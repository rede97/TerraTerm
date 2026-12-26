// SPDX-License-Identifier: GPL-3.0-or-later
//! Pairing on this computer, independent of the selected tab or remote host.
mod host;

use super::{
    ButtonKind, FS_BODY, FS_CAPTION, FS_LABEL, Icon, SessionInfo, Sizing, Status, Tokens, Ui,
    WEIGHT_TITLE, field, kit, tr,
};
use host::{Device, Grant, Offer, Request, Role, Snapshot};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub(super) struct Panel {
    instance: String,
    state: Option<Snapshot>,
    pending: Option<Receiver<host::Result<Snapshot>>>,
    refresh: Instant,
    error: Option<&'static str>,
    form: Form,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Scope {
    #[default]
    Choose,
    One(usize),
    All,
}

enum Confirm {
    Stop(u32),
    Revoke(Device),
}

#[derive(Default)]
struct Form {
    allow_ssh: bool,
    scope: Scope,
    options: Vec<(Scope, SessionLabel)>,
    role: Role,
    code: Zeroizing<String>,
    confirm: Option<Confirm>,
}

struct SessionLabel {
    name: String,
    title: String,
}
impl std::fmt::Display for SessionLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.title.is_empty() {
            write!(f, "{} · ", self.title)?;
        }
        f.write_str(&self.name)
    }
}

impl Role {
    fn label(self) -> &'static str {
        match self {
            Self::Observe => tr("Observe"),
            Self::Control => tr("Control"),
            Self::Manage => tr("Manage"),
        }
    }
}

impl Panel {
    pub(super) fn new(instance: String) -> Self {
        Self {
            instance,
            state: None,
            pending: None,
            refresh: Instant::now(),
            error: None,
            form: Form::default(),
        }
    }

    fn receive(&mut self) {
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(tr("Cannot start a ReConsole worker. Try again."))
            }
            Ok(result) => result,
        };
        self.pending = None;
        self.refresh = Instant::now() + Duration::from_secs(2);
        match result {
            Err(message) => {
                self.error = Some(message);
                self.state = None;
                self.form = Form::default();
            }
            Ok(mut state) => {
                if let Some(old) = &mut self.state {
                    if old.service != state.service {
                        self.form = Form::default();
                    } else {
                        if old.access.pending != state.access.pending {
                            self.form.code = Zeroizing::default();
                        }
                        if state.access.pending.is_none() && state.offer.is_none() {
                            state.offer = old.offer.take();
                        }
                    }
                }
                if state.offer.is_some() || state.access.pending.is_some() {
                    self.form.scope = Scope::Choose;
                    self.form.role = Role::Observe;
                }
                self.state = Some(state);
            }
        }
    }

    fn submit(&mut self, ui: &mut Ui<'_>, request: Request) {
        self.error = None;
        self.form.confirm = None;
        let service = self.state.as_ref().and_then(|s| s.service);
        if matches!(request, Request::Cancel(_))
            && let Some(state) = &mut self.state
        {
            state.offer = None;
        }
        match host::submit(self.instance.clone(), service, request, ui.waker()) {
            Ok(rx) => self.pending = Some(rx),
            Err(message) => self.error = Some(message),
        }
        ui.request_repaint();
    }

    pub(super) fn cancel_confirmation(&mut self) -> bool {
        self.form.confirm.take().is_some()
    }

    pub(super) fn ui(&mut self, ui: &mut Ui<'_>, t: &Tokens, sessions: &[SessionInfo]) {
        self.receive();
        // Confirmations size to their contents, independent of the device list
        // and its scroll offset. Do not refresh the target during confirmation.
        if self.form.confirm.is_some() {
            if let Some(request) = ui.key("confirm", |ui| {
                self.form.confirmation(ui, t, &self.instance)
            }) {
                self.submit(ui, request);
            }
            return;
        }
        let busy = self.pending.is_some();
        let mut request = None;
        ui.row()
            .w_fill()
            .px(14.)
            .py(8.)
            .gap(10.)
            .items_center()
            .children(|ui| {
                ui.icon(Icon::Server).size(16.).text_color(t.accent);
                ui.text(tr("Share this PC"))
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.text);
                ui.text(&self.instance)
                    .mono()
                    .w_fill()
                    .truncate()
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                if busy {
                    ui.text(tr("Loading…"))
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                }
                if kit::square_button(ui, t, Icon::Refresh, 26., tr("Refresh"), busy) {
                    request = Some(Request::Refresh);
                }
                kit::kbd(ui, t, "Esc", None, false);
            });
        kit::hairline(ui, t);
        if let Some(error) = self.error {
            ui.text(error)
                .w_fill()
                .mx(16.)
                .my(12.)
                .text_size(FS_LABEL)
                .text_color(t.bad);
        }
        if let Some(state) = &mut self.state {
            let now = Instant::now();
            if state
                .offer
                .as_ref()
                .is_some_and(|offer| now >= offer.expires)
            {
                state.offer = None;
                self.refresh = now;
                if !busy {
                    request = Some(Request::Refresh);
                }
            }
            let pairing = state.offer.is_some() || state.access.pending.is_some();
            if pairing && !busy {
                if now >= self.refresh {
                    request = Some(Request::Refresh);
                } else {
                    ui.request_repaint_after(self.refresh - now);
                }
            }
            let available = (ui.window_size().1 - 166.).max(120.);
            let page = (
                state.service.is_some(),
                pairing,
                state.access.pending.is_some(),
            );
            ui.key(page, |ui| {
                ui.scroll().w_fill().max_h(available).children(|ui| {
                    ui.column().w_fill().px(16.).py(12.).gap(9.).children(|ui| {
                        if let Some(action) = self.form.body(ui, t, state, sessions, busy) {
                            request = Some(action);
                        }
                    });
                });
            });
        } else if self.error.is_none() && !busy {
            request = Some(Request::Refresh);
        }
        if self.form.confirm.is_none()
            && let Some(request) = request
        {
            self.submit(ui, request);
        }
    }
}

