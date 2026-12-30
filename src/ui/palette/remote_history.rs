// SPDX-License-Identifier: GPL-3.0-or-later
//! The surface owns one service snapshot and its outstanding RPC. Only a picked
//! row becomes a launch action; remote IDs never become local replay actions.
use super::{
    Action, Catalog, Icon, Item, Key, LaunchRow, Page, Palette, RecentKind, Settings, Surface,
    Tokens, Ui, kit, tr,
};
use crate::{
    remote::{
        Client, Launch, Location, Recent, Target,
        catalog::{self, Edit, Request},
        pins::Pin,
    },
    ui::session::Open,
};
use std::io;

pub(super) struct History {
    pin: Box<Pin>,
    target: Target,
    client: Client,
    state: State,
}

enum State {
    Fetch,
    Loading(Request<Vec<Recent>>),
    Editing(Request<()>),
    Ready,
    Failed(String),
}

use super::Pick;

impl Item {
    fn remote_launch(entry: Recent) -> Self {
        let mut item = match entry.kind {
            RecentKind::Serial => Self::new(entry.detail, entry.label, None, None),
            _ => Self::new(entry.label, entry.detail, None, None),
        };
        item.launch = Some(LaunchRow::Remote(entry.id, entry.kind));
        item
    }
}

impl History {
    pub(super) fn refresh(&mut self, items: &mut Vec<Item>) {
        items.clear();
        self.state = State::Fetch;
    }

    pub(super) fn edit(&mut self, edit: Edit, items: &mut Vec<Item>) {
        items.clear();
        self.state = match edit.send(&self.target, &self.client) {
            Ok(request) => State::Editing(request),
            Err(error) => State::Failed(error.to_string()),
        };
    }

