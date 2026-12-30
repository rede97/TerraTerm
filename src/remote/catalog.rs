// SPDX-License-Identifier: GPL-3.0-or-later
//! Short-lived, explicitly targeted RPCs for the host's launcher and history.
use super::{Client, Launch, Location, Target, bad_reply, bridge::Bridge, control, worker};
use cpui::Waker;
use reconsole::Profile;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;
use tokio::sync::oneshot;

pub struct Request<T> {
    result: oneshot::Receiver<io::Result<T>>,
    _cancel: oneshot::Sender<()>,
}

impl<T: Send + 'static> Request<T> {
    pub(crate) fn start(
        target: &Target,
        request: Value,
        decode: fn(Value) -> io::Result<T>,
        client: &Client,
    ) -> io::Result<Self> {
        target.validate()?;
        let target = target.clone();
        let client = client.clone();
        Self::spawn(client.wake.clone(), async move {
            Bridge::call(&client, &target, request)
                .await
                .and_then(decode)
        })
    }

    pub(super) fn spawn(
        wake: Waker,
        task: impl Future<Output = io::Result<T>> + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, result) = oneshot::channel();
        let cancel = worker(async move {
            let reply = task
                .await
                .inspect_err(|error| crate::diagnostics::error("remote.rpc.failed", error.kind()));
            if tx.send(reply).is_ok() {
                wake.wake();
            }
        })?;
        Ok(Self {
            result,
            _cancel: cancel,
        })
    }

    pub fn poll(&mut self) -> Option<io::Result<T>> {
        match self.result.try_recv() {
            Ok(reply) => Some(reply),
            Err(oneshot::error::TryRecvError::Empty) => None,
            Err(oneshot::error::TryRecvError::Closed) => {
                Some(Err(io::ErrorKind::BrokenPipe.into()))
            }
        }
    }
}