fn note(ui: &mut Ui<'_>, t: &Tokens, text: &str, warn: bool) {
    ui.text(text)
        .w_fill()
        .text_size(FS_LABEL)
        .text_color(if warn { t.warn } else { t.muted });
}

fn grant_line(ui: &mut Ui<'_>, t: &Tokens, grant: &Grant) {
    ui.row().w_fill().items_center().gap(8.).children(|ui| {
        ui.text(grant.role.label())
            .text_size(FS_LABEL)
            .text_color(t.accent);
        ui.text(
            grant
                .session
                .as_deref()
                .unwrap_or_else(|| tr("All sessions")),
        )
        .w_fill()
        .mono()
        .text_size(FS_CAPTION)
        .text_color(t.text);
    });
}

fn identity(ui: &mut Ui<'_>, t: &Tokens, device: &Device) {
    ui.text(&device.name)
        .w_fill()
        .mono()
        .text_size(FS_LABEL)
        .font_weight(WEIGHT_TITLE)
        .text_color(t.text);
    grant_line(ui, t, &device.grant);
    ui.row().w_fill().gap(8.).items_center().children(|ui| {
        ui.text(tr("Fingerprint:"))
            .text_size(FS_CAPTION)
            .text_color(t.muted);
        ui.text(&device.fingerprint)
            .mono()
            .w_fill()
            .text_size(FS_LABEL)
            .text_color(t.text);
    });
}

