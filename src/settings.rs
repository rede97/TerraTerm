// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    i18n::Lang,
    keymap::Keymap,
    profiles::Profile,
    recent::History,
    schemes::{self, Colors, Scheme},
    serial,
    ui::theme::{FS_BODY, Skin},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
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

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Lang,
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
    pub history_mib: u32,
    pub ime: ImeMode,
    pub restore: bool,
    pub inline_tab_confirm: bool,
    pub profiles: Vec<Profile>,
    pub default_profile: String,
    pub serial: serial::Settings,
    pub keybindings: Keymap,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Lang::default(),
            skin: Skin::default(),
            color_scheme: String::new(),
            custom_schemes: Vec::new(),
            ui_font_size: None,
            fonts: DEFAULT_FONT.into(),
            size: 16,
            terminal_layout: TerminalLayout::default(),
            history_mib: 1,
            ime: ImeMode::Auto,
            restore: true,
            inline_tab_confirm: false,
            profiles: Vec::new(),
            default_profile: String::new(),
            serial: serial::Settings::default(),
            keybindings: Keymap::default(),
        }
    }
}

impl Settings {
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

#[derive(Default, Serialize, Deserialize)]
pub struct Layout {
    pub tabs: Vec<Bookmark>,
    pub active: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<SavedGroup>,
}

impl Layout {
    pub fn capture<'a>(tabs: impl Iterator<Item = &'a Bookmark>, recent: &[String]) -> Self {
        let tabs: Vec<_> = tabs.filter(|m| !m.temporary()).cloned().collect();
        let active = recent
            .iter()
            .rev()
            .find(|name| tabs.iter().any(|m| m.name == **name))
            .cloned();
        Self {
            tabs,
            active,
            groups: Vec::new(),
        }
    }
}

pub struct Store {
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
                    if !restore && !load::<Layout>(&layout)?.tabs.is_empty() {
                        continue;
                    }
                    return Ok(Self {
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

    pub fn history(&self, instance: &str) -> History {
        History::new(&self.dir, instance)
    }

    pub fn settings(&self, instance: &str) -> io::Result<Settings> {
        let mut s: Settings = load(&self.dir.join("settings.json"))?;
        // Older custom shells carried a fixed cwd. Preserve these pairs before
        // removing the paths so that a failed migration remains retryable.
        if s.profiles.iter().any(|p| p.cwd.is_some()) {
            self.history(instance).import(&mut s.profiles)?;
            self.configure(&s)?;
        }
        if let Some(size) = &mut s.ui_font_size {
            *size = (*size).clamp(*UI_FONT_SIZES.start(), *UI_FONT_SIZES.end());
        }
        s.size = s.size.clamp(8, 36);
        s.terminal_layout.padding = s.terminal_layout.padding.min(MAX_PADDING);
        s.history_mib = s.history_mib.min(64);
        Ok(s)
    }

    pub fn configure(&self, settings: &Settings) -> io::Result<()> {
        save(&self.dir.join("settings.json"), settings)
    }

    pub fn layout(&self) -> io::Result<Layout> {
        load(&self.layout)
    }
    pub fn remember(&self, layout: &Layout) -> io::Result<()> {
        save(&self.layout, layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_tabs_are_excluded_even_after_a_manual_reattach() {
        let mark = |name: &str| Bookmark {
            name: name.into(),
            label: "cmd".into(),
            pid: 72,
            session_id: None,
        };
        let tabs = [mark("terra-1"), mark("terra-tmp-2"), mark("terra-3")];
        let recent = ["terra-3".into(), "terra-1".into(), "terra-tmp-2".into()];
        let layout = Layout::capture(tabs.iter(), &recent);
        assert_eq!(layout.tabs, [tabs[0].clone(), tabs[2].clone()]);
        assert_eq!(layout.active.as_deref(), Some("terra-1"));
        let temporary = Layout::capture(tabs[1..2].iter(), &recent);
        assert!(temporary.tabs.is_empty() && temporary.active.is_none());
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
        assert_eq!(c.layout().unwrap().tabs, layout.tabs);
        assert!(b.layout().unwrap().tabs.is_empty());
        assert!(
            Store::in_dir(dir.clone(), "dev", true)
                .unwrap()
                .layout()
                .unwrap()
                .tabs
                .is_empty()
        );
        drop((b, c));
        fs::remove_dir_all(dir).unwrap();
    }
}
