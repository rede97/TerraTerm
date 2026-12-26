// SPDX-License-Identifier: GPL-3.0-or-later
//! The dashboard is a view of the registry, never a second session store.
mod hosts;
use super::{
    Tab,
    kit::{self, CLEAR},
    palette::{Action, Palette},
    theme::{FS_BODY, FS_CAPTION, FS_LABEL, FS_XL, Tokens, WEIGHT_TITLE, WEIGHT_UI},
};
use crate::{i18n::tr, recent, remote, serial, settings::Settings};
use cpui::{IconName as Icon, Style, Theme, Ui};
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
            remote::Launch::Replay(_) => return false,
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
    pub fn reserved(&self, ui: &Ui<'_>) -> f32 {
        if self.open && self.pinned {
            self.width(ui)
        } else {
            0.
        }
    }
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if !self.open {
            self.hosts.pause();
        }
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
        let width = self.width(ui);
        ui.row()
            .w(width)
            .h_fill()
            .gap(0.)
            .bg(t.sidebar)
            .children(|ui| {
                ui.column().fill().gap(0.).children(|ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .px(12.)
                        .py(12.)
                        .gap(6.)
                        .children(|ui| {
                            kit::logo(ui, 27.);
                            ui.text("Terra")
                                .font_weight(WEIGHT_TITLE)
                                .text_size(FS_XL + 2.)
                                .text_color(t.text);
                            ui.spacer();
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
                            if tool(
                                ui,
                                &t,
                                Icon::SidebarCollapsed,
                                tr("Collapse sidebar"),
                                false,
                            ) {
                                action = Some(Action::Dashboard);
                            }
                        });
                    ui.row().w_fill().px(12.).pb(12.).children(|ui| {
                        let theme = Theme {
                            muted: t.inset,
                            surface: t.btn_solid,
                            ..ui.theme()
                        };
                        if ui.with_theme(theme, |ui| {
                            ui.segmented(&mut self.remote)
                                .w_fill()
                                .aria_label(tr("Session source"))
                                .children(|group| {
                                    group.item(false, "Local").icon(Icon::Laptop);
                                    group.item(true, "Remote").icon(Icon::Server);
                                })
                        }) {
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
        section(
            ui,
            t,
            tr("Running sessions"),
            count,
            &mut self.sessions_closed,
        );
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
                if ui.key(tab.pane.id(), |ui| {
                    row(
                        ui,
                        t,
                        Icon::Globe,
                        tab.label(),
                        tr("Temporary · russh"),
                        Badge::Here,
                        tab.mark.name == active,
                    )
                }) {
                    action = Some(Action::Select(tab.mark.name.clone()));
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
                let badge = if own.is_some() {
                    Badge::Here
                } else if session.status == Status::Detached {
                    Badge::Free
                } else {
                    Badge::Busy
                };
                let serial = serial::from_command(&session.command);
                let shell = recent::profile_name(&palette.local, &session.command);
                let label = if let Some(link) = &serial {
                    link.port.as_str()
                } else if !session.auto_remove {
                    &session.name
                } else {
                    shell
                };
                let activity = host
                    .extra
                    .get("telemetry")
                    .and_then(|v| v.get("activity"))
                    .and_then(|v| v.get("kind"))
                    .and_then(|v| v.as_str())
                    .filter(|s| *s != "idle");
                let location = if let Some(status) = activity {
                    status.to_owned()
                } else if let Some(link) = serial.as_ref() {
                    serial::profile(link)
                } else {
                    session
                        .cwd
                        .as_deref()
                        .map(recent::folder_name)
                        .unwrap_or(shell)
                        .to_owned()
                };
                let detail = format!("{location} · PID {}", host.pid);
                if ui.key(&session.name, |ui| {
                    row(
                        ui,
                        t,
                        super::palette::icon(&session.command),
                        label,
                        &detail,
                        badge,
                        active_view || active == session.name,
                    )
                }) {
                    action = Some(
                        Open::local(
                            &session.name,
                            host.pid,
                            label,
                            session.status == Status::Attached || ui.input().shift,
                        )
                        .action(),
                    );
                }
            }
        }
        ui.column()
            .w_fill()
            .px(6.)
            .py(7.)
            .children(|ui| kit::hairline(ui, t));
        section(
            ui,
            t,
            tr("Launch history"),
            palette.entries.len(),
            &mut self.history_closed,
        );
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
                if ui.key(&e.id, |ui| {
                    row(ui, t, icon, title, &e.profile, Badge::History, false)
                }) {
                    action = Some(Action::Replay(e.id.clone()));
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

fn section(ui: &mut Ui<'_>, t: &Tokens, title: &str, count: usize, closed: &mut bool) {
    let (_, hit) = kit::interactive_keyed(ui, title, Style::row().w_fill(), |ui, over| {
        ui.row()
            .w_fill()
            .items_center()
            .gap(6.)
            .px(6.)
            .py(8.)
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
                kit::group_title(ui, title, t.muted);
                ui.spacer();
                ui.text(format_args!("{count}"))
                    .mono()
                    .text_size(FS_CAPTION)
                    .text_color(t.muted);
            });
    });
    if hit.clicked() {
        *closed = !*closed;
    }
}

#[derive(Clone, Copy)]
enum Badge {
    Here,
    Busy,
    Free,
    History,
}
fn row(
    ui: &mut Ui<'_>,
    t: &Tokens,
    icon: Icon,
    label: &str,
    sub: &str,
    badge: Badge,
    active: bool,
) -> bool {
    let (_, hit) = kit::interactive_keyed(ui, "row", Style::row().w_fill(), |ui, over| {
        ui.row()
            .w_fill()
            .px(9.)
            .py(7.)
            .gap(9.)
            .items_center()
            .rounded(t.radius_ctrl)
            .bg(if active {
                t.selected
            } else if over {
                t.hover
            } else {
                CLEAR
            })
            .children(|ui| {
                ui.icon(icon)
                    .size(16.)
                    .text_color(if active { t.accent } else { t.chrome_text });
                ui.column().w_fill().gap(2.).children(|ui| {
                    ui.text(label)
                        .text_color(t.text)
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_UI)
                        .truncate()
                        .w_fill();
                    ui.text(sub)
                        .text_color(if active { t.chrome_text } else { t.muted })
                        .text_size(FS_CAPTION)
                        .truncate()
                        .w_fill();
                });
                match badge {
                    Badge::Here => {
                        ui.column()
                            .size(7., 7.)
                            .rounded(4.)
                            .bg(t.ok)
                            .children(|_| {});
                    }
                    Badge::Busy => {
                        ui.icon(Icon::Eye).size(14.).text_color(t.warn);
                    }
                    Badge::Free => {
                        ui.icon(Icon::LogIn).size(14.).text_color(t.ok);
                    }
                    Badge::History => {
                        if over {
                            ui.icon(Icon::Play).size(14.).text_color(t.text);
                        }
                    }
                }
            });
    });
    let tip = match badge {
        Badge::Here => tr("Switch"),
        Badge::Busy => tr("In use · switch window or view only"),
        Badge::Free => tr("Connect · Shift+click to view only"),
        Badge::History => tr("Start a new session"),
    };
    ui.tooltip(&hit, format_args!("{label}\n{sub}\n{tip}"));
    hit.clicked()
}
