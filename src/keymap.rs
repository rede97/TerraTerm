// SPDX-License-Identifier: GPL-3.0-or-later
//! Workspace shortcuts. The settings file stores only overrides, by stable command ID.
use crate::i18n::tr;
use cpui::{Input, Key, KeyCode, Shortcut};
use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
use std::sync::Arc;

// The settings rows, array indices and command metadata must stay in the same order.
macro_rules! commands {
    ($($name:ident, $id:literal, $label:expr, $default:expr;)+) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
        pub enum Command { $($name,)+ }

        impl Command {
            pub const ALL: [Self; [$($id),+].len()] = [$(Self::$name,)+];

            fn id(self) -> &'static str {
                match self { $(Self::$name => $id,)+ }
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$name => $label,)+ }
            }

            pub fn default_key(self) -> Option<Shortcut> {
                match self { $(Self::$name => $default,)+ }
            }
        }
    };
}

// Keep TTerm's IDs for shared commands, including the two directions of tab history.
commands! {
    Palette, "workbench.action.showCommands", tr("Command palette"), Some(Shortcut::new('p').ctrl().shift());
    Tabs, "workbench.action.quickOpen", tr("Switch tab"), Some(Shortcut::new('p').ctrl());
    Sessions, "tterm.sessions", tr("ReConsole sessions"), Some(Shortcut::new('r').ctrl().shift());
    Dashboard, "terraterm.dashboard", tr("Toggle sidebar"), Some(Shortcut::new('b').ctrl().shift());
    RemoteHosts, "terraterm.remoteHosts", tr("Remote hosts"), None;
    Recent, "terraterm.recent", tr("Recent launches"), Some(Shortcut::new('h').ctrl().shift());
    Choose, "tterm.newLocalTab", tr("Choose a terminal"), Some(Shortcut::new('t').ctrl());
    OpenFolder, "workbench.action.files.openFolder", tr("Open folder…"), Some(Shortcut::new('o').ctrl().shift());
    NewTab, "workbench.action.newTab", tr("New default terminal"), None;
    Ssh, "tterm.newSshTab", tr("Local OpenSSH"), None;
    QuickSsh, "tterm.tempSsh", tr("Connect with local OpenSSH"), None;
    Serial, "tterm.newSerialTab", tr("New local serial terminal"), None;
    SerialSettings, "terraterm.serial.settings", tr("Serial link settings"), None;
    Details, "tterm.sessionDetails", tr("Session details"), None;
    CloseTab, "workbench.action.closeTab", tr("Close tab"), Some(Shortcut::new('w').ctrl());
    Detach, "tterm.detach", tr("Detach the current tab"), Some(Shortcut::new(']').ctrl());
    PreviousTab, "workbench.action.nextTab", tr("Switch to the previous tab"), Some(Shortcut::new(Key::Tab).ctrl());
    OldestTab, "workbench.action.prevTab", tr("Switch to the least recently used tab"), Some(Shortcut::new(Key::Tab).ctrl().shift());
    Settings, "workbench.action.openSettings", tr("Settings"), Some(Shortcut::new(',').ctrl());
    NewWindow, "tterm.newWindow", tr("New window"), Some(Shortcut::new('n').ctrl().shift());
    Fullscreen, "workbench.action.toggleFullScreen", tr("Toggle full screen"), Some(Shortcut::new(Key::F11));
    Zen, "workbench.action.toggleZenMode", tr("Toggle zen mode"), Some(Shortcut::new(Key::F11).shift());
    Forwards, "terraterm.ssh.forwards", tr("Port forwarding"), Some(Shortcut::new('l').ctrl().shift());
    Find, "workbench.action.terminal.focusFind", tr("Find in the terminal"), Some(Shortcut::new('f').ctrl().shift());
    Copy, "workbench.action.terminal.copySelection", tr("Copy"), Some(Shortcut::new('c').ctrl().shift());
    SelectAll, "workbench.action.terminal.selectAll", tr("Select all"), Some(Shortcut::new('a').ctrl().shift());
}