impl Form {
    fn body(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        state: &Snapshot,
        sessions: &[SessionInfo],
        busy: bool,
    ) -> Option<Request> {
        let mut action = None;
        let Some(service) = state.service else {
            ui.row().w_fill().items_center().gap(9.).children(|ui| {
                ui.text(tr("Service stopped"))
                    .text_size(FS_BODY)
                    .text_color(t.warn);
                ui.spacer();
                ui.text(tr("Allow SSH"))
                    .text_size(FS_LABEL)
                    .text_color(t.text);
                kit::switch(ui, t, &mut self.allow_ssh, "allow-ssh");
                if kit::button(
                    ui,
                    t,
                    tr("Start service"),
                    ButtonKind::Primary,
                    0.,
                    None,
                    busy,
                ) {
                    action = Some(Request::Start(self.allow_ssh));
                }
            });
            note(
                ui,
                t,
                tr(
                    "Start the service to manage devices. This manual start does not change sign-in or on-demand settings.",
                ),
                false,
            );
            prerequisite(ui, t);
            return action;
        };
        ui.row().w_fill().items_center().gap(8.).children(|ui| {
            ui.text(tr("Running")).text_size(FS_BODY).text_color(t.ok);
            ui.text(format_args!("PID {}", service.pid))
                .mono()
                .text_size(FS_LABEL)
                .text_color(t.muted);
            kit::divider(ui, t);
            ui.text(if service.allow_ssh {
                tr("SSH allowed")
            } else {
                tr("SSH off")
            })
            .text_size(FS_LABEL)
            .text_color(if service.allow_ssh { t.ok } else { t.muted });
            ui.spacer();
            if kit::button(
                ui,
                t,
                tr("Stop service"),
                ButtonKind::Danger,
                0.,
                None,
                busy,
            ) {
                self.confirm = Some(Confirm::Stop(service.pid));
                ui.request_repaint();
            }
        });
        if !service.allow_ssh {
            note(
                ui,
                t,
                tr("To pair, stop this service, then turn on Allow SSH and start it again."),
                false,
            );
        }
        prerequisite(ui, t);
        if service.allow_ssh {
            kit::hairline(ui, t);
            action = if let Some(device) = &state.access.pending {
                ui.key(&device.fingerprint, |ui| self.approval(ui, t, device, busy))
            } else if let Some(offer) = &state.offer {
                invitation(ui, t, offer, busy)
            } else {
                self.create(ui, t, sessions, busy)
            };
        }
        kit::hairline(ui, t);
        kit::group_title(ui, tr("Paired devices"), t.muted);
        if state.access.devices.is_empty() {
            note(ui, t, tr("No paired devices."), false);
        }
        for device in &state.access.devices {
            ui.key(&device.name, |ui| {
                ui.column().w_fill().gap(3.).children(|ui| {
                    identity(ui, t, device);
                    ui.row().w_fill().justify_end().children(|ui| {
                        if kit::button(ui, t, tr("Revoke"), ButtonKind::Danger, 0., None, busy) {
                            self.confirm = Some(Confirm::Revoke(device.clone()));
                            ui.request_repaint();
                        }
                    });
                });
                kit::hairline(ui, t);
            });
        }
        action
    }

