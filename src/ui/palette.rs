// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm command palette (`src/ui/kit/palette.css`) and its dialogs
//! (`src/ui/kit/confirm.css`), drawn as opaque CPUI overlays.
pub(super) mod flyout;

use super::{
    SPLIT_PANES, Tab,
    kit::{self, ButtonKind, CLEAR, white},
    pane::render::{CHROME_MONO, TAB_FONT},
    theme::{FS_BODY, FS_CAPTION, FS_CTRL, FS_LABEL, FS_MD, Tokens, WEIGHT_TITLE, WEIGHT_UI},
};
use crate::{
    i18n::tr,
    keymap::{Command, Keymap},
    profiles::{self, Profile},
    recent::{Entry, folder_name, profile_name},
    serial::{self, Flow, Mode, Parity},
    settings::Settings,
    workspace::StopTarget,
};
use cpui::{IconName as Icon, Key, Place, Response, Shortcut, Sizing, Style, Theme, Ui};
use reconsole::{SessionInfo, Status};
use std::{io, path::PathBuf, sync::Arc};

fn icon(command: &[String]) -> Icon {
    if serial::from_command(command).is_some() {
        return Icon::Usb;
    }
    if command
        .first()
        .and_then(|s| std::path::Path::new(s).file_stem())
        .is_some_and(|s| s.eq_ignore_ascii_case("ssh"))
    {
        Icon::Globe
    } else {
        Icon::Terminal
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Commands,
    Tabs,
    Sessions,
    Recent,
    Local,
    Ssh,
    QuickSsh,
    Serial,
    Details,
    Terminate,
    CloseWindow,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Commands => tr("Command palette"),
            Self::Tabs => tr("Switch tab"),
            Self::Sessions => tr("ReConsole sessions"),
            Self::Recent => tr("Recent launches"),
            Self::Local => tr("New local terminal"),
            Self::Ssh => "SSH · OpenSSH",
            Self::QuickSsh => tr("Quick SSH connection"),
            Self::Serial => tr("New serial terminal"),
            Self::Details => tr("Session details"),
            Self::Terminate => tr("Close tab?"),
            Self::CloseWindow => tr("Close window?"),
        }
    }

    /// Dialog pages use the confirm chrome; the others use the palette.
    fn dialog(self) -> bool {
        matches!(
            self,
            Self::QuickSsh | Self::Serial | Self::Details | Self::Terminate | Self::CloseWindow
        )
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Commands => tr("Type a command…"),
            Self::Tabs => tr("Jump to a tab — its number or name"),
            Self::Sessions => tr("Search running sessions and history…"),
            Self::Recent => tr("Search launch history…"),
            Self::Local => tr("Search terminals…"),
            Self::Ssh => tr("Search hosts…"),
            _ => tr("Search names or commands…"),
        }
    }

    pub(super) fn has_history(self) -> bool {
        matches!(self, Self::Sessions | Self::Recent)
    }
}

#[derive(Clone)]
pub enum Action {
    Show(Page),
    Flyout,
    OpenWith(PathBuf),
    Replay(String),
    ForgetRecent(String),
    ClearRecent,
    Settings,
    CloseTab(String),
    Default,
    ToggleResident(usize),
    EndUnmarked,
    DetachAll,
    Select(String),
    Split,
    Merge,
    Details(String),
    Detach(String),
    Join(String),
    Start(Profile),
    StartSsh(Profile),
    Find,
    Fullscreen,
    Zen,
    NewProfile,
    OpenFolder(Option<Profile>),
    ConnectSerial(Profile),
    Stop(StopTarget),
    Window,
    Close,
}

pub fn is_picker(command: Command) -> bool {
    matches!(
        command,
        Command::Palette
            | Command::Sessions
            | Command::Recent
            | Command::Tabs
            | Command::Choose
            | Command::Ssh
    )
}

pub fn shortcut(command: Command, recent: &[String]) -> Option<Action> {
    use Action::*;
    Some(match command {
        Command::Palette => Show(Page::Commands),
        Command::Tabs => Show(Page::Tabs),
        Command::Sessions => Show(Page::Sessions),
        Command::Recent => Show(Page::Recent),
        Command::Choose => Show(Page::Local),
        Command::OpenFolder => OpenFolder(None),
        Command::NewTab => Default,
        Command::Settings => Settings,
        Command::CloseTab => CloseTab(String::new()),
        Command::Detach => Detach(String::new()),
        Command::PreviousTab | Command::OldestTab => {
            let [older @ .., previous, _] = recent else {
                return None;
            };
            let target = if command == Command::PreviousTab {
                previous
            } else {
                older.first().unwrap_or(previous)
            };
            Select(target.clone())
        }
        Command::NewWindow => Window,
        Command::Fullscreen => Fullscreen,
        Command::Zen => Zen,
        Command::Ssh => Show(Page::Ssh),
        Command::QuickSsh => Show(Page::QuickSsh),
        Command::Serial => Show(Page::Serial),
        Command::Details => Details(String::new()),
        // The focused pane owns selection, clipboard and the find field.
        Command::Find | Command::Copy | Command::SelectAll => return None,
    })
}

