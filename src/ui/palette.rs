// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm command palette (`src/ui/kit/palette.css`) and its dialogs
//! (`src/ui/kit/confirm.css`), drawn as opaque CPUI overlays.
pub(super) mod flyout;
mod forwards;
mod inspect;
mod launcher;
mod sharing;
pub(super) use inspect::Session;
use launcher::{Launcher, RemoteChoice};

use super::{
    SPLIT_PANES, Tab,
    kit::{self, ButtonKind, CLEAR, white},
    pane::render::{CHROME_MONO, TAB_FONT},
    theme::{FS_BODY, FS_CAPTION, FS_CTRL, FS_LABEL, Tokens, WEIGHT_TITLE, WEIGHT_UI},
};
use crate::{
    i18n::tr,
    keymap::Command,
    profiles::{self, Profile},
    recent::{Entry, folder_name, profile_name},
    serial::{self, Enter, Flow, Input, Newline, Parity},
    settings::{Bookmark, Settings},
    workspace::StopTarget,
};
use cpui::{IconName as Icon, Key, Place, Response, Shortcut, Sizing, Style, Ui};
use reconsole::{SessionInfo, Status};
use std::{io, path::PathBuf, sync::Arc};

pub(super) fn icon(command: &[String]) -> Icon {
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
    Inspect,
    Sharing,
    Recent,
    Local,
    Ssh,
    QuickSsh,
    Forwards,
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
            Self::Inspect => tr("Session details"),
            Self::Sharing => tr("Share this PC"),
            Self::Recent => tr("Recent launches"),
            Self::Local => tr("New local terminal"),
            Self::Ssh => tr("Local OpenSSH"),
            Self::QuickSsh => tr("Connect with local OpenSSH"),
            Self::Forwards => tr("Port forwarding"),
            Self::Serial => tr("New local serial terminal"),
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
    Dashboard,
    LoadHosts,
    NewRemote(Box<crate::remote::Target>),
    RemoteChoice(RemoteChoice),
    ConfirmClear(Option<Box<crate::remote::Target>>),
    EditRemote(Box<crate::remote::Target>, crate::remote::catalog::Edit),
    Share,
    Inspect(Box<Session>, bool),
    Access(Box<super::dashboard::Open>),
    Claim(String),
    OpenWith(PathBuf),
    Replay(String),
    ForgetRecent(String),
    ClearRecent,
    Settings,
    CloseTab(String),
    Default,
    ToggleResident(usize),
    Duplicate(u32),
    MoveToWindow(u32),
    EndUnmarked,
    DetachAll,
    Select(String),
    Split,
    Merge,
    Details(String),
    Detach(String),
    Join(String),
    Start(Profile),
    StartSsh(usize),
    OpenSsh(Profile),
    Embedded(Box<crate::ssh::Host>),
    Forwards(String),
    Forward(String, crate::ssh::Forward, bool),
    Find,
    Fullscreen,
    Zen,
    NewProfile,
    NewSsh,
    OpenFolder(Option<Profile>),
    SerialPort(String),
    SerialRecipe(serial::Settings),
    SerialEdit(String),
    ConnectSerial,
    Stop(StopTarget),
    Window,
    Close,
}

pub fn is_picker(command: Command) -> bool {
    matches!(
        command,
        Command::Palette
            | Command::Sessions
            | Command::Dashboard
            | Command::Recent
            | Command::Tabs
            | Command::Choose
            | Command::Ssh
            | Command::Forwards
    )
}