#[derive(Clone, PartialEq, Eq)]
struct Binding {
    key: Option<Shortcut>,
    label: String,
}

impl Binding {
    fn new(key: Option<Shortcut>) -> Self {
        Self {
            key,
            label: key.map(|key| key.to_string()).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabClick {
    Abort,
    Detach,
}

impl TabClick {
    pub const ALL: [Self; 2] = [Self::Abort, Self::Detach];

    fn id(self) -> &'static str {
        match self {
            Self::Abort => "tterm.abortOnTabClose",
            Self::Detach => "tterm.detachOnTabClose",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Abort => tr("Abort · Click tab ×"),
            Self::Detach => tr("Detach · Click tab ×"),
        }
    }

    pub fn default_key(self) -> ClickKey {
        match self {
            Self::Abort => ClickKey::new(false, true, false),
            Self::Detach => ClickKey::new(true, false, false),
        }
    }
}

// Unlike a keyboard shortcut, a click binds only the exact held modifiers.
// Zero unbinds a gesture; plain clicks must always ask before ending a process.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClickKey(u8);

impl ClickKey {
    pub const UNBOUND: Self = Self(0);
    const NAMES: [&'static str; 8] = [
        "",
        "Ctrl",
        "Alt",
        "Ctrl+Alt",
        "Shift",
        "Ctrl+Shift",
        "Alt+Shift",
        "Ctrl+Alt+Shift",
    ];

    pub fn new(ctrl: bool, alt: bool, shift: bool) -> Self {
        Self(ctrl as u8 | (alt as u8) << 1 | (shift as u8) << 2)
    }

    pub fn current(input: &Input) -> Self {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_MENU};
        // CPUI exposes Ctrl and Shift on pointer events, but Alt only on key events.
        // SAFETY: read the UI thread's key state for this input frame.
        let alt = unsafe { GetKeyState(i32::from(VK_MENU)) < 0 };
        Self::new(input.command, alt, input.shift)
    }

    fn name(self) -> &'static str {
        Self::NAMES[self.0 as usize]
    }

    pub fn label(self) -> &'static str {
        if self == Self::UNBOUND {
            tr("Unbound")
        } else {
            self.name()
        }
    }

    pub fn options() -> [(Self, &'static str); Self::NAMES.len()] {
        std::array::from_fn(|i| {
            let key = Self(i as u8);
            (key, key.label())
        })
    }
}

// Each physical gesture has a single slot, so changing its action can never
// produce two competing bindings. Terminal and tab-strip clicks are separate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum TerminalClick {
    Middle,
    Right,
    ShiftMiddle,
    ShiftRight,
    CtrlMiddle,
    CtrlRight,
    AltMiddle,
    AltRight,
}

