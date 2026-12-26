// SPDX-License-Identifier: GPL-3.0-or-later
//! The header stays put while the command list scrolls. Recording replaces
//! just the chip; even an invalid assignment leaves every row in place.
use super::{
    ButtonKind, FS_BODY, FS_CAPTION, FS_CTRL, FS_LABEL, Icon, Page, Panel, SETTINGS_BOTTOM,
    SETTINGS_BUTTON_W, SETTINGS_CONTROL_H, SETTINGS_INSET, SETTINGS_PAD, SETTINGS_ROW, Tokens,
    WEIGHT_TITLE, kit, tr,
};
use crate::keymap::{ClickKey, Command, Keymap, MouseCommand, TabClick, TerminalClick};
use cpui::{Key, KeyCode, Mods, Shortcut, Style, Ui};

const RESET_SIZE: f32 = 24.;
const GAP: f32 = 6.;

#[derive(Default)]
pub(super) struct Editor {
    query: String,
    edit: Option<Edit>,
}

#[derive(Clone, Copy)]
struct Edit {
    command: Command,
    candidate: Candidate,
}

#[derive(Clone, Copy)]
enum Candidate {
    Listening,
    Clear,
    Key(Shortcut),
}

enum Conflict {
    Reserved,
    Assigned(Command),
}

impl Edit {
    fn conflict(self, map: &Keymap) -> Option<Conflict> {
        let Candidate::Key(key) = self.candidate else {
            return None;
        };
        if !Keymap::allowed(key) {
            return Some(Conflict::Reserved);
        }
        map.conflict(self.command, key).map(Conflict::Assigned)
    }
}

fn binding(map: &Keymap, command: Command) -> &str {
    match map.label(command) {
        "" => tr("Unbound"),
        label => label,
    }
}

#[derive(Clone, Copy, Hash)]
enum Row {
    Key(Command),
    Click(TabClick),
    Mouse(TerminalClick),
}

impl Row {
    fn all() -> [Self; Command::ALL.len() + TabClick::ALL.len() + TerminalClick::ALL.len()] {
        std::array::from_fn(|i| {
            if i < Command::ALL.len() {
                Self::Key(Command::ALL[i])
            } else if i < Command::ALL.len() + TabClick::ALL.len() {
                Self::Click(TabClick::ALL[i - Command::ALL.len()])
            } else {
                Self::Mouse(TerminalClick::ALL[i - Command::ALL.len() - TabClick::ALL.len()])
            }
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Key(cmd) => cmd.label(),
            Self::Click(action) => action.label(),
            Self::Mouse(click) => click.label(),
        }
    }
}

fn matches(map: &Keymap, row: Row, query: &str) -> bool {
    // The Latin text in both catalogs and all key names are ASCII. Match
    // each term independently, without allocating lowercase copies per row.
    query.split_whitespace().all(|word| {
        let contains = |text: &str| {
            text.as_bytes()
                .windows(word.len())
                .any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
        };
        contains(row.label())
            || contains(match row {
                Row::Key(cmd) => binding(map, cmd),
                Row::Click(action) => map.click_key(action).label(),
                Row::Mouse(click) => map.mouse_action(click).label(),
            })
    })
}

impl Page {
    /// Global search links to the same filtered list as the page's own search.
    pub(super) fn shortcut_matches(&mut self, ui: &mut Ui<'_>, t: &Tokens, query: &str) -> bool {
        let title = Panel::Shortcuts.label();
        let whole = title.to_lowercase().contains(query);
        let count = Row::all()
            .into_iter()
            .filter(|&row| whole || matches(&self.draft.keybindings, row, query))
            .count();
        if count == 0 {
            return false;
        }
        Self::group(ui, t, title, |ui| {
            ui.row()
                .w_fill()
                .h(SETTINGS_ROW)
                .px(SETTINGS_INSET)
                .items_center()
                .children(|ui| {
                    ui.text(format_args!("{} {count}", tr("Matching commands:")))
                        .w_fill()
                        .text_size(FS_BODY)
                        .text_color(t.text);
                    if kit::button(
                        ui,
                        t,
                        tr("View shortcuts"),
                        ButtonKind::Link,
                        SETTINGS_BUTTON_W,
                        None,
                        false,
                    ) {
                        self.shortcuts.query.clear();
                        if !whole {
                            self.shortcuts.query.push_str(self.query.trim());
                        }
                        self.query.clear();
                        self.panel = Panel::Shortcuts;
                        ui.request_repaint();
                    }
                });
        });
        true
    }
}

impl Editor {
    /// Take the keyboard before either search box or the page's Escape handler.
    pub(super) fn input(&mut self, ui: &mut Ui<'_>, map: &mut Keymap) -> bool {
        let Some(edit) = &mut self.edit else {
            return false;
        };
        let input = ui.input();
        if !ui.window_focused()
            || input.pressed
            || input.secondary
            || input.middle_pressed
            || input.scroll != 0.
        {
            self.edit = None;
            return false;
        }
        ui.clear_focus();
        let mut changed = false;
        for &key in &ui.input().shortcuts {
            let plain = key.mods == Mods::default();
            match key.key {
                KeyCode::Named(Key::Escape) if plain => {
                    self.edit = None;
                    break;
                }
                KeyCode::Named(Key::Enter) if plain => {
                    let new = match edit.candidate {
                        Candidate::Listening => continue,
                        Candidate::Clear => None,
                        Candidate::Key(key) => Some(key),
                    };
                    if edit.conflict(map).is_none() {
                        changed = map.set(edit.command, new);
                        self.edit = None;
                        break;
                    }
                }
                KeyCode::Named(Key::Backspace | Key::Delete) if plain => {
                    edit.candidate = Candidate::Clear
                }
                _ => edit.candidate = Candidate::Key(key),
            }
        }
        ui.take_key(Key::Escape);
        ui.take_key(Key::Tab);
        changed
    }