    fn confirmation(&mut self, ui: &mut Ui<'_>, t: &Tokens, instance: &str) -> Option<Request> {
        let confirm = self.confirm.as_ref()?;
        let (title, label) = match confirm {
            Confirm::Stop(_) => (tr("Stop service?"), tr("Confirm stop")),
            Confirm::Revoke(_) => (tr("Revoke device access?"), tr("Confirm revocation")),
        };
        kit::dialog_header(ui, t, title, None);
        ui.column().w_fill().px(20.).py(14.).gap(8.).children(|ui| {
            match confirm {
                Confirm::Stop(pid) => {
                    ui.row().w_fill().items_center().gap(8.).children(|ui| {
                        ui.icon(Icon::Server).size(16.).text_color(t.muted);
                        let name = ui.text(format_args!("ReConsole / {instance}"))
                            .w_fill().truncate().text_size(FS_BODY)
                            .font_weight(WEIGHT_TITLE).text_color(t.text).response();
                        ui.tooltip(&name, instance);
                        ui.text(format_args!("PID {pid}")).mono().text_size(FS_LABEL).text_color(t.muted);
                    });
                    note(ui, t, tr("Connected clients will be disconnected and the current invite will expire."), true);
                    note(ui, t, tr("Terminal sessions will keep running. You can reconnect after restarting the service."), false);
                }
                Confirm::Revoke(device) => {
                    identity(ui, t, device);
                    note(ui, t, tr("This device will disconnect and must pair again. Its sessions keep running."), true);
                }
            }
        });
        let mut result = None;
        kit::dialog_footer(ui, t, |ui| {
            if kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false) {
                self.confirm = None;
                ui.request_repaint();
            }
            if kit::button(ui, t, label, ButtonKind::DangerFill, 88., None, false) {
                result = self.confirm.take().map(|confirm| match confirm {
                    Confirm::Stop(_) => Request::Stop,
                    Confirm::Revoke(device) => Request::Revoke(device),
                });
            }
        });
        result
    }

    fn create(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        sessions: &[SessionInfo],
        busy: bool,
    ) -> Option<Request> {
        self.update_options(sessions);
        field(ui, t, tr("Session"), |ui| {
            kit::combobox(
                ui,
                &mut self.scope,
                &self.options,
                tr("Choose a session"),
                Sizing::FILL,
            );
        });
        field(ui, t, tr("Device access"), |ui| {
            kit::segmented(ui, t, &mut self.role, tr("Device access"), true, |items| {
                for role in [Role::Observe, Role::Control, Role::Manage] {
                    items.item(role, role.label());
                }
            });
        });
        let tip = match (self.role, self.scope) {
            (Role::Observe, Scope::All) => {
                tr("Read-only access to every current and future session.")
            }
            (Role::Observe, _) => {
                tr("Read-only access, including future sessions with the same name.")
            }
            (Role::Control, Scope::All) => {
                tr("Allows input and commands as you in every current and future session.")
            }
            (Role::Control, _) => {
                tr("Allows input and commands as you, including after a session is recreated.")
            }
            (Role::Manage, Scope::All) => {
                tr("Full access to programs, sessions, directories, profiles and history.")
            }
            (Role::Manage, _) => tr("Can run programs and stop or recreate this session."),
        };
        note(
            ui,
            t,
            tip,
            self.role != Role::Observe || self.scope == Scope::All,
        );
        let mut request = None;
        ui.row().w_fill().items_center().gap(6.).children(|ui| {
            ui.text(tr("Replaces any active invite."))
                .w_fill()
                .text_size(FS_CAPTION)
                .text_color(t.muted);
            // The CLI lists pending requests but cannot read back an offered
            // code. Let the owner cancel one even after reopening the panel.
            if kit::button(
                ui,
                t,
                tr("Cancel invite"),
                ButtonKind::Ghost,
                0.,
                None,
                busy,
            ) {
                request = Some(Request::Cancel(None));
            }
            if kit::button(
                ui,
                t,
                tr("Create invite"),
                ButtonKind::Primary,
                0.,
                None,
                busy || self.scope == Scope::Choose,
            ) {
                let session = match self.scope {
                    Scope::Choose => return,
                    Scope::One(i) => Some(self.options[i].1.name.to_ascii_lowercase()),
                    Scope::All => None,
                };
                request = Some(Request::Invite(Grant {
                    role: self.role,
                    session,
                }));
            }
        });
        request
    }

    fn update_options(&mut self, sessions: &[SessionInfo]) {
        let names = sessions
            .iter()
            .filter(|s| matches!(s.status, Status::Attached | Status::Detached))
            .map(|s| {
                let title = s
                    .host
                    .as_ref()
                    .and_then(|h| h.extra.get("title"))
                    .and_then(|v| v.as_str())
                    .and_then(crate::terminal::window_title)
                    .unwrap_or_else(|| crate::recent::profile_name(&[], &s.command));
                (s.name.as_str(), title)
            });
        let all = tr("All sessions");
        if self
            .options
            .iter()
            .map(|(_, entry)| (entry.name.as_str(), entry.title.as_str()))
            .eq(names.clone().chain([(all, "")]))
        {
            return;
        }
        let mut options: Vec<_> = names
            .enumerate()
            .map(|(i, (name, title))| {
                (
                    Scope::One(i),
                    SessionLabel {
                        name: name.into(),
                        title: title.into(),
                    },
                )
            })
            .collect();
        // Never transfer a selection to the next row (especially All) when a
        // session disappears between frames.
        if let Scope::One(i) = self.scope {
            self.scope = options
                .iter()
                .find(|(_, entry)| entry.name == self.options[i].1.name)
                .map_or(Scope::Choose, |(scope, _)| *scope);
        }
        options.push((
            Scope::All,
            SessionLabel {
                name: all.into(),
                title: String::new(),
            },
        ));
        self.options = options;
    }

    fn approval(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        device: &Device,
        busy: bool,
    ) -> Option<Request> {
        kit::group_title(ui, tr("Pending approval"), t.accent);
        identity(ui, t, device);
        note(
            ui,
            t,
            tr(
                "Verify the fingerprint and access. Enter the confirmation code from the other device, not the invite.",
            ),
            true,
        );
        let mut request = None;
        ui.row().w_fill().gap(8.).items_center().children(|ui| {
            kit::editors(ui, |ui| {
                ui.text_input(&mut self.code)
                    .password()
                    .placeholder(tr("8 digits"))
                    .w_fill();
            });
            if kit::button(
                ui,
                t,
                tr("Cancel invite"),
                ButtonKind::Ghost,
                0.,
                None,
                busy,
            ) {
                request = Some(Request::Cancel(Some(device.clone())));
            }
            if kit::button(
                ui,
                t,
                tr("Approve"),
                ButtonKind::Primary,
                0.,
                None,
                busy || !host::eight_digits(&self.code),
            ) {
                request = Some(Request::Approve(
                    device.clone(),
                    std::mem::take(&mut self.code),
                ));
            }
        });
        request
    }
}

