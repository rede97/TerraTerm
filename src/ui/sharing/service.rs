// SPDX-License-Identifier: GPL-3.0-or-later
//! ReConsole owns these settings. Never mirror them in TerraTerm's settings.json.
use super::{
    ButtonKind, Device, FS_BODY, FS_LABEL, Form, Icon, Panel, Request, Snapshot, Tokens, Ui,
    WEIGHT_TITLE,
    host::{Policy, Setting},
    identity, kit, note, tr,
};
use crate::ui::{
    settings::Page,
    theme::{SETTINGS_INSET, SETTINGS_ROW_TALL},
};

const DIALOG: &str = "service-action";

pub(super) enum Confirm {
    Stop(u32),
    Restart { pid: u32, ssh: bool },
    Revoke(Device),
}

impl Panel {
    pub(in crate::ui) fn matches(query: &str) -> bool {
        [
            "ReConsole",
            tr("Service"),
            tr("Service settings"),
            tr("Startup and access"),
            tr("Start service"),
            tr("Stop service"),
            tr("Restart service"),
            tr("Allow SSH"),
            tr("Start at sign-in"),
            tr("Start on SSH request"),
            tr("Paired devices"),
            tr("Revoke"),
            tr("Pair device"),
        ]
        .iter()
        .any(|s| s.to_lowercase().contains(query))
    }

    pub(in crate::ui) fn hide(&mut self) {
        // Drop any displayed secret. Reopening must read the current owner and
        // configuration, not a stale PID from a previous visit.
        if self.state.is_some() || self.error.is_some() || self.pending.is_some() {
            self.state = None;
            self.pending = None;
            self.error = None;
            self.form = Form::default();
        }
    }

    pub(in crate::ui) fn settings(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        let mut request = self.refresh_due(ui, true);
        let busy = self.busy();
        Page::group(ui, t, "", |ui| {
            ui.column()
                .w_fill()
                .px(SETTINGS_INSET)
                .py(12.)
                .gap(9.)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(8.).children(|ui| {
                        ui.icon(Icon::Server).size(16.).text_color(t.muted);
                        let label = ui
                            .text(format_args!("ReConsole / {}", self.instance))
                            .w_fill()
                            .truncate()
                            .text_size(FS_BODY)
                            .font_weight(WEIGHT_TITLE)
                            .text_color(t.text)
                            .response();
                        ui.tooltip(&label, &self.instance);
                        if kit::square_button(
                            ui,
                            t,
                            Icon::Refresh,
                            26.,
                            tr("Refresh"),
                            self.pending.is_some(),
                        ) {
                            request = Some(Request::Refresh);
                        }
                    });
                    if let Some(err) = self.error {
                        ui.text(err).w_fill().text_size(FS_LABEL).text_color(t.bad);
                    } else if let Some(state) = &self.state {
                        if let Some(action) = self.form.lifecycle(ui, t, state, busy) {
                            request = Some(action);
                        }
                    } else {
                        note(ui, t, tr("Loading…"), false);
                    }
                });
        });
        if let Some(state) = &self.state {
            if let Some(policy) = state.policy {
                if let Some(setting) = startup(ui, t, policy, busy) {
                    request = Some(Request::Toggle(setting));
                }
            } else {
                note(
                    ui,
                    t,
                    tr(
                        "Startup settings unavailable. Check the matching luncher.exe and the installation that registered this service. Only manual controls are available.",
                    ),
                    true,
                );
            }
            if let Some(action) = self.form.devices(ui, t, state, busy) {
                request = Some(action);
            }
        }
        if self.form.confirm.is_none()
            && let Some(request) = request
        {
            self.submit(ui, request, true);
        }
    }

    pub(in crate::ui) fn confirming(&self) -> bool {
        self.form.confirm.is_some()
    }

    pub(in crate::ui) fn confirmation(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        let Some(confirm) = self.form.confirm.as_ref() else {
            return;
        };
        let (title, label) = match confirm {
            Confirm::Stop(_) => (tr("Stop service?"), tr("Confirm stop")),
            Confirm::Restart { .. } => (tr("Restart service?"), tr("Confirm restart")),
            Confirm::Revoke(_) => (tr("Revoke device access?"), tr("Confirm revocation")),
        };
        let accepted = ui.dialog(DIALOG).title(title).children(|ui| {
            ui.column().w_fill().gap(8.).children(|ui| {
                match confirm {
                    Confirm::Stop(pid) | Confirm::Restart { pid, .. } => {
                        ui.row().w_fill().items_center().gap(8.).children(|ui| {
                            ui.icon(Icon::Server).size(16.).text_color(t.muted);
                            let name = ui.text(format_args!("ReConsole / {}", self.instance))
                                .w_fill().truncate().text_size(FS_BODY).font_weight(WEIGHT_TITLE).text_color(t.text).response();
                            ui.tooltip(&name, &self.instance);
                            ui.text(format_args!("PID {pid}")).mono().text_size(FS_LABEL).text_color(t.muted);
                        });
                        note(ui, t, tr("Connected clients will be disconnected and the current invite will expire."), true);
                        note(ui, t, tr("Terminal sessions will keep running. You can reconnect after restarting the service."), false);
                        if let Confirm::Restart { ssh, .. } = confirm {
                            note(ui, t, if *ssh { tr("SSH will be allowed after restart.") } else { tr("SSH will be off after restart.") }, false);
                        } else if self.state.as_ref().and_then(|s| s.policy).is_some_and(|p| p.on_demand) {
                            note(ui, t, tr("SSH on-demand startup remains enabled. An authorized connection can start the service again."), true);
                        }
                    }
                    Confirm::Revoke(device) => {
                        identity(ui, t, device);
                        note(ui, t, tr("This device will disconnect and must pair again. Its sessions keep running."), true);
                    }
                }
            });
            ui.row().w_fill().pt(12.).justify_end().gap(8.).children(|ui| {
                if kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false) {
                    ui.close_dialog(DIALOG);
                }
                kit::button(ui, t, label, ButtonKind::DangerFill, 88., None, false)
            })
        });
        if accepted == Some(true) {
            ui.close_dialog(DIALOG);
            let request = match self.form.confirm.take().unwrap() {
                Confirm::Stop(_) => Request::Stop,
                Confirm::Restart { ssh, .. } => Request::Restart(ssh),
                Confirm::Revoke(device) => Request::Revoke(device),
            };
            self.submit(ui, request, true);
        } else if !ui.is_dialog_open(DIALOG) {
            self.form.confirm = None;
        }
    }
}

