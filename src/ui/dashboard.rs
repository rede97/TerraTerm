// SPDX-License-Identifier: GPL-3.0-or-later
//! The dashboard is a view of the registry, never a second session store.
pub(in crate::ui) mod hosts;
mod resize;
use super::{
    Catalog, Tab,
    action::{Action, HostCommand, Sidebar},
    choice,
    kit::{self, CLEAR, IconButton},
    palette::Page,
    session::{Control, Identity, Open, Session},
    theme::{FS_BODY, FS_CAPTION, FS_LABEL, FS_XL, Tokens, WEIGHT_TITLE, WEIGHT_UI},
};
use crate::{i18n::tr, recent, remote, serial, settings::Settings};
use cpui::{IconName as Icon, Rect, Style, Ui};
use reconsole::Status;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Dashboard {
    pub open: bool,
    pub pinned: bool,
    pub remote: bool,
    pub next_sample: Option<Instant>,
    pub error: Option<String>,
    pub hosts: hosts::Board,
    dock: f32,
    pub width: f32,
    drag: Option<resize::Drag>,
}

impl Dashboard {
    pub fn new(path: std::path::PathBuf, pinned: bool) -> Self {
        Self {
            open: pinned,
            pinned,
            hosts: hosts::Board::new(path),
            ..Self::default()
        }
    }
    pub fn animate(&mut self, ui: &mut Ui<'_>, preferred: Option<u32>) -> f32 {
        self.width = resize::width(ui, self.drag.as_ref().map(|d| d.width).or(preferred));
        let reveal = kit::transition(ui, "sidebar", self.open);
        self.dock = kit::transition(ui, "sidebar-dock", self.open && self.pinned);
        (self.width * reveal).round()
    }
    pub fn viewport(&self, ui: &Ui<'_>, top: f32) -> Rect {
        let (w, h) = ui.window_size();
        let left = (self.width * self.dock).round();
        // Slide a full-width surface under the window edge. Resize the PTY
        // only once, at the narrow end, not for every intermediate column.
        let width = if self.dock == 1. { w - left } else { w };
        Rect::new(left, top, width.max(1.), (h - top).max(1.))
    }
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.drag = None;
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
        catalog: &Catalog,
        login: &mut super::ssh::Remote,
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
                        if kit::icon_button(
                            ui,
                            &t,
                            Icon::Refresh,
                            IconButton::Tool(false),
                            if self.remote {
                                tr("Refresh remote hosts")
                            } else {
                                tr("Refresh local sessions")
                            },
                            false,
                        )
                        .clicked()
                        {
                            action = Some(Action::Sidebar(Sidebar::Refresh));
                        }
                        if kit::icon_button(
                            ui,
                            &t,
                            Icon::Pin,
                            IconButton::Tool(self.pinned),
                            if self.pinned {
                                tr("Float over terminal")
                            } else {
                                tr("Pin sidebar")
                            },
                            false,
                        )
                        .clicked()
                        {
                            action = Some(Action::Sidebar(Sidebar::TogglePin));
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
                        .draw(ui, &t, settings, instance, tabs, active, catalog, login);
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
                                let picked = self.local(ui, &t, tabs, active, catalog);
                                action = action.take().or(picked);
                            });
                    });
                    kit::hairline(ui, &t);
                    ui.row()
                        .w_fill()
                        .px(12.)
                        .py(6.)
                        .gap(6.)
                        .items_center()
                        .children(|ui| {
                            ui.column()
                                .w_fill()
                                .children(|ui| kit::namespace(ui, &t, instance));
                            if kit::icon_button(
                                ui,
                                &t,
                                Icon::Server,
                                IconButton::Tool(false),
                                tr("Service settings"),
                                false,
                            )
                            .clicked()
                            {
                                action = Some(Action::ServiceSettings);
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
        catalog: &Catalog,
    ) -> Option<Action> {
        if let Some(error) = &self.error {
            note(ui, t, error, true);
        }
        let local = catalog.sessions.iter().filter(|s| {
            matches!(s.status, Status::Detached | Status::Attached) && s.host.is_some()
        });
        let embedded = tabs.iter().filter(|tab| tab.embedded());
        let local_count = local.clone().count();
        let count = local_count + embedded.clone().count();
        let mut action = session_header(ui, t, count, None);
        if catalog.sessions.iter().any(|s| {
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
        if count != 0 {
            let selected = tabs.iter().find(|tab| tab.mark.name == active);
            ui.column().w_fill().gap(0.).children(|ui| {
                for (index, tab) in embedded.enumerate() {
                    let (_, picked) = ui.key(tab.pane.id(), |ui| {
                        embedded_row(
                            ui,
                            t,
                            tab,
                            tab.mark.name == active,
                            index == 0,
                            index + 1 == count,
                            None,
                        )
                    });
                    action = action.take().or(picked);
                }
                for (index, session) in local.enumerate() {
                    let pid = session.host.as_ref().unwrap().pid;
                    let id = Identity::local(&session.name, pid);
                    let (_, picked) = ui.key((&session.name, pid), |ui| {
                        local_row(
                            ui,
                            t,
                            session,
                            tabs,
                            catalog,
                            selected.is_some_and(|tab| id.matches(tab)),
                            index == 0 && count == local_count,
                            index + 1 == local_count,
                            None,
                        )
                    });
                    action = action.take().or(picked);
                }
            });
        }
        action
    }
}

fn note(ui: &mut Ui<'_>, t: &Tokens, text: &str, error: bool) {
    ui.row().w_fill().px(10.).py(7.).children(|ui| {
        kit::notice(ui, text, if error { t.bad } else { t.muted });
    });
}

pub(super) fn timeline_height(ui: &Ui<'_>, count: usize) -> f32 {
    count as f32 * (20. + 50. * ui.theme().text_scale)
}

/// A fixed subtitle. The two tools are bound to the same namespace as the rows.
pub(in crate::ui) fn session_header(
    ui: &mut Ui<'_>,
    t: &Tokens,
    count: usize,
    remote: Option<(&remote::pins::Pin, bool)>,
) -> Option<Action> {
    ui.row()
        .w_fill()
        .items_center()
        .pl(6.)
        .gap(6.)
        .py(3.)
        .children(|ui| {
            ui.text("Session")
                .font_weight(WEIGHT_TITLE)
                .text_size(FS_LABEL)
                .text_color(t.chrome_text);
            ui.text(format_args!("{count}"))
                .mono()
                .text_size(FS_CAPTION)
                .text_color(t.muted);
            ui.spacer();
            let supported = remote.is_none_or(|(_, recent)| recent);
            let history = ui
                .column()
                .opacity(if supported { 1. } else { 0.35 })
                .children(|ui| {
                    kit::icon_button(
                        ui,
                        t,
                        Icon::History,
                        IconButton::Tool(false),
                        if supported {
                            tr("Launch history")
                        } else {
                            tr("Unavailable on this service")
                        },
                        !supported,
                    )
                    .clicked()
                });
            let new = kit::icon_button(
                ui,
                t,
                Icon::Plus,
                IconButton::Tool(false),
                tr("Start a new session"),
                false,
            )
            .clicked();
            if !(new || history && supported) {
                return None;
            }
            Some(match remote {
                Some((pin, _)) => Action::Host(
                    Box::new(pin.clone()),
                    if new {
                        HostCommand::NewSession
                    } else {
                        HostCommand::History
                    },
                ),
                None => Action::Show(if new { Page::Local } else { Page::Recent }),
            })
        })
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::ui) enum Pick {
    Open,
    Actions,
    Info,
    Remove,
}

pub(in crate::ui) fn local_row(
    ui: &mut Ui<'_>,
    t: &Tokens,
    session: &reconsole::SessionInfo,
    tabs: &[Tab],
    catalog: &Catalog,
    selected: bool,
    first: bool,
    last: bool,
    key: Option<Pick>,
) -> (cpui::Response, Option<Action>) {
    let host = session.host.as_ref().unwrap();
    let identity = Identity::local(&session.name, host.pid);
    let existing = tabs.iter().find(|tab| identity.matches(tab));
    let own = existing.filter(|tab| identity.owns(tab));
    let control = Control::for_seat(own, host.attached);
    let activity = host.extra.get("telemetry").and_then(|v| v.get("activity"));
    let serial = serial::from_command(&session.command);
    let description = serial.as_ref().map(serial::profile);
    let profile = description
        .as_deref()
        .unwrap_or_else(|| recent::profile_name(&catalog.local, &session.command));
    // A generated registration key can also come back as a restored title or tab label.
    let visible = |s: &&str| !s.is_empty() && (!session.auto_remove || *s != session.name);
    let profile = Some(profile).filter(visible);
    let name = (!session.auto_remove).then_some(session.name.as_str());
    let title = own
        .and_then(|tab| tab.pane.title())
        .filter(visible)
        .or_else(|| {
            host.extra
                .get("title")
                .and_then(|v| v.as_str())
                .and_then(crate::terminal::window_title)
                .filter(visible)
        })
        .or_else(|| own.map(|tab| tab.mark.label.as_str()).filter(visible))
        .or_else(|| serial.as_ref().map(|link| link.port.as_str()))
        .or(name)
        .or(profile)
        .unwrap_or_else(|| tr("Terminal"));
    let profile = profile.unwrap_or_default();
    let live_dir = own.and_then(|tab| tab.pane.directory()).or_else(|| {
        host.extra
            .get("cwd")?
            .as_str()
            .filter(|s| !s.is_empty() && !s.contains(remote::control))
    });
    let folder = live_dir
        .or_else(|| session.cwd.as_deref()?.to_str())
        .unwrap_or_default();
    let temporary = own.is_some_and(|tab| !tab.resident);
    let label = SessionLabel {
        title,
        folder: Folder(folder, live_dir.is_none()),
        icon: Icon::Folder,
        tag: Tag {
            name: name.unwrap_or_else(|| if temporary { "" } else { tr("Unnamed") }),
            profile: if profile.eq_ignore_ascii_case(title) {
                ""
            } else {
                profile
            },
            temporary,
        },
        open: open_tip(existing.is_some(), host.attached, true),
    };
    let (body, click) = label.draw(ui, t, selected, |ui| {
        hosts::session_time(
            ui,
            t,
            crate::workspace::started_at(host),
            control,
            first,
            last,
            activity,
        )
    });
    let action = key.or(click).map(|pick| match pick {
        Pick::Open => identity
            .open(title, host.attached || ui.input().shift)
            .action(),
        _ => {
            let detail = existing
                .map(Session::tab)
                .unwrap_or_else(|| Session::local(session, host, title, folder, profile, control));
            pick.on(detail)
        }
    });
    (body, action)
}

pub(in crate::ui) fn embedded_row(
    ui: &mut Ui<'_>,
    t: &Tokens,
    tab: &Tab,
    selected: bool,
    first: bool,
    last: bool,
    key: Option<Pick>,
) -> (cpui::Response, Option<Action>) {
    let client = tab.pane.ssh().unwrap();
    let folder = tab.pane.directory();
    let title = tab.pane.title().unwrap_or(&client.destination.alias);
    let label = SessionLabel {
        title,
        folder: Folder(folder.unwrap_or(&client.endpoint), false),
        icon: if folder.is_some() {
            Icon::Folder
        } else {
            Icon::Globe
        },
        tag: Tag {
            name: "russh",
            profile: "",
            temporary: true,
        },
        open: tr("Open"),
    };
    let (body, click) = label.draw(ui, t, selected, |ui| {
        let started = ui.local(("russh-start", client.started), || {
            std::time::SystemTime::now()
                .checked_sub(client.started.elapsed())?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|t| t.as_millis() as u64)
        });
        hosts::session_time(
            ui,
            t,
            started,
            Control::for_seat(Some(tab), true),
            first,
            last,
            None,
        )
    });
    let action = key.or(click).map(|pick| match pick {
        Pick::Open => Action::Select(tab.mark.name.clone()),
        _ => pick.on(Session::tab(tab)),
    });
    (body, action)
}

impl Pick {
    fn on(self, session: Session) -> Action {
        match self {
            Self::Actions => session.actions(),
            Self::Info | Self::Remove => Action::Inspect(session.into(), self == Self::Remove),
            Self::Open => unreachable!(),
        }
    }
}

fn open_tip(existing: bool, attached: bool, observe: bool) -> &'static str {
    match (existing, attached, observe) {
        (true, _, _) => tr("Open"),
        (_, true, true) => tr("In use · switch window or view only"),
        (_, true, false) => tr("In use · read-only viewing unavailable"),
        (_, false, true) => tr("Connect · Shift+click to view only"),
        _ => tr("Connect"),
    }
}

struct Folder<'a>(&'a str, bool);

