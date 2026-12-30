// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    i18n::Lang,
    keymap::Keymap,
    profiles::{Profile, SshHost},
    schemes::{self, Colors, Scheme},
    serial,
    ui::theme::{FS_BODY, Skin},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeSet,
    env,
    fs::{self, File},
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

pub const DEFAULT_FONT: &str = "JetBrains Mono";
pub const UI_FONT_SIZES: std::ops::RangeInclusive<u32> = 11..=18;
pub const MAX_PADDING: u32 = 10;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalLayout {
    pub padding: u32,
    pub alignment: Alignment,
    pub partial_history: bool,
}

impl Default for TerminalLayout {
    fn default() -> Self {
        Self {
            padding: 2,
            alignment: Alignment::Bottom,
            partial_history: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImeMode {
    Auto,
    Pinned,
    Native,
}

/// Visibility is a local UI preference, not a change to the shared catalog.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Disabled {
    pub shells: BTreeSet<String>,
    pub ssh: BTreeSet<String>,
    pub openssh: BTreeSet<String>,
}

impl Disabled {
    pub fn shells<'a>(&'a self, all: &'a [Profile]) -> impl Iterator<Item = &'a Profile> + Clone {
        all.iter().filter(|p| !self.shells.contains(&p.name))
    }

    pub fn hosts<'a>(
        &'a self,
        all: &'a [SshHost],
    ) -> impl Iterator<Item = (usize, &'a SshHost)> + Clone {
        all.iter().enumerate().filter(|(_, h)| {
            let hidden = if h.imported { &self.openssh } else { &self.ssh };
            !hidden.contains(&h.spec.alias)
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Lang,
    /// Self-reported SSH client label. Empty follows the local computer name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub device_name: String,
    pub skin: Skin,
    /// Empty follows the interface skin until the user picks a terminal scheme.
    pub color_scheme: String,
    pub custom_schemes: Vec<Scheme>,
    /// No override: keep the system text scale, including accessibility changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_font_size: Option<u32>,
    pub fonts: String,
    pub size: u32,
    pub terminal_layout: TerminalLayout,
    /// Local scrollback for connections without host-provided pages.
    pub scrollback_rows: u32,
    pub ime: ImeMode,
    pub restore: bool,
    pub open_default_on_startup: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<u32>,
    pub inline_tab_confirm: bool,
    pub show_terminal_source: bool,
    // Read legacy custom shells once. The live snapshot belongs to ReConsole.
    #[serde(skip_serializing)]
    pub profiles: Vec<Profile>,
    pub default_profile: String,
    pub disabled: Disabled,
    pub show_serial: bool,
    pub serial_profile: serial::Defaults,
    #[serde(skip)]
    pub serials: serial::Catalog,
    #[serde(rename = "serial", skip_serializing)]
    pub legacy_serial: Option<serial::Settings>,
    pub keybindings: Keymap,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Lang::default(),
            device_name: String::new(),
            skin: Skin::default(),
            color_scheme: String::new(),
            custom_schemes: Vec::new(),
            ui_font_size: None,
            fonts: DEFAULT_FONT.into(),
            size: 16,
            terminal_layout: TerminalLayout::default(),
            scrollback_rows: 10_000,
            ime: ImeMode::Auto,
            restore: true,
            open_default_on_startup: true,
            sidebar_width: None,
            inline_tab_confirm: false,
            show_terminal_source: false,
            profiles: Vec::new(),
            default_profile: String::new(),
            disabled: Default::default(),
            show_serial: false,
            serial_profile: Default::default(),
            serials: serial::Catalog::new(&[]),
            legacy_serial: None,
            keybindings: Keymap::default(),
        }
    }
}

fn desktop_name(host: &str) -> String {
    use std::fmt::Write as _;
    let mut name = String::from("desktop-");
    for c in host.trim().chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
            name.push(c.to_ascii_lowercase());
        } else {
            // Keep non-ASCII machine names distinct using protocol-safe text.
            write!(&mut name, "u{:x}", c as u32).unwrap();
        }
        if name.len() >= 64 - "-terraterm".len() {
            name.truncate(64 - "-terraterm".len());
            break;
        }
    }
    if name == "desktop-" {
        name.push_str("pc");
    }
    name.push_str("-terraterm");
    name
}

pub(crate) fn computer_name() -> &'static str {
    static NAME: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| env::var("COMPUTERNAME").unwrap_or_default());
    &NAME
}

impl Settings {
    pub fn device_name(&self) -> &str {
        static DEFAULT: std::sync::LazyLock<String> =
            std::sync::LazyLock::new(|| desktop_name(computer_name()));
        if self.device_name.is_empty() {
            &DEFAULT
        } else {
            &self.device_name
        }
    }