impl Form {
    fn confirm(&mut self, ui: &mut Ui<'_>, action: Confirm) {
        self.confirm = Some(action);
        ui.open_dialog(DIALOG);
    }

    fn lifecycle(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        state: &Snapshot,
        busy: bool,
    ) -> Option<Request> {
        let mut action = None;
        ui.row().w_fill().items_center().gap(8.).children(|ui| {
            if let Some(running) = state.service {
                ui.text(tr("Running")).text_size(FS_BODY).text_color(t.ok);
                ui.text(format_args!("PID {}", running.pid))
                    .mono()
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                kit::divider(ui, t);
                ui.text(if running.allow_ssh {
                    tr("SSH allowed")
                } else {
                    tr("SSH off")
                })
                .text_size(FS_LABEL)
                .text_color(if running.allow_ssh { t.ok } else { t.muted });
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
                    self.confirm(
                        ui,
                        Confirm::Restart {
                            pid: running.pid,
                            ssh: state.policy.map_or(running.allow_ssh, |p| p.allow_ssh),
                        },
                    );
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
                    self.confirm(ui, Confirm::Stop(running.pid));
                }
            } else {
                ui.text(tr("Service stopped"))
                    .text_size(FS_BODY)
                    .text_color(t.muted);
                ui.spacer();
                if state.policy.is_none() {
                    ui.text(tr("Allow SSH for this start"))
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    kit::switch(ui, t, &mut self.allow_ssh, "manual-ssh");
                }
                if kit::button(
                    ui,
                    t,
                    tr("Start service"),
                    ButtonKind::Primary,
                    0.,
                    None,
                    busy,
                ) {
                    action = Some(Request::Start(
                        state.policy.map_or(self.allow_ssh, |p| p.allow_ssh),
                    ));
                }
            }
        });
        if let (Some(live), Some(saved)) = (state.service, state.policy)
            && live.allow_ssh != saved.allow_ssh
        {
            note(
                ui,
                t,
                tr(
                    "Restart to apply the saved SSH setting. Existing connections have not changed.",
                ),
                true,
            );
        }
        action
    }

    fn devices(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        state: &Snapshot,
        busy: bool,
    ) -> Option<Request> {
        let mut request = None;
        Page::group(ui, t, tr("Device access"), |ui| {
            let Some(running) = state.service else {
                Page::note(
                    ui,
                    t,
                    tr("Start the service to view and revoke device access."),
                );
                return;
            };
            let access = &state.access;
            ui.row()
                .w_fill()
                .items_center()
                .min_h(48.)
                .px(SETTINGS_INSET)
                .gap(8.)
                .children(|ui| {
                    ui.text(tr("Paired devices"))
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text);
                    ui.text(access.devices.len())
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    ui.spacer();
                    if running.allow_ssh && access.pending.is_none() {
                        let label = if self.pairing_open {
                            tr("Hide pairing")
                        } else {
                            tr("Pair device")
                        };
                        if kit::button(ui, t, label, ButtonKind::Link, 0., Some(Icon::Key), busy) {
                            self.pairing_open = !self.pairing_open;
                            ui.request_repaint();
                        }
                    }
                });
            if running.allow_ssh && (self.pairing_open || access.pending.is_some()) {
                ui.column()
                    .w_fill()
                    .gap(9.)
                    .px(SETTINGS_INSET)
                    .pb(14.)
                    .children(|ui| {
                        request = self.pairing(ui, t, state, busy);
                    });
            }
            for device in &access.devices {
                kit::hairline(ui, t);
                ui.key(&device.fingerprint, |ui| {
                    ui.row()
                        .w_fill()
                        .px(SETTINGS_INSET)
                        .py(10.)
                        .gap(12.)
                        .items_center()
                        .children(|ui| {
                            ui.column()
                                .w_fill()
                                .gap(3.)
                                .children(|ui| identity(ui, t, device));
                            if kit::button(ui, t, tr("Revoke"), ButtonKind::Danger, 0., None, busy)
                            {
                                self.confirm(ui, Confirm::Revoke(device.clone()));
                            }
                        });
                });
            }
        });
        request
    }
}