struct Item {
    label: String,
    meta: String,
    icon: Option<Icon>,
    badge: Option<String>,
    kbd: Option<String>,
    group: Option<&'static str>,
    mono: bool,
    search: String,
    host_pid: Option<u32>,
    action: Option<Action>,
}

impl Item {
    fn new(
        label: impl Into<String>,
        meta: impl Into<String>,
        icon: Option<Icon>,
        action: Option<Action>,
    ) -> Self {
        let label = label.into();
        let meta = meta.into();
        let search = format!("{label} {meta}").to_lowercase();
        Self {
            label,
            meta,
            icon,
            badge: None,
            kbd: None,
            group: None,
            mono: false,
            search,
            host_pid: None,
            action,
        }
    }

    fn group(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }

    fn kbd(mut self, kbd: &str) -> Self {
        self.kbd = Some(kbd.into());
        self
    }

    fn badge(mut self, badge: String) -> Self {
        self.badge = Some(badge);
        self
    }

    fn launch(entry: &Entry) -> Self {
        let mut item = Self::new(
            format!("{} - {}", folder_name(&entry.directory), entry.profile),
            entry.directory.to_string_lossy(),
            Some(Icon::History),
            Some(Action::Replay(entry.id.clone())),
        )
        .group(tr("Launch history"));
        item.search.push(' ');
        item.search.push_str(&entry.command.to_lowercase());
        item
    }

    fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

#[derive(Default)]
pub struct Palette {
    page: Option<Page>,
    items: Vec<Item>,
    query: String,
    selected: usize,
    visible: Vec<usize>,
    focus_search: bool,
    confirm_clear: bool,
    confirm_stop: Option<StopTarget>,
    delete_held: bool,
    parent: Option<(Page, String, usize)>,
    folder: Option<PathBuf>,
    target: String,
    pub ports: Vec<String>,
    pub serial: serial::Settings,
    pub local: Arc<[Profile]>,
    pub entries: Arc<[Entry]>,
    pub hosts: Vec<String>,
    pub sessions: Vec<SessionInfo>,
    error: String,
}

impl Palette {
    pub fn open(&self) -> bool {
        self.page.is_some()
    }

    fn begin(&mut self, page: Page) {
        self.page = Some(page);
        self.parent = None;
        self.folder = None;
        self.confirm_clear = false;
        self.focus_search = !page.dialog();
        self.query.clear();
        self.error.clear();
        self.selected = 0;
    }

    pub fn show(&mut self, page: Page, tabs: &[Tab], settings: &Settings) {
        self.begin(page);
        if page == Page::Serial {
            self.serial = settings.serial.clone();
        }
        self.populate(tabs, &settings.keybindings);
    }

    pub fn show_folder(&mut self, folder: PathBuf, tabs: &[Tab], settings: &Settings) {
        let parent = self
            .page
            .filter(|p| p.has_history())
            .map(|page| (page, std::mem::take(&mut self.query), self.selected));
        self.begin(Page::Local);
        self.parent = parent;
        self.folder = Some(folder);
        self.populate(tabs, &settings.keybindings);
    }

    pub fn can_switch(&self) -> bool {
        !self.confirm_clear && self.page.is_none_or(|page| !page.dialog())
    }

    pub fn showing_sessions(&self) -> bool {
        self.page == Some(Page::Sessions)
    }

    pub fn close(&mut self) {
        self.page = None;
        self.confirm_clear = false;
        self.parent = None;
        self.confirm_stop = None;
    }

    pub fn ports(&mut self, ports: Vec<String>) {
        self.ports = ports;
    }

