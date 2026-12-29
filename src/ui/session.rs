// SPDX-License-Identifier: GPL-3.0-or-later
//! Session lifetime, capabilities and presentation shared by tabs and the dashboard.
use super::{Tab, action::Action};
use crate::{
    i18n::tr,
    profiles::CommandLine,
    remote::{self, catalog},
    serial,
    settings::Bookmark,
    workspace::StopTarget,
};
use reconsole::HostInfo;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Shell,
    Serial,
    Russh,
    Viewer,
    Controller,
}

impl Kind {
    pub fn can_detach(self) -> bool {
        matches!(self, Self::Shell | Self::Serial)
    }
    pub fn connection(self) -> bool {
        matches!(self, Self::Viewer | Self::Controller)
    }
    pub fn can_duplicate(self) -> bool {
        !self.connection()
    }
}

impl Tab {
    pub fn kind(&self) -> Kind {
        if let Some(peer) = self.pane.shared() {
            if peer.read_only() {
                Kind::Viewer
            } else {
                Kind::Controller
            }
        } else if self.pane.ssh().is_some() {
            Kind::Russh
        } else if self.serial.is_some() {
            Kind::Serial
        } else {
            Kind::Shell
        }
    }

    // A local read-only tab is also a participant, but not a remote host.
    pub fn remote_target(&self) -> Option<&remote::Target> {
        match self.pane.shared()? {
            crate::shared::Connection::Remote(client) => Some(&client.target),
            crate::shared::Connection::Local(_) => None,
        }
    }

    pub fn source_hint(&self) -> impl std::fmt::Display + '_ {
        struct Hint<'a>(&'static str, &'a str);
        impl std::fmt::Display for Hint<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.0)?;
                if !self.1.is_empty() {
                    write!(f, " · {}", self.1)?;
                }
                Ok(())
            }
        }
        if let Some(target) = self.remote_target() {
            Hint(tr("Remote"), &target.host.alias)
        } else if let Some(ssh) = self.pane.ssh() {
            Hint(tr("Built-in russh"), &ssh.destination.alias)
        } else if let Some(serial) = &self.serial {
            Hint(tr("Local Serial"), &serial.link.port)
        } else if let Some(host) = &self.openssh {
            Hint(tr("Local OpenSSH"), host)
        } else if self.shared() {
            Hint(tr("Local ReConsole"), tr("Read only"))
        } else {
            Hint(tr("Local Shell"), crate::settings::computer_name())
        }
    }

    pub fn embedded(&self) -> bool {
        self.kind() == Kind::Russh
    }
    pub fn shared(&self) -> bool {
        self.kind().connection()
    }
    pub fn hosted(&self) -> bool {
        self.kind().can_detach()
    }

    pub fn badge_action(&self, index: usize) -> Action {
        match self.kind() {
            Kind::Viewer | Kind::Controller => Action::Details(self.mark.name.clone()),
            Kind::Russh => Action::Forwards(self.mark.name.clone()),
            Kind::Shell | Kind::Serial => Action::ToggleResident(index),
        }
    }
}

/// A name alone can refer to a different process after a registry refresh.
#[derive(Clone, Copy)]
pub(super) struct Identity<'a> {
    target: Option<&'a remote::Target>,
    name: &'a str,
    pid: u32,
}

impl<'a> Identity<'a> {
    pub fn local(name: &'a str, pid: u32) -> Self {
        Self {
            target: None,
            name,
            pid,
        }
    }
    pub fn remote(target: &'a remote::Target, name: &'a str, pid: u32) -> Self {
        Self {
            target: Some(target),
            name,
            pid,
        }
    }
    pub fn of(tab: &'a Tab) -> Option<Self> {
        if let Some(peer) = tab.pane.shared() {
            let (target, name, pid) = peer.session()?;
            Some(Self { target, name, pid })
        } else if tab.hosted() {
            Some(Self::local(&tab.mark.name, tab.mark.pid))
        } else {
            None
        }
    }
    pub fn matches(self, tab: &Tab) -> bool {
        Identity::of(tab).is_some_and(|other| {
            self.name == other.name && self.pid == other.pid && self.target == other.target
        })
    }
    pub fn owns(self, tab: &Tab) -> bool {
        tab.kind() != Kind::Viewer && self.matches(tab)
    }
    pub fn viewer(self, tab: &Tab) -> bool {
        tab.kind() == Kind::Viewer && self.matches(tab)
    }
    pub fn open(self, label: &str, view: bool) -> Open {
        let name = self.name.to_owned();
        let pid = self.pid;
        Open {
            target: self.target.cloned(),
            launch: if view {
                remote::Launch::Observe { name, pid }
            } else {
                remote::Launch::Attach { name, pid }
            },
            label: label.into(),
            focus_only: false,
        }
    }
}

#[derive(Clone)]
pub(super) struct Open {
    pub target: Option<remote::Target>,
    pub launch: remote::Launch,
    pub label: String,
    /// An occupied seat without observe support may still be in another local window.
    pub focus_only: bool,
}

