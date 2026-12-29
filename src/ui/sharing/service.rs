// SPDX-License-Identifier: GPL-3.0-or-later
//! ReConsole owns these settings. Never mirror them in TerraTerm's settings.json.
use super::{
    ButtonKind, FS_BODY, FS_LABEL, Icon, Panel, Request, Snapshot, Tokens, Ui, WEIGHT_TITLE,
    history, kit, tr,
};
use crate::{
    service::Startup,
    ui::{
        settings::Page,
        theme::{SETTINGS_INSET, SETTINGS_ROW_TALL},
    },
};

const DIALOG: &str = "service-action";

pub(super) enum Confirm {
    Stop(u32),
    Restart(u32),
}

fn ssh_access() -> &'static str {
    tr(
        "Anyone signed in to this account over SSH can manage all sessions. Connecting over SSH starts ReConsole if it is stopped.",
    )
}

impl Panel {
    pub(in crate::ui) fn matches(query: &str) -> bool {
        [
            "ReConsole",
            tr("Service"),
            tr("Service settings"),
            tr(history::TITLE),
            tr(history::ROWS),
            tr(history::HELP),
            tr("Startup and access"),
            tr("Start service"),
            tr("Stop service"),
            tr("Restart service"),
            tr("Start at sign-in"),
            ssh_access(),
            tr("Active SSH clients"),
            tr("Connections"),
        ]
        .iter()
        .any(|s| s.to_lowercase().contains(query))
    }

    pub(in crate::ui) fn hide(&mut self) {
        self.history.hide();
        if self.client.state.is_some() || self.client.error.is_some() || self.client.pending() {
            self.client.clear();
            self.confirm = None;
        }
    }

    pub(in crate::ui) fn settings(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        let mut request = self.refresh_due(ui);
        let busy = self.client.busy();
        Page::group(ui, t, "", |ui| {
            ui.column()
                .w_fill()
                .px(SETTINGS_INSET)
                .py(12.)
                .gap(9.)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(8.).children(|ui| {
                        self.service_name(ui, t);
                        if self.refresh_button(ui, t) {
                            request = Some(Request::Refresh);
                        }
                    });
                    if let Some(err) = self.client.error {
                        kit::notice(ui, err, t.bad);
                    } else if let Some(state) = &self.client.state {
                        if let Some(action) = self.lifecycle(ui, t, state.pid, busy) {
                            request = Some(action);
                        }
                    } else {
                        kit::notice(ui, tr("Loading…"), t.muted);
                    }
                });
        });
        Page::group(ui, t, tr(history::TITLE), |ui| {
            ui.column()
                .w_fill()
                .p(SETTINGS_INSET)
                .gap(10.)
                .children(|ui| {
                    self.history
                        .draw(ui, t, crate::service::Task::poll, |ui, change| {
                            crate::service::history(&self.runtime, change, ui.waker())
                        });
                });
        });
        if let Some(state) = &self.client.state {
            if startup(ui, t, state.startup, busy) {
                request = Some(Request::ToggleSignIn);
            }
            clients(ui, t, state);
        }
        if self.confirm.is_none()
            && let Some(request) = request
        {
            self.submit(ui, request);
        }
    }

    fn service_name(&self, ui: &mut Ui<'_>, t: &Tokens) {
        ui.icon(Icon::Server).size(16.).text_color(t.muted);
        let label = ui
            .text(format_args!("ReConsole / {}", self.client.instance))
            .w_fill()
            .truncate()
            .text_size(FS_BODY)
            .font_weight(WEIGHT_TITLE)
            .text_color(t.text)
            .response();
        ui.tooltip(&label, &self.client.instance);
    }

    pub(in crate::ui) fn confirming(&self) -> bool {
        self.confirm.is_some()
    }

    pub(in crate::ui) fn confirmation(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        let Some(confirm) = self.confirm.as_ref() else {
            return;
        };
        let (title, label, pid, request) = match confirm {
            Confirm::Stop(pid) => (tr("Stop service?"), tr("Confirm stop"), pid, Request::Stop),
            Confirm::Restart(pid) => (
                tr("Restart service?"),
                tr("Confirm restart"),
                pid,
                Request::Restart,
            ),
        };
        let accepted = ui.dialog(DIALOG).title(title).children(|ui| {
            ui.column().w_fill().gap(8.).children(|ui| {
                ui.row().w_fill().items_center().gap(8.).children(|ui| {
                    self.service_name(ui, t);
                    ui.text(format_args!("PID {pid}")).mono().text_size(FS_LABEL).text_color(t.muted);
                });
                kit::notice(ui, tr("Connected clients will be disconnected."), t.warn);
                kit::notice(ui, tr("Terminal sessions will keep running. You can reconnect after restarting the service."), t.muted);
                if matches!(confirm, Confirm::Stop(_)) {
                    kit::notice(ui, ssh_access(), t.warn);
                }
            });
            ui.row().w_fill().pt(12.).justify_end().gap(8.).children(|ui| {
                let (cancel, accept) = kit::confirm_actions(ui, t, tr("Cancel"), label, ButtonKind::DangerFill, 88., false);
                if cancel {
                    ui.close_dialog(DIALOG);
                }
                accept
            })
        });
        if accepted == Some(true) {
            ui.close_dialog(DIALOG);
            self.submit(ui, request);
        } else if !ui.is_dialog_open(DIALOG) {
            self.confirm = None;
        }
    }
    fn confirm(&mut self, ui: &mut Ui<'_>, action: Confirm) {
        self.confirm = Some(action);
        ui.open_dialog(DIALOG);
    }

    fn lifecycle(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        pid: Option<u32>,
        busy: bool,
    ) -> Option<Request> {
        let mut action = None;
        ui.row().w_fill().items_center().gap(8.).children(|ui| {
            if let Some(pid) = pid {
                ui.text(tr("Running")).text_size(FS_BODY).text_color(t.ok);
                ui.text(format_args!("PID {pid}"))
                    .mono()
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                ui.spacer();
                if kit::button(
                    ui,
                    t,
                    tr("Restart service"),
                    ButtonKind::Link,
                    0.,
                    None,
                    busy,
                ) {
                    self.confirm(ui, Confirm::Restart(pid));
                }
                if kit::button(
                    ui,
                    t,
                    tr("Stop service"),
                    ButtonKind::Danger,
                    0.,
                    None,
                    busy,
                ) {
                    self.confirm(ui, Confirm::Stop(pid));
                }
            } else {
                ui.text(tr("Service stopped"))
                    .text_size(FS_BODY)
                    .text_color(t.muted);
                ui.spacer();
                if kit::button(
                    ui,
                    t,
                    tr("Start service"),
                    ButtonKind::Primary,
                    0.,
                    None,
                    busy,
                ) {
                    action = Some(Request::Start);
                }
            }
        });
        action
    }
}

