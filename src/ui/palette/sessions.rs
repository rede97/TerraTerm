// SPDX-License-Identifier: GPL-3.0-or-later
//! One command surface for a clicked pane or an exact ReConsole process.
use super::*;

pub(super) struct Menu {
    pub session: Rc<Session>,
    instance: String,
    source: String,
}

impl Menu {
    pub(super) fn alive(&self, tabs: &[Tab]) -> bool {
        self.session
            .pane
            .is_none_or(|id| tabs.iter().any(|tab| tab.pane.id() == id))
    }

    pub(super) fn header(&self, ui: &mut Ui<'_>, t: &Tokens) {
        let s = &self.session;
        ui.column().w_fill().gap(3.).px(14.).py(9.).children(|ui| {
            ui.row().w_fill().items_center().gap(7.).children(|ui| {
                ui.icon(Icon::Terminal).size(16.).text_color(t.muted);
                let title = ui
                    .text(&s.title)
                    .font(TAB_FONT)
                    .w_fill()
                    .truncate()
                    .font_weight(WEIGHT_TITLE)
                    .text_size(FS_BODY)
                    .text_color(t.text)
                    .response();
                ui.tooltip(&title, &s.title);
                let ink = if s.viewer {
                    t.muted
                } else {
                    s.control.ink(ui, t)
                };
                ui.text(s.status()).text_size(FS_LABEL).text_color(ink);
            });
            ui.row().w_fill().items_center().gap(8.).children(|ui| {
                let source = ui
                    .text(&self.source)
                    .w_fill()
                    .truncate()
                    .text_size(FS_LABEL)
                    .text_color(t.muted)
                    .response();
                ui.tooltip(&source, &self.source);
                if s.pid != 0 {
                    ui.text(format_args!("PID {}", s.pid))
                        .font(CHROME_MONO)
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                }
                if !s.is_ssh() {
                    kit::namespace(
                        ui,
                        t,
                        s.target().map_or(&self.instance, |target| &target.service),
                    );
                }
            });
        });
        kit::hairline(ui, t);
    }
}

// Keep the per-pane operations in sync with the main command palette. Resolve
// by pane id, not the selected tab index, even if tabs move while filtering.
pub(super) fn tab_commands(tab: &Tab, mut add: impl FnMut(&'static str, Icon, Action)) {
    let id = tab.pane.id();
    if tab.kind().can_duplicate() {
        add(
            if tab.serial.is_some() {
                tr("Duplicate to another port…")
            } else {
                tr("Duplicate tab")
            },
            Icon::Copy,
            Action::Duplicate(id),
        );
    }
    add(
        tr("Move to new window"),
        Icon::FloatingWindow,
        Action::MoveToWindow(id),
    );
    if tab.kind() == Kind::Viewer {
        add(
            tr("Connect when free"),
            Icon::Keyboard,
            Action::Claim(tab.mark.name.clone()),
        );
    }
    if tab.hosted() {
        add(
            if tab.resident {
                tr("Stop keeping in background")
            } else {
                tr("Keep in background")
            },
            Icon::Pin,
            Action::ToggleResident(id),
        );
    }
}

impl Menu {
    pub(super) fn new(session: Rc<Session>, instance: &str, tab: Option<&Tab>) -> Self {
        let source = if let Some(target) = session.target() {
            format!("{} · {}", target.host.alias, target.host.endpoint())
        } else if session.is_ssh() {
            format!("{} · {}", tr("Temporary · russh"), session.name)
        } else if let Some(tab) = tab {
            if tab.hosted() {
                format!(
                    "{} · {}",
                    tab.source_hint(),
                    if tab.resident {
                        tr("Persistent session")
                    } else {
                        tr("Temporary")
                    }
                )
            } else {
                tab.source_hint().to_string()
            }
        } else {
            format!("{} · {}", tr("Local ReConsole"), session.display_name())
        };
        Self {
            session,
            instance: instance.into(),
            source,
        }
    }
}

impl Palette {
    pub(in crate::ui) fn session_actions(
        &mut self,
        session: Rc<Session>,
        instance: &str,
        tabs: &[Tab],
        settings: &Settings,
    ) {
        let tab = session
            .pane
            .and_then(|id| tabs.iter().find(|tab| tab.pane.id() == id));
        self.begin(Surface::SessionActions(Menu::new(
            session.clone(),
            instance,
            tab,
        )));
        let mut add = |label: &'static str, icon, action, key: &str| {
            let mut item = Item::new(label, "", Some(icon), Some(action));
            if !key.is_empty() {
                item = item.kbd(key);
            }
            self.items.push(item);
        };
        add(
            tr("Session details"),
            Icon::Info,
            Action::Inspect(session.clone(), false),
            "F2",
        );
        if let Some(tab) = tab {
            add(
                tr("Switch tab"),
                Icon::Terminal,
                Action::Select(tab.mark.name.clone()),
                "",
            );
            tab_commands(tab, |label, icon, action| add(label, icon, action, ""));
            if tab.embedded() {
                add(
                    tr("Port forwarding"),
                    Icon::ArrowLeftRight,
                    Action::Forwards(tab.mark.name.clone()),
                    "",
                );
            } else {
                if tab.serial.is_some() {
                    add(
                        tr("Serial link settings"),
                        Icon::Usb,
                        Action::SerialEdit(tab.mark.name.clone()),
                        "",
                    );
                }
                let label = if tab.shared() {
                    tr("Close connection")
                } else {
                    tr("Detach")
                };
                add(
                    label,
                    Icon::Unlink,
                    Action::Detach(tab.mark.name.clone()),
                    settings.keybindings.label(Command::Detach),
                );
            }
        } else {
            if !session.attached {
                add(tr("Connect"), Icon::Terminal, session.open(false), "");
            }
            if session.observe {
                add(
                    if session.attached {
                        tr("Switch / view")
                    } else {
                        tr("Read only")
                    },
                    Icon::Eye,
                    session.open(true),
                    "",
                );
            } else if session.attached {
                add(tr("Switch tab"), Icon::Terminal, session.open(false), "");
            }
        }
        if session.can_end() {
            let label = if session.is_ssh() {
                tr("Disconnect…")
            } else {
                tr("Abort…")
            };
            add(label, Icon::Stop, Action::Inspect(session, true), "");
        }
    }
}
