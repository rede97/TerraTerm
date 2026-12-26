// SPDX-License-Identifier: GPL-3.0-or-later
//! Owner commands only. The CLI authenticates the manager and owns device storage.
use crate::{i18n::tr, profiles};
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

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Role {
    #[default]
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
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub pending: Option<Device>,
    pub devices: Vec<Device>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Running {
    pub pid: u32,
    pub allow_ssh: bool,
}

pub(super) struct Offer {
    pub code: Zeroizing<String>,
    pub expires: Instant,
    pub grant: Grant,
}

pub(super) struct Snapshot {
    pub service: Option<Running>,
    pub access: Devices,
    pub offer: Option<Offer>,
}

pub(super) enum Request {
    Refresh,
    Start(bool),
    Stop,
    Invite(Grant),
    Cancel(Option<Device>),
    Approve(Device, Zeroizing<String>),
    Revoke(Device),
}

pub(super) fn eight_digits(text: &str) -> bool {
    text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit())
}

fn invalid() -> &'static str {
    tr("Invalid ReConsole service reply")
}

fn executable() -> Result<(PathBuf, File)> {
    let missing = tr(
        "Install reconsole.exe beside TerraTerm or set TERRATERM_RECONSOLE_DIR to its local folder.",
    );
    let path = match env::var_os("TERRATERM_RECONSOLE_DIR") {
        Some(dir) => PathBuf::from(dir).join("reconsole.exe"),
        None => env::current_exe()
            .map_err(|_| missing)?
            .with_file_name("reconsole.exe"),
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
        cli.current_dir(self.exe.parent().ok_or_else(invalid)?)
            .creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .args(["--service", self.instance, "--json"])
            .args(args);
        let output = timeout(Duration::from_secs(12), cli.output())
            .await
            .map_err(|_| tr("ReConsole timed out. Refresh before trying again."))?
            .map_err(|_| {
                tr("Cannot run the local reconsole.exe. Check its installation and permissions.")
            })?;
        // The invite and QR token both appear in stdout. Never forward process
        // output or parser errors into diagnostics, even on failure.
        let bytes = Zeroizing::new(output.stdout);
        if !output.status.success() {
            return Err(error);
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid())
    }

    async fn status(&self) -> Result<Option<Running>> {
        #[derive(Deserialize)]
        struct Status {
            service: String,
            running: bool,
            pid: Option<u32>,
            allow_ssh: Option<bool>,
        }
        let status: Status = self
            .call(
                &["service", "status"],
                tr("Cannot check ReConsole. Verify the installation and Windows account."),
            )
            .await?;
        if !status.service.eq_ignore_ascii_case(self.instance) {
            return Err(invalid());
        }
        match (status.running, status.pid, status.allow_ssh) {
            (false, None, None) => Ok(None),
            (true, Some(pid), Some(allow_ssh)) if pid != 0 => Ok(Some(Running { pid, allow_ssh })),
            _ => Err(invalid()),
        }
    }

    async fn devices(&self) -> Result<Devices> {
        let list: Devices = self
            .call(
                &["devices"],
                tr("Cannot read devices. Check the local service and update ReConsole."),
            )
            .await?;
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

    async fn invite(&self, grant: Grant) -> Result<Offer> {
        #[derive(Deserialize)]
        struct Invitation {
            code: String,
            expires_in: u64,
            #[serde(flatten)]
            grant: Grant,
        }
        let scope;
        let mut args = vec!["pair"];
        if let Some(name) = &grant.session {
            scope = format!("--session={name}");
            args.push(&scope);
        }
        match grant.role {
            Role::Observe => {}
            Role::Control => args.push("--control"),
            Role::Manage => args.push("--manage"),
        }
        let start = Instant::now();
        let reply: Invitation = self
            .call(
                &args,
                tr("Cannot create an invite. Check that the service allows SSH."),
            )
            .await?;
        let code = Zeroizing::new(reply.code);
        let expires = start
            .checked_add(Duration::from_secs(reply.expires_in))
            .ok_or_else(invalid)?;
        if !eight_digits(&code) || reply.grant != grant || expires <= Instant::now() {
            return Err(invalid());
        }
        Ok(Offer {
            code,
            expires,
            grant,
        })
    }

    async fn confirm(&self, args: &[&str], error: &'static str) -> Result<()> {
        if self.call::<bool>(args, error).await? {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    async fn run(&self, expected: Option<Running>, request: Request) -> Result<Snapshot> {
        // Recheck identity at the point of use. Never stop a replacement
        // manager or apply an old confirmation to a recycled device name.
        let mut service = self.status().await?;
        let changed = tr("The service or device changed. Refresh and review it again.");
        if !matches!(request, Request::Refresh) && service != expected {
            return Err(changed);
        }
        match request {
            Request::Refresh => {}
            Request::Start(ssh) if service.is_none() => {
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
                service = self.status().await?;
                if service
                    != Some(Running {
                        pid: started.pid,
                        allow_ssh: ssh,
                    })
                {
                    return Err(changed);
                }
            }
            Request::Stop if service.is_some() => {
                self.confirm(
                    &["service", "stop"],
                    tr("Cannot stop ReConsole. Refresh and check the running service."),
                )
                .await?;
                service = self.status().await?;
            }
            Request::Invite(grant) if service.is_some_and(|s| s.allow_ssh) => {
                let access = self.devices().await?;
                if access.pending.is_some() {
                    return Err(changed);
                }
                let offer = Some(self.invite(grant).await?);
                return Ok(Snapshot {
                    service,
                    access,
                    offer,
                });
            }
            Request::Cancel(pending) if self.devices().await?.pending == pending => {
                self.confirm(
                    &["pair", "cancel"],
                    tr("Cannot cancel the invite. Refresh and check the service."),
                )
                .await?;
            }
            Request::Approve(device, code)
                if eight_digits(&code)
                    && self.devices().await?.pending.as_ref() == Some(&device) =>
            {
                self.confirm(&["devices", "approve", "--", &device.name, &code], tr("Approval failed. Refresh and check the code on the requesting device or invite it again.")).await?;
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
            access,
            offer: None,
        })
    }
}

pub(super) fn submit(
    instance: String,
    expected: Option<Running>,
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
                let (exe, _image) = executable()?;
                let host = Host {
                    exe,
                    instance: &instance,
                };
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| unavailable)?
                    .block_on(host.run(expected, request))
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
    fn a_missing_session_is_not_unrestricted_access() {
        assert!(serde_json::from_str::<Grant>(r#"{"role":"observe"}"#).is_err());
        let all: Grant = serde_json::from_str(r#"{"role":"observe","session":null}"#).unwrap();
        assert!(all.session.is_none());
    }

    #[test]
    fn confirmation_preserves_leading_zeroes_and_rejects_non_ascii() {
        assert!(eight_digits("00001234"));
        for wrong in ["1234", "123456789", "12é4567", "+1234567", "1234567 "] {
            assert!(!eight_digits(wrong));
        }
    }
}
