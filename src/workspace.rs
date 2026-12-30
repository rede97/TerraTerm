// SPDX-License-Identifier: GPL-3.0-or-later
pub(crate) mod legacy;
use crate::i18n::tr;
use crate::{
    profiles::{self, Profile},
    recent::{self, Change, Entry, History},
    serial,
    settings::Bookmark,
};
use cpui::Waker;
use reconsole::{Runtime, SessionInfo, Status, View};
use std::{
    io,
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
};
use winc_pty::protocol::Size;

#[derive(Debug, Default)]
pub enum Launch {
    #[default]
    Restore,
    New,
    Profile(String),
    Recent(String),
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LaunchHistory {
    Record,
    Skip,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StopTarget {
    Tab(Bookmark),
    Session {
        name: String,
        pid: u32,
        attached: bool,
    },
}

impl StopTarget {
    pub fn name(&self) -> &str {
        match self {
            Self::Tab(mark) => &mark.name,
            Self::Session { name, .. } => name,
        }
    }

    pub fn matches(&self, info: &SessionInfo) -> bool {
        let (status, pid) = match self {
            Self::Tab(mark) => (Status::Attached, mark.pid),
            Self::Session { pid, attached, .. } => (
                if *attached {
                    Status::Attached
                } else {
                    Status::Detached
                },
                *pid,
            ),
        };
        info.name == self.name()
            && info.status == status
            && info.host.as_ref().is_some_and(|h| h.pid == pid)
    }
}

pub enum Job {
    Start(Profile, LaunchHistory, Size),
    Duplicate(Bookmark, Size),
    Replay(String, Size),
    Join(String, Option<Bookmark>, Size),
    Claim(String, u32, Size),
    Dashboard,
    Sessions,
    Local,
    History(Change),
    Ssh(PathBuf),
    Ports,
    Serial(serial::Settings, Size),
    ConfigureSerial(Bookmark, serial::Draft),
    Terminate(StopTarget),
}

// Keep the request's purpose even when execution fails: a stale bookmark
// completes one restore attempt, not an unrelated pending launch or stop.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Restore,
    Change,
    Local,
    Query,
}

impl Job {
    fn work(&self) -> Work {
        match self {
            Self::Join(_, Some(_), _) => Work::Restore,
            Self::Local => Work::Local,
            Self::Dashboard
            | Self::Sessions
            | Self::Ssh(_)
            | Self::Ports
            | Self::History(Change::Refresh | Change::Language) => Work::Query,
            Self::Start(..)
            | Self::Duplicate(..)
            | Self::Replay(..)
            | Self::Join(_, None, _)
            | Self::Claim(..)
            | Self::Serial(..)
            | Self::ConfigureSerial(..)
            | Self::Terminate(_)
            | Self::History(Change::Clear | Change::Forget(_)) => Work::Change,
        }
    }
}

impl Work {
    fn blocks_close(self) -> bool {
        matches!(self, Self::Restore | Self::Change)
    }
}

pub enum Event {
    Joined {
        mark: Bookmark,
        view: View,
        size: Size,
        resident: bool,
        serial: Option<serial::Settings>,
        openssh: Option<String>,
        file_root: Option<PathBuf>,
        refresh_recent: bool,
    },
    Recent(Arc<[Entry]>),
    Sessions(Vec<SessionInfo>),
    Dashboard(io::Result<Vec<SessionInfo>>),
    Local(Vec<Profile>, Arc<[Profile]>),
    Ssh(Vec<profiles::SshHost>, Option<String>),
    SerialChanged(Bookmark, serial::Draft),
    Ports(Vec<String>),
    Stopping(StopTarget),
}

fn detached(info: &SessionInfo, saved: Option<&Bookmark>) -> io::Result<u32> {
    let reason = match info.status {
        Status::Attached => tr("Another window uses it; not taken over"),
        Status::Exited => tr("The process exited; the command was not run again"),
        Status::Unavailable => info
            .error
            .as_deref()
            .unwrap_or(tr("The session cannot be verified")),
        Status::Detached => {
            if let Some(host) = &info.host
                && saved.is_none_or(|m| m.name == info.name && m.pid == host.pid)
            {
                return Ok(host.pid);
            }
            tr("The host changed; choose it by hand")
        }
    };
    Err(io::Error::other(format!("{} · {reason}", info.name)))
}

fn launch(
    runtime: &Runtime,
    command: &[String],
    cwd: Option<&std::path::Path>,
    remember: bool,
) -> io::Result<reconsole::Session> {
    let (exe, args) = command
        .split_first()
        .ok_or_else(|| io::Error::other(tr("No executable was given")))?;
    let mut builder = runtime.launch().remember(remember);
    if let Some(cwd) = cwd {
        if !cwd.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{}: {}", tr("Folder not found"), cwd.display()),
            ));
        }
        builder = builder.cwd(cwd);
    }
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    builder.start(exe, &args)
}

