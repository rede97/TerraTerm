// SPDX-License-Identifier: GPL-3.0-or-later
//! Local owner commands only. The CLI authenticates the manager; namespace
//! settings use the workspace's existing ReConsole runtime.
pub(crate) mod maintenance;
use crate::{i18n::tr, profiles};
use reconsole::Runtime;
use reconsole_protocol::valid_name;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    env,
    fs::File,
    os::windows::{fs::MetadataExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::PathBuf,
    process::Stdio,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use tokio::{process::Command, time::timeout};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_NAME_OPENED, FILE_SHARE_READ, GetDriveTypeW, GetFinalPathNameByHandleW,
        SECURITY_ANONYMOUS, VOLUME_NAME_GUID,
    },
    System::{
        Threading::CREATE_NO_WINDOW,
        WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    },
};

type Result<T, E = &'static str> = std::result::Result<T, E>;

/// Labels are supplied by the SSH client, not verified by the account.
#[derive(Deserialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct SshClient {
    pub name: String,
    pub app: String,
    pub platform: String,
    pub connections: std::num::NonZeroU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    Unregistered,
    Disabled,
    Enabled,
}

impl Startup {
    fn toggle(self) -> (&'static str, Self) {
        match self {
            Self::Unregistered => ("install", Self::Enabled),
            Self::Disabled => ("enable", Self::Enabled),
            Self::Enabled => ("disable", Self::Disabled),
        }
    }
}

#[derive(Deserialize)]
struct Status {
    service: String,
    running: bool,
    pid: Option<u32>,
}

impl Status {
    fn running_pid(&self, instance: &str) -> Result<Option<u32>> {
        if !self.service.eq_ignore_ascii_case(instance)
            || self.running != self.pid.is_some()
            || self.pid == Some(0)
        {
            return Err(invalid());
        }
        Ok(self.pid)
    }
}

#[derive(Deserialize)]
struct LauncherStatus {
    #[serde(flatten)]
    status: Status,
    installed: bool,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    startup_entry: Option<String>,
}

impl LauncherStatus {
    fn startup(&self) -> Result<Startup> {
        match (self.installed, self.startup_entry.is_some()) {
            (false, false) => Ok(Startup::Unregistered),
            (true, false) => Ok(Startup::Disabled),
            (true, true) => Ok(Startup::Enabled),
            (false, true) => Err(invalid()),
        }
    }
}

type Expected = (Option<u32>, Option<Startup>);

pub struct Snapshot {
    pub pid: Option<u32>,
    pub startup: Option<Startup>,
    // Older managers may support service controls but not the client list.
    pub clients: Option<Result<Vec<SshClient>>>,
}

pub enum Request {
    Refresh,
    Start,
    Restart,
    Stop,
    ToggleSignIn,
}

pub struct Task<T>(Receiver<Result<T>>);

impl<T> Task<T> {
    pub fn poll(&mut self) -> Option<Result<T>> {
        match self.0.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(unavailable())),
            Ok(result) => Some(result),
        }
    }
}

struct Pending {
    task: Task<Snapshot>,
    changing: bool,
}

pub struct Client {
    pub instance: String,
    pub state: Option<Snapshot>,
    pub error: Option<&'static str>,
    pending: Option<Pending>,
    refresh: Instant,
}

impl Client {
    pub fn new(instance: String) -> Self {
        Self {
            instance,
            state: None,
            error: None,
            pending: None,
            refresh: Instant::now(),
        }
    }

    /// Require fresh status and configuration when reopening settings.
    pub fn clear(&mut self) {
        self.state = None;
        self.pending = None;
        self.error = None;
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn busy(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.changing || self.state.is_none())
    }