    // Validate before the first RPC, consuming any reply, and drawing any
    // actionable row or confirmation, even if a profile changed while open.
    fn poll(
        &mut self,
        settings: &Settings,
        catalog: &Catalog,
        items: &mut Vec<Item>,
    ) -> io::Result<()> {
        if matches!(self.state, State::Failed(_)) {
            return Ok(());
        }
        self.pin
            .check_target(settings, &catalog.hosts, &self.target)?;
        if let State::Editing(request) = &mut self.state
            && let Some(reply) = request.poll()
        {
            reply?;
            self.state = State::Fetch;
        }
        match &mut self.state {
            State::Fetch => {
                self.state = State::Loading(catalog::recent(&self.target, &self.client)?);
            }
            State::Loading(request) => {
                if let Some(reply) = request.poll() {
                    Item::append_history(items, reply?.into_iter().map(Item::remote_launch));
                    self.state = State::Ready;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn pick(
        &mut self,
        items: &mut Vec<Item>,
        index: usize,
        pick: Pick,
    ) -> Option<Action> {
        let item = &items[index];
        let LaunchRow::Remote(id, kind) = item.launch.as_ref()? else {
            return None;
        };
        match pick {
            Pick::Replay => Some(
                Open {
                    target: Some(self.target.clone()),
                    launch: Launch::Replay(id.clone()),
                    label: format!(
                        "{} · {}",
                        self.target.host.alias,
                        if *kind == RecentKind::Serial {
                            &item.meta
                        } else {
                            &item.label
                        }
                    ),
                    focus_only: false,
                }
                .action(),
            ),
            Pick::Choose => {
                let location = match kind {
                    RecentKind::Shell => Location::Shell(item.meta.clone()),
                    RecentKind::Serial => Location::Serial(item.meta.clone()),
                    RecentKind::ReplayOnly => return None,
                };
                Some(Action::NewRemote(
                    Box::new(self.target.clone()),
                    Some(location),
                ))
            }
            Pick::Remove => {
                self.edit(Edit::Remove(id.clone()), items);
                None
            }
        }
    }
}

impl Palette {
    pub(in crate::ui) fn host_history(
        &mut self,
        pin: Box<Pin>,
        target: Target,
        client: &Client,
    ) -> io::Result<()> {
        target.validate()?;
        self.begin(Surface::RemoteHistory(Box::new(History {
            pin,
            target,
            client: client.clone(),
            state: State::Fetch,
        })));
        Ok(())
    }

    pub(in crate::ui) fn history_pin(&self) -> Option<&Pin> {
        match &self.surface {
            Surface::RemoteHistory(history) => Some(&history.pin),
            _ => None,
        }
    }

    pub(super) fn history_list(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        settings: &Settings,
        catalog: &Catalog,
    ) -> Option<Action> {
        let Surface::RemoteHistory(history) = &mut self.surface else {
            unreachable!()
        };
        if let Err(error) = history.poll(settings, catalog, &mut self.items) {
            self.items.clear();
            self.confirm_clear = false;
            history.state = State::Failed(error.to_string());
        }
        match &history.state {
            State::Ready => return self.list(ui, t, Page::RemoteHistory, &[], None),
            State::Failed(error) => {
                let retry = ui
                    .row()
                    .w_fill()
                    .p(12.)
                    .gap(8.)
                    .items_center()
                    .children(|ui| {
                        kit::notice(ui, error, t.bad);
                        kit::chrome_button(ui, t, Icon::Refresh, tr("Refresh"), "F5")
                    });
                if retry || ui.input().preedit.is_empty() && ui.take_key(Key::F5) {
                    history.refresh(&mut self.items);
                    ui.request_repaint();
                }
            }
            State::Loading(_) | State::Editing(_) => {
                let text = if matches!(history.state, State::Editing(_)) {
                    tr("Saving…")
                } else {
                    tr("Loading…")
                };
                ui.column()
                    .w_fill()
                    .p(14.)
                    .children(|ui| kit::notice(ui, text, t.muted));
            }
            State::Fetch => unreachable!(),
        }
        self.focus_search = true;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        profiles::SshHost,
        remote::{Pool, pins::Source},
        ui::palette::flyout::Flyout,
    };
    use cpui::{Context, Offscreen, Waker};

    #[derive(Default)]
    struct Picker {
        palette: Palette,
        catalog: Catalog,
        settings: Settings,
        action: Option<Action>,
    }

    impl cpui::App for Picker {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            if let Some(action) = self.palette.ui(
                ui,
                &[],
                &self.settings,
                &self.catalog,
                &crate::ui::dashboard::hosts::Board::default(),
                &Flyout::default(),
                32.,
            ) {
                assert!(self.action.replace(action).is_none(), "duplicate action");
            }
        }
    }

    impl Picker {
        fn open(&mut self, service: &str) -> Target {
            let host = SshHost::new(
                crate::ssh::Host {
                    alias: "build".into(),
                    hostname: "host.invalid".into(),
                    port: 2222,
                    user: "dev".into(),
                    ..Default::default()
                },
                true,
            );
            let pin = Pin {
                source: Source::from_host(&host),
                service: service.into(),
                compression: Default::default(),
            };
            self.catalog.hosts = vec![host];
            let target = pin.target(&self.settings, &self.catalog.hosts).unwrap();
            let (client, _) = Pool::new(Default::default(), "fixture").client(Waker::new(|| {}));
            self.palette
                .host_history(Box::new(pin), target.clone(), &client)
                .unwrap();
            let Surface::RemoteHistory(history) = &mut self.palette.surface else {
                unreachable!()
            };
            history.state = State::Ready;
            Item::append_history(
                &mut self.palette.items,
                [
                    ("same", "bash", "/srv/项目 A", RecentKind::Shell),
                    ("device", "COM9", "9600", RecentKind::Serial),
                    ("unsafe", "sh", "relative", RecentKind::ReplayOnly),
                    ("older", "zsh", "/srv/项目 A", RecentKind::Shell),
                ]
                .into_iter()
                .map(|(id, label, detail, kind)| {
                    Item::remote_launch(Recent {
                        id: id.into(),
                        label: label.into(),
                        detail: detail.into(),
                        kind,
                    })
                }),
            );
            target
        }
    }

    #[test]
    fn grouped_launches_keep_their_ids_and_directories_after_navigation_and_filtering() {
        let mut picker = Picker::default();
        let mut ctx = Context::new(picker.settings.skin.ui());
        ctx.set_window_focused(true);
        let mut surface = Offscreen::new(800., 480., 1.).unwrap();
        let target = picker.open("lab");
        ctx.frame(&mut surface, &mut picker);
        ctx.input.push_key(Key::Down);
        ctx.frame(&mut surface, &mut picker);
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut picker);
        assert!(matches!(picker.action.take(), Some(Action::Access(open))
            if open.target.as_ref() == Some(&target) && matches!(&open.launch, Launch::Replay(id) if id == "older")));

        let entry = |id: &str, path: &str, profile: &str| crate::recent::Entry {
            id: id.into(),
            directory: path.into(),
            profile: profile.into(),
            command: format!("{profile}.exe"),
            serial: None,
        };
        picker.catalog.entries = [
            entry("new", r"D:\src\app", "PowerShell"),
            entry("other", r"C:\src\app", "cmd"),
            entry("older", r"D:\src\app", "cmd"),
        ]
        .into();
        picker
            .palette
            .show(Page::Sessions, &[], &picker.settings, &picker.catalog);
        ctx.frame(&mut surface, &mut picker);
        ctx.input.command = true;
        ctx.input.shift = true;
        ctx.input
            .push_shortcut(cpui::Shortcut::new(Key::Delete).ctrl().shift());
        ctx.frame(&mut surface, &mut picker);
        ctx.input.command = false;
        ctx.input.shift = false;
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut picker);
        assert!(picker.action.is_none());
        ctx.input.push_key(Key::F5);
        ctx.frame(&mut surface, &mut picker);
        assert!(matches!(
            picker.action.take(),
            Some(Action::Show(Page::Sessions))
        ));

        picker
            .palette
            .show(Page::Recent, &[], &picker.settings, &picker.catalog);
        ctx.frame(&mut surface, &mut picker);
        ctx.input.push_key(Key::Down);
        ctx.frame(&mut surface, &mut picker);
        ctx.input.push_key(Key::Tab);
        ctx.frame(&mut surface, &mut picker);
        assert!(
            matches!(picker.action.take(), Some(Action::OpenWith(p)) if p == std::path::Path::new(r"D:\src\app"))
        );
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut picker);
        assert!(matches!(picker.action.take(), Some(Action::Replay(id)) if id == "older"));
        ctx.input.push_key(Key::Down);
        ctx.frame(&mut surface, &mut picker);
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut picker);
        assert!(matches!(picker.action.take(), Some(Action::Replay(id)) if id == "other"));
        ctx.input.text.push_str(r"D:\src cmd.exe");
        ctx.frame(&mut surface, &mut picker);
        ctx.input.push_shortcut(cpui::Shortcut::new(Key::Delete));
        ctx.frame(&mut surface, &mut picker);
        assert!(matches!(picker.action.take(), Some(Action::ForgetRecent(id)) if id == "older"));
    }

    #[test]
    fn filtered_launches_bind_service_and_preserve_the_remote_location() {
        let mut picker = Picker::default();
        picker.catalog.entries = [crate::recent::Entry {
            id: "same".into(),
            directory: "C:\\local".into(),
            profile: "cmd".into(),
            command: "cmd.exe".into(),
            serial: None,
        }]
        .into();
        let mut ctx = Context::new(picker.settings.skin.ui());
        let mut surface = Offscreen::new(800., 480., 1.).unwrap();
        for service in ["lab", "prod"] {
            let target = picker.open(service);
            ctx.frame(&mut surface, &mut picker);
            ctx.input.text.push_str("bash");
            ctx.frame(&mut surface, &mut picker);
            ctx.input.push_key(Key::Enter);
            ctx.frame(&mut surface, &mut picker);
            assert!(matches!(picker.action.take(), Some(Action::Access(open))
                if open.target.as_ref() == Some(&target) && matches!(&open.launch, Launch::Replay(id) if id == "same")));
            ctx.input.push_key(Key::Tab);
            ctx.frame(&mut surface, &mut picker);
            assert!(
                matches!(picker.action.take(), Some(Action::NewRemote(t, Some(Location::Shell(path))))
                if *t == target && path == "/srv/项目 A")
            );
            picker.palette.query = "9600".into();
            ctx.input.command = true;
            ctx.input.push_key(Key::Enter);
            ctx.frame(&mut surface, &mut picker);
            assert!(
                matches!(picker.action.take(), Some(Action::NewRemote(t, Some(Location::Serial(port))))
                if *t == target && port == "COM9")
            );
            picker.palette.query = "relative".into();
            ctx.input.push_key(Key::Enter);
            ctx.frame(&mut surface, &mut picker);
            assert!(picker.action.is_none());
            ctx.input.command = false;
            ctx.input.push_key(Key::Tab);
            ctx.frame(&mut surface, &mut picker);
            assert!(picker.action.is_none());
            ctx.input.push_key(Key::Enter);
            ctx.frame(&mut surface, &mut picker);
            assert!(matches!(picker.action.take(), Some(Action::Access(open))
                if open.target.as_ref() == Some(&target) && matches!(&open.launch, Launch::Replay(id) if id == "unsafe")));
        }
        picker
            .palette
            .show(Page::Recent, &[], &picker.settings, &picker.catalog);
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut picker);
        assert!(matches!(picker.action.take(), Some(Action::Replay(id)) if id == "same"));
    }

    #[test]
    fn escape_cancels_clear_and_a_profile_change_invalidates_the_snapshot() {
        let mut picker = Picker::default();
        picker.open("lab");
        let mut ctx = Context::new(picker.settings.skin.ui());
        let mut surface = Offscreen::new(800., 480., 1.).unwrap();
        ctx.frame(&mut surface, &mut picker);
        ctx.input.command = true;
        ctx.input.shift = true;
        ctx.input.push_key(Key::Delete);
        ctx.frame(&mut surface, &mut picker);
        assert!(picker.palette.confirm_clear);
        ctx.input.command = false;
        ctx.input.shift = false;
        ctx.input.push_key(Key::Escape);
        ctx.frame(&mut surface, &mut picker);
        assert!(picker.action.is_none() && !picker.palette.confirm_clear);
        assert_eq!(picker.palette.history_pin().unwrap().service, "lab");
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut picker);
        assert!(matches!(picker.action.take(), Some(Action::Access(_))));
        picker.catalog.hosts[0].spec.identity_file = r"C:\keys\changed".into();
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut picker);
        assert!(picker.action.is_none() && picker.palette.items.is_empty());
        ctx.input.push_key(Key::Escape);
        ctx.frame(&mut surface, &mut picker);
        assert!(picker.palette.history_pin().is_none());
    }
}