    pub fn populate(&mut self, tabs: &[Tab], keys: &Keymap) {
        use Action::*;
        self.confirm_stop = None;
        self.items.clear();
        match self.page {
            Some(Page::Commands) => {
                let session = tr("Session");
                let view = tr("View");
                let window = tr("Window");
                let mut add = |label: &'static str, icon, group, action, key: &str| {
                    let mut item = Item::new(label, "", Some(icon), Some(action)).group(group);
                    if !key.is_empty() {
                        item = item.kbd(key);
                    }
                    self.items.push(item);
                };
                for (command, icon, group, action) in [
                    (Command::Choose, Icon::Terminal, session, Show(Page::Local)),
                    (Command::Recent, Icon::History, session, Show(Page::Recent)),
                    (
                        Command::OpenFolder,
                        Icon::FolderOpen,
                        session,
                        OpenFolder(None),
                    ),
                    (Command::NewTab, Icon::Plus, session, Default),
                    (Command::Ssh, Icon::Globe, session, Show(Page::Ssh)),
                    (
                        Command::QuickSsh,
                        Icon::ArrowUpRight,
                        session,
                        Show(Page::QuickSsh),
                    ),
                    (Command::Serial, Icon::Usb, session, Show(Page::Serial)),
                    (
                        Command::Sessions,
                        Icon::Layers,
                        session,
                        Show(Page::Sessions),
                    ),
                    (Command::Tabs, Icon::List, session, Show(Page::Tabs)),
                    (
                        Command::Details,
                        Icon::Info,
                        session,
                        Details(String::new()),
                    ),
                    (
                        Command::CloseTab,
                        Icon::Close,
                        session,
                        CloseTab(String::new()),
                    ),
                    (
                        Command::Detach,
                        Icon::Unlink,
                        session,
                        Detach(String::new()),
                    ),
                    (Command::Find, Icon::Search, view, Find),
                    (Command::Settings, Icon::Settings, view, Settings),
                    (Command::Fullscreen, Icon::Expand, view, Fullscreen),
                    (Command::Zen, Icon::Shrink, view, Zen),
                ] {
                    add(command.label(), icon, group, action, keys.label(command));
                }
                add(tr("New profile…"), Icon::Plus, session, NewProfile, "");
                if SPLIT_PANES {
                    add(
                        tr("Move to a new column"),
                        Icon::FloatingWindow,
                        view,
                        Split,
                        "",
                    );
                    add(tr("Merge all columns"), Icon::Layers, view, Merge, "");
                }
                add(
                    Command::NewWindow.label(),
                    Icon::FloatingWindow,
                    window,
                    Window,
                    keys.label(Command::NewWindow),
                );
                add(tr("Close window"), Icon::Close, window, Close, "Alt+F4");
            }
            Some(Page::Tabs) => {
                for (index, tab) in tabs.iter().enumerate() {
                    self.items.push(
                        Item::new(
                            tab.label(),
                            if tab.resident {
                                tr("Persistent session")
                            } else {
                                tr("Unmarked session")
                            },
                            None,
                            Some(Select(tab.mark.name.clone())),
                        )
                        .mono()
                        .badge(format!("{}", index + 1)),
                    );
                }
            }
            Some(Page::Local) => {
                for p in self.local.iter() {
                    let Some(exe) = p.command.first() else {
                        continue;
                    };
                    let hint = std::path::Path::new(exe)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(exe);
                    self.items.push(Item::new(
                        &p.name,
                        hint,
                        Some(Icon::Terminal),
                        Some(Start(p.clone())),
                    ));
                }
                if self.folder.is_some() {
                    return;
                }
                for (label, icon, action) in [
                    (tr("New profile…"), Icon::Plus, NewProfile),
                    (tr("Open folder…"), Icon::FolderOpen, OpenFolder(None)),
                    ("SSH", Icon::Globe, Show(Page::Ssh)),
                    (tr("Serial"), Icon::Usb, Show(Page::Serial)),
                ] {
                    self.items
                        .push(Item::new(label, "", Some(icon), Some(action)));
                }
            }
            Some(Page::Ssh) => {
                self.items.push(Item::new(
                    tr("Quick connect…"),
                    "user@host:port",
                    Some(Icon::Plus),
                    Some(Show(Page::QuickSsh)),
                ));
                for host in &self.hosts {
                    if let Ok(profile) = profiles::ssh(host) {
                        self.items.push(Item::new(
                            host,
                            "~/.ssh/config",
                            Some(Icon::Globe),
                            Some(StartSsh(profile)),
                        ));
                    }
                }
            }
            Some(Page::Sessions) => {
                for s in &self.sessions {
                    let (hint, action) = match s.status {
                        Status::Attached if tabs.iter().any(|t| t.mark.name == s.name) => {
                            (tr("Switch"), Some(Select(s.name.clone())))
                        }
                        Status::Attached => (tr("In use"), None),
                        Status::Detached => (tr("Reconnect"), Some(Join(s.name.clone()))),
                        Status::Exited | Status::Unavailable => continue,
                    };
                    let profile = profile_name(&self.local, &s.command);
                    let (label, detail) = if s.auto_remove
                        && let Some(dir) = &s.cwd
                    {
                        let pid = s
                            .host
                            .as_ref()
                            .map(|host| format!("PID {}   ", host.pid))
                            .unwrap_or_default();
                        (
                            format!("{} - {profile}", folder_name(dir)),
                            format!("{pid}{hint}"),
                        )
                    } else {
                        (s.name.clone(), format!("{profile}   {hint}"))
                    };
                    let mut item = Item::new(label, detail, Some(icon(&s.command)), action)
                        .group(tr("Running sessions"));
                    item.host_pid = s.host.as_ref().map(|host| host.pid);
                    if let Some(dir) = &s.cwd {
                        item.search.push(' ');
                        item.search.push_str(&dir.to_string_lossy().to_lowercase());
                    }
                    if s.auto_remove {
                        item.search.push(' ');
                        item.search.push_str(&s.name);
                    }
                    self.items.push(item);
                }
            }
            _ => {}
        }
        if self.page.is_some_and(Page::has_history) {
            self.items.extend(self.entries.iter().map(Item::launch));
        }
    }