    pub fn submit(&mut self, request: Request, wake: cpui::Waker) {
        self.error = None;
        let expected = self
            .state
            .as_ref()
            .map(|s| (s.pid, s.startup))
            .unwrap_or_default();
        // A click supersedes an in-flight read, never a mutation. The worker
        // rechecks the exact state the user saw before applying the change.
        let changing = !matches!(request, Request::Refresh);
        match request {
            Request::Refresh => {}
            Request::Start => crate::diagnostics::event("service.start"),
            Request::Restart => crate::diagnostics::event("service.restart"),
            Request::Stop => crate::diagnostics::event("service.stop"),
            Request::ToggleSignIn => crate::diagnostics::event("service.startup.toggle"),
        }
        self.pending = None;
        match submit(self.instance.clone(), expected, request, wake) {
            Ok(task) => self.pending = Some(Pending { task, changing }),
            Err(message) => self.error = Some(message),
        }
    }

    fn receive(&mut self) {
        let Some(pending) = &mut self.pending else {
            return;
        };
        let Some(result) = pending.task.poll() else {
            return;
        };
        let changing = pending.changing;
        self.pending = None;
        self.refresh = Instant::now() + Duration::from_secs(5);
        match result {
            Err(message) => {
                if changing {
                    crate::diagnostics::event("service.change.failed");
                } else {
                    crate::diagnostics::event("service.status.failed");
                }
                self.error = Some(message);
                self.state = None;
            }
            Ok(state) => {
                // An older manager can reject every periodic client list request.
                if matches!(state.clients, Some(Err(_)))
                    && !matches!(
                        self.state.as_ref().and_then(|s| s.clients.as_ref()),
                        Some(Err(_))
                    )
                {
                    crate::diagnostics::event("service.clients.failed");
                }
                self.state = Some(state);
            }
        }
    }

    /// Report the delay until the next read.
    pub fn poll(&mut self) -> Option<Duration> {
        self.receive();
        if self.pending() || self.error.is_some() {
            None
        } else if self.state.is_some() {
            Some(self.refresh.saturating_duration_since(Instant::now()))
        } else {
            Some(Duration::ZERO)
        }
    }
}

fn invalid() -> &'static str {
    tr("Invalid ReConsole service reply")
}

fn executable(program: &str) -> Result<(PathBuf, File)> {
    let missing = tr(
        "Install reconsole.exe beside TerraTerm or set TERRATERM_RECONSOLE_DIR to its local folder.",
    );
    let path = match env::var_os("TERRATERM_RECONSOLE_DIR") {
        Some(dir) => PathBuf::from(dir).join(program),
        None => env::current_exe()
            .map_err(|_| missing)?
            .with_file_name(program),
    };
    let file = lock_image(&path, missing)?;
    Ok((path, file))
}

fn lock_image(path: &std::path::Path, missing: &'static str) -> Result<File> {
    if !profiles::local_path(path) {
        return Err(missing);
    }
    let bytes = path.as_os_str().as_encoded_bytes();
    let root = [bytes[0] as u16, b':' as u16, b'\\' as u16, 0];
    // Reject alternate streams and mapped shares before opening the selected image.
    if bytes[2..].contains(&b':')
        || !matches!(
            unsafe { GetDriveTypeW(root.as_ptr()) },
            DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK
        )
    {
        return Err(missing);
    }
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .security_qos_flags(SECURITY_ANONYMOUS)
        .open(path)
        .map_err(|_| missing)?;
    let meta = file.metadata().map_err(|_| missing)?;
    // A parent junction can still redirect a drive path to a share. Require a
    // local volume GUID and hold the image open without write/delete sharing.
    let local = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            VOLUME_NAME_GUID | FILE_NAME_OPENED,
        )
    };
    if local == 0
        || !meta.is_file()
        || meta.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE) != 0
    {
        return Err(missing);
    }
    Ok(file)
}

struct Host<'a> {
    exe: PathBuf,
    instance: &'a str,
}

