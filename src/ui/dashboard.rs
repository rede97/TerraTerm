// SPDX-License-Identifier: GPL-3.0-or-later
//! The dashboard is a view of the registry, never a second session store.
mod hosts;
use super::{
    Tab,
    kit::{self, CLEAR},
    palette::{Action, Page, Palette, Session},
    theme::{FS_BODY, FS_CAPTION, FS_LABEL, FS_XL, Tokens, WEIGHT_TITLE, WEIGHT_UI},
};
use crate::{i18n::tr, recent, remote, serial, settings::Settings};
use cpui::{IconName as Icon, Rect, Style, Ui};
use reconsole::Status;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct Open {
    pub target: Option<remote::Target>,
    pub launch: remote::Launch,
    pub label: String,
}

impl Open {
    pub fn local(name: &str, pid: u32, label: &str, view: bool) -> Self {
        let name = name.to_owned();
        Self {
            target: None,
            launch: if view {
                remote::Launch::Observe { name, pid }
            } else {
                remote::Launch::Attach { name, pid }
            },
            label: label.into(),
        }
    }
    pub fn matches(&self, tab: &Tab) -> bool {
        let (name, pid, view) = match &self.launch {
            remote::Launch::Attach { name, pid } => (name, *pid, false),
            remote::Launch::Observe { name, pid } => (name, *pid, true),
            remote::Launch::Replay(_) | remote::Launch::Profile { .. } => return false,
        };
        if let Some(peer) = tab.pane.shared() {
            return (view || !peer.read_only())
                && peer.session().is_some_and(|(target, id, process)| {
                    id == name && process == pid && target == self.target.as_ref()
                });
        }
        self.target.is_none() && tab.mark.name == *name && tab.mark.pid == pid
    }
    pub fn action(self) -> Action {
        Action::Access(Box::new(self))
    }
}

#[derive(Default)]
pub(super) struct Dashboard {
    pub open: bool,
    pub pinned: bool,
    pub remote: bool,
    pub next_sample: Option<Instant>,
    pub error: Option<String>,
    pub hosts: hosts::Board,
    reveal: f32,
    dock: f32,
    sessions_closed: bool,
    history_closed: bool,
}

