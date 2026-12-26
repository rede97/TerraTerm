// SPDX-License-Identifier: GPL-3.0-or-later
//! Owner commands only. The CLI authenticates the manager and owns device storage.
use crate::{i18n::tr, profiles, remote};
use reconsole_protocol::valid_name;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    env,
    fs::File,
    os::windows::{fs::MetadataExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::PathBuf,
    process::Stdio,
    sync::mpsc::{self, Receiver},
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
use zeroize::Zeroizing;

pub(super) type Result<T, E = &'static str> = std::result::Result<T, E>;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Role {
    Observe,
    Control,
    Manage,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
pub(super) struct Grant {
    pub role: Role,
    // Only an explicit JSON null means all sessions. A missing scope is not a grant.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub session: Option<String>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
pub(super) struct Device {
    pub name: String,
    pub fingerprint: String,
    #[serde(flatten)]
    pub grant: Grant,
}

#[derive(Default, Deserialize)]
pub(super) struct Devices {
    pub pair_id: Option<u64>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub pending: Option<Device>,
    pub devices: Vec<Device>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Running {
    pub pid: u32,
    pub allow_ssh: bool,
}

/// Saved policy and the running process can legitimately differ until restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Policy {
    registered: bool,
    pub allow_ssh: bool,
    pub sign_in: bool,
    pub on_demand: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
    AllowSsh,
    SignIn,
    OnDemand,
}

impl Policy {
    // Changing one switch never silently enables another way into the account.
    // Older, conflicting registrations must still be possible to turn off.
    pub fn toggled(mut self, setting: Setting) -> Option<Self> {
        match setting {
            Setting::AllowSsh if !self.on_demand || !self.allow_ssh => {
                self.allow_ssh = !self.allow_ssh
            }
            Setting::SignIn if !self.on_demand || self.sign_in => self.sign_in = !self.sign_in,
            Setting::OnDemand if self.on_demand || (self.allow_ssh && !self.sign_in) => {
                self.on_demand = !self.on_demand
            }
            _ => return None,
        }
        self.registered |= setting != Setting::OnDemand || self.on_demand;
        Some(self)
    }
}

#[derive(Deserialize)]
struct Status {
    service: String,
    running: bool,
    pid: Option<u32>,
    allow_ssh: Option<bool>,
}

impl Status {
    fn running(&self, instance: &str) -> Result<Option<Running>> {
        if !self.service.eq_ignore_ascii_case(instance) {
            return Err(invalid());
        }
        match (self.running, self.pid, self.allow_ssh) {
            (false, None, None) => Ok(None),
            (true, Some(pid), Some(allow_ssh)) if pid != 0 => Ok(Some(Running { pid, allow_ssh })),
            _ => Err(invalid()),
        }
    }
}

#[derive(Deserialize)]
struct LauncherStatus {
    #[serde(flatten)]
    status: Status,
    installed: bool,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    startup_entry: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    startup_allow_ssh: Option<bool>,
    ssh_on_demand: bool,
}

impl LauncherStatus {
    fn policy(&self) -> Result<Policy> {
        if self.installed != self.startup_allow_ssh.is_some()
            || (!self.installed && self.startup_entry.is_some())
        {
            return Err(invalid());
        }
        Ok(Policy {
            registered: self.installed,
            allow_ssh: self
                .startup_allow_ssh
                .or(self.status.allow_ssh)
                .unwrap_or(false),
            sign_in: self.startup_entry.is_some(),
            on_demand: self.ssh_on_demand,
        })
    }
}

pub(super) type Expected = (Option<Running>, Option<Policy>);

pub(super) struct Offer {
    pub key: Zeroizing<String>,
    pub qr: Option<qrcode::QrCode>,
    pub expires: Instant,
}

pub(super) struct Snapshot {
    pub service: Option<Running>,
    pub policy: Option<Policy>,
    pub access: Devices,
    pub offer: Option<Offer>,
}

pub(super) enum Request {
    Refresh,
    Start(bool),
    Restart(bool),
    Stop,
    Toggle(Setting),
    Invite { digits: bool },
    Cancel(u64),
    Approve(Device),
    Revoke(Device),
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
    if !profiles::local_path(&path) {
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
        .open(&path)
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
    Ok((path, file))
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

    async fn launcher<T: DeserializeOwned>(&self, args: &[&str]) -> Result<T> {
        let error = tr(
            "Cannot update startup settings. Check luncher.exe and which installation owns this service.",
        );
        let (path, _image) = executable("luncher.exe").map_err(|_| error)?;
        let mut cli = Command::new(path);
        cli.args(["--service", self.instance]).args(args);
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
        // stdout can contain a pairing secret. Never forward it or parser
        // errors into diagnostics, even on failure.
        let bytes = Zeroizing::new(output.stdout);
        if !output.status.success() {
            return Err(error);
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid())
    }

    async fn status(&self, management: bool) -> Result<Expected> {
        // The launcher also queries the adjacent manager. Missing or foreign
        // registrations must not prevent manual control or device revocation.
        if management && let Ok(info) = self.launcher::<LauncherStatus>(&["status"]).await {
            return Ok((info.status.running(self.instance)?, Some(info.policy()?)));
        }
        let status: Status = self
            .call(
                &["service", "status"],
                tr("Cannot check ReConsole. Verify the installation and Windows account."),
            )
            .await?;
        Ok((status.running(self.instance)?, None))
    }

    async fn configure(&self, old: Policy, next: Policy) -> Result<()> {
        if old.registered != next.registered || old.allow_ssh != next.allow_ssh {
            let args: &[&str] = match (next.sign_in, next.allow_ssh) {
                (true, true) => &["install", "--allow-ssh"],
                (true, false) => &["install"],
                (false, true) => &["install", "--disabled", "--allow-ssh"],
                (false, false) => &["install", "--disabled"],
            };
            self.set(args).await?;
        } else if old.sign_in != next.sign_in {
            self.set(&[if next.sign_in { "enable" } else { "disable" }])
                .await?;
        }
        if old.on_demand != next.on_demand {
            #[derive(Deserialize)]
            struct ColdStart {
                service: String,
                ssh_on_demand: bool,
            }
            let action = if next.on_demand {
                "ssh-enable"
            } else {
                "ssh-disable"
            };
            let result: ColdStart = self.launcher(&[action]).await?;
            if !result.service.eq_ignore_ascii_case(self.instance)
                || result.ssh_on_demand != next.on_demand
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    async fn set(&self, args: &[&str]) -> Result<()> {
        if self.launcher::<bool>(args).await? {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    async fn devices(&self) -> Result<Devices> {
        let list: Devices = self
            .call(
                &["devices"],
                tr("Cannot read devices. Check the local service and update ReConsole."),
            )
            .await?;
        if list.pending.is_some() && list.pair_id.is_none() {
            return Err(tr(
                "Update ReConsole and restart its service before pairing.",
            ));
        }
        for device in list.pending.iter().chain(&list.devices) {
            if !valid_name(&device.name)
                || device
                    .grant
                    .session
                    .as_deref()
                    .is_some_and(|s| !valid_name(s))
                || !device.fingerprint.strip_prefix("SHA256:").is_some_and(|s| {
                    s.len() == 43
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
                })
            {
                return Err(invalid());
            }
        }
        Ok(list)
    }

    async fn invite(&self, digits: bool) -> Result<(u64, Offer)> {
        #[derive(Deserialize)]
        struct Invitation {
            key: String,
            pair_id: u64,
            expires_in: u64,
        }
        let start = Instant::now();
        let reply: Invitation = self
            .call(
                if digits {
                    &["pair", "--digits"]
                } else {
                    &["pair"]
                },
                tr("Cannot create an invite. Check that the service allows SSH."),
            )
            .await?;
        let key = Zeroizing::new(reply.key);
        if reply.expires_in != 600 {
            return Err(invalid());
        }
        let qr = if digits && remote::pairing_code(&key) {
            None
        } else if !digits
            && remote::pairing_service(&key).is_some_and(|s| s.eq_ignore_ascii_case(self.instance))
        {
            Some(qrcode::QrCode::new(key.as_bytes()).map_err(|_| invalid())?)
        } else {
            return Err(invalid());
        };
        Ok((
            reply.pair_id,
            Offer {
                key,
                qr,
                expires: start + Duration::from_secs(reply.expires_in),
            },
        ))
    }

    async fn confirm(&self, args: &[&str], error: &'static str) -> Result<()> {
        if self.call::<bool>(args, error).await? {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    async fn run(
        &self,
        expected: Expected,
        management: bool,
        request: Request,
    ) -> Result<Snapshot> {
        // An open confirmation is for a specific process and saved policy.
        let (mut service, mut policy) = self.status(management).await?;
        let changed = tr("The service or device changed. Refresh and review it again.");
        if !matches!(request, Request::Refresh) && (service, policy) != expected {
            return Err(changed);
        }
        match request {
            Request::Refresh => {}
            Request::Toggle(setting) => {
                let old = policy.ok_or(changed)?;
                let next = old.toggled(setting).ok_or(changed)?;
                self.configure(old, next).await?;
                let (running, saved) = self.status(true).await?;
                if running != service || saved != Some(next) {
                    return Err(changed);
                }
                policy = saved;
            }
            Request::Start(_) | Request::Stop | Request::Restart(_) => {
                if matches!(request, Request::Start(_)) != service.is_none() {
                    return Err(changed);
                }
                if service.is_some() {
                    self.confirm(
                        &["service", "stop"],
                        tr("Cannot stop ReConsole. Refresh and check the running service."),
                    )
                    .await?;
                    service = None;
                }
                if let Request::Start(ssh) | Request::Restart(ssh) = request {
                    let args: &[&str] = if ssh {
                        &["service", "start", "--allow-ssh"]
                    } else {
                        &["service", "start"]
                    };
                    #[derive(Deserialize)]
                    struct Started {
                        pid: u32,
                    }
                    let started: Started = self.call(args, tr("Cannot start ReConsole. Check for another manager or a conflicting installation.")).await?;
                    service = Some(Running {
                        pid: started.pid,
                        allow_ssh: ssh,
                    });
                }
                let (actual, saved) = self.status(management).await?;
                if actual != service {
                    return Err(changed);
                }
                policy = saved;
            }
            Request::Invite { digits } if service.is_some_and(|s| s.allow_ssh) => {
                let mut access = self.devices().await?;
                if access.pending.is_some() {
                    return Err(changed);
                }
                let (id, offer) = self.invite(digits).await?;
                access.pair_id = Some(id);
                return Ok(Snapshot {
                    service,
                    policy,
                    access,
                    offer: Some(offer),
                });
            }
            Request::Cancel(id) if self.devices().await?.pair_id == Some(id) => {
                self.confirm(
                    &["pair", "cancel"],
                    tr("Cannot cancel the invite. Refresh and check the service."),
                )
                .await?;
            }
            Request::Approve(device) if self.devices().await?.pending.as_ref() == Some(&device) => {
                self.confirm(
                    &[
                        "devices",
                        "approve",
                        "--",
                        &device.name,
                        &device.fingerprint,
                    ],
                    tr("Approval failed. Check the device fingerprint or create a new invitation."),
                )
                .await?;
            }
            Request::Revoke(device) if self.devices().await?.devices.contains(&device) => {
                self.confirm(
                    &["devices", "revoke", "--", &device.name],
                    tr("Cannot revoke this device. Refresh and check its registration."),
                )
                .await?;
            }
            _ => return Err(changed),
        }
        let access = if service.is_some() {
            self.devices().await?
        } else {
            Devices::default()
        };
        Ok(Snapshot {
            service,
            policy,
            access,
            offer: None,
        })
    }
}

pub(super) fn submit(
    instance: String,
    expected: Expected,
    management: bool,
    request: Request,
    wake: cpui::Waker,
) -> Result<Receiver<Result<Snapshot>>> {
    let (tx, rx) = mpsc::channel();
    let unavailable = tr("Cannot start a ReConsole worker. Try again.");
    std::thread::Builder::new()
        .name("TerraTerm device access".into())
        .spawn(move || {
            let run = || {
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
                    .map_err(|_| unavailable)?
                    .block_on(host.run(expected, management, request))
            };
            if tx.send(run()).is_ok() {
                wake.wake();
            }
        })
        .map_err(|_| unavailable)?;
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_and_ssh_cold_start_are_explicit_and_mutually_exclusive() {
        let initial = Policy {
            registered: false,
            sign_in: false,
            allow_ssh: false,
            on_demand: false,
        };
        assert!(initial.toggled(Setting::OnDemand).is_none());
        let ssh = initial.toggled(Setting::AllowSsh).unwrap();
        assert!(ssh.registered && ssh.allow_ssh && !ssh.sign_in && !ssh.on_demand);
        let cold = ssh.toggled(Setting::OnDemand).unwrap();
        assert!(cold.toggled(Setting::SignIn).is_none());
        assert!(cold.toggled(Setting::AllowSsh).is_none());
        assert_eq!(cold.toggled(Setting::OnDemand), Some(ssh));
        let desktop = ssh.toggled(Setting::SignIn).unwrap();
        assert!(desktop.toggled(Setting::OnDemand).is_none());
        let local = desktop.toggled(Setting::AllowSsh).unwrap();
        assert!(local.sign_in && !local.allow_ssh);
    }

    #[test]
    fn live_ssh_and_saved_ssh_can_differ_until_restart() {
        let reply: LauncherStatus = serde_json::from_str(r#"{"service":"dev","running":true,"pid":18,"allow_ssh":true,"installed":true,"startup_entry":null,"startup_allow_ssh":false,"ssh_on_demand":false}"#).unwrap();
        assert!(reply.status.running("dev").unwrap().unwrap().allow_ssh);
        assert!(!reply.policy().unwrap().allow_ssh);
        assert!(reply.status.running("other").is_err());
        assert!(
            LauncherStatus {
                installed: false,
                ..reply
            }
            .policy()
            .is_err()
        );
    }

    #[test]
    fn a_missing_session_is_not_unrestricted_access() {
        assert!(serde_json::from_str::<Grant>(r#"{"role":"observe"}"#).is_err());
        let all: Grant = serde_json::from_str(r#"{"role":"observe","session":null}"#).unwrap();
        assert!(all.session.is_none());
    }
}