    /// `.pal-row`: icon, index badge, label, key chip and the right-hand meta.
    fn row(ui: &mut Ui<'_>, t: &Tokens, item: &Item, picked: bool, armed: bool) -> Response {
        let live = item.action.is_some();
        let (_, hit) =
            kit::interactive_keyed(ui, &item.label, Style::row().w_fill().mx(4.), |ui, over| {
                let background = if armed {
                    t.close_confirm
                } else if picked {
                    t.selected
                } else if over {
                    t.hover
                } else {
                    CLEAR
                };
                ui.row()
                    .absolute()
                    .inset(0.)
                    .rounded(t.radius_ctrl)
                    .bg(background)
                    .children(|_| {});
                ui.row()
                    .w_fill()
                    .items_center()
                    .gap(10.)
                    .px(12.)
                    .py(7.)
                    .children(|ui| {
                        if let Some(icon) = item.icon {
                            ui.icon(icon).size(15.).text_color(if picked && live {
                                t.text
                            } else {
                                t.muted
                            });
                        }
                        if let Some(badge) = &item.badge {
                            kit::badge(ui, t, badge, picked);
                        }
                        let label = ui.text(&item.label).w_fill().truncate().text_size(FS_BODY);
                        let label = if item.mono {
                            label.font(CHROME_MONO)
                        } else {
                            label.font_weight(WEIGHT_UI)
                        };
                        label.text_color(if armed {
                            white(1.)
                        } else if live {
                            t.text
                        } else {
                            t.muted
                        });
                        if armed {
                            ui.text(tr("Press Del again to end"))
                                .font_weight(WEIGHT_TITLE)
                                .text_size(FS_LABEL)
                                .text_color(white(1.));
                            return;
                        }
                        if let Some(kbd) = &item.kbd {
                            kit::kbd(ui, t, kbd, None, picked);
                        }
                        if !item.meta.is_empty() {
                            ui.text(&item.meta)
                                .font(CHROME_MONO)
                                .text_size(FS_CAPTION)
                                .w(Sizing::Percent(0.5))
                                .truncate()
                                .text_color(if picked { white(0.72) } else { t.muted });
                        }
                    });
            });
        hit
    }

    fn navigate(&mut self, up: bool, down: bool) {
        let count = self.visible.len();
        self.selected = self.selected.min(count.saturating_sub(1));
        for step in 0..count {
            if up {
                self.selected = (self.selected + count - 1) % count;
            } else if down || step > 0 {
                self.selected = (self.selected + 1) % count;
            }
            if self.items[self.visible[self.selected]].action.is_some() {
                break;
            }
        }
    }

