// SPDX-License-Identifier: GPL-3.0-or-later
use crate::i18n::tr;
use crate::{
    profiles::{self, Profile},
    serial,
    settings::Bookmark,
};
use cpui::Waker;
use reconsole::{Runtime, SessionInfo, Status, View};
use std::{
    io,
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
use winc_pty::protocol::Size;

#[derive(Debug, Default)]
pub enum Launch {
    #[default]
    Restore,
    New,
    Attach(String),
    Local(Vec<String>),
    Ssh(String),
}

#[derive(Debug)]
pub struct Options {
    pub instance: String,
    pub cwd: Option<PathBuf>,
    pub launch: Launch,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            instance: "default".into(),
            cwd: None,
            launch: Launch::Restore,
        }
    }
}

/// The registration outlives a view. Keep the lifetime in the generated name
/// so a manual reattach (even from another window) cannot silently promote it.
const TEMP_PREFIX: &str = "terra-tmp-";

#[derive(Clone, Copy)]
pub enum Lifetime {
    Regular,
    Temporary,
}

impl Lifetime {
    fn name(self, stamp: u128) -> String {
        let prefix = match self {
            Self::Regular => "terra-",
            Self::Temporary => TEMP_PREFIX,
        };
        format!("{prefix}{:x}-{stamp:x}", std::process::id())
    }
}

impl Bookmark {
    pub fn temporary(&self) -> bool {
        self.name.starts_with(TEMP_PREFIX)
    }
}

pub enum Job {
    Start(Profile, Lifetime, usize, Size),
    Join(String, Option<Bookmark>, Size),
    Sessions,
    Local(Vec<Profile>),
    Ssh,
    Ports,
    Terminate(Bookmark),
    Forget(String),
}

pub enum Event {
    Joined {
        mark: Bookmark,
        view: View,
        size: Size,
    },
    Sessions(Vec<SessionInfo>),
    Local(Vec<Profile>),
    Ssh(Vec<String>),
    Ports(Vec<String>),
    Stopping(Bookmark),
}

fn detached(info: &SessionInfo, saved: Option<&Bookmark>) -> io::Result<u32> {
    let reason = match info.status {
        Status::Attached => tr("其他窗口正在使用，未抢占"),
        Status::Exited => tr("进程已退出，未重新执行命令"),
        Status::Unavailable => info.error.as_deref().unwrap_or(tr("无法验证会话")),
        Status::Detached => {
            if let Some(host) = &info.host
                && saved.is_none_or(|m| m.name == info.name && m.pid == host.pid)
            {
                return Ok(host.pid);
            }
            tr("原宿主已更换，请手动选择")
        }
    };
    Err(io::Error::other(format!("{} · {reason}", info.name)))
}

fn execute(runtime: &Runtime, job: Job) -> io::Result<Event> {
    let (session, restored, label, size) = match job {
        Job::Sessions => return runtime.sessions().map(Event::Sessions),
        Job::Local(custom) => return Ok(Event::Local(profiles::local(&custom))),
        Job::Ssh => return Ok(Event::Ssh(profiles::ssh_hosts())),
        Job::Ports => return serial::ports().map(Event::Ports),
        Job::Forget(name) => {
            // The SDK checks for a confirmed exit while holding the registry lock.
            runtime.get(&name)?.forget()?;
            return runtime.sessions().map(Event::Sessions);
        }
        Job::Terminate(mark) => {
            let session = runtime.get(&mark.name)?;
            let info = session.info()?;
            if info.status != Status::Attached || info.host.is_none_or(|h| h.pid != mark.pid) {
                return Err(io::Error::other(tr("原会话已断开，未终止进程")));
            }
            session.terminate()?;
            return Ok(Event::Stopping(mark));
        }
        Job::Join(name, saved, size) => (runtime.get(&name)?, saved, name, size),
        Job::Start(profile, lifetime, history, size) => {
            let (exe, args) = profile
                .command
                .split_first()
                .ok_or_else(|| io::Error::other(tr("未指定可执行文件")))?;
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_micros();
            let name = lifetime.name(stamp);
            let mut builder = runtime.session(&name).history(history);
            if let Some(cwd) = profile.cwd {
                builder = builder.cwd(cwd);
            }
            let args: Vec<_> = args.iter().map(String::as_str).collect();
            let session = builder.start(exe, &args)?;
            (session, None, profile.name, size)
        }
    };
    let info = session.info()?;
    let pid = detached(&info, restored.as_ref())?;
    // attach_view is exclusive and never launches an exited registration. In
    // particular, never use open_view/get_or_start to restore saved tabs.
    let view = session.attach_view(size.cols, size.rows)?;
    let session_id = view.capabilities().session_id().map(str::to_owned);
    if restored
        .as_ref()
        .is_some_and(|m| m.session_id != session_id)
    {
        return Err(io::Error::other(format!(
            "{} · {}",
            info.name,
            tr("会话身份已变更")
        )));
    }
    let label = restored.map_or(label, |m| m.label);
    let mark = Bookmark {
        name: info.name,
        label,
        pid,
        session_id,
    };
    Ok(Event::Joined { mark, view, size })
}

// Keep discovery, process startup and registry I/O off the event loop. An
// attachment crosses the channel only once, before its reader is created.
pub struct Worker {
    jobs: mpsc::Sender<Job>,
    pub events: mpsc::Receiver<io::Result<Event>>,
    pub pending: usize,
}

impl Worker {
    pub fn new(runtime: Runtime, wake: Waker) -> io::Result<Self> {
        let (jobs, requests) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        thread::Builder::new()
            .name("TerraTerm registry".into())
            .spawn(move || {
                for job in requests {
                    if tx.send(execute(&runtime, job)).is_err() {
                        break;
                    }
                    wake.wake();
                }
            })?;
        Ok(Self {
            jobs,
            events,
            pending: 0,
        })
    }

    pub fn send(&mut self, job: Job) -> io::Result<()> {
        self.jobs
            .send(job)
            .map_err(|_| io::Error::other(tr("会话线程已退出")))?;
        self.pending += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_same_detached_host_can_be_restored() {
        let saved = Bookmark {
            name: "test".into(),
            label: "test".into(),
            pid: 42,
            session_id: None,
        };
        let mut info = SessionInfo {
            name: "test".into(),
            status: Status::Detached,
            host: Some(reconsole::HostInfo {
                pid: 42,
                cols: 80,
                rows: 24,
                attached: false,
                extra: Default::default(),
            }),
            cwd: None,
            command: vec![],
            error: None,
        };
        assert_eq!(detached(&info, Some(&saved)).unwrap(), 42);
        info.host.as_mut().unwrap().pid = 43;
        assert!(detached(&info, Some(&saved)).is_err());
        assert_eq!(detached(&info, None).unwrap(), 43);
        for status in [Status::Exited, Status::Attached, Status::Unavailable] {
            info.status = status;
            assert!(detached(&info, None).is_err());
        }
    }
}