fn clients(ui: &mut Ui<'_>, t: &Tokens, state: &Snapshot) {
    let Some(clients) = &state.clients else {
        return;
    };
    Page::group(ui, t, tr("Active SSH clients"), |ui| {
        let clients = match clients {
            Err(message) => return Page::note(ui, t, message),
            Ok(list) if list.is_empty() => return Page::note(ui, t, tr("No active SSH clients.")),
            Ok(list) => list,
        };
        Page::note(
            ui,
            t,
            tr(
                "Clients report their own name, app and platform. These labels do not verify identity.",
            ),
        );
        for client in clients {
            kit::hairline(ui, t);
            ui.row()
                .w_fill()
                .px(SETTINGS_INSET)
                .py(10.)
                .gap(12.)
                .items_center()
                .children(|ui| {
                    for label in [&client.name, &client.app, &client.platform] {
                        let text = ui
                            .text(label)
                            .mono()
                            .w_fill()
                            .truncate()
                            .text_size(FS_LABEL)
                            .text_color(t.text)
                            .response();
                        ui.tooltip(&text, label);
                    }
                    ui.text(format_args!(
                        "{}: {}",
                        tr("Connections"),
                        client.connections
                    ))
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                });
        }
    });
}

fn startup(ui: &mut Ui<'_>, t: &Tokens, startup: Option<Startup>, busy: bool) -> bool {
    let mut change = false;
    Page::group(ui, t, tr("Startup and access"), |ui| {
        if let Some(startup) = startup {
            let title = tr("Start at sign-in");
            let mut enabled = startup == Startup::Enabled;
            ui.row()
                .w_fill()
                .items_center()
                .min_h(SETTINGS_ROW_TALL)
                .px(SETTINGS_INSET)
                .py(11.)
                .gap(16.)
                .children(|ui| {
                    ui.column().w_fill().gap(3.).children(|ui| {
                        ui.text(title)
                            .text_size(FS_BODY)
                            .font_weight(WEIGHT_TITLE)
                            .text_color(t.text);
                        kit::notice(
                            ui,
                            tr("Start ReConsole when you sign in to Windows, without opening TerraTerm."),
                            t.muted,
                        );
                    });
                    ui.row().disabled(busy).children(|ui| {
                        change = kit::switch(ui, t, &mut enabled, title) && !busy;
                    });
                });
        } else {
            Page::note(
                ui,
                t,
                tr(
                    "Startup settings unavailable. Check the matching luncher.exe and the installation that registered this service.",
                ),
            );
        }
        kit::hairline(ui, t);
        Page::note(ui, t, ssh_access());
    });
    change
}