    // CPUI delivers repeated key-downs but no key-up events. Require an
    // observed release before accepting a second destructive keystroke.
    fn delete_pressed(&mut self, ui: &mut Ui<'_>) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_DELETE};
        let pressed = ui.take_key(Key::Delete);
        let first = pressed && !self.delete_held;
        if pressed || self.delete_held {
            // SAFETY: read this UI thread's current keyboard state.
            self.delete_held = unsafe { GetKeyState(i32::from(VK_DELETE)) < 0 };
            if self.delete_held {
                ui.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        first
    }

    fn delete_selected(&mut self, tabs: &[Tab], history_only: bool) -> Option<Action> {
        let item = &self.items[*self.visible.get(self.selected)?];
        let action = item.action.as_ref()?;
        if let Action::Replay(id) = action {
            self.focus_search = true;
            return Some(Action::ForgetRecent(id.clone()));
        }
        if history_only {
            return None;
        }
        let pid = item.host_pid?;
        let target = match action {
            Action::Join(name) => StopTarget::Detached {
                name: name.clone(),
                pid,
            },
            Action::Select(name) => {
                let tab = tabs
                    .iter()
                    .find(|t| t.mark.name == *name && t.mark.pid == pid)?;
                StopTarget::Tab(tab.mark.clone())
            }
            _ => return None,
        };
        if self.confirm_stop.as_ref() == Some(&target) {
            self.confirm_stop.take().map(Action::Stop)
        } else {
            self.confirm_stop = Some(target);
            None
        }
    }

    fn list(&mut self, ui: &mut Ui<'_>, t: &Tokens, page: Page, tabs: &[Tab]) -> Option<Action> {
        let composing = !ui.input().preedit.is_empty();
        let ctrl = ui.input().command;
        let shift = ui.input().shift;
        let enter = !composing && ui.take_key(Key::Enter);
        if self.confirm_clear {
            let mut clear = enter;
            kit::dialog_header(ui, t, tr("Clear history"), None);
            kit::dialog_footer(ui, t, |ui| {
                if kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false) {
                    self.focus_search = true;
                    self.confirm_clear = false;
                }
                clear |= kit::button(
                    ui,
                    t,
                    tr("Confirm clear"),
                    ButtonKind::DangerFill,
                    88.,
                    None,
                    false,
                );
            });
            if clear {
                self.focus_search = true;
                self.confirm_clear = false;
                return Some(Action::ClearRecent);
            }
            return None;
        }
        let mut action = None;
        let down = !composing && ui.take_key(Key::Down);
        let up = !composing && ui.take_key(Key::Up);
        let history_keys = page.has_history() && !composing && ui.window_focused();
        let plain_delete = ui.input().shortcuts.contains(&Shortcut::new(Key::Delete));
        let delete = history_keys && self.delete_pressed(ui);
        let tab = history_keys && !ctrl && !shift && ui.take_key(Key::Tab);
        let mut clear = delete && ctrl && shift;
        if up || down || !history_keys || ui.input().pressed || clear {
            self.confirm_stop = None;
        }
        let mut refresh = !composing && page.has_history() && ui.take_key(Key::F5);
        let mut scroll = down || up || self.focus_search;
        if let Some(folder) = &self.folder {
            ui.column().w_fill().px(12.).py(8.).children(|ui| {
                ui.text(folder.to_string_lossy())
                    .w_fill()
                    .truncate()
                    .font(CHROME_MONO)
                    .text_size(FS_CAPTION)
                    .text_color(t.muted);
            });
        }
        // `.pal-input-wrap`: an inset row closed by a hairline; the ">" prefix
        // belongs to the command root only.
        ui.row()
            .w_fill()
            .items_center()
            .bg(t.inset)
            .px(12.)
            .py(11.)
            .rounded_t(t.radius_sm)
            .children(|ui| {
                if page == Page::Commands {
                    ui.text(">")
                        .font(CHROME_MONO)
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .mr(8.)
                        .text_color(t.accent);
                }
                let theme = Theme {
                    muted_foreground: t.faint,
                    font_size: ui.theme().text_size(FS_MD),
                    ..ui.theme()
                };
                ui.with_theme(theme, |ui| {
                    let search = ui
                        .text_input(&mut self.query)
                        .unframed()
                        .placeholder(page.placeholder())
                        .autofocus()
                        .w_fill()
                        .response();
                    if std::mem::take(&mut self.focus_search) {
                        ui.focus(&search);
                    }
                    if search.changed() {
                        self.selected = 0;
                        self.confirm_stop = None;
                        scroll = true;
                    }
                });
            });
        kit::hairline(ui, t);
        let query = self.query.trim().to_lowercase();
        self.visible.clear();
        let mut group = None;
        let mut groups = 0;
        for (index, item) in self.items.iter().enumerate() {
            if query
                .split_whitespace()
                .all(|term| item.search.contains(term))
            {
                self.visible.push(index);
                if item.group.is_some() && item.group != group {
                    group = item.group;
                    groups += 1;
                }
            }
        }
        self.navigate(up, down);
        if delete && !clear && (plain_delete || ctrl) && !up && !down {
            action = self.delete_selected(tabs, !plain_delete);
        }
        let count = self.visible.len();
        let content = count as f32 * (ui.theme().row_height + 3.) + groups as f32 * 30. + 10.;
        let height = (ui.window_size().1 * 0.58).min(420.).min(content.max(52.));
        let history_start = if page.has_history() {
            self.items.len() - self.entries.len()
        } else {
            self.items.len()
        };
        ui.scroll().w_fill().h(height).py(4.).children(|ui| {
            if count == 0 {
                ui.column().w_fill().py(16.).center().children(|ui| {
                    ui.text(if page == Page::Recent && self.entries.is_empty() {
                        tr("No recent local launches")
                    } else {
                        tr("No matches")
                    })
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                });
                return;
            }
            let mut group: Option<&str> = None;
            for (row, &index) in self.visible.iter().enumerate() {
                let item = &self.items[index];
                if item.group.is_some() && item.group != group {
                    group = item.group;
                    ui.column().px(12.).pt(8.).pb(4.).children(|ui| {
                        kit::group_title(ui, group.unwrap_or_default(), t.faint);
                    });
                }
                let picked = self.selected == row && item.action.is_some();
                ui.key(index, |ui| {
                    ui.row().w_fill().pr(4.).items_center().children(|ui| {
                        let armed = picked && self.confirm_stop.is_some();
                        let hit = Self::row(ui, t, item, picked, armed);
                        if picked && scroll {
                            ui.scroll_into_view(&hit);
                        }
                        if !armed && !delete && (hit.clicked() || (picked && enter)) {
                            action = item.action.clone();
                        }
                        if index >= history_start {
                            let entry = &self.entries[index - history_start];
                            ui.tooltip(&hit, format_args!("{}\n{}", item.meta, entry.command));
                            if kit::chrome_button(
                                ui,
                                t,
                                Icon::ChevronRight,
                                tr("Open with profile…"),
                                "Tab",
                            ) || (picked && (tab || ctrl && enter))
                            {
                                action = Some(Action::OpenWith(entry.directory.clone()));
                            }
                            if kit::chrome_button(
                                ui,
                                t,
                                Icon::Close,
                                tr("Remove from history"),
                                "Del",
                            ) {
                                action = Some(Action::ForgetRecent(entry.id.clone()));
                                self.focus_search = true;
                            }
                        } else if self.folder.is_none()
                            && let Some(Action::Start(profile)) = &item.action
                            && (kit::chrome_button(
                                ui,
                                t,
                                Icon::FolderOpen,
                                tr("Choose a folder for this shell"),
                                "Ctrl+Enter",
                            ) || (picked && ctrl && enter))
                        {
                            action = Some(Action::OpenFolder(Some(profile.clone())));
                        }
                    });
                });
            }
        });
        kit::hairline(ui, t);
        ui.row()
            .w_fill()
            .items_center()
            .gap(8.)
            .px(12.)
            .py(6.)
            .children(|ui| {
                let selected = self.visible.get(self.selected).map(|&i| &self.items[i]);
                let history =
                    selected.is_some_and(|item| matches!(item.action, Some(Action::Replay(_))));
                let hint = |ui: &mut Ui<'_>, key: &str, icon, label: &str| {
                    kit::divider(ui, t);
                    kit::kbd(ui, t, key, icon, true);
                    ui.text(label).text_size(FS_LABEL).text_color(t.muted);
                };
                if self.confirm_stop.is_some() {
                    kit::kbd(ui, t, "Del", None, true);
                    ui.text(tr("Abort")).text_size(FS_LABEL).text_color(t.bad);
                } else {
                    ui.row().items_center().gap(3.).children(|ui| {
                        kit::kbd(ui, t, "", Some(Icon::ArrowUp), true);
                        kit::kbd(ui, t, "", Some(Icon::ArrowDown), true);
                    });
                    ui.text(tr("Select"))
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    hint(ui, "Enter", Some(Icon::ReturnKey), tr("Open"));
                    if history {
                        hint(ui, "Tab", None, "Shell");
                        hint(ui, "Del", None, tr("Remove"));
                    } else if selected
                        .is_some_and(|item| item.host_pid.is_some() && item.action.is_some())
                    {
                        hint(ui, "Del", None, tr("Abort"));
                    }
                }
                if !history {
                    hint(ui, "Esc", Some(Icon::Close), tr("Cancel"));
                }
                ui.spacer();
                if page.has_history() {
                    refresh |= kit::chrome_button(ui, t, Icon::Refresh, tr("Refresh"), "F5");
                    if !self.entries.is_empty() {
                        clear |= kit::chrome_button(
                            ui,
                            t,
                            Icon::Trash,
                            tr("Clear history"),
                            "Ctrl+Shift+Delete",
                        );
                    }
                }
            });
        if clear && !self.entries.is_empty() {
            self.confirm_clear = true;
            ui.request_repaint();
            return None;
        }
        if refresh {
            return Some(Action::Show(page));
        }
        if let Some(Action::Start(profile)) = &mut action
            && let Some(folder) = &self.folder
        {
            profile.cwd = Some(folder.clone());
        }
        action
    }