    pub fn default_shell<'a>(&self, local: &'a [Profile]) -> Option<&'a Profile> {
        let enabled = |p: &&Profile| !self.disabled.shells.contains(&p.name);
        local
            .iter()
            .find(|p| p.name == self.default_profile && enabled(p))
            .or_else(|| local.iter().find(enabled))
    }

    pub fn replace_profiles(&mut self, profiles: Vec<Profile>) {
        self.serials = serial::Catalog::new(&profiles);
        self.profiles = profiles;
    }

    pub fn colors(&self) -> Colors {
        schemes::resolve(&self.color_scheme, &self.custom_schemes, self.skin)
    }

    pub fn ui_text_scale(&self) -> cpui::TextScale {
        match self.ui_font_size {
            Some(px) => cpui::TextScale::Fixed(px as f32 / FS_BODY),
            None => cpui::TextScale::System,
        }
    }

    pub fn font_list(&self) -> Vec<String> {
        self.fonts
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub name: String,
    pub label: String,
    pub pid: u32,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedGroup {
    pub tabs: Vec<String>,
    pub active: String,
    pub share: f32,
}

/// Outer position and content size, in CPUI logical pixels. The rectangle
/// always belongs to the unmaximized window.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WindowPlacement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPlacement>,
    #[serde(default)]
    pub sidebar_pinned: bool,
    pub tabs: Vec<Bookmark>,
    pub active: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<SavedGroup>,
}

impl Layout {
    pub fn capture<'a>(
        tabs: impl Iterator<Item = (&'a Bookmark, bool)>,
        recent: &[String],
    ) -> Self {
        let tabs: Vec<_> = tabs
            .filter_map(|(mark, resident)| resident.then(|| mark.clone()))
            .collect();
        let active = recent
            .iter()
            .rev()
            .find(|name| tabs.iter().any(|m| m.name == **name))
            .cloned();
        Self {
            tabs,
            active,
            ..Self::default()
        }
    }
}

pub struct Store {
    pub startup: Layout,
    dir: PathBuf,
    layout: PathBuf,
    _lease: File,
}

pub(crate) fn load<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|e| {
            io::Error::new(ErrorKind::InvalidData, format!("{}: {e}", path.display()))
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}

pub(crate) fn save(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let data = serde_json::to_vec_pretty(value)?;
    File::create(&tmp)?.write_all(&data)?;
    fs::rename(tmp, path)
}

impl Store {
    pub fn directory(&self) -> &Path {
        &self.dir
    }