fn prerequisite(ui: &mut Ui<'_>, t: &Tokens) {
    note(
        ui,
        t,
        tr(
            "The other device needs verified, non-interactive OpenSSH login as this user and reconsole on the SSH PATH.",
        ),
        false,
    );
}

fn invitation(ui: &mut Ui<'_>, t: &Tokens, offer: &Offer, busy: bool) -> Option<Request> {
    let left = offer.expires.saturating_duration_since(Instant::now());
    ui.request_repaint_after(left.min(Duration::from_secs(1)));
    grant_line(ui, t, &offer.grant);
    let mut request = None;
    ui.row().w_fill().items_center().gap(12.).children(|ui| {
        ui.text(tr("Pairing code"))
            .text_size(FS_LABEL)
            .text_color(t.muted);
        ui.text(offer.code.as_str())
            .mono()
            .text_size(20.)
            .font_weight(WEIGHT_TITLE)
            .text_color(t.accent);
        let seconds = left.as_secs_f32().ceil() as u64;
        ui.text(format_args!("{}:{:02}", seconds / 60, seconds % 60))
            .mono()
            .text_size(FS_LABEL)
            .text_color(t.muted);
        ui.spacer();
        if kit::button(
            ui,
            t,
            tr("Cancel invite"),
            ButtonKind::Danger,
            0.,
            None,
            busy,
        ) {
            request = Some(Request::Cancel(None));
        }
    });
    note(
        ui,
        t,
        tr(
            "On the other device, choose Add remote host → Pair device. Share this code privately. Closing this panel does not cancel it.",
        ),
        false,
    );
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vanishing_scope_never_promotes_an_invite_to_all_sessions() {
        let session = |name: &str| SessionInfo {
            name: name.into(),
            status: Status::Detached,
            auto_remove: false,
            remember: false,
            cwd: None,
            command: Vec::new(),
            host: None,
            error: None,
        };
        let mut form = Form::default();
        form.update_options(&[session("one"), session("two")]);
        form.scope = Scope::One(1);
        form.update_options(&[session("two"), session("one")]);
        assert!(form.scope == Scope::One(0));
        form.update_options(&[]);
        assert!(form.scope == Scope::Choose);
    }
}