impl Host<'_> {
    async fn call<T: DeserializeOwned>(&self, args: &[&str], error: &'static str) -> Result<T> {
        let mut cli = Command::new(&self.exe);
        cli.args(["--service", self.instance, "--json"]).args(args);
        self.invoke(cli, error).await
    }

    async fn launcher<T: DeserializeOwned>(&self, action: &str) -> Result<T> {
        let error = tr(
            "Cannot update startup settings. Check luncher.exe and which installation owns this service.",
        );
        let (path, _image) = executable("luncher.exe").map_err(|_| error)?;
        let mut cli = Command::new(path);
        cli.args(["--service", self.instance, action]);
        self.invoke(cli, error).await
    }

    async fn invoke<T: DeserializeOwned>(
        &self,
        mut cli: Command,
        error: &'static str,
    ) -> Result<T> {
        cli.current_dir(self.exe.parent().ok_or_else(invalid)?)
            .creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        let output = timeout(Duration::from_secs(12), cli.output())
            .await
            .map_err(|_| tr("ReConsole timed out. Refresh before trying again."))?
            .map_err(|_| {
                tr("Cannot run the local reconsole.exe. Check its installation and permissions.")
            })?;
        if !output.status.success() {
            return Err(error);
        }
        serde_json::from_slice(&output.stdout).map_err(|_| invalid())
    }

    async fn status(&self) -> Result<Expected> {
        // The launcher also queries the adjacent manager. Missing or foreign
        // registrations must not prevent manual control.
        if let Ok(info) = self.launcher::<LauncherStatus>("status").await {
            return Ok((
                info.status.running_pid(self.instance)?,
                Some(info.startup()?),
            ));
        }
        Ok((self.manager_pid().await?, None))
    }

    async fn manager_pid(&self) -> Result<Option<u32>> {
        let status: Status = self
            .call(
                &["service", "status"],
                tr("Cannot check ReConsole. Verify the installation and Windows account."),
            )
            .await?;
        status.running_pid(self.instance)
    }

    async fn clients(&self) -> Result<Vec<SshClient>> {
        let clients: Vec<SshClient> = self
            .call(
                &["clients"],
                tr("Cannot list SSH clients. Check the local service and update ReConsole."),
            )
            .await?;
        for client in &clients {
            if !valid_name(&client.name)
                || !valid_name(&client.app)
                || !valid_name(&client.platform)
            {
                return Err(invalid());
            }
        }
        Ok(clients)
    }

    async fn run(&self, expected: Expected, request: Request) -> Result<Snapshot> {
        let (mut pid, mut startup) = self.status().await?;
        let changed = tr("The service or its settings changed. Refresh and review it again.");
        if !matches!(request, Request::Refresh) && (pid, startup) != expected {
            return Err(changed);
        }
        match request {
            Request::Refresh => {}
            Request::ToggleSignIn => {
                let (action, next) = startup.ok_or(changed)?.toggle();
                if !self.launcher::<bool>(action).await? {
                    return Err(invalid());
                }
                startup = Some(next);
                if self.status().await? != (pid, startup) {
                    return Err(changed);
                }
            }
            Request::Start | Request::Stop | Request::Restart => {
                if matches!(request, Request::Start) != pid.is_none() {
                    return Err(changed);
                }
                if pid.is_some() {
                    let stopped: bool = self
                        .call(
                            &["service", "stop"],
                            tr("Cannot stop ReConsole. Refresh and check the running service."),
                        )
                        .await?;
                    if !stopped {
                        return Err(invalid());
                    }
                    pid = None;
                }
                if matches!(request, Request::Start | Request::Restart) {
                    #[derive(Deserialize)]
                    struct Started {
                        pid: u32,
                    }
                    let started: Started = self
                        .call(
                            &["service", "start"],
                            tr("Cannot start ReConsole. Check for another manager or a conflicting installation."),
                        )
                        .await?;
                    pid = Some(started.pid);
                }
                let (actual, saved) = self.status().await?;
                if actual != pid {
                    return Err(changed);
                }
                startup = saved;
            }
        }
        let clients = if pid.is_some() {
            Some(self.clients().await)
        } else {
            None
        };
        Ok(Snapshot {
            pid,
            startup,
            clients,
        })
    }
}

