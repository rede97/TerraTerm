// SPDX-License-Identifier: GPL-3.0-or-later
//! A dashboard selection is bound to a host lifetime, never a row number.
use super::{
    Action, ButtonKind, CHROME_MONO, FS_BODY, FS_LABEL, Icon, Tokens, Ui, WEIGHT_TITLE, kit, tr,
};
use crate::{remote::catalog, ui::session::Session};
use std::time::Duration;

pub(super) struct Inspector {
    session: Box<Session>,
    confirm: bool,
    request: Option<catalog::Request<catalog::Inspection>>,
    error: Option<String>,
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, value: &str, copy: bool) {
    ui.row().w_fill().min_h(28.).items_center().children(|ui| {
        kit::field(ui, t, label, 110., FS_LABEL, |ui| {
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
    });
}

impl Inspector {
    pub(super) fn new(ui: &Ui<'_>, session: Box<Session>, confirm: bool) -> std::io::Result<Self> {
        let request = session
            .target()
            .map(|target| catalog::inspect(target, &session.name, ui.waker()))
            .transpose()?;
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
        let ssh = session.is_ssh();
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
            if let Some(target)=session.target() {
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