pub fn recent(target: &Target, client: &Client) -> io::Result<Request<Vec<super::Recent>>> {
    Request::start(
        target,
        json!({"op":"recent.list"}),
        super::monitor::recent,
        client,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Clear,
    Remove(String),
    Abort {
        name: String,
        pid: u32,
        attached: bool,
    },
}
impl Edit {
    pub fn send(&self, target: &Target, client: &Client) -> io::Result<Request<()>> {
        let request = match self {
            Self::Clear => json!({"op":"recent.clear"}),
            Self::Remove(id) => json!({"op":"recent.remove","id":id}),
            Self::Abort {
                name,
                pid,
                attached,
            } => json!({"op":"kill_for","name":name,"pid":pid,"attached":attached}),
        };
        Request::start(
            target,
            request,
            |v| if v == true { Ok(()) } else { Err(bad_reply()) },
            client,
        )
    }
}

#[derive(Deserialize)]
pub struct InstalledKey {
    pub added: bool,
    pub fingerprint: String,
}

pub fn install_key(
    target: &Target,
    public_key: String,
    client: &Client,
) -> io::Result<Request<InstalledKey>> {
    Request::start(
        target,
        json!({"op":"ssh.install_key","public_key":public_key}),
        |v| serde_json::from_value(v).map_err(|_| bad_reply()),
        client,
    )
}

#[derive(Deserialize)]
pub struct Occupant {
    pub name: String,
    pub app: String,
    pub platform: String,
}

/// Command arguments are fetched only when a user explicitly inspects a host.
#[derive(Deserialize)]
pub struct Inspection {
    pub auto_remove: Option<bool>,
    pub occupant: Option<Occupant>,
    pub observers: Option<u64>,
    pub name: String,
    pub host: reconsole::HostInfo,
    pub cwd: Option<String>,
    pub command: Vec<String>,
}
pub fn inspect(
    target: &Target,
    name: &str,
    pid: u32,
    client: &Client,
) -> io::Result<Request<Inspection>> {
    Request::start(
        target,
        json!({"op":"info","name":name,"pid":pid}),
        |v| serde_json::from_value(v).map_err(|_| bad_reply()),
        client,
    )
}

pub enum Catalog {
    Profiles(Profiles),
    Folders(Folders),
    Changed,
}

#[derive(Default, Deserialize)]
pub struct Profiles {
    pub home: String,
    pub login: Option<Profile>,
    pub saved: Vec<Profile>,
    pub discovered: Vec<Profile>,
    #[serde(skip)]
    pub legacy: bool,
}

impl Profiles {
    pub fn get(&self, index: usize) -> &Profile {
        self.saved
            .iter()
            .chain(&self.discovered)
            .chain(&self.login)
            .nth(index)
            .expect("index from the current launcher snapshot")
    }

    pub fn launch(&self, index: usize, location: Location) -> Launch {
        if let Some(profile) = self.saved.get(index) {
            Launch::Profile {
                alias: profile.name.clone(),
                location,
            }
        } else {
            let Location::Shell(cwd) = location else {
                unreachable!()
            };
            Launch::Command {
                command: self.get(index).command.clone(),
                cwd,
            }
        }
    }

    fn decode(value: Value, legacy_home: Option<String>) -> io::Result<Self> {
        let profiles: Self = if let Some(home) = legacy_home {
            Self {
                // This protocol generation exposes fs.home, but has no way
                // to query the login shell. The Linux system shell is enough.
                login: home.starts_with('/').then(|| Profile {
                    name: "sh".into(),
                    command: vec!["/bin/sh".into()],
                }),
                legacy: true,
                home,
                saved: serde_json::from_value(value).map_err(|_| bad_reply())?,
                discovered: Vec::new(),
            }
        } else {
            serde_json::from_value(value).map_err(|_| bad_reply())?
        };
        if !absolute(&profiles.home)
            || profiles
                .saved
                .iter()
                .chain(&profiles.discovered)
                .chain(&profiles.login)
                .any(|p| p.name.contains(control) || p.validate().is_err())
            || profiles
                .discovered
                .iter()
                .chain(&profiles.login)
                .any(|p| !absolute(&p.command[0]))
        {
            return Err(bad_reply());
        }
        Ok(profiles)
    }
}

// Do not let Windows Path semantics reinterpret a Unix server's file names.
pub fn absolute(path: &str) -> bool {
    !path.contains(control)
        && (path.starts_with('/')
            || matches!(
                path.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
            ))
}

#[derive(Deserialize)]
pub struct Folders {
    pub path: String,
    pub entries: Vec<Entry>,
    pub next: Option<String>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    kind: String,
}

pub fn profiles(target: &Target, client: &Client) -> io::Result<Request<Catalog>> {
    target.validate()?;
    let target = target.clone();
    let client = client.clone();
    Request::spawn(client.wake.clone(), async move {
        let value = Bridge::call(
            &client,
            &target,
            json!({"op":"profile.list","launcher":true}),
        )
        .await?;
        // Managers predating discovery ignore the option and return only
        // saved templates. Their working directory is not the user's home.
        let home = if value.is_array() {
            let reply = Bridge::call(&client, &target, json!({"op":"fs.home"})).await?;
            Some(reply["path"].as_str().ok_or_else(bad_reply)?.to_owned())
        } else {
            None
        };
        Profiles::decode(value, home).map(Catalog::Profiles)
    })
}

pub fn change_profile(
    target: &Target,
    client: &Client,
    old: Option<&Profile>,
    new: Option<&Profile>,
) -> io::Result<Request<Catalog>> {
    let request = match (old, new) {
        (None, Some(new)) => json!({"op":"profile.create","profile":new}),
        (Some(old), Some(new)) => json!({"op":"profile.update","old":old,"profile":new}),
        (Some(old), None) => json!({"op":"profile.remove","old":old}),
        (None, None) => unreachable!(),
    };
    Request::start(
        target,
        request,
        |ok| {
            if ok == true {
                Ok(Catalog::Changed)
            } else {
                Err(bad_reply())
            }
        },
        client,
    )
}

pub fn folders(
    target: &Target,
    path: &str,
    after: Option<&str>,
    client: &Client,
) -> io::Result<Request<Catalog>> {
    // A path is always in server syntax. Never resolve it on the client.
    let mut req = if path.is_empty() {
        json!({"op":"fs.roots"})
    } else {
        json!({"op":"fs.list","path":path})
    };
    if let Some(cursor) = after {
        req["after"] = json!(cursor);
    }
    Request::start(
        target,
        req,
        |value| {
            let mut folders: Folders = serde_json::from_value(value).map_err(|_| bad_reply())?;
            if !folders.path.is_empty() && !absolute(&folders.path) {
                return Err(bad_reply());
            }
            folders.entries.retain(|entry| {
                entry.kind == "directory" && !entry.name.contains(control) && absolute(&entry.path)
            });
            Ok(Catalog::Folders(folders))
        },
        client,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::start_request;

    #[test]
    fn remote_commands_inherit_the_service_budget_with_a_safe_legacy_fallback() {
        let profiles = Profiles::decode(
            json!({
                "home":"/home/a", "history":false,
                "login":{"name":"Bash","command":["/bin/bash"]},
                "saved":[{"name":"work","command":["zsh","-l"]}],
                "discovered":[{"name":"omp","command":["/home/a/.local/bin/omp"]}]
            }),
            None,
        )
        .unwrap();
        for (i, command) in [(1, "/home/a/.local/bin/omp"), (2, "/bin/bash")] {
            let request = start_request(profiles.launch(i, Location::Shell("/srv/项目 A".into())));
            assert_eq!(
                request,
                json!({"op":"start","cwd":"/srv/项目 A","command":[command],"history":"0MiB","history_default":true})
            );
        }
        let request = start_request(profiles.launch(0, Location::Shell(profiles.home.clone())));
        assert_eq!(
            request,
            json!({"op":"profile.start","alias":"work","cwd":"/home/a","history":"0MiB","history_default":true})
        );
    }

    #[test]
    fn legacy_catalogs_keep_linux_shell_and_windows_serial_locations() {
        let linux = Profiles::decode(json!([]), Some("/home/guest".into())).unwrap();
        let request = start_request(linux.launch(0, Location::Shell(linux.home.clone())));
        assert_eq!(request["command"], json!(["/bin/sh"]));
        assert_eq!(request["cwd"], "/home/guest");
        assert_eq!(request["history"], "0MiB");
        let windows = Profiles::decode(
            json!([{"name":"board","command":
            reconsole::serial::profile_command(&Default::default()).unwrap()}]),
            Some(r"C:\Users\dev".into()),
        )
        .unwrap();
        assert!(windows.login.is_none());
        let request = start_request(windows.launch(0, Location::Serial("COM4".into())));
        assert_eq!(
            request,
            json!({"op":"profile.start","alias":"board","port":"COM4","history":"0MiB","history_default":true})
        );
    }

    #[test]
    fn discovery_cannot_supply_a_relative_program_or_unsafe_label() {
        for program in [
            json!({"name":"sh","command":["./sh"]}),
            json!({"name":"x\u{202e}","command":["/bin/sh"]}),
            json!({"name":"sh","command":[]}),
        ] {
            assert!(Profiles::decode(json!({"home":"/home/a","history":false,"saved":[],"login":program,"discovered":[]}), None).is_err());
        }
    }
}