fn startup(ui: &mut Ui<'_>, t: &Tokens, policy: Policy, busy: bool) -> Option<Setting> {
    use Setting::*;
    let mut change = None;
    Page::group(ui, t, tr("Startup and access"), |ui| {
        for setting in [AllowSsh, SignIn, OnDemand] {
            let (title, detail, mut enabled) = match setting {
                AllowSsh => (
                    tr("Allow SSH"),
                    tr(
                        "Allow paired devices to connect through this account’s SSH login. Applies on the next service start.",
                    ),
                    policy.allow_ssh,
                ),
                SignIn => (
                    tr("Start at sign-in"),
                    tr("Start ReConsole when you sign in to Windows, without opening TerraTerm."),
                    policy.sign_in,
                ),
                OnDemand => (
                    tr("Start on SSH request"),
                    tr(
                        "Let an authorized SSH request start a stopped service. This does not start OpenSSH.",
                    ),
                    policy.on_demand,
                ),
            };
            let locked = policy.toggled(setting).is_none();
            let detail = if !locked {
                detail
            } else if policy.on_demand {
                tr("Turn off SSH on-demand startup first.")
            } else if policy.sign_in {
                tr("Turn off sign-in startup first.")
            } else {
                tr("Turn on Allow SSH first.")
            };
            if setting != AllowSsh {
                kit::hairline(ui, t);
            }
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
                        note(ui, t, detail, false);
                    });
                    ui.row()
                        .disabled(locked || busy)
                        .opacity(if locked { 0.45 } else { 1. })
                        .children(|ui| {
                            if kit::switch(ui, t, &mut enabled, title) && !locked && !busy {
                                change = Some(setting);
                            }
                        });
                });
        }
    });
    change
}