impl Open {
    pub fn identity(&self) -> Option<Identity<'_>> {
        let (name, pid) = match &self.launch {
            remote::Launch::Attach { name, pid } | remote::Launch::Observe { name, pid } => {
                (name, *pid)
            }
            remote::Launch::Replay(_)
            | remote::Launch::Profile { .. }
            | remote::Launch::Command { .. } => return None,
        };
        Some(Identity {
            target: self.target.as_ref(),
            name,
            pid,
        })
    }
    pub fn matches(&self, tab: &Tab) -> bool {
        self.identity().is_some_and(|id| {
            if matches!(self.launch, remote::Launch::Observe { .. }) {
                id.matches(tab)
            } else {
                id.owns(tab)
            }
        })
    }
    pub fn detached_target(&self) -> Option<StopTarget> {
        match (&self.target, &self.launch) {
            (None, remote::Launch::Attach { name, pid }) => Some(StopTarget::Session {
                name: name.clone(),
                pid: *pid,
                attached: false,
            }),
            _ => None,
        }
    }
    pub fn action(self) -> Action {
        Action::Access(Box::new(self))
    }
}
#[derive(Clone)]
enum Source {
    Local,
    Remote {
        target: Box<remote::Target>,
        named: Option<bool>,
    },
    Ssh(Bookmark),
}

#[derive(Clone)]
pub(super) struct Session {
    source: Source,
    pub(super) name: String,
    pub(super) pid: u32,
    pub(super) attached: bool,
    pub(super) title: String,
    pub(super) directory: String,
    pub(super) profile: String,
    pub(super) command: String,
    pub(super) status: &'static str,
    pub(super) running: Option<(Duration, Instant)>,
}

fn running(start: Option<u64>) -> Option<(Duration, Instant)> {
    let start = UNIX_EPOCH.checked_add(Duration::from_millis(start.filter(|ms| *ms > 0)?))?;
    Some((
        SystemTime::now().duration_since(start).ok()?,
        Instant::now(),
    ))
}

fn clean(text: &str) -> String {
    text.replace(
        |c: char| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'),
        " ",
    )
}

impl Session {
    pub(super) fn local(
        session: &reconsole::SessionInfo,
        host: &HostInfo,
        title: &str,
        directory: &str,
        profile: &str,
        status: &'static str,
    ) -> Self {
        let mut info = Self {
            source: Source::Local,
            name: session.name.clone(),
            pid: host.pid,
            attached: host.attached,
            title: clean(title),
            directory: clean(directory),
            profile: clean(profile),
            command: String::new(),
            status,
            running: None,
        };
        info.fill(host, &session.command);
        info
    }
    pub(super) fn remote(
        target: &remote::Target,
        row: &remote::Row,
        title: &str,
        directory: &str,
        status: &'static str,
    ) -> Self {
        Self {
            source: Source::Remote {
                target: Box::new(target.clone()),
                named: row.named,
            },
            name: row.name.clone(),
            pid: row.pid,
            attached: row.attached,
            title: clean(title),
            directory: clean(directory),
            profile: row.profile.clone(),
            command: String::new(),
            status,
            running: running(row.started_at_ms),
        }
    }
    pub(super) fn ssh(
        mark: &Bookmark,
        title: &str,
        client: &crate::ssh::Connection,
        directory: Option<&str>,
    ) -> Self {
        Self {
            source: Source::Ssh(mark.clone()),
            name: client.endpoint.clone(),
            pid: 0,
            attached: true,
            title: clean(title),
            directory: directory.unwrap_or_default().into(),
            profile: client.destination.alias.clone(),
            command: format!("russh · {}", client.endpoint),
            status: if client.ready {
                tr("Temporary · russh")
            } else {
                tr("Connecting…")
            },
            running: Some((Duration::ZERO, client.started)),
        }
    }
    fn fill(&mut self, host: &HostInfo, command: &[String]) {
        let extra = |key: &str| {
            host.extra
                .get(key)
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        };
        if let Some(profile) = extra("profile") {
            self.profile = clean(profile);
        }
        if let Some(link) = serial::from_command(command) {
            if self.profile.is_empty() {
                self.profile = serial::profile(&link);
            }
            self.command = serial::title(&link);
        } else {
            if self.profile.is_empty()
                && let Some(exe) = command.first()
            {
                self.profile = clean(exe.rsplit(['/', '\\']).next().unwrap_or(exe));
            }
            self.command = if self.target().is_some() {
                command.first().map(|exe| clean(exe)).unwrap_or_default()
            } else {
                clean(&CommandLine(command).to_string())
            };
        }
        if self.running.is_none() {
            self.running = running(host.extra.get("started_at_ms").and_then(|v| v.as_u64()));
        }
    }
    pub fn is_ssh(&self) -> bool {
        matches!(self.source, Source::Ssh(_))
    }
    pub fn display_name(&self) -> &str {
        match &self.source {
            Source::Remote {
                named: Some(false), ..
            } => tr("Unnamed"),
            Source::Remote { named: None, .. } => tr("Not reported"),
            _ => &self.name,
        }
    }
    pub fn target(&self) -> Option<&remote::Target> {
        match &self.source {
            Source::Remote { target, .. } => Some(target),
            _ => None,
        }
    }
    pub fn update(&mut self, reply: catalog::Inspection) -> Result<(), String> {
        if reply.name != self.name
            || reply.host.pid != self.pid
            || reply.host.attached != self.attached
        {
            return Err(tr("The session was disconnected; the process was not ended").into());
        }
        if self.directory.is_empty()
            && let Some(dir) = reply.cwd
        {
            self.directory = clean(&dir);
        }
        self.fill(&reply.host, &reply.command);
        Ok(())
    }
    pub fn abort(&self) -> Action {
        match &self.source {
            Source::Local => Action::Stop(StopTarget::Session {
                name: self.name.clone(),
                pid: self.pid,
                attached: self.attached,
            }),
            Source::Ssh(mark) => Action::Stop(StopTarget::Tab(mark.clone())),
            Source::Remote { target, .. } => Action::EditRemote(
                target.clone(),
                catalog::Edit::Abort {
                    name: self.name.clone(),
                    pid: self.pid,
                    attached: self.attached,
                },
            ),
        }
    }
}