impl std::fmt::Display for Folder<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.is_empty() {
            return f.write_str(tr("Not reported"));
        }
        if self.1 {
            write!(f, "{} ", tr("Started in"))?;
        }
        f.write_str(self.0)
    }
}

struct Tag<'a> {
    name: &'a str,
    profile: &'a str,
    temporary: bool,
}

impl std::fmt::Display for Tag<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.temporary {
            f.write_str(tr("Temporary"))?;
            if !self.name.is_empty() {
                f.write_str(" · ")?;
            }
        }
        f.write_str(self.name)?;
        if !self.profile.is_empty() && self.profile != self.name {
            write!(f, " · {}", self.profile)?;
        }
        Ok(())
    }
}

struct SessionLabel<'a> {
    title: &'a str,
    folder: Folder<'a>,
    icon: Icon,
    tag: Tag<'a>,
    open: &'static str,
}

impl SessionLabel<'_> {
    fn draw(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        selected: bool,
        details: impl FnOnce(&mut Ui<'_>) -> bool,
    ) -> (cpui::Response, Option<Pick>) {
        let folder = &self.folder;
        let tag = &self.tag;
        ui.row()
            .w_fill()
            .items_center()
            .gap(0.)
            .rounded(t.radius_ctrl)
            .bg(if selected { t.selected } else { CLEAR })
            .hover(|s| s.bg(if selected { t.selected } else { t.hover }))
            .children(|ui| {
                let info = details(ui);
                let (_, body) =
                    kit::interactive_keyed(ui, "open", Style::column().w_fill(), |ui, _| {
                        ui.column().w_fill().gap(3.).py(7.).children(|ui| {
                            ui.text(self.title)
                                .w_fill()
                                .truncate()
                                .text_size(FS_BODY)
                                .font_weight(WEIGHT_TITLE)
                                .text_color(t.text);
                            ui.row().w_fill().items_center().gap(4.).children(|ui| {
                                ui.icon(self.icon).size(12.).text_color(t.muted);
                                ui.text(folder)
                                    .w_fill()
                                    .truncate()
                                    .text_size(FS_CAPTION)
                                    .text_color(t.muted);
                            });
                            ui.row().w_fill().items_center().gap(4.).children(|ui| {
                                ui.icon(Icon::Tag).size(12.).text_color(t.muted);
                                ui.text(tag)
                                    .w_fill()
                                    .truncate()
                                    .text_size(FS_CAPTION)
                                    .text_color(t.muted);
                            });
                        });
                    });
                if body.hovered() {
                    let title = self.title;
                    let tip = self.open;
                    ui.tooltip(&body, format_args!("{title}\n{folder}\n{tag}\n{tip}"));
                }
                let actions = kit::icon_button(
                    ui,
                    t,
                    Icon::Info,
                    IconButton::Tool(false),
                    tr("Session actions"),
                    false,
                );
                let pick = if info
                    || actions.clicked()
                    || actions.secondary_clicked()
                    || body.secondary_clicked()
                {
                    Some(Pick::Actions)
                } else {
                    body.clicked().then_some(Pick::Open)
                };
                (body, pick)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_session_actions_stay_bound_to_their_service() {
        use cpui::{Context, Offscreen};
        use remote::pins::{Pin, Source};

        struct Bar {
            remote: Option<(Pin, bool)>,
            pick: Option<Action>,
        }
        impl cpui::App for Bar {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let remote = self.remote.as_ref().map(|(pin, recent)| (pin, *recent));
                let action = session_header(ui, &Settings::default().skin.tokens(), 0, remote);
                self.pick = self.pick.take().or(action);
            }
        }

        let pin = Pin {
            source: Source {
                alias: "build".into(),
                endpoint: "dev@build:22".into(),
                imported: true,
            },
            service: "lab".into(),
            compression: Default::default(),
        };
        let mut ctx = Context::new(Settings::default().skin.ui());
        ctx.set_window_focused(true);
        let mut target = Offscreen::new(320., 50., 1.).unwrap();
        let mut click = |remote, x| {
            let mut bar = Bar { remote, pick: None };
            ctx.input.pointer = Some((x, 16.));
            ctx.frame(&mut target, &mut bar);
            ctx.input.pressed = true;
            ctx.input.down = true;
            ctx.frame(&mut target, &mut bar);
            ctx.input.down = false;
            ctx.input.released = true;
            ctx.frame(&mut target, &mut bar);
            bar.pick
        };

        let (history, new) = (275., 307.);
        assert!(matches!(
            click(None, history),
            Some(Action::Show(Page::Recent))
        ));
        assert!(matches!(click(None, new), Some(Action::Show(Page::Local))));
        assert!(click(Some((pin.clone(), false)), history).is_none());
        assert!(matches!(click(Some((pin.clone(), false)), new),
            Some(Action::Host(target, HostCommand::NewSession)) if *target == pin));
        assert!(matches!(click(Some((pin.clone(), true)), history),
            Some(Action::Host(target, HostCommand::History)) if *target == pin));
    }

    #[test]
    fn right_click_and_info_target_the_clicked_session_not_the_highlight() {
        use cpui::{Context, Offscreen};
        use reconsole::{HostInfo, SessionInfo};
        struct Rows {
            catalog: Catalog,
            pick: Option<Action>,
        }
        impl cpui::App for Rows {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let t = Settings::default().skin.tokens();
                ui.column().w_fill().gap(0.).children(|ui| {
                    for (i, session) in self.catalog.sessions.iter().enumerate() {
                        let (_, action) = ui.key(i, |ui| {
                            local_row(
                                ui,
                                &t,
                                session,
                                &[],
                                &self.catalog,
                                i == 0,
                                i == 0,
                                i == 1,
                                None,
                            )
                        });
                        self.pick = self.pick.take().or(action);
                    }
                });
            }
        }
        let mut rows = Rows {
            catalog: Catalog::default(),
            pick: None,
        };
        for pid in [41, 42] {
            rows.catalog.sessions.push(SessionInfo {
                name: format!("job-{pid}"),
                status: Status::Detached,
                auto_remove: false,
                remember: false,
                cwd: None,
                command: vec!["cmd.exe".into()],
                error: None,
                host: Some(HostInfo {
                    pid,
                    cols: 80,
                    rows: 24,
                    attached: false,
                    extra: Default::default(),
                }),
            });
        }
        let mut ctx = Context::new(Settings::default().skin.ui());
        ctx.set_window_focused(true);
        let mut screen = Offscreen::new(350., 180., 1.).unwrap();
        for (x, secondary) in [(168., true), (336., false)] {
            ctx.input.pointer = Some((x, 100.));
            ctx.frame(&mut screen, &mut rows);
            if secondary {
                ctx.input.secondary = true;
            } else {
                ctx.input.pressed = true;
                ctx.input.down = true;
                ctx.frame(&mut screen, &mut rows);
                ctx.input.released = true;
                ctx.input.down = false;
            }
            ctx.frame(&mut screen, &mut rows);
            assert!(
                matches!(rows.pick.take(), Some(Action::SessionActions(session))
                if session.name=="job-42" && session.pid==42)
            );
        }
    }

    #[test]
    fn task_activity_does_not_replace_control_or_reveal_generated_keys() {
        use cpui::{Context, Offscreen};
        use reconsole::{HostInfo, SessionInfo};
        struct Window {
            session: SessionInfo,
            status: Option<&'static str>,
        }
        impl cpui::App for Window {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let t = Settings::default().skin.tokens();
                let (_, Some(Action::Inspect(detail, false))) = local_row(
                    ui,
                    &t,
                    &self.session,
                    &[],
                    &Catalog::default(),
                    true,
                    true,
                    true,
                    Some(Pick::Info),
                ) else {
                    panic!("missing details")
                };
                assert_eq!(detail.display_name(), tr("Unnamed"));
                assert_ne!(detail.title, self.session.name);
                self.status = Some(detail.status());
            }
        }
        let mut ctx = Context::new(Settings::default().skin.ui());
        let mut target = Offscreen::new(320., 100., 1.).unwrap();
        for (attached, activity, expected) in [
            (false, "progress", "Available"),
            (true, "success", "In use"),
            (true, "error", "In use"),
        ] {
            let mut window = Window {
                session: SessionInfo {
                    name: "run-123".into(),
                    status: if attached {
                        Status::Attached
                    } else {
                        Status::Detached
                    },
                    auto_remove: true,
                    remember: false,
                    cwd: None,
                    command: vec!["cmd.exe".into()],
                    host: Some(HostInfo {
                        pid: 123,
                        cols: 80,
                        rows: 25,
                        attached,
                        extra: [
                            ("title".into(), serde_json::json!("run-123")),
                            (
                                "telemetry".into(),
                                serde_json::json!({"activity":{"kind":activity,"percent":78}}),
                            ),
                        ]
                        .into_iter()
                        .collect(),
                    }),
                    error: None,
                },
                status: None,
            };
            ctx.frame(&mut target, &mut window);
            assert_eq!(window.status, Some(tr(expected)));
        }
    }
}
