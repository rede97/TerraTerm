// SPDX-License-Identifier: GPL-3.0-or-later
//! Pairing on this computer, independent of the selected tab or remote host.
mod host;

use super::{ButtonKind, FS_BODY, FS_CAPTION, FS_LABEL, Icon, Tokens, Ui, WEIGHT_TITLE, kit, tr};
use host::{Device, Grant, Offer, Request, Role, Snapshot};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

pub(super) struct Panel {
    instance: String,
    state: Option<Snapshot>,
    pending: Option<Receiver<host::Result<Snapshot>>>,
    refresh: Instant,
    error: Option<&'static str>,
    form: Form,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Method {
    Digits,
    #[default]
    Key,
    Qr,
}

enum Confirm {
    Stop(u32),
    Revoke(Device),
}

#[derive(Default)]
struct Form {
    allow_ssh: bool,
    method: Method,
    copied_until: Option<Instant>,
    confirm: Option<Confirm>,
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
                    } else if state.access.pending.is_none()
                        && state.offer.is_none()
                        && old.access.pair_id == state.access.pair_id
                    {
                        // Only the issuing window ever receives the secret. A
                        // replacement from another window must hide the old QR.
                        state.offer = old.offer.take();
                    } else {
                        self.form.copied_until = None;
                    }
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