impl TerminalClick {
    pub const ALL: [Self; 8] = [
        Self::Middle,
        Self::Right,
        Self::ShiftMiddle,
        Self::ShiftRight,
        Self::CtrlMiddle,
        Self::CtrlRight,
        Self::AltMiddle,
        Self::AltRight,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Middle => "terminal.middleClick",
            Self::Right => "terminal.rightClick",
            Self::ShiftMiddle => "terminal.shiftMiddleClick",
            Self::ShiftRight => "terminal.shiftRightClick",
            Self::CtrlMiddle => "terminal.ctrlMiddleClick",
            Self::CtrlRight => "terminal.ctrlRightClick",
            Self::AltMiddle => "terminal.altMiddleClick",
            Self::AltRight => "terminal.altRightClick",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Middle => tr("Terminal · Middle click"),
            Self::Right => tr("Terminal · Right click"),
            Self::ShiftMiddle => tr("Terminal · Shift + Middle click"),
            Self::ShiftRight => tr("Terminal · Shift + Right click"),
            Self::CtrlMiddle => tr("Terminal · Ctrl + Middle click"),
            Self::CtrlRight => tr("Terminal · Ctrl + Right click"),
            Self::AltMiddle => tr("Terminal · Alt + Middle click"),
            Self::AltRight => tr("Terminal · Alt + Right click"),
        }
    }

    pub fn default_action(self) -> MouseCommand {
        match self {
            Self::Right => MouseCommand::CopyOrPaste,
            Self::ShiftRight => MouseCommand::Menu,
            _ => MouseCommand::Off,
        }
    }

    pub fn allows_menu(self) -> bool {
        // CPUI context menus are triggered by the secondary button.
        matches!(
            self,
            Self::Right | Self::ShiftRight | Self::CtrlRight | Self::AltRight
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseCommand {
    Off,
    CopyOrPaste,
    Copy,
    Paste,
    PasteSelection,
    Menu,
}

impl MouseCommand {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => tr("Disabled"),
            Self::CopyOrPaste => tr("Copy selection or paste"),
            Self::Copy => tr("Copy selection"),
            Self::Paste => tr("Paste clipboard"),
            Self::PasteSelection => tr("Paste last selection (Linux)"),
            Self::Menu => tr("Open context menu"),
        }
    }
}

// Settings drafts share the displayed labels until an edit. Neither drawing nor
// dispatch needs to parse or format keys.
#[derive(Clone, PartialEq, Eq)]
pub struct Keymap {
    keys: Arc<[Binding; Command::ALL.len()]>,
    clicks: [ClickKey; TabClick::ALL.len()],
    mouse: [MouseCommand; TerminalClick::ALL.len()],
}

impl Default for Keymap {
    fn default() -> Self {
        Self {
            keys: Arc::new(Command::ALL.map(|c| Binding::new(c.default_key()))),
            clicks: TabClick::ALL.map(TabClick::default_key),
            mouse: TerminalClick::ALL.map(TerminalClick::default_action),
        }
    }
}

impl Keymap {
    pub fn mouse_action(&self, click: TerminalClick) -> MouseCommand {
        self.mouse[click as usize]
    }

    pub fn set_mouse(&mut self, click: TerminalClick, action: MouseCommand) -> bool {
        if (action == MouseCommand::Menu && !click.allows_menu())
            || self.mouse_action(click) == action
        {
            return false;
        }
        self.mouse[click as usize] = action;
        true
    }

    pub fn uses_selection(&self) -> bool {
        self.mouse.contains(&MouseCommand::PasteSelection)
    }

    pub fn terminal_click(&self, middle: bool, mods: ClickKey) -> MouseCommand {
        use TerminalClick::*;
        let click = match (middle, mods.0) {
            (true, 0) => Middle,
            (false, 0) => Right,
            (true, 1) => CtrlMiddle,
            (false, 1) => CtrlRight,
            (true, 2) => AltMiddle,
            (false, 2) => AltRight,
            (true, 4) => ShiftMiddle,
            (false, 4) => ShiftRight,
            _ => return MouseCommand::Off,
        };
        self.mouse_action(click)
    }

    pub fn click_key(&self, action: TabClick) -> ClickKey {
        self.clicks[action as usize]
    }

    pub fn tab_click(&self, key: ClickKey) -> Option<TabClick> {
        if key == ClickKey::UNBOUND {
            return None;
        }
        TabClick::ALL
            .into_iter()
            .find(|&a| self.click_key(a) == key)
    }

    pub fn set_click(&mut self, action: TabClick, key: ClickKey) -> Result<(), TabClick> {
        if let Some(other) = self.tab_click(key)
            && other != action
        {
            return Err(other);
        }
        self.clicks[action as usize] = key;
        Ok(())
    }

    pub fn get(&self, command: Command) -> Option<Shortcut> {
        self.keys[command as usize].key
    }

    pub fn label(&self, command: Command) -> &str {
        &self.keys[command as usize].label
    }