    pub fn open(instance: &str, restore: bool) -> io::Result<Self> {
        let dir = PathBuf::from(
            env::var_os("LOCALAPPDATA")
                .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))?,
        )
        .join("TerraTerm");
        Self::in_dir(dir, instance, restore)
    }

    fn in_dir(dir: PathBuf, instance: &str, restore: bool) -> io::Result<Self> {
        // Runtime::open has already validated the namespace. Separate window slots
        // prevent a second window from replacing the first window's tab list.
        fs::create_dir_all(&dir)?;
        for index in 0u32.. {
            let layout = dir.join(format!("tabs-{instance}-{index}.json"));
            let file = File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .open(layout.with_extension("lock"))?;
            match file.try_lock() {
                Ok(()) => {
                    // A one-off command or --new must not replace a closed
                    // window's layout just because its lease is now free.
                    let startup = load::<Layout>(&layout)
                        .inspect_err(|e| crate::diagnostics::error("layout.read", e.kind()))?;
                    if !restore && !startup.tabs.is_empty() {
                        continue;
                    }
                    return Ok(Self {
                        startup,
                        dir,
                        layout,
                        _lease: file,
                    });
                }
                Err(fs::TryLockError::WouldBlock) => continue,
                Err(fs::TryLockError::Error(e)) => return Err(e),
            }
        }
        unreachable!()
    }

    pub fn settings(&self) -> io::Result<Settings> {
        let mut s: Settings = load(&self.dir.join("settings.json"))?;
        if let Some(size) = &mut s.ui_font_size {
            *size = (*size).clamp(*UI_FONT_SIZES.start(), *UI_FONT_SIZES.end());
        }
        s.size = s.size.clamp(8, 36);
        s.terminal_layout.padding = s.terminal_layout.padding.min(MAX_PADDING);
        s.scrollback_rows = s.scrollback_rows.min(reconsole::MAX_HISTORY_ROWS);
        Ok(s)
    }

    pub fn configure(&self, settings: &Settings) -> io::Result<()> {
        save(&self.dir.join("settings.json"), settings)
    }

    pub fn remember(&self, layout: &Layout) -> io::Result<()> {
        save(&self.layout, layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_scrollback_does_not_reinterpret_old_host_budgets() {
        let dir = env::temp_dir().join(format!("terraterm-scrollback-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let store = Store::in_dir(dir.clone(), "default", false).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"history_mib":0}"#).unwrap();
        let mut settings = store.settings().unwrap();
        assert_eq!(settings.scrollback_rows, 10_000);
        settings.scrollback_rows = 0;
        store.configure(&settings).unwrap();
        assert_eq!(store.settings().unwrap().scrollback_rows, 0);
        let json: serde_json::Value = load(&path).unwrap();
        assert!(json.get("history_mib").is_none());
        fs::write(path, r#"{"scrollback_rows":100001}"#).unwrap();
        assert_eq!(store.settings().unwrap().scrollback_rows, 100_000);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ssh_client_name_is_portable_and_only_overrides_are_stored() {
        assert_eq!(desktop_name("LAB-PC"), "desktop-lab-pc-terraterm");
        assert_ne!(desktop_name("一"), desktop_name("二"));
        for host in ["", "work.pc", &"电脑".repeat(64)] {
            let name = desktop_name(host);
            assert!(reconsole_protocol::valid_name(&name) && name.ends_with("-terraterm"));
        }
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(
            serde_json::to_value(&settings)
                .unwrap()
                .get("device_name")
                .is_none()
        );
        settings.device_name = "living-room".into();
        let restored: Settings =
            serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert_eq!(restored.device_name(), "living-room");
    }

    #[test]
    fn light_skin_and_source_preference_survive_a_terminal_palette_override() {
        let mut settings: Settings = serde_json::from_str(r#"{"skin":"light"}"#).unwrap();
        assert!(!settings.show_terminal_source);
        assert!(!settings.skin.ui().is_dark());
        assert!(!winc_pty::protocol::Theme::from(settings.colors()).is_dark());
        settings.show_terminal_source = true;
        settings.color_scheme = "Cursor Dark".into();
        let mut saved: Settings =
            serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        assert!(saved.show_terminal_source);
        assert!(saved.skin == Skin::Light);
        assert!(winc_pty::protocol::Theme::from(saved.colors()).is_dark());
        saved.color_scheme.clear();
        assert!(!winc_pty::protocol::Theme::from(saved.colors()).is_dark());
    }

    #[test]
    fn startup_terminal_preference_is_independent_of_tab_restore() {
        let mut settings: Settings = serde_json::from_str(r#"{"restore":false}"#).unwrap();
        assert!(!settings.restore);
        assert!(settings.open_default_on_startup);

        settings.restore = true;
        settings.open_default_on_startup = false;
        let saved: Settings =
            serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        assert!(saved.restore);
        assert!(!saved.open_default_on_startup);
    }

    #[test]
    fn restore_only_resident_tabs_in_strip_order_regardless_of_launch_name() {
        let mark = |name: &str| Bookmark {
            name: name.into(),
            label: "cmd".into(),
            pid: 72,
            session_id: None,
        };
        let tabs = [mark("terra-tmp-old"), mark("run-new"), mark("run-other")];
        let recent = ["run-other".into(), "terra-tmp-old".into(), "run-new".into()];
        let layout = Layout::capture(tabs.iter().zip([true, false, true]), &recent);
        assert_eq!(layout.tabs, [tabs[0].clone(), tabs[2].clone()]);
        assert_eq!(layout.active.as_deref(), Some("terra-tmp-old"));
        let empty = Layout::capture(tabs.iter().zip([false; 3]), &recent);
        assert!(empty.tabs.is_empty() && empty.active.is_none());
    }

    #[test]
    fn window_slots_keep_their_placement_and_pin_without_restoring_tabs() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("tabs-demo-0.json"),
            r#"{"tabs":[],"active":null}"#,
        )
        .unwrap();
        let open = || Store::in_dir(dir.path().to_owned(), "demo", false).unwrap();
        let store = open();
        assert!(store.startup.window.is_none() && !store.startup.sidebar_pinned);
        let normal = WindowPlacement {
            x: -1150.,
            y: 110.,
            width: 970.,
            height: 610.,
            maximized: true,
        };
        store
            .remember(&Layout {
                window: Some(normal),
                sidebar_pinned: true,
                ..Layout::default()
            })
            .unwrap();
        let mut settings = store.settings().unwrap();
        settings.restore = false;
        settings.sidebar_width = Some(355);
        store.configure(&settings).unwrap();
        let second = open();
        assert!(second.startup.window.is_none() && !second.startup.sidebar_pinned);
        drop(store);
        let again = open();
        assert_eq!(again.startup.window, Some(normal));
        assert!(again.startup.sidebar_pinned);
        assert_eq!(again.settings().unwrap().sidebar_width, Some(355));
    }

    #[test]
    fn another_window_cannot_erase_the_first_windows_tabs() {
        let dir = env::temp_dir().join(format!("terraterm-layout-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let a = Store::in_dir(dir.clone(), "default", true).unwrap();
        let b = Store::in_dir(dir.clone(), "default", false).unwrap();
        let mut layout = Layout::default();
        layout.tabs.push(Bookmark {
            name: "agent".into(),
            label: "构建".into(),
            pid: 72,
            session_id: None,
        });
        a.remember(&layout).unwrap();
        b.remember(&Layout::default()).unwrap();
        drop(a);
        let temporary = Store::in_dir(dir.clone(), "default", false).unwrap();
        temporary.remember(&Layout::default()).unwrap();
        drop(temporary);
        let c = Store::in_dir(dir.clone(), "default", true).unwrap();
        assert_eq!(c.startup.tabs, layout.tabs);
        assert!(load::<Layout>(&b.layout).unwrap().tabs.is_empty());
        assert!(
            Store::in_dir(dir.clone(), "dev", true)
                .unwrap()
                .startup
                .tabs
                .is_empty()
        );
        drop((b, c));
        fs::remove_dir_all(dir).unwrap();
    }
}