impl Dashboard {
    pub fn new(path: std::path::PathBuf) -> Self {
        Self {
            hosts: hosts::Board::new(path),
            ..Self::default()
        }
    }
    pub fn width(&self, ui: &Ui<'_>) -> f32 {
        (276. * ui.theme().text_scale.max(1.))
            .min(352.)
            .min(ui.window_size().0 * 0.52)
            .floor()
    }
    pub fn animate(&mut self, ui: &mut Ui<'_>) -> f32 {
        let reveal = kit::transition(ui, "sidebar", self.open);
        if reveal == 0. && self.reveal > 0. {
            // Keep expanded hosts intact until the last visible frame.
            self.hosts.pause();
        }
        self.reveal = reveal;
        self.dock = kit::transition(ui, "sidebar-dock", self.open && self.pinned);
        (self.width(ui) * reveal).round()
    }
    pub fn viewport(&self, ui: &Ui<'_>, top: f32) -> Rect {
        let (w, h) = ui.window_size();
        let left = (self.width(ui) * self.dock).round();
        // Slide a full-width surface under the window edge. Resize the PTY
        // only once, at the narrow end, not for every intermediate column.
        let width = if self.dock == 1. { w - left } else { w };
        Rect::new(left, top, width.max(1.), (h - top).max(1.))
    }
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.next_sample = None;
    }
    pub fn dismiss_float(&mut self) {
        if self.open && !self.pinned {
            self.toggle();
        }
    }
    pub fn modal(&self) -> bool {
        self.hosts.modal()
    }
    pub fn sample_due(&mut self, ui: &mut Ui<'_>, idle: bool) -> bool {
        if !self.open || self.remote {
            return false;
        }
        let now = Instant::now();
        if let Some(next) = self.next_sample
            && next > now
        {
            ui.request_repaint_after(next - now);
            return false;
        }
        if !idle {
            return false;
        }
        let period = Duration::from_secs(1);
        self.next_sample = Some(now + period);
        ui.request_repaint_after(period);
        true
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        settings: &Settings,
        instance: &str,
        tabs: &[Tab],
        active: &str,
        palette: &Palette,
    ) -> Option<Action> {
        let t = settings.skin.tokens();
        let mut action = None;
        ui.row().fill().gap(0.).bg(t.sidebar).children(|ui| {
            ui.column().fill().gap(0.).children(|ui| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .px(12.)
                    .py(12.)
                    .gap(6.)
                    .children(|ui| {
                        kit::logo(ui, 27.);
                        ui.text("TerraTerm")
                            .font_weight(WEIGHT_TITLE)
                            .text_size(FS_XL + 2.)
                            .text_color(t.text);
                        ui.spacer();
                        if tool(ui, &t, Icon::Key, tr("Share this PC"), false) {
                            action = Some(Action::Share);
                        }
                        if tool(
                            ui,
                            &t,
                            Icon::Pin,
                            if self.pinned {
                                tr("Float over terminal")
                            } else {
                                tr("Pin sidebar")
                            },
                            self.pinned,
                        ) {
                            self.pinned = !self.pinned;
                            ui.request_repaint();
                        }
                    });
                ui.row().w_fill().px(12.).pb(12.).children(|ui| {
                    if kit::segmented(
                        ui,
                        &t,
                        &mut self.remote,
                        tr("Session source"),
                        true,
                        |group| {
                            group.item(false, "Local").icon(Icon::Laptop);
                            group.item(true, "Remote").icon(Icon::Server);
                        },
                    ) {
                        if !self.remote {
                            self.hosts.pause();
                            self.next_sample = None;
                        } else {
                            action = Some(Action::LoadHosts);
                        }
                        ui.request_repaint();
                    }
                });
                kit::hairline(ui, &t);
                if self.remote {
                    let selected = self
                        .hosts
                        .draw(ui, &t, settings, instance, tabs, active, palette);
                    action = action.take().or(selected);
                } else {
                    ui.scroll().fill().children(|ui| {
                        ui.column()
                            .w_fill()
                            .px(8.)
                            .pt(5.)
                            .pb(12.)
                            .gap(2.)
                            .children(|ui| {
                                let picked = self.local(ui, &t, tabs, active, palette);
                                action = action.take().or(picked);
                            });
                    });
                    kit::hairline(ui, &t);
                    ui.row()
                        .w_fill()
                        .px(12.)
                        .py(6.)
                        .gap(8.)
                        .items_center()
                        .children(|ui| {
                            ui.icon(Icon::Laptop).size(15.).text_color(t.muted);
                            ui.text(instance)
                                .mono()
                                .text_size(FS_LABEL)
                                .w_fill()
                                .truncate()
                                .text_color(t.muted);
                            if tool(ui, &t, Icon::Refresh, tr("Refresh"), false) {
                                self.next_sample = None;
                                ui.request_repaint();
                            }
                        });
                }
            });
            ui.column()
                .w(1.)
                .h_fill()
                .bg(t.line_strong)
                .children(|_| {});
        });
        action
    }
}