    pub fn conflict(&self, command: Command, key: Shortcut) -> Option<Command> {
        Command::ALL
            .into_iter()
            .find(|&other| other != command && self.get(other) == Some(key))
    }

    pub fn allowed(Shortcut { key, mods }: Shortcut) -> bool {
        use Key::*;
        if mods.cmd {
            return false;
        }
        let modified = mods.ctrl || mods.alt;
        match key {
            // Windows CPUI reports the unshifted character, lowercasing ASCII.
            // All Ctrl+V variants paste, even with Shift or Alt held.
            KeyCode::Char(c) => {
                modified
                    && c.is_ascii_graphic()
                    && !c.is_ascii_uppercase()
                    && !(mods.ctrl && (c == 'v' || (c == 'c' && !mods.alt && !mods.shift)))
            }
            KeyCode::Named(F4) => !mods.alt,
            KeyCode::Named(F1 | F2 | F3 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12) => true,
            KeyCode::Named(Tab) => mods.ctrl && !mods.alt,
            // CPUI treats Shift+Insert as paste and Ctrl+Insert as copy, also with Alt.
            KeyCode::Named(Insert) => modified && mods.ctrl == mods.shift,
            KeyCode::Named(Delete) => mods.ctrl != mods.alt,
            KeyCode::Named(
                Backspace | Left | Right | Up | Down | Home | End | Enter | PageUp | PageDown,
            ) => modified,
            // Escape, Space (system menu/IME), and synthetic editing actions.
            _ => false,
        }
    }

    pub fn set(&mut self, command: Command, key: Option<Shortcut>) -> bool {
        if self.get(command) == key
            || key.is_some_and(|key| !Self::allowed(key) || self.conflict(command, key).is_some())
        {
            return false;
        }
        Arc::make_mut(&mut self.keys)[command as usize] = Binding::new(key);
        true
    }

    pub fn pressed(&self, input: &Input) -> Option<Command> {
        if !input.preedit.is_empty() {
            return None;
        }
        input.shortcuts.iter().find_map(|&key| {
            Command::ALL
                .into_iter()
                .find(|&command| self.get(command) == Some(key))
        })
    }
}

impl Serialize for Keymap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut overrides = serializer.serialize_map(None)?;
        for command in Command::ALL {
            if self.get(command) != command.default_key() {
                // An empty string explicitly unbinds an inherited shortcut.
                overrides.serialize_entry(command.id(), self.label(command))?;
            }
        }
        for action in TabClick::ALL {
            let key = self.click_key(action);
            if key != action.default_key() {
                overrides.serialize_entry(action.id(), key.name())?;
            }
        }
        for click in TerminalClick::ALL {
            let action = self.mouse_action(click);
            if action != click.default_action() {
                overrides.serialize_entry(click.id(), &action)?;
            }
        }
        overrides.end()
    }
}

fn parse(text: &str) -> Option<Shortcut> {
    // Accept CPUI keymap notation and the '+' separators used by TTerm and
    // Shortcut's Windows display. Preserve a literal plus or minus at the end.
    let text = text.trim();
    if text.starts_with(['+', '-']) {
        return None;
    }
    if !text.contains('+') || text.ends_with("-+") {
        return Shortcut::parse(text);
    }
    let mut normalized = text.replace('+', "-");
    if text.ends_with("++") {
        normalized.pop();
        normalized.push('+');
    }
    Shortcut::parse(&normalized)
}

