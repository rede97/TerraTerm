// SPDX-License-Identifier: GPL-3.0-or-later
//! Short-lived, explicitly targeted RPCs for the host's launcher and history.
use super::{Target, bad_reply, bridge::Bridge, control, worker};
use cpui::Waker;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;
use tokio::sync::oneshot;

pub struct Request<T> {
    result: oneshot::Receiver<io::Result<T>>,
    _cancel: oneshot::Sender<()>,
}

impl<T: Send + 'static> Request<T> {
    fn start(
        target: &Target,
        request: Value,
        decode: fn(Value) -> io::Result<T>,
        wake: Waker,
    ) -> io::Result<Self> {
        target.validate()?;
        let target = target.clone();
        let (tx, result) = oneshot::channel();
        let cancel = worker(async move {
            let reply = Bridge::call(&target, request).await.and_then(decode);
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
    pub fn send(&self, target: &Target, wake: Waker) -> io::Result<Request<()>> {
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
            wake,
        )
    }
}

/// Command arguments are fetched only when a user explicitly inspects a host.
#[derive(Deserialize)]
pub struct Inspection {
    pub name: String,
    pub host: reconsole::HostInfo,
    pub cwd: Option<String>,
    pub command: Vec<String>,
}
pub fn inspect(target: &Target, name: &str, wake: Waker) -> io::Result<Request<Inspection>> {
    Request::start(
        target,
        json!({"op":"info","name":name}),
        |v| serde_json::from_value(v).map_err(|_| bad_reply()),
        wake,
    )
}

pub enum Catalog {
    Profiles(Vec<reconsole::Profile>),
    Folders(Folders),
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

pub fn profiles(target: &Target, wake: Waker) -> io::Result<Request<Catalog>> {
    Request::start(
        target,
        json!({"op":"profile.list"}),
        |value| {
            let profiles: Vec<reconsole::Profile> =
                serde_json::from_value(value).map_err(|_| bad_reply())?;
            for profile in &profiles {
                if profile.name.contains(control) || profile.validate().is_err() {
                    return Err(bad_reply());
                }
            }
            Ok(Catalog::Profiles(profiles))
        },
        wake,
    )
}

pub fn folders(
    target: &Target,
    path: &str,
    after: Option<&str>,
    wake: Waker,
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
            if folders.path.contains(control) {
                return Err(bad_reply());
            }
            folders.entries.retain(|entry| {
                entry.kind == "directory"
                    && !entry.name.contains(control)
                    && !entry.path.is_empty()
                    && !entry.path.contains(control)
            });
            Ok(Catalog::Folders(folders))
        },
        wake,
    )
}
