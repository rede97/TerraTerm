// SPDX-License-Identifier: GPL-3.0-or-later
//! A detail request lives only as long as its selected session. Never query on hover.
use super::{sessions::Menu, *};
use crate::{remote::catalog, service};
use std::time::Duration;

enum Pending {
    Local(service::Task<reconsole::SessionInfo>),
    Remote(catalog::Request<catalog::Inspection>),
}

pub(super) struct Inspector {
    menu: Menu,
    confirm: bool,
    request: Option<Pending>,
    error: Option<String>,
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, value: &str, copy: bool) {
    ui.row().w_fill().min_h(28.).items_center().children(|ui| {
        kit::field(ui, t, label, 118., FS_LABEL, |ui| {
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
    pub(super) fn new(
        ui: &Ui<'_>,
        runtime: &reconsole::Runtime,
        client: &crate::remote::Client,
        menu: Menu,
        confirm: bool,
    ) -> Self {
        let session = &menu.session;
        let confirm = confirm && session.can_end();
        let result = if session.is_ssh() {
            Ok(None)
        } else if session.pid == 0 {
            Err(tr("Connecting…").to_owned())
        } else if let Some(target) = session.target() {
            catalog::inspect(target, &session.name, session.pid, client)
                .map(|r| Some(Pending::Remote(r)))
                .map_err(|e| e.to_string())
        } else {
            service::inspect(runtime, &session.name, ui.waker())
                .map(|r| Some(Pending::Local(r)))
                .map_err(str::to_owned)
        };
        let (request, error) = match result {
            Ok(request) => (request, None),
            Err(e) => (None, Some(e)),
        };
        Self {
            menu,
            confirm,
            request,
            error,
        }
    }

    fn poll(&mut self, catalog: &Catalog) {
        let session = &mut self.menu.session;
        let result = match &mut self.request {
            Some(Pending::Remote(req)) => req.poll().map(|reply| {
                reply
                    .map_err(|e| e.to_string())
                    .and_then(|info| Rc::make_mut(session).update(info))
            }),
            Some(Pending::Local(req)) => req.poll().map(|reply| {
                reply
                    .map_err(str::to_owned)
                    .and_then(|info| Rc::make_mut(session).update_local(&info, &catalog.local))
            }),
            None => return,
        };
        if let Some(result) = result {
            self.request = None;
            self.error = result.err();
        }
    }

    pub(super) fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        catalog: &Catalog,
        tabs: &[Tab],
        dismiss: &mut bool,
    ) -> Option<Action> {
        if !self.menu.alive(tabs) {
            *dismiss = true;
            return None;
        }
        self.poll(catalog);
        let s = &self.menu.session;
        let ssh = s.is_ssh();
        let ready = self.request.is_none() && self.error.is_none();
        let enabled = ready && !*dismiss && s.can_end();
        let keys = ui.window_focused() && ui.input().preedit.is_empty() && !*dismiss;
        let confirm =
            enabled && keys && self.confirm && ui.input().command && ui.take_key(Key::Enter);
        if enabled && keys && !self.confirm && ui.take_key(Key::Delete) {
            self.confirm = true;
        }
        let abort = if ssh { tr("Disconnect") } else { tr("Abort") };
        self.menu.header(ui, t);
        let mut refresh =
            keys && !ssh && self.request.is_none() && !self.confirm && ui.take_key(Key::F5);
        ui.row()
            .w_fill()
            .items_center()
            .px(16.)
            .py(5.)
            .children(|ui| {
                ui.text(if self.confirm {
                    abort
                } else {
                    tr("Session details")
                })
                .font_weight(WEIGHT_TITLE)
                .text_color(t.text)
                .text_size(FS_BODY);
                ui.spacer();
                if !self.confirm && !ssh && self.request.is_none() {
                    refresh |= kit::chrome_button(ui, t, Icon::Refresh, tr("Refresh"), "F5");
                }
            });
        if let Some(err) = &self.error {
            ui.column()
                .w_fill()
                .px(16.)
                .pb(12.)
                .children(|ui| kit::notice(ui, err, t.bad));
        } else if !ready {
            ui.column()
                .w_fill()
                .px(16.)
                .pb(12.)
                .children(|ui| kit::notice(ui, tr("Loading…"), t.muted));
        } else {
            let fields = if ssh {
                5
            } else {
                6 + usize::from(s.occupant.is_some())
                    + usize::from(s.observers.is_some())
                    + usize::from(s.history.is_some())
            };
            let available = (ui.window_size().1 - if self.confirm { 284. } else { 222. }).max(84.);
            let height = (fields as f32 * 28. + 6.).min(available);
            ui.scroll().w_fill().px(16.).h(height).children(|ui| {
                field(
                    ui,
                    t,
                    tr("Session"),
                    s.display_name(),
                    s.display_name() == s.name,
                );
                field(ui, t, tr("Profile"), &s.profile, false);
                field(ui, t, tr("Command"), &s.command, true);
                field(ui, t, tr("Working directory"), &s.directory, true);
                if let Some((cols, rows)) = s.grid {
                    field(
                        ui,
                        t,
                        tr("Terminal size"),
                        &format!("{cols} × {rows}"),
                        false,
                    );
                }
                let uptime = s.running.map(|(elapsed, when)| {
                    ui.request_repaint_after(Duration::from_secs(1));
                    let secs = (elapsed + when.elapsed()).as_secs();
                    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
                });
                field(
                    ui,
                    t,
                    tr("Uptime"),
                    uptime.as_deref().unwrap_or_default(),
                    false,
                );
                if let Some(owner) = &s.occupant {
                    field(ui, t, tr("Controller"), owner, false);
                }
                if let Some(count) = s.observers {
                    field(ui, t, tr("Observers"), &count.to_string(), false);
                }
                if let Some(rows) = &s.history {
                    field(ui, t, tr("Scrollback rows"), rows, false);
                }
            });
            if self.confirm || s.viewer {
                let warning = if s.viewer {
                    tr(
                        "Closing this view never stops the host. Input is exclusive; ask the active client to detach first.",
                    )
                } else if ssh {
                    tr("Disconnecting closes all forwards.")
                } else if s.attached {
                    tr(
                        "This session is attached. Aborting ends the process for every client and discards unsaved work.",
                    )
                } else {
                    tr("Ending the process discards unsaved work.")
                };
                ui.column().w_fill().px(16.).py(7.).children(|ui| {
                    kit::notice(ui, warning, if self.confirm { t.warn } else { t.muted })
                });
            }
        }
        let mut action = None;
        kit::dialog_footer(ui, t, |ui| {
            if enabled && self.confirm {
                kit::kbd(ui, t, "Ctrl+Enter", None, false);
            }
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
            if s.can_end()
                && (kit::button(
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
                    !enabled,
                ) || confirm)
                && enabled
            {
                if self.confirm {
                    action = Some(s.abort());
                } else {
                    self.confirm = true;
                    ui.request_repaint();
                }
            }
        });
        if refresh {
            return Some(Action::Inspect(s.clone(), false));
        }
        action
    }
}