    pub(super) fn search(&mut self, ui: &mut Ui<'_>) -> bool {
        kit::editors(ui, |ui| {
            ui.text_input(&mut self.query)
                .icon(Icon::Search)
                .placeholder(tr("Search commands or shortcuts"))
                .clearable()
                .w(264.)
                .changed()
        })
    }

    pub(super) fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        map: &mut Keymap,
        defaults: &Keymap,
        filter_changed: bool,
    ) -> bool {
        let mut changed = false;
        let conflict = self.edit.and_then(|edit| edit.conflict(map));
        ui.column()
            .fill()
            .px(SETTINGS_PAD)
            .pb(SETTINGS_BOTTOM)
            .gap(10.)
            .children(|ui| {
                if self.toolbar(ui, t, map, conflict.as_ref()) {
                    // Restore atomically, even if two commands exchanged keys.
                    map.clone_from(defaults);
                    changed = true;
                }
                ui.column()
                    .fill()
                    .rounded(t.radius_sm)
                    .border(1., t.line_strong)
                    .overflow_hidden()
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .h(SETTINGS_CONTROL_H)
                            .px(SETTINGS_INSET)
                            .pr(SETTINGS_INSET + RESET_SIZE + GAP)
                            .bg(t.well)
                            .items_center()
                            .justify_between()
                            .children(|ui| {
                                for text in [tr("Command"), tr("Shortcut")] {
                                    ui.text(text)
                                        .text_size(FS_CAPTION)
                                        .font_weight(WEIGHT_TITLE)
                                        .text_color(t.muted);
                                }
                            });
                        kit::hairline(ui, t);
                        changed |= self.list(ui, t, map, filter_changed, conflict.is_some());
                    });
            });
        changed
    }

    fn toolbar(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        map: &Keymap,
        conflict: Option<&Conflict>,
    ) -> bool {
        ui.row()
            .w_fill()
            .h(SETTINGS_CONTROL_H)
            .items_center()
            .gap(8.)
            .children(|ui| {
                let message = match conflict {
                    Some(Conflict::Assigned(other)) => ui.text(format_args!(
                        "{} {}",
                        tr("Already assigned to:"),
                        other.label()
                    )),
                    Some(Conflict::Reserved) => {
                        ui.text(tr("This shortcut is reserved or unsupported."))
                    }
                    None if self.edit.is_some() => ui.text(tr(
                        "Enter to save · Esc to cancel · Backspace or Delete to clear",
                    )),
                    None => ui.text(tr("Click a shortcut to change it.")),
                };
                message
                    .w_fill()
                    .truncate()
                    .text_size(FS_CTRL)
                    .text_color(if conflict.is_some() { t.bad } else { t.muted });
                let modified = TerminalClick::ALL
                    .into_iter()
                    .any(|click| map.mouse_action(click) != click.default_action())
                    || TabClick::ALL
                        .into_iter()
                        .any(|a| map.click_key(a) != a.default_key())
                    || Command::ALL
                        .into_iter()
                        .any(|cmd| map.get(cmd) != cmd.default_key());
                modified
                    && kit::button(
                        ui,
                        t,
                        tr("Reset all"),
                        ButtonKind::Link,
                        SETTINGS_BUTTON_W,
                        Some(Icon::RotateCcw),
                        false,
                    )
            })
    }

    fn list(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        map: &mut Keymap,
        filter_changed: bool,
        conflict: bool,
    ) -> bool {
        let mut changed = false;
        let mut rows = Row::all();
        let mut count = rows.len();
        if !self.query.trim().is_empty() {
            count = 0;
            for row in rows {
                if matches(map, row, &self.query) {
                    rows[count] = row;
                    count += 1;
                }
            }
        }
        if count == 0 {
            Page::note(ui, t, tr("No matching commands"));
            return false;
        }
        let list = ui
            .list(count)
            .fill()
            .row_height(SETTINGS_ROW)
            .row_key(|i| rows[i])
            .show(|ui, i| {
                ui.column().fill().children(|ui| {
                    changed |= self.row(ui, t, map, rows[i], conflict);
                    if i + 1 < count {
                        kit::hairline(ui, t);
                    }
                });
            });
        if filter_changed {
            ui.set_scroll_offset(&list, 0.);
        }
        changed
    }

    fn row(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        map: &mut Keymap,
        row: Row,
        conflict: bool,
    ) -> bool {
        ui.row()
            .fill()
            .px(SETTINGS_INSET)
            .gap(GAP)
            .items_center()
            .children(|ui| {
                ui.text(row.label())
                    .w_fill()
                    .truncate()
                    .text_size(FS_BODY)
                    .text_color(t.text);
                let command = match row {
                    Row::Mouse(click) => {
                        let current = map.mouse_action(click);
                        let mut value = current;
                        use MouseCommand::*;
                        let options = [Off, PasteSelection, Paste, CopyOrPaste, Copy, Menu]
                            .map(|action| (action, action.label()));
                        let len = options.len() - usize::from(!click.allows_menu());
                        let changed = kit::select(ui, &mut value, &options[..len], 216.);
                        if reset_button(ui, t, current != click.default_action()) {
                            value = click.default_action();
                        } else if !changed {
                            return false;
                        }
                        return map.set_mouse(click, value);
                    }
                    Row::Click(action) => {
                        let mut key = map.click_key(action);
                        let changed = kit::select(ui, &mut key, &ClickKey::options(), 154.);
                        if reset_button(ui, t, map.click_key(action) != action.default_key()) {
                            key = action.default_key();
                        } else if !changed {
                            return false;
                        }
                        if let Err(other) = map.set_click(action, key) {
                            ui.toast(format_args!(
                                "{} {}",
                                tr("Already assigned to:"),
                                other.label()
                            ))
                            .danger();
                            return false;
                        }
                        return true;
                    }
                    Row::Key(command) => command,
                };
                let edit = self.edit.filter(|edit| edit.command == command);
                let (_, hit) =
                    kit::interactive(ui, Style::row().h(SETTINGS_CONTROL_H), |ui, over| {
                        let stroke = if edit.is_some() && conflict {
                            t.bad
                        } else if edit.is_some() || over {
                            t.focus
                        } else {
                            t.line_strong
                        };
                        ui.row()
                            .h_fill()
                            .px(10.)
                            .items_center()
                            .rounded(t.radius_ctrl)
                            .bg(if edit.is_some() { t.inset } else { t.well })
                            .border(1., stroke)
                            .children(|ui| {
                                let (label, ink) = match edit.map(|edit| edit.candidate) {
                                    Some(Candidate::Listening) => {
                                        (ui.text(tr("Press keys…")), t.muted)
                                    }
                                    Some(Candidate::Clear) => (ui.text(tr("Unbound")), t.muted),
                                    Some(Candidate::Key(key)) => {
                                        (ui.text(key), if conflict { t.bad } else { t.text })
                                    }
                                    None => (
                                        ui.text(binding(map, command)),
                                        if map.get(command).is_some() {
                                            t.text
                                        } else {
                                            t.faint
                                        },
                                    ),
                                };
                                label.text_size(FS_LABEL).text_color(ink);
                            });
                    });
                if hit.clicked() {
                    ui.clear_focus();
                    ui.scroll_into_view(&hit);
                    self.edit = Some(Edit {
                        command,
                        candidate: Candidate::Listening,
                    });
                    ui.request_repaint();
                }
                let default = command.default_key();
                if !reset_button(ui, t, map.get(command) != default) {
                    return false;
                }
                if let Some(key) = default
                    && map.conflict(command, key).is_some()
                {
                    self.edit = Some(Edit {
                        command,
                        candidate: Candidate::Key(key),
                    });
                    ui.request_repaint();
                    return false;
                }
                map.set(command, default)
            })
    }
}

fn reset_button(ui: &mut Ui<'_>, t: &Tokens, modified: bool) -> bool {
    let slot = Style::row()
        .size(RESET_SIZE, RESET_SIZE)
        .items_center()
        .justify_center();
    if !modified {
        ui.row().style(slot).children(|_| {});
        return false;
    }
    let (_, reset) = kit::interactive(ui, slot, |ui, over| {
        ui.icon(Icon::RotateCcw)
            .size(14.)
            .text_color(if over { t.accent } else { t.muted });
    });
    ui.tooltip(&reset, tr("Restore default"));
    reset.clicked()
}
