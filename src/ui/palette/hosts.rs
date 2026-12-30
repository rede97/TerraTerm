// SPDX-License-Identifier: GPL-3.0-or-later
//! Host rows carry the saved identity, never a mutable sidebar index.
use super::*;
use crate::{
    remote::pins::Pin,
    ui::action::{HostCommand, HostState},
};

impl Palette {
    pub(in crate::ui) fn remote_hosts<'a>(&mut self, pins: impl Iterator<Item = &'a Pin>) {
        self.begin(Surface::Page(Page::RemoteHosts));
        for pin in pins {
            let label = format!("{} / {}", pin.source.alias, pin.service);
            self.items.push(
                Item::new(
                    label,
                    &pin.source.endpoint,
                    Some(Icon::Server),
                    Some(Action::Host(Box::new(pin.clone()), HostCommand::Configure)),
                )
                .group(tr("Remote hosts")),
            );
        }
        self.items.push(Item::new(
            tr("Add remote host"),
            "",
            Some(Icon::Plus),
            Some(Action::AddRemote),
        ));
    }

    pub(in crate::ui) fn host_actions(&mut self, pin: &Pin, state: HostState) {
        self.begin(Surface::Page(Page::HostActions));
        self.host_label = Some(Box::new(pin.clone()));
        let mut add = |label, icon, cmd| {
            self.items.push(Item::new(
                tr(label),
                "",
                Some(icon),
                Some(Action::Host(Box::new(pin.clone()), cmd)),
            ));
        };
        if !state.connected {
            add("Connect", Icon::Link, HostCommand::Connect);
        }
        if state.connected {
            add("Remote sessions", Icon::Layers, HostCommand::Sessions);
        }
        add("Start a new session", Icon::Plus, HostCommand::NewSession);
        add(
            "Transfer compression",
            Icon::Settings,
            HostCommand::Compression,
        );
        if state.recent {
            add("Launch history", Icon::History, HostCommand::History);
        }
        if state.online {
            add("Host status", Icon::Cpu, HostCommand::Status);
        }
        if state.scrollback {
            add(
                crate::ui::settings::history::TITLE,
                Icon::Settings,
                HostCommand::Scrollback,
            );
        }
        if state.install {
            add("Install SSH public key", Icon::Key, HostCommand::Install);
        }
        if state.online {
            add("Refresh", Icon::Refresh, HostCommand::Refresh);
        }
        if state.connected {
            add("Disconnect", Icon::Unlink, HostCommand::Disconnect);
        }
        let source = if pin.source.imported {
            "SSH config"
        } else {
            "ssh.json"
        };
        self.items.push(Item::new(
            tr("SSH settings"),
            source,
            Some(Icon::Globe),
            Some(Action::SshSettings),
        ));
        self.items.push(Item::new(
            tr("Reload SSH profiles"),
            "",
            Some(Icon::Refresh),
            Some(Action::LoadHosts),
        ));
        self.items.push(Item::new(
            tr("Unpin host"),
            "",
            Some(Icon::Trash),
            Some(Action::Host(Box::new(pin.clone()), HostCommand::Unpin)),
        ));
    }

    pub(in crate::ui) fn host_sessions(&mut self, pin: Box<Pin>) {
        self.begin(Surface::Page(Page::HostSessions));
        self.host_label = Some(pin);
    }

    // Connecting from a filtered list must not throw away the selected host.
    // If the user entered its configuration first, return to the same list.
    pub(in crate::ui) fn resume_host_list(&mut self) -> bool {
        if self.surface.page() == Some(Page::HostActions)
            && self.parent.as_ref().and_then(|p| p.surface.page()) == Some(Page::RemoteHosts)
        {
            *self = *self.parent.take().unwrap();
        }
        if self.surface.page() != Some(Page::RemoteHosts) {
            return false;
        }
        self.focus_search = true;
        true
    }

    pub(in crate::ui) fn host_shortcut(&self, command: Command) -> Option<Action> {
        let cmd = match command {
            Command::Choose => HostCommand::NewSession,
            Command::Recent => HostCommand::History,
            Command::Sessions => HostCommand::Sessions,
            _ => return None,
        };
        let pin = self
            .host_label
            .as_deref()
            .or_else(|| self.history_pin())
            .or_else(|| {
                if matches!(self.surface, Surface::SessionActions(_)) {
                    self.parent.as_ref()?.host_label.as_deref()
                } else {
                    None
                }
            })
            .or_else(|| {
                let item = self.items.get(*self.visible.get(self.selected)?)?;
                match item.action.as_ref()? {
                    Action::Host(pin, _) => Some(pin.as_ref()),
                    _ => None,
                }
            })?;
        Some(Action::Host(Box::new(pin.clone()), cmd))
    }

    pub(super) fn host_list(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        page: Page,
        board: &Board,
        tabs: &[Tab],
    ) -> Option<Action> {
        let keyboard = ui.input().preedit.is_empty() && ui.window_focused();
        let mut action = None;
        if page == Page::HostSessions {
            self.host_header(ui, t);
            let scroll = self.search(ui, t, page, false);
            let pin = self.host_label.as_deref()?;
            action = board.palette_sessions(
                ui,
                t,
                pin,
                tabs,
                &self.query.trim().to_lowercase(),
                &mut self.selected,
                scroll,
            );
            kit::hairline(ui, t);
            ui.row()
                .w_fill()
                .items_center()
                .gap(8.)
                .px(12.)
                .py(6.)
                .children(|ui| {
                    choice::hint(ui, t, "Enter", Some(Icon::ReturnKey), tr("Open"));
                    choice::hint(ui, t, "F2", None, tr("Session details"));
                    choice::hint(ui, t, "Del", None, tr("Abort…"));
                    ui.spacer();
                    if kit::chrome_button(ui, t, Icon::Settings, tr("Configure host"), "") {
                        action = Some(Action::Host(Box::new(pin.clone()), HostCommand::Configure));
                    }
                });
            return action;
        }
        let up = keyboard && ui.take_key(Key::Up);
        let down = keyboard && ui.take_key(Key::Down);
        let enter = keyboard && ui.take_key(Key::Enter);
        let ctrl = ui.input().command;
        let config = keyboard && ui.take_key(Key::F2);
        let history = keyboard && ui.take_key(Key::Tab);
        let scroll = self.search(ui, t, page, false) || up || down;
        self.filter(false);
        self.navigate(up, down);
        // The final Add action is a single line, not a three-line host card.
        let add = usize::from(
            self.visible
                .last()
                .is_some_and(|&i| matches!(self.items[i].action, Some(Action::AddRemote))),
        );
        let scale = ui.theme().text_scale;
        let height = ((self.visible.len() - add) as f32 * (34. + 36. * scale)
            + add as f32 * Self::row_height(ui)
            + 10.)
            .clamp(52., (ui.window_size().1 * 0.56).clamp(52., 420.));
        ui.scroll().w_fill().h(height).px(8.).py(4.).children(|ui| {
            if self.visible.is_empty() {
                ui.column()
                    .w_fill()
                    .center()
                    .py(12.)
                    .children(|ui| kit::notice(ui, tr("No matches"), t.muted));
            }
            for (index, &i) in self.visible.iter().enumerate() {
                let item = &self.items[i];
                let selected = index == self.selected;
                ui.key(i, |ui| {
                    if let Some(Action::Host(pin, _)) = &item.action {
                        let (hit, clicked) = board.palette_host(ui, t, pin, selected);
                        if selected && scroll {
                            ui.scroll_into_view(&hit);
                        }
                        if let Some(pick) = clicked {
                            self.selected = index;
                            action = Some(pick);
                        }
                        if selected
                            && (enter || history || config)
                            && let Some(state) = board.state(pin)
                        {
                            let command = if config {
                                HostCommand::Configure
                            } else if history {
                                HostCommand::History
                            } else if ctrl {
                                if state.connected {
                                    HostCommand::Disconnect
                                } else {
                                    HostCommand::Connect
                                }
                            } else if state.online {
                                HostCommand::Sessions
                            } else {
                                HostCommand::Configure
                            };
                            action = Some(Action::Host(pin.clone(), command));
                        }
                    } else {
                        let hit = Self::row(ui, t, item, selected, false);
                        if selected && scroll {
                            ui.scroll_into_view(&hit);
                        }
                        if hit.clicked() || selected && enter {
                            action = item.action.clone();
                        }
                    }
                });
            }
        });
        kit::hairline(ui, t);
        ui.row()
            .w_fill()
            .gap(8.)
            .px(12.)
            .py(7.)
            .items_center()
            .children(|ui| {
                let hint = |ui: &mut Ui<'_>, key: &str, icon, label: &str| {
                    ui.row().items_center().gap(4.).children(|ui| {
                        choice::hint(ui, t, key, icon, label);
                    });
                };
                hint(ui, "Enter", None, tr("Open"));
                hint(ui, "F2", Some(Icon::Settings), tr("Config"));
                hint(ui, "Tab", Some(Icon::History), tr("History"));
                ui.spacer();
                let connected =
                    self.visible
                        .get(self.selected)
                        .and_then(|&i| match &self.items[i].action {
                            Some(Action::Host(pin, _)) => board.state(pin),
                            _ => None,
                        });
                if let Some(state) = connected {
                    hint(
                        ui,
                        "Ctrl+Enter",
                        None,
                        if state.connected {
                            tr("Disconnect")
                        } else {
                            tr("Connect")
                        },
                    );
                }
            });
        action
    }

    pub(super) fn host_header(&self, ui: &mut Ui<'_>, t: &Tokens) {
        let Some(pin) = self.host_label.as_deref().or_else(|| self.history_pin()) else {
            return;
        };
        ui.row()
            .w_fill()
            .items_center()
            .gap(6.)
            .px(14.)
            .py(9.)
            .children(|ui| {
                ui.icon(Icon::Server).size(15.).text_color(t.muted);
                let host = ui
                    .text(format_args!(
                        "{} · {}",
                        pin.source.alias, pin.source.endpoint
                    ))
                    .w_fill()
                    .truncate()
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_UI)
                    .text_color(t.text)
                    .response();
                ui.tooltip(
                    &host,
                    format_args!("{} · {}", pin.source.alias, pin.source.endpoint),
                );
                kit::namespace(ui, t, &pin.service);
            });
        kit::hairline(ui, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::pins::Source;

    #[test]
    fn commands_for_same_alias_keep_the_selected_namespace_after_discovery() {
        let pin = |name: &str| Pin {
            source: Source {
                alias: "Workstation".into(),
                endpoint: "dev@host:22".into(),
                imported: true,
            },
            service: name.into(),
            compression: Default::default(),
        };
        let pins = [pin("default"), pin("build")];
        let mut p = Palette::default();
        p.remote_hosts(pins.iter());
        let Some(Action::Host(selected, HostCommand::Configure)) = p.items[1].action.clone() else {
            panic!("missing pinned service")
        };
        p.host_actions(
            &selected,
            HostState {
                connected: true,
                online: true,
                recent: true,
                scrollback: true,
                install: false,
            },
        );
        p.populate(&[], &Settings::default(), &Catalog::default());
        let commands: Vec<_> = p
            .items
            .iter()
            .filter_map(|item| match &item.action {
                Some(Action::Host(host, command)) => {
                    assert_eq!(host.as_ref(), &pins[1]);
                    Some(*command)
                }
                _ => None,
            })
            .collect();
        assert!(
            commands.contains(&HostCommand::History) && commands.contains(&HostCommand::Disconnect)
        );
        assert!(
            !commands.contains(&HostCommand::Install) && !commands.contains(&HostCommand::Connect)
        );
    }
}
