// SPDX-License-Identifier: GPL-3.0-or-later
//! A dashboard selection is bound to a host lifetime, never a row number.
use super::{
    Action, Bookmark, ButtonKind, CHROME_MONO, FS_BODY, FS_LABEL, Icon, StopTarget, Tokens, Ui,
    WEIGHT_TITLE, kit, tr,
};
use crate::{
    profiles::CommandLine,
    remote::{self, catalog},
    serial,
};
use reconsole::HostInfo;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
enum Source {
    Local,
    Remote(Box<remote::Target>),
    Ssh(Bookmark),
}

#[derive(Clone)]
pub(in crate::ui) struct Session {
    source: Source,
    name: String,
    pid: u32,
    attached: bool,
    title: String,
    directory: String,
    can_abort: bool,
    profile: String,
    command: String,
    status: &'static str,
    running: Option<(Duration, Instant)>,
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
    pub(in crate::ui) fn local(
        session: &reconsole::SessionInfo,
        host: &HostInfo,
        title: &str,
        directory: &str,
        profile: &str,
        status: &'static str,
    ) -> Self {
        let mut info = Self {
            source: Source::Local,
            can_abort: true,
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
    pub(in crate::ui) fn remote(
        target: &remote::Target,
        row: &remote::Row,
        title: &str,
        directory: &str,
        status: &'static str,
        can_abort: bool,
    ) -> Self {
        Self {
            source: Source::Remote(Box::new(target.clone())),
            can_abort,
            name: row.name.clone(),
            pid: row.pid,
            attached: row.attached,
            title: clean(title),
            directory: clean(directory),
            profile: String::new(),
            command: String::new(),
            status,
            running: running(row.started_at_ms),
        }
    }
    pub(in crate::ui) fn ssh(
        mark: &Bookmark,
        title: &str,
        client: &crate::ssh::Connection,
        directory: Option<&str>,
    ) -> Self {
        Self {
            source: Source::Ssh(mark.clone()),
            can_abort: true,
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
            self.command = clean(&CommandLine(command).to_string());
        }
        if self.running.is_none() {
            self.running = running(host.extra.get("started_at_ms").and_then(|v| v.as_u64()));
        }
    }
    fn update(&mut self, reply: catalog::Inspection) -> Result<(), String> {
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
    fn abort(&self) -> Action {
        match &self.source {
            Source::Local => Action::Stop(StopTarget::Session {
                name: self.name.clone(),
                pid: self.pid,
                attached: self.attached,
            }),
            Source::Ssh(mark) => Action::Stop(StopTarget::Tab(mark.clone())),
            Source::Remote(target) => Action::EditRemote(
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

pub(super) struct Inspector {
    session: Box<Session>,
    confirm: bool,
    request: Option<catalog::Request<catalog::Inspection>>,
    error: Option<String>,
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, value: &str, copy: bool) {
    ui.row()
        .w_fill()
        .min_h(28.)
        .items_center()
        .gap(8.)
        .children(|ui| {
            ui.text(label)
                .w(110.)
                .text_size(FS_LABEL)
                .text_color(t.muted);
            let text = if value.is_empty() {
                tr("Not reported")
            } else {
                value
            };
            let line = ui
                .text(text)
                .font(CHROME_MONO)
                .text_size(FS_LABEL)
                .text_color(t.text)
                .w_fill()
                .truncate()
                .response();
            if !value.is_empty() {
                ui.tooltip(&line, value);
                if copy && kit::square_button(ui, t, Icon::Copy, 24., tr("Copy"), false) {
                    ui.copy_text(value);
                }
            }
        });
}

impl Inspector {
    pub(super) fn new(ui: &Ui<'_>, session: Box<Session>, confirm: bool) -> std::io::Result<Self> {
        let request = match &session.source {
            Source::Remote(target) => Some(catalog::inspect(target, &session.name, ui.waker())?),
            _ => None,
        };
        Ok(Self {
            session,
            confirm,
            request,
            error: None,
        })
    }
    pub(super) fn ui(&mut self, ui: &mut Ui<'_>, t: &Tokens, dismiss: &mut bool) -> Option<Action> {
        let session = &mut self.session;
        if let Some(req) = &mut self.request
            && let Some(reply) = req.poll()
        {
            self.request = None;
            self.error = reply
                .map_err(|e| e.to_string())
                .and_then(|data| session.update(data))
                .err();
        }
        let ssh = matches!(session.source, Source::Ssh(_));
        let abort = if ssh { tr("Disconnect") } else { tr("Abort") };
        kit::dialog_header(
            ui,
            t,
            if self.confirm {
                abort
            } else {
                tr("Session details")
            },
            Some(session.status),
        );
        ui.column().w_fill().px(18.).py(10.).gap(3.).children(|ui|{
            let title=ui.text(&session.title).text_size(FS_BODY).font_weight(WEIGHT_TITLE).text_color(t.text).w_fill().truncate().response();
            ui.tooltip(&title,&session.title);
            if let Source::Remote(target)=&session.source {
                ui.text(format_args!("{} · {} / {}",target.host.alias,target.host.endpoint(),target.service)).text_size(FS_LABEL).w_fill().truncate().text_color(t.muted);
            }
            field(ui,t,tr("Session"),&session.name,false);
            if let Some(error)=&self.error{ui.text(error).text_size(FS_LABEL).text_color(t.bad).w_fill();}
            else if self.request.is_some(){ui.text(tr("Loading…")).text_size(FS_LABEL).text_color(t.muted);}
            else{
                field(ui,t,tr("Profile"),&session.profile,false);
                field(ui,t,tr("Command"),&session.command,true);
                field(ui,t,tr("Working directory"),&session.directory,true);
                if !ssh{field(ui,t,"PID",&session.pid.to_string(),false);}
                let uptime=session.running.map(|(elapsed,when)|{
                    ui.request_repaint_after(Duration::from_secs(1));
                    let secs=(elapsed+when.elapsed()).as_secs();
                    format!("{:02}:{:02}:{:02}",secs/3600,secs/60%60,secs%60)
                });
                field(ui,t,tr("Uptime"),uptime.as_deref().unwrap_or_default(),false);
                if self.confirm {
                    let warning=if ssh{tr("Disconnecting closes all forwards.")}else if session.attached{tr("This session is attached. Aborting ends the process for every client and discards unsaved work.")}else{tr("Ending the process discards unsaved work.")};
                    ui.text(warning).text_size(FS_LABEL).text_color(t.warn).w_fill();
                }
            }
        });
        let mut action = None;
        kit::dialog_footer(ui, t, |ui| {
            if kit::button(
                ui,
                t,
                if self.confirm {
                    tr("Cancel")
                } else {
                    tr("Done")
                },
                ButtonKind::Ghost,
                80.,
                None,
                false,
            ) {
                *dismiss = true;
            }
            if session.can_abort
                && kit::button(
                    ui,
                    t,
                    if self.confirm {
                        abort
                    } else if ssh {
                        tr("Disconnect…")
                    } else {
                        tr("Abort…")
                    },
                    if self.confirm {
                        ButtonKind::DangerFill
                    } else {
                        ButtonKind::Danger
                    },
                    88.,
                    None,
                    self.request.is_some() || self.error.is_some(),
                )
            {
                if self.confirm {
                    action = Some(session.abort());
                } else {
                    self.confirm = true;
                    ui.request_repaint();
                }
            }
        });
        action
    }
}
