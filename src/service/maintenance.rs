// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive setup only. The installer supplies its registered directory, never a list of
//! PIDs to kill. No command line, setup switch or saved preference can grant consent.
mod dialog;

use super::{Host, SshClient, lock_image};
use crate::{i18n, update::install};
use reconsole::{Runtime, windows::WindowsBackend};
use reconsole_platform_windows::{host::Namespace, ipc};
use reconsole_protocol::valid_name;
use reconsole_tty::SessionBackend;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::WAIT_TIMEOUT,
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

// Retain each kernel process object through review. A second inventory must match the
// first, including the seat state; PIDs alone are not identities after process exit.
struct Process {
    pid: u32,
    handle: OwnedHandle,
}

impl Process {
    fn pin(pid: u32) -> io::Result<Self> {
        // SAFETY: only synchronization rights, never PROCESS_TERMINATE.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            pid,
            handle: unsafe { OwnedHandle::from_raw_handle(handle) },
        })
    }

    fn live(&self) -> bool {
        // SAFETY: the handle stays owned throughout the wait.
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }

    fn wait(&self, until: Instant) -> io::Result<()> {
        let ms = until.saturating_duration_since(Instant::now()).as_millis() as u32;
        // SAFETY: the handle stays owned throughout the wait.
        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), ms) } {
            0 => Ok(()),
            WAIT_TIMEOUT => Err(io::ErrorKind::TimedOut.into()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

struct Manager {
    process: Process,
    clients: Vec<SshClient>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Access {
    Registered,
    DirectUser,
}

struct Seat {
    process: Process,
    attached: bool,
    access: Access,
}

#[derive(Default)]
struct Inventory {
    managers: BTreeMap<String, Manager>,
    seats: BTreeMap<(String, String), Seat>,
}

impl Inventory {
    fn is_empty(&self) -> bool {
        self.managers.is_empty() && self.seats.is_empty()
    }

    fn matches(&self, next: &Self) -> bool {
        self.managers.len() == next.managers.len()
            && self.seats.len() == next.seats.len()
            && self.managers.iter().all(|(name, old)| {
                old.process.live()
                    && next.managers.get(name).is_some_and(|new| {
                        old.process.pid == new.process.pid && old.clients == new.clients
                    })
            })
            && self.seats.iter().all(|(name, old)| {
                old.process.live()
                    && next.seats.get(name).is_some_and(|new| {
                        old.process.pid == new.process.pid
                            && old.attached == new.attached
                            && old.access == new.access
                    })
            })
    }
}

struct Installation<'a> {
    dir: &'a Path,
    cli: PathBuf,
    _images: [File; 2],
}

impl<'a> Installation<'a> {
    fn open(dir: &'a Path) -> io::Result<Self> {
        ipc::service_user()?;
        // Do not follow the user's optional TERRATERM_RECONSOLE_DIR override. The
        // installed CLI is the only image the Windows manager accepts as its owner.
        let cli = dir.join("reconsole.exe");
        let lock = |path: &Path| lock_image(path, "Invalid local image").map_err(io::Error::other);
        let images = [lock(&cli)?, lock(&dir.join("OpenConsole.exe"))?];
        Ok(Self {
            dir,
            cli,
            _images: images,
        })
    }

    fn manager<'b>(&self, instance: &'b str) -> Host<'b> {
        Host {
            exe: self.cli.clone(),
            instance,
        }
    }

    // Unregistered `reconsole direct --auth user` hosts have no registry entry.
    // Use only the SDK's user-authenticated reply on a verified local host. Never
    // retry a failed key proof here or send a termination without a PID and seat.
    fn direct(
        &self,
        instance: &str,
        name: &str,
        end: Option<&Seat>,
    ) -> io::Result<serde_json::Value> {
        let scope = Namespace::with_identity(
            instance,
            ipc::Identity::current()?.with_host_directory(self.dir)?,
        )?;
        let until = Instant::now() + Duration::from_millis(1500);
        let (stream, peer) = scope.identity().open_host_process(
            &scope.pipe_name(name, "ctl")?,
            end.map(|s| s.process.pid),
            until,
        )?;
        let (method, params) = match end {
            None => ("session.info", serde_json::json!({})),
            Some(seat) => (
                "session.terminate_if",
                serde_json::json!({"attached":seat.attached}),
            ),
        };
        let mut ctl = stream.deadline(until);
        reconsole_tty::write_request(&mut ctl, method, &params)?;
        reconsole_tty::read_user_reply(
            &mut ctl,
            method,
            peer.id(),
            scope.name(),
            scope.owner(),
            name,
        )
    }

    fn seat(&self, instance: &str, name: &str) -> io::Result<Option<Seat>> {
        let backend = WindowsBackend::with_host_directory(instance, self.dir)?;
        let (host, access) = if backend.has_credential(name)? {
            let Some(info) = backend.info(name)? else {
                return Ok(None);
            };
            (info, Access::Registered)
        } else {
            if backend
                .directory()
                .join(format!("session-{name}.json"))
                .try_exists()?
            {
                return Ok(None);
            }
            let info = serde_json::from_value(self.direct(instance, name, None)?)?;
            (info, Access::DirectUser)
        };
        Ok(Some(Seat {
            process: Process::pin(host.pid)?,
            attached: host.attached,
            access,
        }))
    }

    async fn scan(&self) -> io::Result<Inventory> {
        let identity = ipc::Identity::current()?;
        let user = identity.user()?;
        let service = format!("reconsole-service.v1.{user}.");
        let session = format!("reconsole.v1.{user}.{}.", identity.logon()?);
        let mut namespaces = BTreeSet::new();
        let mut result = Inventory::default();
        // Names are discovery hints only. Both the CLI and the host SDK verify
        // the kernel pipe peer, account, logon and image before accepting a row.
        for pipe in fs::read_dir(r"\\.\pipe\")? {
            let name = pipe?.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(instance) = name.strip_prefix(&service).filter(|s| valid_name(s)) {
                namespaces.insert(instance.to_ascii_lowercase());
                continue;
            }
            let Some((instance, name)) = name
                .strip_prefix(&session)
                .and_then(|tail| tail.strip_suffix(".ctl"))
                .and_then(|tail| tail.split_once('.'))
            else {
                continue;
            };
            if !valid_name(instance) || !valid_name(name) {
                continue;
            }
            if let Ok(Some(seat)) = self.seat(instance, name) {
                result
                    .seats
                    .insert((instance.to_owned(), name.to_owned()), seat);
            }
        }
        for instance in namespaces {
            let backend = WindowsBackend::new(&instance)?;
            if !backend.directory().is_dir() {
                continue;
            }
            let cli = self.manager(&instance);
            // The endpoint name is account-wide. Another installation may own it.
            let Ok(Some(pid)) = cli.manager_pid().await else {
                continue;
            };
            let process = Process::pin(pid)?;
            let mut clients = cli.clients().await.map_err(io::Error::other)?;
            clients.sort_unstable();
            result
                .managers
                .insert(instance, Manager { process, clients });
        }
        Ok(result)
    }

    async fn close_confirmed(&self, approved: &Inventory) -> io::Result<()> {
        let changed = || io::Error::from(io::ErrorKind::ResourceBusy);
        if !approved.matches(&self.scan().await?) {
            return Err(changed());
        }
        let mut runtimes = BTreeMap::new();
        for ((instance, name), seat) in &approved.seats {
            if !seat.process.live() {
                return Err(changed());
            }
            if seat.access == Access::DirectUser {
                self.direct(instance, name, Some(seat))?;
                continue;
            }
            if !runtimes.contains_key(instance) {
                let backend = WindowsBackend::with_host_directory(instance, self.dir)?;
                runtimes.insert(instance, Runtime::from_backend(backend)?);
            }
            runtimes[instance]
                .get(name)?
                .terminate_if(seat.process.pid, seat.attached)?;
        }
        let until = Instant::now() + Duration::from_secs(5);
        for seat in approved.seats.values() {
            seat.process.wait(until)?;
        }
        // Ending an attached session can remove a channel. Never disconnect a
        // newly arrived client or stop a replacement manager on stale consent.
        let remaining = self.scan().await?;
        if !remaining.seats.is_empty() || remaining.managers.len() != approved.managers.len() {
            return Err(changed());
        }
        for (instance, now) in remaining.managers {
            let old = approved.managers.get(&instance).ok_or_else(changed)?;
            let cli = self.manager(&instance);
            if now.process.pid != old.process.pid
                || !old.process.live()
                || !clients_subset(&now.clients, &old.clients)
                || cli.manager_pid().await.map_err(io::Error::other)? != Some(old.process.pid)
            {
                return Err(changed());
            }
            let stopped: bool = cli
                .call(&["service", "stop"], "Cannot stop ReConsole")
                .await
                .map_err(io::Error::other)?;
            if !stopped {
                return Err(changed());
            }
            old.process.wait(Instant::now() + Duration::from_secs(5))?;
        }
        Ok(())
    }
}