    fn serial(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        let s = &mut self.serial;
        field(ui, t, tr("Device"), |ui| {
            kit::editors(ui, |ui| {
                ui.text_input(&mut s.port).w_fill().placeholder("COM1");
                if !self.ports.is_empty() {
                    let options: Vec<(String, String)> = self
                        .ports
                        .iter()
                        .map(|port| (port.clone(), port.clone()))
                        .collect();
                    ui.combobox(&mut s.port, &options)
                        .placeholder(tr("Choose a device"))
                        .w(138.);
                }
            })
        });
        field(ui, t, tr("Mode"), |ui| {
            kit::select(
                ui,
                &mut s.mode,
                &[
                    (Mode::Terminal, "Terminal"),
                    (Mode::Log, tr("Log · security log")),
                    (Mode::At, tr("AT · commands")),
                ],
                Sizing::FILL,
            );
        });
        field(ui, t, tr("Baud rate"), |ui| {
            kit::editors(ui, |ui| {
                ui.number_input(&mut s.baud, 1..=u32::MAX).no_steppers();
            });
        });
        field(ui, t, tr("Data / parity / stop"), |ui| {
            kit::select(
                ui,
                &mut s.bits,
                &[(5, "5"), (6, "6"), (7, "7"), (8, "8")],
                73.,
            );
            kit::select(
                ui,
                &mut s.parity,
                &[
                    (Parity::None, tr("None")),
                    (Parity::Odd, tr("Odd")),
                    (Parity::Even, tr("Even")),
                ],
                Sizing::FILL,
            );
            kit::select(ui, &mut s.stops, &[(1, "1"), (2, "2")], 73.);
        });
        field(ui, t, tr("Flow control"), |ui| {
            kit::select(
                ui,
                &mut s.flow,
                &[
                    (Flow::None, tr("None")),
                    (Flow::Hardware, "RTS / CTS"),
                    (Flow::Software, "XON / XOFF"),
                ],
                Sizing::FILL,
            );
        });
        ui.text(tr("After Ctrl+A press R to reconnect, B to change the baud rate, N to switch the AT line ending, Q to quit"))
            .text_size(FS_CAPTION)
            .text_color(t.muted);
    }