impl<'de> Deserialize<'de> for Keymap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = serde_json::Value::deserialize(deserializer)?;
        let mut map = Self::default();
        for click in TerminalClick::ALL {
            if let Some(value) = values.get(click.id())
                && let Ok(action) = MouseCommand::deserialize(value)
            {
                map.set_mouse(click, action);
            }
        }
        for action in TabClick::ALL {
            if let Some(text) = values.get(action.id()).and_then(|v| v.as_str())
                && let Some(i) = ClickKey::NAMES
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(text))
            {
                map.clicks[action as usize] = ClickKey(i as u8);
            }
        }
        // A malformed duplicate must never turn a detach gesture into an abort.
        if map.click_key(TabClick::Abort) == map.click_key(TabClick::Detach) {
            map.clicks[TabClick::Abort as usize] = ClickKey::UNBOUND;
        }
        for command in Command::ALL {
            let Some(text) = values.get(command.id()).and_then(|v| v.as_str()) else {
                continue;
            };
            let key = if text.is_empty() {
                None
            } else if let Some(key) = parse(text).filter(|&key| Self::allowed(key)) {
                Some(key)
            } else {
                continue;
            };
            Arc::make_mut(&mut map.keys)[command as usize] = Binding::new(key);
        }
        // Resolve only after all moves, so swaps and unbind/reassign work in any
        // JSON order. An inherited default wins; otherwise keep the earlier row.
        // Restoring a default can expose another collision further up the chain.
        while let Some(command) = Command::ALL.into_iter().rev().find(|&command| {
            map.get(command).is_some_and(|key| {
                Some(key) != command.default_key() && map.conflict(command, key).is_some()
            })
        }) {
            Arc::make_mut(&mut map.keys)[command as usize] = Binding::new(command.default_key());
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::{Command::*, *};
    use serde_json::json;

    #[test]
    fn terminal_mouse_overrides_round_trip_without_stealing_other_gestures() {
        use MouseCommand::*;
        let mut map = Keymap::default();
        let plain = ClickKey::new(false, false, false);
        let shift = ClickKey::new(false, false, true);
        assert_eq!(map.terminal_click(true, plain), Off);
        assert_eq!(map.terminal_click(false, plain), CopyOrPaste);
        assert_eq!(map.terminal_click(false, shift), Menu);
        assert!(map.set_mouse(TerminalClick::Middle, PasteSelection));
        assert!(map.set_mouse(TerminalClick::Right, Menu));
        assert!(map.set_mouse(TerminalClick::ShiftRight, CopyOrPaste));
        assert!(!map.set_mouse(TerminalClick::Middle, Menu));
        let restored: Keymap = serde_json::from_value(serde_json::to_value(&map).unwrap()).unwrap();
        assert_eq!(restored.terminal_click(true, plain), PasteSelection);
        assert_eq!(restored.terminal_click(false, plain), Menu);
        assert_eq!(restored.terminal_click(false, shift), CopyOrPaste);
        assert_eq!(
            restored.terminal_click(true, ClickKey::new(true, false, true)),
            Off
        );
        let invalid: Keymap = serde_json::from_value(
            json!({"terminal.middleClick":"menu","terminal.rightClick":"typo"}),
        )
        .unwrap();
        assert_eq!(invalid.terminal_click(true, plain), Off);
        assert_eq!(invalid.terminal_click(false, plain), CopyOrPaste);
    }

    #[test]
    fn tab_close_gestures_require_exact_modifiers_and_never_steal_detach() {
        use TabClick::{Abort, Detach};
        let mut map = Keymap::default();
        let alt = ClickKey::new(false, true, false);
        let ctrl = ClickKey::new(true, false, false);
        let both = ClickKey::new(true, true, false);
        assert_eq!(map.tab_click(alt), Some(Abort));
        assert_eq!(map.tab_click(ctrl), Some(Detach));
        assert_eq!(map.tab_click(both), None);
        assert_eq!(map.set_click(Abort, ctrl), Err(Detach));
        map.set_click(Abort, ClickKey::UNBOUND).unwrap();
        map.set_click(Detach, both).unwrap();
        let restored: Keymap = serde_json::from_value(serde_json::to_value(map).unwrap()).unwrap();
        assert_eq!(restored.tab_click(ClickKey::UNBOUND), None);
        assert_eq!(restored.tab_click(alt), None);
        assert_eq!(restored.tab_click(ctrl), None);
        assert_eq!(restored.tab_click(both), Some(Detach));
        let duplicate: Keymap =
            serde_json::from_value(json!({"tterm.abortOnTabClose":"Ctrl"})).unwrap();
        assert_eq!(duplicate.tab_click(ctrl), Some(Detach));
    }

    #[test]
    fn moving_a_default_survives_reload_and_blocks_a_conflicting_reset() {
        let mut map = Keymap::default();
        let key = Detach.default_key();
        assert!(map.set(Detach, None));
        assert!(map.set(NewTab, key));
        let json = serde_json::to_value(&map).unwrap();
        assert_eq!(
            json,
            json!({"tterm.detach": "", "workbench.action.newTab": "Ctrl+]"})
        );
        let mut loaded: Keymap = serde_json::from_value(json).unwrap();
        assert!(!loaded.set(Detach, key));
        assert_eq!(loaded.get(Detach), None);
        assert_eq!(loaded.conflict(Detach, key.unwrap()), Some(NewTab));
        assert!(loaded.set(NewTab, None));
        assert!(loaded.set(Detach, key));
        assert_eq!(serde_json::to_value(loaded).unwrap(), json!({}));
    }

    #[test]
    fn windows_key_labels_round_trip_and_swapped_defaults_dispatch() {
        for text in [
            "Ctrl+Tab",
            "Ctrl+Shift+Tab",
            "Ctrl+]",
            "Ctrl+,",
            "Ctrl+-",
            "Ctrl++",
            "Alt+PageDown",
            "Shift+F11",
        ] {
            let key = parse(text).unwrap();
            assert!(Keymap::allowed(key));
            assert_eq!(key.to_string(), text);
            assert_eq!(parse(&key.to_string()), Some(key));
        }
        let map: Keymap = serde_json::from_value(json!({
            "workbench.action.openSettings": "ctrl+tab",
            "workbench.action.nextTab": "ctrl-,"
        }))
        .unwrap();
        let mut input = Input::default();
        input.push_shortcut(Shortcut::new(Key::Tab).ctrl());
        assert_eq!(map.pressed(&input), Some(Settings));
        input.preedit.push('a');
        assert_eq!(map.pressed(&input), None);
        assert_eq!(map.get(PreviousTab), Some(Shortcut::new(',').ctrl()));
    }

    #[test]
    fn invalid_overrides_do_not_steal_keys_or_discard_other_settings() {
        let settings: crate::settings::Settings = serde_json::from_value(json!({
            "size": 21,
            "keybindings": {
                "workbench.action.showCommands": "ctrl+p",
                "workbench.action.quickOpen": "ctrl+t",
                "tterm.newLocalTab": "ctrl+shift+v",
                "tterm.detach": ["Ctrl+K"],
                "workbench.action.openSettings": "not-a-key",
                "tterm.newWindow": "alt+f8"
            }
        }))
        .unwrap();
        assert_eq!(settings.size, 21);
        assert_eq!(settings.keybindings.label(NewWindow), "Alt+F8");
        for command in [Palette, Tabs, Choose, Detach, Settings] {
            assert_eq!(settings.keybindings.get(command), command.default_key());
        }
    }

    #[test]
    fn terminal_typing_paste_and_system_keys_cannot_be_reassigned() {
        let mut map = Keymap::default();
        for text in [
            "x",
            "shift-1",
            "space",
            "enter",
            "cmd-j",
            "ctrl-v",
            "ctrl-shift-v",
            "ctrl-alt-v",
            "shift-insert",
            "alt-shift-insert",
            "ctrl-c",
            "ctrl-insert",
            "alt-f4",
            "alt-tab",
            "alt-space",
            "ctrl-alt-delete",
        ] {
            assert!(!map.set(NewTab, Shortcut::parse(text)), "{text}");
        }
        assert!(!map.set(NewTab, Some(Shortcut::new(Key::WordLeft).ctrl())));
        assert_eq!(map.get(NewTab), None);
    }
}