    pub(super) fn ui(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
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
            let pairing = state.access.pair_id.is_some();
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
                        if let Some(action) = self.form.body(ui, t, state, busy) {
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
        if service.allow_ssh {
            kit::hairline(ui, t);
            action = if let (Some(device), Some(id)) = (&state.access.pending, state.access.pair_id)
            {
                ui.key(&device.fingerprint, |ui| approval(ui, t, device, id, busy))
            } else {
                self.pairing(ui, t, state, busy)
            };
        } else {
            prerequisite(ui, t);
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

    fn pairing(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        state: &Snapshot,
        busy: bool,
    ) -> Option<Request> {
        kit::segmented(
            ui,
            t,
            &mut self.method,
            tr("Pairing method"),
            true,
            |items| {
                items.item(Method::Digits, tr("Numeric code"));
                items.item(Method::Key, tr("Pairing key"));
                items.item(Method::Qr, tr("QR code"));
            },
        );
        let digits = self.method == Method::Digits;
        // Key and QR are two views of one secret. Switching to a different
        // credential type requires an explicit issuance, never a silent downgrade.
        if let (Some(id), Some(offer)) = (state.access.pair_id, &state.offer)
            && digits == offer.qr.is_none()
        {
            return self.invitation(ui, t, offer, id, busy);
        }
        note(
            ui,
            t,
            tr(
                "Approval allows running programs as you, managing all current and future sessions, browsing directories, profiles and history.",
            ),
            true,
        );
        prerequisite(ui, t);
        let mut request = None;
        ui.row().w_fill().items_center().gap(8.).children(|ui| {
            let active = state.access.pair_id;
            let hint = if active.is_some() {
                tr("Generating a new invite invalidates the previous one.")
            } else {
                tr("One use. Approve within 10 minutes.")
            };
            ui.text(hint)
                .w_fill()
                .text_size(FS_LABEL)
                .text_color(t.muted);
            if let Some(id) = active
                && cancel(ui, t, busy)
            {
                request = Some(Request::Cancel(id));
            }
            let label = match self.method {
                Method::Digits => tr("Generate code"),
                Method::Key => tr("Generate key"),
                Method::Qr => tr("Generate QR code"),
            };
            if kit::button(ui, t, label, ButtonKind::Primary, 0., None, busy) {
                request = Some(Request::Invite { digits });
            }
        });
        request
    }

    fn invitation(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        offer: &Offer,
        id: u64,
        busy: bool,
    ) -> Option<Request> {
        let now = Instant::now();
        let left = offer.expires.saturating_duration_since(now);
        ui.request_repaint_after(left.min(Duration::from_secs(1)));
        let mut request = None;
        ui.row().w_fill().gap(16.).items_center().children(|ui| {
            if self.method == Method::Qr && let Some(qr) = &offer.qr {
                qr_code(ui, qr);
            }
            ui.column().w_fill().gap(10.).children(|ui| {
                ui.row().w_fill().gap(8.).items_center().children(|ui| {
                    kit::group_title(ui, tr("All sessions"), t.muted);
                    ui.spacer();
                    let seconds = left.as_secs_f32().ceil() as u64;
                    ui.text(format_args!("{}:{:02}", seconds / 60, seconds % 60))
                        .mono().text_size(FS_BODY).font_weight(WEIGHT_TITLE)
                        .text_color(if seconds <= 60 { t.warn } else { t.accent });
                });
                if self.method != Method::Qr {
                    let size = if self.method == Method::Digits { 24. } else { FS_BODY };
                    ui.text(offer.key.as_str()).w_fill().mono().text_size(size).text_color(t.text);
                }
                note(ui, t, if self.method == Method::Qr {
                    tr("Scan with a compatible client. Keep this QR code private.")
                } else {
                    tr("On the other device, open Add remote host → Pair device. Share this invitation privately.")
                }, false);
                ui.row().w_fill().justify_end().gap(6.).children(|ui| {
                    if cancel(ui, t, busy) { request = Some(Request::Cancel(id)); }
                    let copied = self.copied_until.is_some_and(|until| now < until);
                    let label = if copied { tr("Copied") } else if self.method == Method::Digits { tr("Copy code") } else { tr("Copy key") };
                    let icon = if copied { Icon::Check } else { Icon::Copy };
                    if kit::button(ui, t, label, ButtonKind::Primary, 100., Some(icon), false) {
                        ui.copy_text(offer.key.as_str());
                        self.copied_until = Some(now + Duration::from_secs(2));
                        ui.request_repaint();
                    }
                });
            });
        });
        request
    }
}

fn cancel(ui: &mut Ui<'_>, t: &Tokens, busy: bool) -> bool {
    kit::button(
        ui,
        t,
        tr("Cancel invite"),
        ButtonKind::Ghost,
        0.,
        None,
        busy,
    )
}

fn approval(ui: &mut Ui<'_>, t: &Tokens, device: &Device, id: u64, busy: bool) -> Option<Request> {
    kit::group_title(ui, tr("Pending approval"), t.accent);
    identity(ui, t, device);
    note(
        ui,
        t,
        tr(
            "Compare the fingerprint with the requesting device. Approving grants management of all current and future sessions.",
        ),
        true,
    );
    let mut request = None;
    ui.row().w_fill().justify_end().gap(8.).children(|ui| {
        if cancel(ui, t, busy) {
            request = Some(Request::Cancel(id));
        }
        if kit::button(ui, t, tr("Approve"), ButtonKind::Primary, 0., None, busy) {
            request = Some(Request::Approve(device.clone()));
        }
    });
    request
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

fn qr_code(ui: &mut Ui<'_>, qr: &qrcode::QrCode) {
    use cpui::{Color, Rect};
    // Four white modules on all sides, with integer physical pixels per
    // module even on a fractional DPI display. Never tint with the theme.
    let width = qr.width();
    let modules = (width + 8) as f32;
    let scale = ui.scale_factor();
    let unit = (164. * scale / modules).round().max(1.) / scale;
    let side = modules * unit;
    ui.canvas(side, side).pointer_events_none().paint(|p| {
        p.rect(Rect::new(0., 0., side, side), Color::hex(0xffffff));
        for y in 0..width {
            let mut x = 0;
            while x < width {
                if qr[(x, y)] == qrcode::Color::Light {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < width && qr[(x, y)] == qrcode::Color::Dark {
                    x += 1;
                }
                p.rect(
                    Rect::new(
                        (start + 4) as f32 * unit,
                        (y + 4) as f32 * unit,
                        (x - start) as f32 * unit,
                        unit,
                    ),
                    Color::hex(0),
                );
            }
        }
    });
}