    fn dialog(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        page: Page,
        current: Option<&Tab>,
    ) -> io::Result<Option<Action>> {
        let mut action = None;
        let (mut primary, mut secondary, mut danger, mut cancel) = (false, false, false, false);
        ui.column()
            .w_fill()
            .px(20.)
            .py(16.)
            .gap(12.)
            .children(|ui| match page {
                Page::QuickSsh => {
                    ui.text(tr("Windows OpenSSH handles host key verification and login."))
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    primary = kit::editors(ui, |ui| {
                        ui.text_input(&mut self.query)
                            .placeholder("user@host:2222")
                            .autofocus()
                            .w_fill()
                            .submitted()
                    });
                }
                Page::Serial => self.serial(ui, t),
                Page::Details | Page::Terminate => {
                    let Some(tab) = current else {
                        ui.text(tr("The session was disconnected")).text_color(t.muted);
                        return;
                    };
                    let mark = &tab.mark;
                    ui.text(tab.label())
                        .font(TAB_FONT)
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .truncate()
                        .text_color(t.text);
                    ui.text(format_args!("{}   /   PID {}", mark.name, mark.pid))
                        .font(CHROME_MONO)
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    ui.text(if tab.resident { tr("Persistent session") } else { tr("Unmarked session") })
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    if page == Page::Terminate {
                        ui.text(tr("Detach keeps the process running. Reconnect from Sessions."))
                            .w_fill()
                            .text_size(FS_BODY)
                            .line_height(20.)
                            .text_color(t.text);
                        ui.text(tr("Ending the process discards unsaved work."))
                            .w_fill()
                            .text_size(FS_BODY)
                            .line_height(20.)
                            .text_color(t.text);
                    }
                }
                Page::CloseWindow => {
                    ui.text(tr("Persistent sessions will keep running. End unmarked sessions or keep them all in the background?"))
                        .w_fill()
                        .text_size(FS_BODY)
                        .line_height(20.)
                        .text_color(t.text);
                    ui.text(tr("Ending the process discards unsaved work."))
                        .w_fill()
                        .text_size(FS_BODY)
                        .line_height(20.)
                        .text_color(t.muted);
                }
                _ => {}
            });
        if !self.error.is_empty() {
            ui.column().w_fill().px(20.).pb(12.).children(|ui| {
                ui.text(&self.error).text_size(FS_LABEL).text_color(t.bad);
            });
        }
        kit::dialog_footer(ui, t, |ui| match page {
            Page::QuickSsh => {
                primary |= kit::button(ui, t, tr("Connect"), ButtonKind::Primary, 88., None, false);
            }
            Page::Serial => {
                primary = kit::button(
                    ui,
                    t,
                    tr("Connect the port"),
                    ButtonKind::Primary,
                    88.,
                    None,
                    false,
                );
            }
            Page::Details | Page::Terminate if current.is_none() => {
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false);
            }
            Page::Details => {
                if kit::button(
                    ui,
                    t,
                    tr("Copy name"),
                    ButtonKind::Ghost,
                    0.,
                    Some(Icon::Copy),
                    false,
                ) && let Some(tab) = current
                {
                    ui.copy_text(&tab.mark.name);
                }
                ui.spacer();
                secondary = kit::button(ui, t, tr("Close…"), ButtonKind::Danger, 0., None, false);
                primary = kit::button(ui, t, tr("Detach"), ButtonKind::Primary, 88., None, false);
            }
            Page::Terminate | Page::CloseWindow => {
                let window = page == Page::CloseWindow;
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 0., None, false);
                primary = kit::button(
                    ui,
                    t,
                    if window {
                        tr("Detach all")
                    } else {
                        tr("Detach")
                    },
                    ButtonKind::Ghost,
                    0.,
                    None,
                    false,
                );
                danger = kit::button(
                    ui,
                    t,
                    if window {
                        tr("End unmarked")
                    } else {
                        tr("Abort")
                    },
                    ButtonKind::DangerFill,
                    0.,
                    None,
                    false,
                );
            }
            _ => {}
        });
        match page {
            Page::QuickSsh if primary => {
                action = Some(Action::StartSsh(profiles::ssh(&self.query)?));
            }
            Page::Serial if primary => {
                let command = serial::command(&self.serial)?;
                action = Some(Action::ConnectSerial(Profile {
                    name: format!("{} · {:?}", self.serial.port, self.serial.mode),
                    command,
                    cwd: None,
                }));
            }
            Page::Details if secondary => action = Some(Action::Show(Page::Terminate)),
            Page::Details | Page::Terminate if primary => {
                action = current.map(|tab| Action::Detach(tab.mark.name.clone()));
            }
            Page::Terminate if danger => {
                action = current.map(|tab| Action::Stop(StopTarget::Tab(tab.mark.clone())));
            }
            Page::CloseWindow if primary => action = Some(Action::DetachAll),
            Page::CloseWindow if danger => action = Some(Action::EndUnmarked),
            _ => {}
        }
        if cancel {
            self.close();
        }
        Ok(action)
    }

    pub fn target(&mut self, name: String) {
        self.target = name;
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        tabs: &[Tab],
        settings: &Settings,
        flyout: &flyout::Flyout,
        top: f32,
    ) -> Option<Action> {
        let page = self.page?;
        if page == Page::Tabs
            && (tabs.len() != self.items.len()
                || self
                    .items
                    .iter()
                    .zip(tabs)
                    .any(|(item, tab)| item.label != tab.label()))
        {
            self.populate(tabs, &settings.keybindings);
        }
        let t = settings.skin.tokens();
        let (w, _) = ui.window_size();
        let dialog = page.dialog();
        let panel_w = if dialog {
            (w - 48.).min(460. * ui.theme().text_scale.max(1.))
        } else {
            (w - 32.).min(560.)
        };
        let mut action = None;
        let mut dismiss = ui.input().preedit.is_empty() && ui.take_key(Key::Escape);
        if dismiss && self.confirm_stop.take().is_some() {
            dismiss = false;
            self.focus_search = true;
        } else if dismiss && let Some((parent, query, selected)) = self.parent.take() {
            self.begin(parent);
            self.query = query;
            self.selected = selected;
            self.populate(tabs, &settings.keybindings);
            ui.request_repaint();
            return None;
        } else if dismiss && self.confirm_clear {
            self.confirm_clear = false;
            dismiss = false;
            self.focus_search = true;
        }
        // `.pal-overlay` / `.cf-overlay`: the scrim; a press outside dismisses.
        // A float layer is a widget of its own, so it needs no hit area inside.
        let (_, scrim) = ui
            .overlay(Place::Fill)
            .bg(t.scrim)
            .children_with_response(|_| {});
        if scrim.clicked() {
            dismiss = true;
        }
        let place = if dialog {
            Place::Center
        } else {
            Place::At((w - panel_w) * 0.5, top + 4.)
        };
        ui.overlay(place)
            .w(panel_w)
            .bg(t.well)
            .border(
                1.,
                if matches!(page, Page::Terminate | Page::CloseWindow) {
                    t.warn.alpha(0.55)
                } else if dialog {
                    t.line
                } else {
                    t.line_strong
                },
            )
            .rounded(t.radius_sm)
            .shadow(20., 8., t.shadow)
            .children(|ui| {
                if dialog {
                    kit::dialog_header(ui, &t, page.title(), None);
                    let target = tabs.iter().find(|tab| tab.mark.name == self.target);
                    match self.dialog(ui, &t, page, target) {
                        Ok(Some(a)) => action = Some(a),
                        Ok(None) => {}
                        Err(e) => {
                            self.error = e.to_string();
                            ui.request_repaint();
                        }
                    }
                } else {
                    action = ui.key(page, |ui| self.list(ui, &t, page, tabs));
                }
            });
        if dismiss {
            let switch = scrim.clicked() && self.can_switch();
            self.close();
            if switch {
                return flyout.toolbar_action(ui);
            }
            return None;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_requires_the_same_host_twice_but_history_is_removed_immediately() {
        let mut palette = Palette::default();
        let mut session = Item::new("cmd", "", None, Some(Action::Join("run-a".into())));
        session.host_pid = Some(10);
        palette.items.push(session);
        palette.items.push(Item::new(
            "cmd",
            "",
            None,
            Some(Action::Replay("launch".into())),
        ));
        palette.visible.extend([0, 1]);
        assert!(palette.delete_selected(&[], false).is_none());
        palette.items[0].host_pid = Some(20);
        assert!(palette.delete_selected(&[], false).is_none());
        assert!(matches!(palette.delete_selected(&[], false),
            Some(Action::Stop(StopTarget::Detached { name, pid: 20 })) if name == "run-a"));
        assert!(palette.confirm_stop.is_none());
        palette.selected = 1;
        assert!(
            matches!(palette.delete_selected(&[], false), Some(Action::ForgetRecent(id)) if id == "launch")
        );
    }

    #[test]
    fn only_running_hosts_and_replayable_history_are_listed() {
        let keys = Keymap::default();
        let mut palette = Palette::default();
        for (name, status) in [
            ("closed", Status::Exited),
            ("unknown", Status::Unavailable),
            ("busy", Status::Attached),
            ("free", Status::Detached),
        ] {
            palette.sessions.push(SessionInfo {
                name: name.into(),
                status,
                auto_remove: false,
                remember: false,
                cwd: None,
                command: vec!["cmd.exe".into()],
                host: None,
                error: None,
            });
        }
        palette.entries = Arc::from([Entry {
            id: "saved".into(),
            directory: "work".into(),
            profile: "cmd".into(),
            command: "cmd /d".into(),
        }]);
        palette.begin(Page::Sessions);
        palette.populate(&[], &keys);
        assert_eq!(palette.items.len(), 3);
        assert_eq!(palette.items[0].label, "busy");
        assert!(palette.items[0].action.is_none());
        assert!(matches!(&palette.items[1].action, Some(Action::Join(name)) if name == "free"));
        assert!(matches!(&palette.items[2].action, Some(Action::Replay(id)) if id == "saved"));
        palette.visible.extend(0..3);
        palette.navigate(false, false);
        assert_eq!(palette.selected, 1);
        palette.navigate(true, false);
        assert_eq!(palette.selected, 2);
        palette.navigate(false, true);
        assert_eq!(palette.selected, 1);
        palette.begin(Page::Recent);
        palette.populate(&[], &keys);
        assert_eq!(palette.items.len(), 1);
        assert!(matches!(&palette.items[0].action, Some(Action::Replay(id)) if id == "saved"));
        assert!(palette.items[0].search.contains("cmd /d"));
    }
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, body: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().gap(8.).items_center().children(|ui| {
        ui.text(label)
            .w(120.)
            .text_size(FS_CTRL)
            .text_color(t.muted);
        body(ui);
    });
}