pub(crate) fn started_at(host: &reconsole::HostInfo) -> Option<u64> {
    host.extra
        .get("started_at_ms")?
        .as_u64()
        .filter(|ms| (1..=253_402_300_799_999).contains(ms))
}

// Match the remote timeline. Sort once on the registry worker, never per frame.
fn timeline(runtime: &Runtime) -> io::Result<Vec<SessionInfo>> {
    let mut sessions = runtime.sessions()?;
    let started = |s: &SessionInfo| s.host.as_ref().and_then(started_at);
    sessions.sort_unstable_by(|a, b| {
        started(b)
            .cmp(&started(a))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(sessions)
}

fn execute(runtime: &Runtime, history: &mut History, job: Job) -> io::Result<Event> {
    let mut refresh_recent = false;
    // Any existing session we join is already running in the background.
    // A replay, like every other new launch, starts unmarked.
    let resident = matches!(job, Job::Join(..) | Job::Claim(..));
    let expected = if let Job::Claim(_, pid, _) = &job {
        Some(*pid)
    } else {
        None
    };
    let (session, restored, label, size) = match job {
        Job::History(edit) => return history.update(runtime, edit).map(Event::Recent),
        Job::Sessions => return timeline(runtime).map(Event::Sessions),
        Job::Dashboard => return Ok(Event::Dashboard(timeline(runtime))),
        Job::Local => {
            let custom = profiles::shared::load(runtime)?;
            history.local = profiles::local(&custom).into();
            return Ok(Event::Local(custom, history.local.clone()));
        }
        Job::Ssh(path) => {
            let (hosts, error) = crate::ssh::catalog(&path);
            return Ok(Event::Ssh(hosts, error));
        }
        Job::Serial(settings, size) => {
            refresh_recent = true;
            (runtime.launch_serial(&settings, None)?, None, None, size)
        }
        Job::ConfigureSerial(mark, mut draft) => {
            let session = runtime.get(&mark.name)?;
            let info = session.info()?;
            if info.status != Status::Attached || info.host.is_none_or(|h| h.pid != mark.pid) {
                return Err(io::Error::other(tr("The session was disconnected")));
            }
            session.configure_serial(&draft.link)?;
            draft.link = session.serial_settings()?;
            return Ok(Event::SerialChanged(mark, draft));
        }
        Job::Ports => return serial::ports().map(Event::Ports),
        Job::Terminate(target) => {
            let session = runtime.get(target.name())?;
            if !target.matches(&session.info()?) {
                return Err(io::Error::other(tr(
                    "The session was disconnected; the process was not ended",
                )));
            }
            match &target {
                StopTarget::Tab(mark) => session.terminate_for(mark.pid)?,
                StopTarget::Session { pid, attached, .. } => {
                    session.terminate_if(*pid, *attached)?
                }
            }
            return Ok(Event::Stopping(target));
        }
        Job::Claim(name, _, size) => (runtime.get(&name)?, None, None, size),
        Job::Join(name, saved, size) => (runtime.get(&name)?, saved, None, size),
        Job::Replay(id, size) => {
            refresh_recent = true;
            (runtime.replay(&id)?, None, None, size)
        }
        Job::Start(profile, policy, size) => {
            refresh_recent = policy == LaunchHistory::Record;
            let session = launch(
                runtime,
                &profile.command,
                profile.cwd.as_deref(),
                refresh_recent,
            )?;
            let label = match profile.cwd {
                Some(cwd) if refresh_recent => {
                    format!("{} - {}", recent::folder_name(&cwd), profile.name)
                }
                _ => profile.name,
            };
            (session, None, Some(label), size)
        }
        Job::Duplicate(mark, size) => {
            // Duplicate the actual launch, never the volatile OSC title or a
            // possibly renamed or deleted profile with a similar name.
            let info = runtime.get(&mark.name)?.info()?;
            if info.status != Status::Attached || info.host.is_none_or(|host| host.pid != mark.pid)
            {
                return Err(io::Error::other(tr("The session was disconnected")));
            }
            refresh_recent = info.remember;
            let session = launch(runtime, &info.command, info.cwd.as_deref(), info.remember)?;
            (session, None, Some(mark.label), size)
        }
    };
    let info = session.info()?;
    let pid = detached(&info, restored.as_ref())?;
    // attach_view is exclusive and never launches an exited registration. In
    // particular, never use open_view/get_or_start to restore saved tabs.
    if expected.is_some_and(|expected| expected != pid) {
        return Err(io::Error::other(tr("The host changed; choose it by hand")));
    }
    let view = session.attach_view_for(pid, size.cols, size.rows)?;
    let session_id = view.capabilities().session_id().map(str::to_owned);
    if restored
        .as_ref()
        .is_some_and(|m| m.session_id != session_id)
    {
        return Err(io::Error::other(format!(
            "{} · {}",
            info.name,
            tr("The session identity changed")
        )));
    }
    if let Some(host) = &info.host {
        crate::diagnostics::attached(host);
    }
    let serial = match serial::from_command(&info.command) {
        Some(s) if resident => match session.serial_settings() {
            Ok(current) => Some(current),
            Err(e) if e.kind() == io::ErrorKind::Unsupported => Some(s),
            Err(e) => return Err(e),
        },
        other => other,
    };
    let label = serial
        .as_ref()
        .map(serial::title)
        .or_else(|| restored.map(|m| m.label))
        .or(label)
        .unwrap_or_else(|| {
            if info.auto_remove
                && let Some(dir) = &info.cwd
            {
                let profile = recent::profile_name(&history.local, &info.command);
                format!("{} - {profile}", recent::folder_name(dir))
            } else {
                info.name.clone()
            }
        });
    // Recompute from the registered argv for joins, duplicates and replay.
    // A remote program can change the window title but not the destination.
    let openssh = profiles::openssh_host(&info.command).map(str::to_owned);
    let mark = Bookmark {
        name: info.name,
        label,
        pid,
        session_id,
    };
    Ok(Event::Joined {
        mark,
        view,
        size,
        resident,
        // Only local shells have a trusted launch directory. Never interpret a
        // serial device's or SSH peer's output as paths on this machine.
        file_root: if openssh.is_none() && serial.is_none() {
            info.cwd
        } else {
            None
        },
        serial,
        openssh,
        refresh_recent,
    })
}

// Keep discovery, process startup and registry I/O off the event loop. An
// attachment crosses the channel only once, before its reader is created.
pub struct Worker {
    jobs: mpsc::Sender<(Work, Job)>,
    events: mpsc::Receiver<(Work, io::Result<Event>)>,
    pub pending: usize,
    changes: usize,
}

impl Worker {
    pub fn new(runtime: Runtime, wake: Waker, mut history: History) -> io::Result<Self> {
        let (jobs, requests) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        thread::Builder::new()
            .name("TerraTerm registry".into())
            .spawn(move || {
                let mut run = |job| execute(&runtime, &mut history, job);
                for (work, job) in requests {
                    let result = match job {
                        Job::Join(_, Some(_), _) => run(job).inspect_err(|error| {
                            crate::diagnostics::error("workspace.restore.failed", error.kind())
                        }),
                        Job::Join(..) | Job::Claim(..) => run(job).inspect_err(|error| {
                            crate::diagnostics::error("workspace.attach.failed", error.kind())
                        }),
                        Job::Start(..) | Job::Serial(..) | Job::Duplicate(..) | Job::Replay(..) => {
                            run(job).inspect_err(|error| {
                                crate::diagnostics::error("workspace.launch.failed", error.kind())
                            })
                        }
                        Job::Terminate(_) => run(job).inspect_err(|error| {
                            crate::diagnostics::error("workspace.terminate.failed", error.kind())
                        }),
                        _ => run(job),
                    };
                    if matches!(result, Ok(Event::Joined { .. })) {
                        crate::diagnostics::event("workspace.attached");
                    }
                    if tx.send((work, result)).is_err() {
                        break;
                    }
                    wake.wake();
                }
            })?;
        Ok(Self {
            jobs,
            events,
            pending: 0,
            changes: 0,
        })
    }

    pub fn send(&mut self, job: Job) -> io::Result<()> {
        let work = job.work();
        self.jobs
            .send((work, job))
            .map_err(|_| io::Error::other(tr("The session thread exited")))?;
        self.pending += 1;
        self.changes += usize::from(work.blocks_close());
        Ok(())
    }

    pub fn receive(&mut self) -> Option<(Work, io::Result<Event>)> {
        let (work, result) = self.events.try_recv().ok()?;
        self.pending -= 1;
        self.changes -= usize::from(work.blocks_close());
        Some((work, result))
    }

    // A transfer or close must reconcile live seats, not wait for Explorer
    // or a read-only catalog refresh.
    pub fn busy(&self) -> bool {
        self.changes != 0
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
            auto_remove: false,
            remember: false,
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
        let target = StopTarget::Session {
            name: saved.name.clone(),
            pid: saved.pid,
            attached: false,
        };
        assert!(target.matches(&info));
        info.status = Status::Attached;
        assert!(!target.matches(&info));
        let occupied = StopTarget::Session {
            name: saved.name.clone(),
            pid: saved.pid,
            attached: true,
        };
        assert!(occupied.matches(&info));
        info.status = Status::Detached;
        info.host.as_mut().unwrap().pid = 43;
        assert!(!target.matches(&info));
        assert!(!occupied.matches(&info));
        assert!(detached(&info, Some(&saved)).is_err());
        assert_eq!(detached(&info, None).unwrap(), 43);
        for status in [Status::Exited, Status::Attached, Status::Unavailable] {
            info.status = status;
            assert!(detached(&info, None).is_err());
        }
    }
}