pub fn shortcut(command: Command, recent: &[String]) -> Option<Action> {
    use Action::*;
    Some(match command {
        Command::Palette => Show(Page::Commands),
        Command::Tabs => Show(Page::Tabs),
        Command::Sessions => Show(Page::Sessions),
        Command::Dashboard => Dashboard,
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
        Command::Forwards => Forwards(String::new()),
        Command::Serial => Show(Page::Serial),
        Command::SerialSettings => SerialEdit(String::new()),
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

    fn shell(&self) -> bool {
        matches!(
            self.action,
            Some(Action::Start(_) | Action::RemoteChoice(RemoteChoice::Shell(_)))
        )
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
        if let Some(link) = &entry.serial {
            return Self::new(
                &link.port,
                &entry.profile,
                Some(Icon::Usb),
                Some(Action::Replay(entry.id.clone())),
            )
            .group(tr("Launch history"));
        }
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

enum Clear {
    List,
    Sidebar(Option<Box<crate::remote::Target>>),
}

#[derive(Default)]
pub struct Palette {
    page: Option<Page>,
    items: Vec<Item>,
    query: String,
    selected: usize,
    visible: Vec<usize>,
    focus_search: bool,
    confirm_clear: Option<Clear>,
    confirm_stop: Option<StopTarget>,
    delete_held: bool,
    parent: Option<(Page, String, usize)>,
    folder: Option<PathBuf>,
    target: String,
    pub ports: Vec<String>,
    pub serial: serial::Draft,
    pub live_serial: Option<Bookmark>,
    pub embedded: bool,
    pub ssh_error: Option<String>,
    forwards: forwards::State,
    launcher: Option<Launcher>,
    sharing: Option<sharing::Panel>,
    inspector: Option<inspect::Inspector>,
    has_embedded: bool,
    pub local: Arc<[Profile]>,
    pub entries: Arc<[Entry]>,
    pub hosts: Vec<profiles::SshHost>,
    pub sessions: Vec<SessionInfo>,
    error: String,
}

impl Palette {
    pub fn open(&self) -> bool {
        self.page.is_some()
    }

    fn begin(&mut self, page: Page) {
        self.page = Some(page);
        self.launcher = None;
        self.sharing = None;
        self.inspector = None;
        self.embedded = false;
        self.live_serial = None;
        self.parent = None;
        self.folder = None;
        self.confirm_clear = None;
        self.focus_search = !page.dialog();
        self.query.clear();
        self.error.clear();
        self.selected = 0;
    }

    pub fn show(&mut self, page: Page, tabs: &[Tab], settings: &Settings) {
        self.begin(page);
        if page == Page::Serial {
            let link = settings
                .serials
                .for_device(&settings.serial_profile, String::new())
                .unwrap_or_else(|_| serial::Settings {
                    port: String::new(),
                    mode: serial::Mode::LOG,
                    ..Default::default()
                });
            self.serial = settings.serials.draft(&settings.serial_profile, link);
        }
        if page == Page::Forwards {
            self.forwards = Default::default();
        }
        self.has_embedded = page == Page::CloseWindow && tabs.iter().any(Tab::embedded);
        self.populate(tabs, settings);
    }

    pub fn show_folder(&mut self, folder: PathBuf, tabs: &[Tab], settings: &Settings) {
        let parent = self
            .page
            .filter(|p| p.has_history())
            .map(|page| (page, std::mem::take(&mut self.query), self.selected));
        self.begin(Page::Local);
        self.parent = parent;
        self.folder = Some(folder);
        self.populate(tabs, settings);
    }

    pub fn can_switch(&self) -> bool {
        self.confirm_clear.is_none()
            && self.sharing.is_none()
            && self.inspector.is_none()
            && self.page.is_none_or(|page| !page.dialog())
    }

    pub fn share(&mut self, instance: &str) {
        self.begin(Page::Sharing);
        self.sharing = Some(sharing::Panel::new(instance.to_owned()));
    }

    pub fn inspect(&mut self, ui: &Ui<'_>, session: Box<Session>, confirm: bool) -> io::Result<()> {
        let panel = inspect::Inspector::new(ui, session, confirm)?;
        self.begin(Page::Inspect);
        self.inspector = Some(panel);
        Ok(())
    }

    pub fn confirm_history(&mut self, target: Option<Box<crate::remote::Target>>) {
        self.begin(Page::Recent);
        self.confirm_clear = Some(Clear::Sidebar(target));
    }

    fn finish_clear(&mut self, confirmed: bool) -> Option<Action> {
        let scope = self.confirm_clear.take()?;
        if matches!(scope, Clear::List) {
            self.focus_search = true;
        } else {
            self.close();
        }
        if !confirmed {
            return None;
        }
        Some(match scope {
            Clear::Sidebar(Some(host)) => {
                Action::EditRemote(host, crate::remote::catalog::Edit::Clear)
            }
            _ => Action::ClearRecent,
        })
    }

    pub fn showing_sessions(&self) -> bool {
        self.page == Some(Page::Sessions)
    }

    pub fn close(&mut self) {
        self.page = None;
        self.launcher = None;
        self.inspector = None;
        self.sharing = None;
        self.confirm_clear = None;
        self.parent = None;
        self.confirm_stop = None;
    }

    pub fn ports(&mut self, ports: Vec<String>) {
        self.ports = ports;
    }

    pub fn populate(&mut self, tabs: &[Tab], settings: &Settings) {
        use Action::*;
        if self.launcher.is_some() {
            return;
        }
        let keys = &settings.keybindings;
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
                    (Command::Dashboard, Icon::Sidebar, view, Dashboard),
                    (Command::Find, Icon::Search, view, Find),
                    (Command::Settings, Icon::Settings, view, Settings),
                    (Command::Fullscreen, Icon::Expand, view, Fullscreen),
                    (Command::Zen, Icon::Shrink, view, Zen),
                ] {
                    add(command.label(), icon, group, action, keys.label(command));
                }
                if let Some(tab) = tabs.iter().find(|tab| tab.mark.name == self.target) {
                    if tab.embedded() {
                        add(
                            Command::Forwards.label(),
                            Icon::ArrowLeftRight,
                            session,
                            Forwards(self.target.clone()),
                            keys.label(Command::Forwards),
                        );
                    } else if tab.serial.is_some() {
                        add(
                            Command::SerialSettings.label(),
                            Icon::Usb,
                            session,
                            SerialEdit(self.target.clone()),
                            keys.label(Command::SerialSettings),
                        );
                    }
                }
                add(tr("New profile…"), Icon::Plus, session, NewProfile, "");
                add(tr("New SSH host…"), Icon::Plus, session, NewSsh, "");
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
                            if let Some(peer) = tab.pane.shared() {
                                peer.status()
                            } else if tab.embedded() {
                                tr("Temporary · russh")
                            } else if tab.resident {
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
                for p in settings.disabled.shells(&self.local) {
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
                    if self.items.is_empty() {
                        self.items.push(Item::new(
                            tr("Enable a shell in Settings"),
                            "",
                            Some(Icon::FileShell),
                            Some(Settings),
                        ));
                    }
                    return;
                }
                for (label, icon, action) in [
                    (tr("New profile…"), Icon::Plus, NewProfile),
                    (tr("Open folder…"), Icon::FolderOpen, OpenFolder(None)),
                    ("SSH", Icon::Globe, Show(Page::Ssh)),
                    (tr("Local Serial"), Icon::Usb, Show(Page::Serial)),
                ] {
                    self.items
                        .push(Item::new(label, "", Some(icon), Some(action)));
                }
            }
            Some(Page::Ssh) => {
                self.items.push(Item::new(
                    tr("Connect by address…"),
                    "",
                    Some(Icon::ArrowUpRight),
                    Some(Show(Page::QuickSsh)),
                ));
                for (index, host) in settings.disabled.hosts(&self.hosts) {
                    self.items.push(Item::new(
                        &host.spec.alias,
                        &host.endpoint,
                        Some(Icon::Globe),
                        Some(StartSsh(index)),
                    ));
                }
                self.items.push(Item::new(
                    tr("New SSH host…"),
                    "ssh.json",
                    Some(Icon::Plus),
                    Some(NewSsh),
                ));
            }
            Some(Page::Sessions) => {
                for tab in tabs.iter().filter(|tab| tab.embedded()) {
                    let mut item = Item::new(
                        tab.label(),
                        tr("Temporary · russh"),
                        Some(Icon::Globe),
                        Some(Select(tab.mark.name.clone())),
                    )
                    .group(tr("Running sessions"));
                    item.host_pid = Some(tab.mark.pid);
                    self.items.push(item);
                }
                for s in &self.sessions {
                    let (hint, action) = match s.status {
                        Status::Attached if tabs.iter().any(|t| t.mark.name == s.name) => {
                            (tr("Switch"), Some(Select(s.name.clone())))
                        }
                        Status::Attached => (
                            tr("Switch / view"),
                            s.host.as_ref().map(|h| {
                                super::dashboard::Open::local(&s.name, h.pid, &s.name, true)
                                    .action()
                            }),
                        ),
                        Status::Detached => (tr("Reconnect"), Some(Join(s.name.clone()))),
                        Status::Exited | Status::Unavailable => continue,
                    };
                    let profile = profile_name(&self.local, &s.command);
                    let (label, detail) = if let Some(link) = serial::from_command(&s.command) {
                        let current = tabs
                            .iter()
                            .find(|tab| tab.mark.name == s.name)
                            .and_then(|tab| tab.serial.as_ref())
                            .map(|draft| &draft.link)
                            .unwrap_or(&link);
                        (serial::title(current), hint.to_owned())
                    } else if s.auto_remove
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
                    if !matches!(item.action, Some(Access(_))) {
                        item.host_pid = s.host.as_ref().map(|host| host.pid);
                    }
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
                        let ssh = matches!(item.action, Some(Action::StartSsh(_)));
                        let label = ui
                            .text(&item.label)
                            .w(if ssh { Sizing::Fit } else { Sizing::FILL })
                            .truncate()
                            .text_size(FS_BODY);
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
                                .w(if ssh {
                                    Sizing::FILL
                                } else {
                                    Sizing::Percent(0.5)
                                })
                                .text_align(if ssh {
                                    cpui::Align::End
                                } else {
                                    cpui::Align::Start
                                })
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
            Action::Join(name) => StopTarget::Session {
                name: name.clone(),
                pid,
                attached: false,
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
        if let Some(scope) = &self.confirm_clear {
            let mut clear = enter;
            let mut cancel = false;
            kit::dialog_header(ui, t, tr("Clear history"), None);
            ui.column().w_fill().px(16.).py(8.).gap(5.).children(|ui| {
                if let Clear::Sidebar(Some(host)) = scope {
                    ui.text(format_args!(
                        "{} · {} / {}",
                        host.host.alias,
                        host.host.endpoint(),
                        host.service
                    ))
                    .w_fill()
                    .text_size(FS_BODY)
                    .text_color(t.text);
                } else {
                    ui.text("Local").text_size(FS_BODY).text_color(t.text);
                }
                ui.text(tr(
                    "Remove all launch history? Running sessions will not be affected.",
                ))
                .w_fill()
                .text_size(FS_LABEL)
                .text_color(t.muted);
            });
            kit::dialog_footer(ui, t, |ui| {
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false);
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
            if cancel || clear {
                ui.request_repaint();
                return self.finish_clear(clear && !cancel);
            }
            return None;
        }
        let mut action = None;
        let down = !composing && ui.take_key(Key::Down);
        let up = !composing && ui.take_key(Key::Up);
        let history_keys = page.has_history() && !composing && ui.window_focused();
        let plain_delete = ui.input().shortcuts.contains(&Shortcut::new(Key::Delete));
        let delete = history_keys && self.delete_pressed(ui);
        let browsing = self.launcher.as_ref().is_some_and(Launcher::nested);
        let can_pick_folder = page == Page::Local && self.folder.is_none() && !browsing;
        let tab = (history_keys || can_pick_folder && !composing && ui.window_focused())
            && !ctrl
            && !shift
            && ui.take_key(Key::Tab);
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
            .py(7.)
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
                kit::editors(ui, |ui| {
                    let search = ui
                        .text_input(&mut self.query)
                        .placeholder(if browsing {
                            tr("Search folders…")
                        } else {
                            page.placeholder()
                        })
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
                        if page == Page::Ssh && !item.meta.is_empty() {
                            ui.tooltip(&hit, format_args!("{}\n{}", item.label, item.meta));
                        }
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
                                if entry.serial.is_some() {
                                    tr("Configure port…")
                                } else {
                                    tr("Open with profile…")
                                },
                                "Tab",
                            ) || (picked && (tab || ctrl && enter))
                            {
                                action = Some(if let Some(link) = &entry.serial {
                                    Action::SerialRecipe(link.clone())
                                } else {
                                    Action::OpenWith(entry.directory.clone())
                                });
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
                        } else if can_pick_folder
                            && item.shell()
                            && (kit::chrome_button(
                                ui,
                                t,
                                Icon::FolderOpen,
                                tr("Choose a folder for this shell"),
                                "Tab / Ctrl+Enter",
                            ) || picked && (tab || ctrl && enter))
                        {
                            action = match &item.action {
                                Some(Action::Start(profile)) => {
                                    Some(Action::OpenFolder(Some(profile.clone())))
                                }
                                Some(Action::RemoteChoice(RemoteChoice::Shell(alias))) => {
                                    Some(Action::RemoteChoice(RemoteChoice::Browse(alias.clone())))
                                }
                                _ => None,
                            };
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
                        let serial = self
                            .visible
                            .get(self.selected)
                            .and_then(|&i| i.checked_sub(history_start))
                            .and_then(|i| self.entries.get(i))
                            .is_some_and(|entry| entry.serial.is_some());
                        hint(ui, "Tab", None, if serial { tr("Serial") } else { "Shell" });
                        hint(ui, "Del", None, tr("Remove"));
                    } else if can_pick_folder && selected.is_some_and(Item::shell) {
                        hint(ui, "Tab", Some(Icon::FolderOpen), tr("Choose folder"));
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
                if page == Page::Ssh {
                    let shift = ui.input().shift;
                    ui.text(if shift {
                        tr("Temporary · russh")
                    } else {
                        "Shift · russh"
                    })
                    .text_size(FS_LABEL)
                    .text_color(if shift { t.accent } else { t.muted });
                }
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
            self.confirm_clear = Some(Clear::List);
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

    fn serial(&mut self, ui: &mut Ui<'_>, t: &Tokens, catalog: &serial::Catalog) {
        let s = &mut self.serial.link;
        field(ui, t, tr("Device"), |ui| {
            if self.live_serial.is_some() {
                ui.text(&s.port).text_color(t.text);
                return;
            }
            kit::editors(ui, |ui| {
                ui.text_input(&mut s.port).w_fill().placeholder("COM1");
            });
            if !self.ports.is_empty() {
                let options: Vec<_> = self
                    .ports
                    .iter()
                    .map(|port| (port.as_str(), port.as_str()))
                    .collect();
                let mut selected = s.port.as_str();
                if kit::combobox(ui, &mut selected, &options, tr("Choose a device"), 138.) {
                    s.port = selected.to_owned();
                }
            }
        });
        Self::link_fields(ui, t, s);
        kit::hairline(ui, t);
        let mut kind = if s.mode.vt {
            serial::Kind::Term
        } else {
            serial::Kind::Raw
        };
        field(ui, t, tr("Mode"), |ui| {
            if kit::segmented(ui, t, &mut kind, tr("Mode"), true, |group| {
                group.item(serial::Kind::Term, "Term");
                group.item(serial::Kind::Raw, "RAW");
            }) {
                self.serial.switch(kind);
            }
        });
        if self.serial.link.mode.vt {
            ui.text(serial::description(serial::Mode::TERM))
                .w_fill()
                .text_size(FS_CAPTION)
                .text_color(t.muted);
        } else {
            Self::raw_fields(ui, t, &mut self.serial, catalog);
        }
    }

    pub(super) fn link_fields(ui: &mut Ui<'_>, t: &Tokens, s: &mut serial::Settings) {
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
    }

    pub(super) fn raw_fields(
        ui: &mut Ui<'_>,
        t: &Tokens,
        draft: &mut serial::Draft,
        catalog: &serial::Catalog,
    ) {
        field(ui, t, tr("RAW profile"), |ui| {
            let mut selected = draft.selected(catalog).unwrap_or(usize::MAX);
            if kit::combobox(ui, &mut selected, &catalog.0, tr("Custom"), Sizing::FILL) {
                draft.choose(&catalog.0[selected].1);
            }
        });
        let s = &mut draft.link;
        field(ui, t, tr("Input / Enter"), |ui| {
            kit::select(
                ui,
                &mut s.mode.input,
                &[
                    (Input::Direct, tr("Direct")),
                    (Input::Echo, tr("Local echo")),
                    (Input::Line, tr("Line editing")),
                ],
                Sizing::FILL,
            );
            kit::select(
                ui,
                &mut s.mode.enter,
                &[(Enter::Cr, "CR"), (Enter::Lf, "LF"), (Enter::CrLf, "CRLF")],
                90.,
            );
        });
        field(ui, t, tr("Output newline"), |ui| {
            let options = [
                Newline::Keep,
                Newline::CrInLf,
                Newline::LfInCr,
                Newline::CrLf,
                Newline::Lf,
                Newline::Cr,
                Newline::Strip,
            ]
            .map(|n| (n, serial::newline(n)));
            kit::select(ui, &mut s.mode.newline, &options, Sizing::FILL);
        });
        ui.text(serial::description(s.mode))
            .w_fill()
            .text_size(FS_CAPTION)
            .text_color(t.muted);
    }

    fn dialog(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        page: Page,
        current: Option<&Tab>,
        catalog: &serial::Catalog,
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
                    kit::select(ui,&mut self.embedded,&[(false,tr("Local OpenSSH")),(true,tr("Temporary · russh"))],Sizing::FILL);
                    ui.text(if self.embedded {tr("Built-in SSH is temporary and cannot detach.")} else {tr("ReConsole runs OpenSSH on this PC. The remote host only needs an SSH server.")})
                        .w_fill()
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
                Page::Serial => {
                    let available=ui.window_size().1-168.;
                    let content=if self.serial.link.mode.vt {270.}else{390.};
                    if available<content*ui.theme().text_scale.max(1.) {
                        ui.scroll().w_fill().h(available).children(|ui|ui.column().w_fill().gap(10.).pr(8.).children(|ui|self.serial(ui,t,catalog)));
                    }else{self.serial(ui,t,catalog);}
                }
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
                    if let Some(peer)=tab.pane.shared(){
                        ui.text(peer.status()).text_size(FS_LABEL).text_color(t.warn);
                        if let Some((target,name,pid))=peer.session(){
                            if let Some(target)=target{ui.text(format_args!("{} · {}",target.host.endpoint(),target.service)).w_fill().truncate().text_color(t.muted);}
                            ui.text(format_args!("{name} · PID {pid}")).w_fill().truncate().mono().text_size(FS_LABEL).text_color(t.muted);
                        }
                        ui.text(tr("Closing this view never stops the host. Input is exclusive; ask the active client to detach first.")).w_fill().text_size(FS_LABEL).text_color(t.muted);
                        return;
                    }
                    if let Some(client) = tab.pane.ssh() {
                        ui.text(&client.endpoint).w_fill().truncate().mono().text_color(t.muted);
                        ui.text(tr("Built-in SSH is temporary and cannot detach.")).w_fill().text_size(FS_LABEL).text_color(t.warn);
                        if page==Page::Details && kit::button(ui,t,tr("Port forwarding"),ButtonKind::Link,0.,Some(Icon::ArrowLeftRight),false){
                            action=Some(Action::Forwards(mark.name.clone()));
                        }
                        if page==Page::Terminate {ui.text(tr("Disconnecting closes all forwards.")).text_color(t.muted);}
                        return;
                    }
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
                    if self.has_embedded {
                        ui.text(tr("Built-in SSH connections and their forwards will close. Only ReConsole sessions can stay in the background.")).w_fill().text_size(FS_BODY).text_color(t.warn);
                    }
                    ui.text(if self.has_embedded {tr("End unmarked ReConsole sessions or keep them running?")}else{tr("Persistent sessions will keep running. End unmarked sessions or keep them all in the background?")})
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
                    if self.live_serial.is_some() {
                        tr("Apply")
                    } else {
                        tr("Connect the port")
                    },
                    ButtonKind::Primary,
                    88.,
                    None,
                    false,
                );
            }
            Page::Details | Page::Terminate if current.is_none() => {
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false);
            }
            Page::Details | Page::Terminate if current.is_some_and(Tab::shared) => {
                if let Some(tab) = current
                    && tab.pane.shared().is_some_and(|c| c.read_only())
                    && kit::button(
                        ui,
                        t,
                        tr("Connect when free"),
                        ButtonKind::Link,
                        0.,
                        Some(Icon::Keyboard),
                        false,
                    )
                {
                    action = Some(Action::Claim(tab.mark.name.clone()));
                }
                cancel = kit::button(ui, t, tr("Done"), ButtonKind::Ghost, 0., None, false);
                primary = kit::button(
                    ui,
                    t,
                    tr("Close connection"),
                    ButtonKind::Primary,
                    0.,
                    None,
                    false,
                );
            }
            Page::Details if current.is_some_and(Tab::embedded) => {
                secondary = kit::button(
                    ui,
                    t,
                    tr("Disconnect…"),
                    ButtonKind::Danger,
                    0.,
                    None,
                    false,
                );
                cancel = kit::button(ui, t, tr("Done"), ButtonKind::Primary, 80., None, false);
            }
            Page::Terminate if current.is_some_and(Tab::embedded) => {
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 80., None, false);
                danger = kit::button(
                    ui,
                    t,
                    tr("Disconnect"),
                    ButtonKind::DangerFill,
                    90.,
                    None,
                    false,
                );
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
                    if window && self.has_embedded {
                        tr("Keep hosted sessions")
                    } else if window {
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
                action = Some(if self.embedded {
                    Action::Embedded(Box::new(profiles::embedded_host(&self.query, &self.hosts)?))
                } else if let Some(host) = self
                    .hosts
                    .iter()
                    .find(|h| !h.imported && h.spec.alias.eq_ignore_ascii_case(self.query.trim()))
                {
                    Action::OpenSsh(host.openssh()?)
                } else {
                    Action::OpenSsh(profiles::ssh(&self.query)?)
                });
            }
            Page::Serial if primary => {
                self.serial.link.port.make_ascii_uppercase();
                self.serial.link.validate()?;
                action = Some(Action::ConnectSerial);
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
            self.populate(tabs, settings);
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
        if dismiss
            && self
                .sharing
                .as_mut()
                .is_some_and(sharing::Panel::cancel_confirmation)
        {
            dismiss = false;
            ui.request_repaint();
        }
        if dismiss && self.launcher.as_ref().is_some_and(Launcher::nested) {
            return Some(Action::RemoteChoice(RemoteChoice::Back));
        }
        if dismiss && page == Page::Forwards && self.forwards.cancel_remove() {
            dismiss = false;
            self.focus_search = true;
        } else if dismiss && self.confirm_stop.take().is_some() {
            dismiss = false;
            self.focus_search = true;
        } else if dismiss && let Some((parent, query, selected)) = self.parent.take() {
            self.begin(parent);
            self.query = query;
            self.selected = selected;
            self.populate(tabs, settings);
            ui.request_repaint();
            return None;
        } else if dismiss && self.confirm_clear.is_some() {
            self.finish_clear(false);
            ui.request_repaint();
            return None;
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
                    let title = match page {
                        Page::QuickSsh if self.embedded => tr("Built-in SSH · temporary"),
                        Page::Serial if self.live_serial.is_some() => tr("Serial link settings"),
                        _ => page.title(),
                    };
                    kit::dialog_header(ui, &t, title, None);
                    let target = tabs.iter().find(|tab| tab.mark.name == self.target);
                    match self.dialog(ui, &t, page, target, &settings.serials) {
                        Ok(Some(a)) => action = Some(a),
                        Ok(None) => {}
                        Err(e) => {
                            self.error = e.to_string();
                            ui.request_repaint();
                        }
                    }
                } else if let Some(panel) = &mut self.sharing {
                    ui.key(page, |ui| panel.ui(ui, &t, &self.sessions));
                } else if let Some(panel) = &mut self.inspector {
                    action = ui.key(page, |ui| panel.ui(ui, &t, &mut dismiss));
                } else if self.launcher.is_some() {
                    action = ui.key("host-launcher", |ui| self.remote_list(ui, &t, tabs));
                } else if page == Page::Forwards {
                    if let Some(client) = tabs
                        .iter()
                        .find(|tab| tab.mark.name == self.target)
                        .and_then(|tab| tab.pane.ssh())
                    {
                        action = ui.key(page, |ui| self.forward_list(ui, &t, client));
                    } else {
                        dismiss = true;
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
            Some(Action::Stop(StopTarget::Session { name, pid: 20, attached:false })) if name == "run-a"));
        assert!(palette.confirm_stop.is_none());
        palette.selected = 1;
        assert!(
            matches!(palette.delete_selected(&[], false), Some(Action::ForgetRecent(id)) if id == "launch")
        );
    }

    #[test]
    fn tab_on_a_filtered_shell_picks_its_directory_instead_of_launching_it() {
        struct Launcher {
            palette: Palette,
            settings: Settings,
            action: Option<Action>,
        }
        impl cpui::App for Launcher {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                if let Some(action) =
                    self.palette
                        .ui(ui, &[], &self.settings, &flyout::Flyout::default(), 32.)
                {
                    self.action = Some(action);
                }
            }
        }
        let mut launcher = Launcher {
            palette: Palette::default(),
            settings: Settings::default(),
            action: None,
        };
        let selected = profiles::custom("tools", "cmd.exe /d").unwrap();
        launcher.palette.local = [
            profiles::custom("regular", "cmd.exe").unwrap(),
            selected.clone(),
        ]
        .into();
        launcher.palette.show(Page::Local, &[], &launcher.settings);
        let mut ctx = cpui::Context::new(launcher.settings.skin.ui());
        let mut surface = cpui::Offscreen::new(800., 480., 1.).unwrap();
        ctx.frame(&mut surface, &mut launcher);
        ctx.input.text.push_str("tools");
        ctx.frame(&mut surface, &mut launcher);
        for ctrl in [false, true] {
            ctx.input.command = ctrl;
            ctx.input.push_key(if ctrl { Key::Enter } else { Key::Tab });
            ctx.frame(&mut surface, &mut launcher);
            assert!(
                matches!(launcher.action.take(),Some(Action::OpenFolder(Some(p))) if p==selected)
            );
        }
        ctx.input.command = false;
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut launcher);
        assert!(matches!(launcher.action,Some(Action::Start(p)) if p==selected));
    }

    #[test]
    fn hidden_shells_and_ssh_sources_keep_their_identity_after_filtering() {
        let mut settings = Settings::default();
        let mut palette = Palette::default();
        palette.local = [
            profiles::custom("cmd", "cmd.exe").unwrap(),
            profiles::custom("tools", "cmd.exe /d").unwrap(),
        ]
        .into();
        settings.disabled.shells.insert("cmd".into());
        let host = crate::ssh::Host {
            alias: "router".into(),
            hostname: "example.net".into(),
            ..Default::default()
        };
        palette.hosts = vec![
            profiles::SshHost::new(host.clone(), false),
            profiles::SshHost::new(host, true),
        ];
        settings.disabled.ssh.insert("router".into());
        let mut loaded: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(loaded.default_shell(&palette.local).unwrap().name, "tools");
        palette.show_folder("D:/work".into(), &[], &loaded);
        assert_eq!(palette.items.len(), 1);
        assert_eq!(palette.items[0].label, "tools");
        loaded.disabled.shells.insert("tools".into());
        assert!(loaded.default_shell(&palette.local).is_none());
        let listed = |p: &Palette| {
            p.items
                .iter()
                .filter_map(|item| match &item.action {
                    Some(Action::StartSsh(i)) => Some(*i),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        palette.show(Page::Ssh, &[], &loaded);
        assert_eq!(listed(&palette), [1]);
        loaded.disabled.ssh.clear();
        loaded.disabled.openssh.insert("router".into());
        palette.populate(&[], &loaded);
        assert_eq!(listed(&palette), [0]);
        loaded.disabled.ssh.insert("router".into());
        palette.populate(&[], &loaded);
        assert!(listed(&palette).is_empty());
        assert!(
            palette
                .items
                .iter()
                .any(|i| matches!(i.action, Some(Action::Show(Page::QuickSsh))))
        );
        assert!(
            palette
                .items
                .iter()
                .any(|i| matches!(i.action, Some(Action::NewSsh)))
        );
    }

    #[test]
    fn only_running_hosts_and_replayable_history_are_listed() {
        let settings = Settings::default();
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
            serial: None,
            directory: "work".into(),
            profile: "cmd".into(),
            command: "cmd /d".into(),
        }]);
        palette.begin(Page::Sessions);
        palette.populate(&[], &settings);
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
        palette.populate(&[], &settings);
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