impl Dashboard {
    fn local(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        tabs: &[Tab],
        active: &str,
        palette: &Palette,
    ) -> Option<Action> {
        let mut action = None;
        if let Some(error) = &self.error {
            note(ui, t, error, true);
        }
        let local = palette.sessions.iter().filter(|s| {
            matches!(s.status, Status::Detached | Status::Attached) && s.host.is_some()
        });
        let embedded = tabs.iter().filter(|tab| tab.embedded());
        let count = local.clone().count() + embedded.clone().count();
        if section(
            ui,
            t,
            Section::Session { create: true },
            count,
            &mut self.sessions_closed,
        ) {
            return Some(Action::Show(Page::Local));
        }
        if !self.sessions_closed {
            if palette.sessions.iter().any(|s| {
                s.status == Status::Unavailable
                    && s.error
                        .as_deref()
                        .is_some_and(|e| e.contains("OpenConsole.exe"))
            }) {
                note(
                    ui,
                    t,
                    tr("Some sessions use a different OpenConsole. Check TERRATERM_RECONSOLE_DIR."),
                    true,
                );
            } else if count == 0 && self.error.is_none() {
                note(ui, t, tr("No running sessions"), false);
            }
            for tab in embedded {
                let client = tab.pane.ssh().unwrap();
                let badge = if client.ready {
                    Badge::Embedded
                } else {
                    Badge::Connecting
                };
                let folder = tab.pane.directory();
                let pick = ui.key(tab.pane.id(), |ui| {
                    session_row(
                        ui,
                        t,
                        tab.label(),
                        folder.unwrap_or(&client.endpoint),
                        if folder.is_some() {
                            Icon::Folder
                        } else {
                            Icon::Globe
                        },
                        badge,
                        tab.mark.name == active,
                        true,
                    )
                });
                if let Some(pick) = pick {
                    action = Some(match pick {
                        Pick::Open => Action::Select(tab.mark.name.clone()),
                        Pick::Info | Pick::Remove => Action::Inspect(
                            Box::new(Session::ssh(&tab.mark, tab.label(), client, folder)),
                            pick == Pick::Remove,
                        ),
                    });
                }
            }
            for session in local {
                let host = session.host.as_ref().unwrap();
                let own = tabs
                    .iter()
                    .find(|t| t.mark.name == session.name && t.mark.pid == host.pid);
                let active_view = tabs.iter().any(|tab| {
                    tab.mark.name == active
                        && tab.pane.shared().and_then(|c| c.session())
                            == Some((None, session.name.as_str(), host.pid))
                });
                let activity = host
                    .extra
                    .get("telemetry")
                    .and_then(|t| t.get("activity"))
                    .and_then(|a| a.get("kind"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let badge = Badge::host(own.is_some(), host.attached, activity);
                let serial = serial::from_command(&session.command);
                let profile = recent::profile_name(&palette.local, &session.command);
                let fallback = if let Some(link) = &serial {
                    link.port.as_str()
                } else if !session.auto_remove {
                    &session.name
                } else {
                    profile
                };
                let title = own
                    .and_then(|tab| tab.pane.title())
                    .or_else(|| {
                        host.extra
                            .get("title")
                            .and_then(|v| v.as_str())
                            .and_then(crate::terminal::window_title)
                    })
                    .or_else(|| own.map(Tab::label))
                    .unwrap_or(fallback);
                let folder = own
                    .and_then(|tab| tab.pane.directory())
                    .or_else(|| session.cwd.as_deref()?.to_str())
                    .unwrap_or_default();
                let pick = ui.key((&session.name, host.pid), |ui| {
                    session_row(
                        ui,
                        t,
                        title,
                        folder,
                        Icon::Folder,
                        badge,
                        active_view || active == session.name,
                        true,
                    )
                });
                if let Some(pick) = pick {
                    action = Some(match pick {
                        Pick::Open => Open::local(
                            &session.name,
                            host.pid,
                            title,
                            host.attached || ui.input().shift,
                        )
                        .action(),
                        Pick::Info | Pick::Remove => {
                            let description = serial.as_ref().map(serial::profile);
                            let info = Session::local(
                                session,
                                host,
                                title,
                                folder,
                                description.as_deref().unwrap_or(profile),
                                badge.status(),
                            );
                            Action::Inspect(Box::new(info), pick == Pick::Remove)
                        }
                    });
                }
            }
        }
        ui.column()
            .w_fill()
            .px(6.)
            .py(7.)
            .children(|ui| kit::hairline(ui, t));
        if section(
            ui,
            t,
            Section::History,
            palette.entries.len(),
            &mut self.history_closed,
        ) {
            return Some(Action::ConfirmClear(None));
        }
        if !self.history_closed {
            if palette.entries.is_empty() {
                note(ui, t, tr("No recent launches"), false);
            }
            for e in palette.entries.iter() {
                let title = recent::folder_name(&e.directory);
                let icon = if e.serial.is_some() {
                    Icon::Usb
                } else {
                    Icon::History
                };
                if let Some(remove) =
                    ui.key(&e.id, |ui| history_row(ui, t, icon, title, &e.profile))
                {
                    action = Some(if remove {
                        Action::ForgetRecent(e.id.clone())
                    } else {
                        Action::Replay(e.id.clone())
                    });
                }
            }
        }
        action
    }
}

fn note(ui: &mut Ui<'_>, t: &Tokens, text: &str, error: bool) {
    ui.row().w_fill().px(10.).py(7.).children(|ui| {
        ui.text(text)
            .w_fill()
            .text_size(FS_LABEL)
            .text_color(if error { t.bad } else { t.muted });
    });
}

fn tool(ui: &mut Ui<'_>, t: &Tokens, icon: Icon, tip: &str, on: bool) -> bool {
    let (_, hit) = kit::interactive_keyed(ui, tip, Style::column().size(26., 26.), |ui, over| {
        ui.row()
            .fill()
            .center()
            .rounded(t.radius_ctrl)
            .bg(if on {
                t.selected
            } else if over {
                t.chrome_hover
            } else {
                CLEAR
            })
            .children(|ui| {
                ui.icon(icon).size(15.).text_color(if on {
                    t.accent
                } else if over {
                    t.text
                } else {
                    t.chrome_text
                });
            });
    });
    ui.tooltip(&hit, tip);
    hit.clicked()
}

enum Section {
    Session { create: bool },
    History,
}

// Keep the disclosure and trailing command as sibling hit targets.
fn section(ui: &mut Ui<'_>, t: &Tokens, kind: Section, count: usize, closed: &mut bool) -> bool {
    let (title, icon, tip, enabled) = match kind {
        Section::Session { create } => ("Session", Icon::Plus, tr("Start a new session"), create),
        Section::History => ("History", Icon::Trash, tr("Clear history"), count != 0),
    };
    ui.row().w_fill().gap(2.).items_center().children(|ui| {
        let (_, hit) = kit::interactive_keyed(ui, title, Style::row().w_fill(), |ui, over| {
            ui.row()
                .w_fill()
                .items_center()
                .gap(6.)
                .px(6.)
                .py(7.)
                .rounded(t.radius_ctrl)
                .bg(if over { t.hover } else { CLEAR })
                .children(|ui| {
                    ui.icon(if *closed {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    })
                    .size(12.)
                    .text_color(t.muted);
                    ui.text(title)
                        .font_weight(WEIGHT_TITLE)
                        .text_size(FS_LABEL)
                        .text_color(t.chrome_text);
                    ui.spacer();
                    ui.text(format_args!("{count}"))
                        .mono()
                        .text_size(FS_CAPTION)
                        .text_color(t.muted);
                });
        });
        if hit.clicked() {
            *closed = !*closed;
            ui.request_repaint();
        }
        ui.column()
            .disabled(!enabled)
            .opacity(if enabled { 1. } else { 0.35 })
            .children(|ui| tool(ui, t, icon, tip, false) && enabled)
    })
}

#[derive(Clone, Copy)]
enum Badge {
    Here,
    Busy,
    Free,
    Embedded,
    Connecting,
    Error,
    Paused,
    Working,
    Done,
}

impl Badge {
    fn host(own: bool, attached: bool, activity: &str) -> Self {
        match activity.split_ascii_whitespace().next().unwrap_or_default() {
            "error" | "failure" => Self::Error,
            "paused" => Self::Paused,
            "busy" | "progress" => Self::Working,
            "finished" | "success" => Self::Done,
            _ if own => Self::Here,
            _ if attached => Self::Busy,
            _ => Self::Free,
        }
    }
    fn status(self) -> &'static str {
        match self {
            Self::Here => tr("Connected here"),
            Self::Busy => tr("In use"),
            Self::Free => tr("Detached"),
            Self::Embedded => tr("Temporary · russh"),
            Self::Connecting => tr("Connecting…"),
            Self::Error => tr("Error"),
            Self::Paused => tr("Paused"),
            Self::Working => tr("Running"),
            Self::Done => tr("Finished"),
        }
    }
    fn appearance(self, t: &Tokens) -> (Icon, cpui::Color) {
        match self {
            Self::Here => (Icon::Terminal, t.ok),
            Self::Busy => (Icon::Eye, t.warn),
            Self::Free => (Icon::Unlink, t.chrome_text),
            Self::Embedded => (Icon::Globe, t.ok),
            Self::Connecting | Self::Working => (Icon::Loader, t.accent),
            Self::Error => (Icon::Alert, t.bad),
            Self::Paused => (Icon::Pause, t.warn),
            Self::Done => (Icon::Check, t.ok),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Open,
    Info,
    Remove,
}

fn close(ui: &mut Ui<'_>, t: &Tokens, tip: &str) -> bool {
    let (_, hit) = kit::interactive_keyed(ui, "remove", Style::row().size(24., 26.), |ui, over| {
        ui.row()
            .fill()
            .center()
            .rounded(t.radius_ctrl)
            .bg(if over { t.bad.alpha(0.14) } else { CLEAR })
            .children(|ui| {
                ui.icon(Icon::Close)
                    .size(13.)
                    .text_color(if over { t.bad } else { t.muted });
            });
    });
    ui.tooltip(&hit, tip);
    hit.clicked()
}

fn session_row(
    ui: &mut Ui<'_>,
    t: &Tokens,
    title: &str,
    folder: &str,
    icon: Icon,
    badge: Badge,
    active: bool,
    can_abort: bool,
) -> Option<Pick> {
    let mut pick = None;
    let folder = if folder.is_empty() {
        tr("Not reported")
    } else {
        folder
    };
    ui.row()
        .w_fill()
        .items_center()
        .gap(3.)
        .px(2.)
        .rounded(t.radius_ctrl)
        .bg(if active { t.selected } else { CLEAR })
        .hover(|s| s.bg(if active { t.selected } else { t.hover }))
        .children(|ui| {
            let (symbol, color) = badge.appearance(t);
            let (_, status) =
                kit::interactive_keyed(ui, "status", Style::row().size(27., 28.), |ui, over| {
                    ui.row()
                        .fill()
                        .center()
                        .rounded(t.radius_ctrl)
                        .bg(if over { t.btn_solid } else { CLEAR })
                        .children(|ui| {
                            ui.icon(symbol).size(16.).text_color(color);
                        });
                });
            ui.tooltip(
                &status,
                format_args!("{} · {}", badge.status(), tr("Session details")),
            );
            if status.clicked() {
                pick = Some(Pick::Info);
            }
            let (_, body) =
                kit::interactive_keyed(ui, "open", Style::column().w_fill(), |ui, _| {
                    ui.column().w_fill().gap(3.).py(7.).children(|ui| {
                        ui.text(title)
                            .w_fill()
                            .truncate()
                            .text_size(FS_BODY)
                            .font_weight(WEIGHT_UI)
                            .text_color(t.text);
                        ui.row().w_fill().items_center().gap(5.).children(|ui| {
                            ui.icon(icon).size(12.).text_color(t.muted);
                            ui.text(folder)
                                .w_fill()
                                .truncate()
                                .text_size(FS_CAPTION)
                                .text_color(if active { t.chrome_text } else { t.muted });
                        });
                    });
                });
            let tip = match badge {
                Badge::Busy => tr("In use · switch window or view only"),
                Badge::Free => tr("Connect · Shift+click to view only"),
                _ => tr("Open"),
            };
            ui.tooltip(&body, format_args!("{title}\n{folder}\n{tip}"));
            if body.clicked() {
                pick = Some(Pick::Open);
            }
            if !can_abort {
                let hit = ui
                    .row()
                    .size(24., 26.)
                    .center()
                    .children_with_response(|ui| {
                        ui.icon(Icon::Close).size(13.).text_color(t.faint);
                    })
                    .1;
                ui.tooltip(&hit, tr("Aborting requires management access"));
            } else if close(
                ui,
                t,
                if matches!(badge, Badge::Embedded | Badge::Connecting) {
                    tr("Disconnect…")
                } else {
                    tr("Abort…")
                },
            ) {
                pick = Some(Pick::Remove);
            }
        });
    pick
}

fn history_row(ui: &mut Ui<'_>, t: &Tokens, icon: Icon, label: &str, sub: &str) -> Option<bool> {
    ui.row()
        .w_fill()
        .gap(3.)
        .px(2.)
        .items_center()
        .rounded(t.radius_ctrl)
        .hover(|s| s.bg(t.hover))
        .children(|ui| {
            let (_, body) =
                kit::interactive_keyed(ui, "history", Style::row().w_fill(), |ui, _| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .pl(6.)
                        .gap(8.)
                        .py(7.)
                        .children(|ui| {
                            ui.icon(icon).size(15.).text_color(t.muted);
                            ui.column().w_fill().gap(2.).children(|ui| {
                                ui.text(label)
                                    .w_fill()
                                    .truncate()
                                    .text_size(FS_BODY)
                                    .font_weight(WEIGHT_UI)
                                    .text_color(t.text);
                                ui.text(sub)
                                    .w_fill()
                                    .truncate()
                                    .text_size(FS_CAPTION)
                                    .text_color(t.muted);
                            });
                        });
                });
            ui.tooltip(
                &body,
                format_args!("{label}\n{sub}\n{}", tr("Start a new session")),
            );
            let remove = close(ui, t, tr("Remove from history"));
            (remove || body.clicked()).then_some(remove)
        })
}