fn clients_subset(now: &[SshClient], approved: &[SshClient]) -> bool {
    now.iter().all(|client| {
        approved.iter().any(|old| {
            old.name == client.name
                && old.app == client.app
                && old.platform == client.platform
                && client.connections <= old.connections
        })
    })
}

/// Private installer entry point. Exit 0 requests another exclusive-file check;
/// neither a successful dialog nor a successful RPC implies the files are free.
pub fn review_installation(mut args: impl Iterator<Item = String>) -> ExitCode {
    let (Some(mode), Some(language), Some(dir), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        return ExitCode::FAILURE;
    };
    let removing = match mode.as_str() {
        "install" => false,
        "uninstall" => true,
        _ => return ExitCode::FAILURE,
    };
    i18n::set(match language.as_str() {
        "english" => i18n::Lang::EnUs,
        "chinesesimplified" => i18n::Lang::ZhCn,
        _ => return ExitCode::FAILURE,
    });
    let dir = Path::new(&dir);
    if !install::matches_directory(dir) {
        return ExitCode::FAILURE;
    }
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::FAILURE;
    };
    let installation = Installation::open(dir);
    let inventory = installation
        .as_ref()
        .ok()
        .and_then(|i| rt.block_on(i.scan()).ok());
    match dialog::review(dir, removing, inventory.as_ref()) {
        dialog::Choice::Recheck => ExitCode::SUCCESS,
        dialog::Choice::Close => {
            let (Ok(i), Some(approved)) = (installation, inventory) else {
                return ExitCode::FAILURE;
            };
            if !approved.is_empty()
                && install::matches_directory(dir)
                && rt.block_on(i.close_confirmed(&approved)).is_ok()
            {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(3)
            }
        }
        dialog::Choice::Cancel => ExitCode::from(2),
        dialog::Choice::Failed => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection() -> Inventory {
        let mut inventory = Inventory::default();
        inventory.seats.insert(
            ("lab".into(), "build".into()),
            Seat {
                process: Process::pin(std::process::id()).unwrap(),
                attached: false,
                access: Access::Registered,
            },
        );
        inventory
    }

    #[test]
    fn a_confirmed_selection_cannot_follow_a_replacement_or_changed_seat() {
        let before = selection();
        let mut now = selection();
        assert!(before.matches(&now));
        let seat = now.seats.values_mut().next().unwrap();
        seat.attached = true;
        assert!(!before.matches(&now));
        let mut now = selection();
        now.seats.values_mut().next().unwrap().access = Access::DirectUser;
        assert!(!before.matches(&now));
        let mut now = selection();
        now.seats.values_mut().next().unwrap().process.pid += 1;
        assert!(!before.matches(&now));
        let mut now = selection();
        let (_, seat) = now.seats.pop_first().unwrap();
        now.seats.insert(("other".into(), "build".into()), seat);
        assert!(!before.matches(&now));
        assert!(!Inventory::default().matches(&before));
    }

    #[test]
    fn a_new_client_or_channel_requires_another_review() {
        let client = |name: &str, count| SshClient {
            name: name.into(),
            app: "terraterm".into(),
            platform: "android".into(),
            connections: std::num::NonZeroU64::new(count).unwrap(),
        };
        let approved = [client("phone", 2)];
        assert!(clients_subset(&[client("phone", 1)], &approved));
        assert!(!clients_subset(&[client("phone", 3)], &approved));
        assert!(!clients_subset(&[client("laptop", 1)], &approved));
    }
}