fn submit(
    instance: String,
    expected: Expected,
    request: Request,
    wake: cpui::Waker,
) -> Result<Task<Snapshot>> {
    worker(wake, move || {
        if !valid_name(&instance) || instance.starts_with('-') {
            return Err(tr("Invalid ReConsole service name"));
        }
        let (exe, _image) = executable("reconsole.exe")?;
        let host = Host {
            exe,
            instance: &instance,
        };
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| unavailable())?
            .block_on(host.run(expected, request))
    })
}

/// History is a namespace preference, even when the manager is stopped or
/// the CLI is unavailable. Recheck the displayed limits before replacing them.
pub fn history(
    runtime: &Runtime,
    change: Option<(u32, u32)>,
    wake: cpui::Waker,
) -> Result<Task<u32>> {
    let runtime = runtime.clone();
    worker(wake, move || {
        if let Some((previous, next)) = change {
            runtime
                .set_history_rows(next, Some(previous))
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        tr("The service or its settings changed. Refresh and review it again.")
                    } else {
                        tr("Cannot save scrollback settings for this service.")
                    }
                })?;
            Ok(next)
        } else {
            runtime
                .history_rows()
                .map_err(|_| tr("Cannot read scrollback settings for this service."))
        }
    })
}

pub fn inspect(
    runtime: &Runtime,
    name: &str,
    wake: cpui::Waker,
) -> Result<Task<reconsole::SessionInfo>> {
    let runtime = runtime.clone();
    let name = name.to_owned();
    worker(wake, move || {
        runtime
            .get(&name)
            .and_then(|s| s.info())
            .map_err(|_| tr("The session was disconnected"))
    })
}

fn unavailable() -> &'static str {
    tr("Cannot start a ReConsole worker. Try again.")
}

fn worker<T: Send + 'static>(
    wake: cpui::Waker,
    run: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<Task<T>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("TerraTerm service settings".into())
        .spawn(move || {
            if tx.send(run()).is_ok() {
                wake.wake();
            }
        })
        .inspect_err(|error| crate::diagnostics::error("service.worker.failed", error.kind()))
        .map_err(|_| unavailable())?;
    Ok(Task(rx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_requires_the_selected_service_and_a_consistent_pid() {
        let mut reply: Status =
            serde_json::from_str(r#"{"service":"dev","running":true,"pid":18}"#).unwrap();
        assert_eq!(reply.running_pid("DEV"), Ok(Some(18)));
        assert!(reply.running_pid("other").is_err());
        reply.pid = Some(0);
        assert!(reply.running_pid("dev").is_err());
        reply.pid = None;
        assert!(reply.running_pid("dev").is_err());
        reply.running = false;
        assert_eq!(reply.running_pid("dev"), Ok(None));
        reply.pid = Some(18);
        assert!(reply.running_pid("dev").is_err());
    }

    #[test]
    fn sign_in_preserves_an_existing_registration_even_when_stopped() {
        let mut reply: LauncherStatus = serde_json::from_str(
            r#"{"service":"dev","running":false,"pid":null,"installed":false,"startup_entry":null}"#,
        )
        .unwrap();
        assert_eq!(reply.status.running_pid("dev"), Ok(None));
        assert_eq!(
            reply.startup().unwrap().toggle(),
            ("install", Startup::Enabled)
        );
        reply.installed = true;
        assert_eq!(
            reply.startup().unwrap().toggle(),
            ("enable", Startup::Enabled)
        );
        reply.startup_entry = Some("ReConsole-dev".into());
        assert_eq!(
            reply.startup().unwrap().toggle(),
            ("disable", Startup::Disabled)
        );
        reply.installed = false;
        assert!(reply.startup().is_err());
    }
}
