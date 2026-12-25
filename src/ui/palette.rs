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
    serial::{self, Flow, Mode, Parity},
    settings::{Bookmark, Settings},
};
use cpui::{IconName as Icon, Key, Place, Response, Sizing, Style, Theme, Ui};
use reconsole::{SessionInfo, Status};
use std::io;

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
    Local,
    Ssh,
    Temporary,
    Serial,
    Details,
    Terminate,
    CloseWindow,
    Forget,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Commands => tr("Command palette"),
            Self::Tabs => tr("Switch tab"),
            Self::Sessions => tr("ReConsole sessions"),
            Self::Local => tr("New local terminal"),
            Self::Ssh => "SSH · OpenSSH",
            Self::Temporary => tr("Quick SSH connection"),
            Self::Serial => tr("New serial terminal"),
            Self::Details => tr("Session details"),
            Self::Terminate => tr("Close tab?"),
            Self::CloseWindow => tr("Close window?"),
            Self::Forget => tr("Remove the exited session?"),
        }
    }

    /// Dialog pages use the confirm chrome; the others use the palette.
    fn dialog(self) -> bool {
        matches!(
            self,
            Self::Temporary
                | Self::Serial
                | Self::Details
                | Self::Terminate
                | Self::CloseWindow
                | Self::Forget
        )
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Commands => tr("Type a command…"),
            Self::Tabs => tr("Jump to a tab — its number or name"),
            Self::Sessions => tr("Search sessions…"),
            Self::Local => tr("Search terminals…"),
            Self::Ssh => tr("Search hosts…"),
            _ => tr("Search names or commands…"),
        }
    }

    /// `.pal-footer`: the key hints of a secondary page; the command root has none.
    fn footer(self) -> Vec<(&'static str, &'static str)> {
        match self {
            Self::Commands => Vec::new(),
            Self::Sessions | Self::Ssh => vec![("↑↓", tr("Select")), ("↵", tr("Connect"))],
            Self::Temporary => vec![("↵", tr("Connect"))],
            _ => vec![("↑↓", tr("Select")), ("↵", tr("Open"))],
        }
    }
}

#[derive(Clone)]
pub enum Action {
    Show(Page),
    Flyout,
    Settings,
    CloseTab(String),
    Default,
    Temporary,
    StartOnce(Profile),
    EndTemporary,
    DetachAll,
    Select(String),
    Split,
    Merge,
    Details(String),
    Detach(String),
    Join(String),
    Start(Profile),
    Find,
    Fullscreen,
    Zen,
    NewProfile,
    OpenFolder,
    ForgetFolder(std::path::PathBuf),
    ConnectSerial(Profile),
    Remove(String),
    Forget(String),
    Stop(Bookmark),
    Window,
    Close,
}

pub fn shortcut(command: Command, recent: &[String]) -> Option<Action> {
    use Action::*;
    Some(match command {
        Command::Palette => Show(Page::Commands),
        Command::Tabs => Show(Page::Tabs),
        Command::Sessions => Show(Page::Sessions),
        Command::Choose => Flyout,
        Command::OpenFolder => OpenFolder,
        Command::NewTab => Default,
        Command::Temporary => Temporary,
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
        Command::QuickSsh => Show(Page::Temporary),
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
    submitted: bool,
    target: String,
    pub ports: Vec<String>,
    pub serial: serial::Settings,
    pub local: Vec<Profile>,
    pub hosts: Vec<String>,
    pub sessions: Vec<SessionInfo>,
    error: String,
}

impl Palette {
    pub fn open(&self) -> bool {
        self.page.is_some()
    }

    pub fn show(&mut self, page: Page, tabs: &[Tab], settings: &Settings) {
        self.page = Some(page);
        self.query.clear();
        self.error.clear();
        self.selected = 0;
        if page == Page::Serial {
            self.serial = settings.serial.clone();
        }
        self.populate(tabs, &settings.keybindings);
    }

    pub fn close(&mut self) {
        self.page = None;
    }

    pub fn ports(&mut self, ports: Vec<String>) {
        self.ports = ports;
    }

    pub fn populate(&mut self, tabs: &[Tab], keys: &Keymap) {
        use Action::*;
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
                add(
                    tr("New local terminal"),
                    Icon::Terminal,
                    session,
                    Show(Page::Local),
                    "",
                );
                for (command, icon, group, action) in [
                    (Command::Choose, Icon::ChevronDown, session, Flyout),
                    (Command::OpenFolder, Icon::FolderOpen, session, OpenFolder),
                    (Command::NewTab, Icon::Plus, session, Default),
                    (Command::Temporary, Icon::Terminal, session, Temporary),
                    (Command::Ssh, Icon::Globe, session, Show(Page::Ssh)),
                    (
                        Command::QuickSsh,
                        Icon::ArrowUpRight,
                        session,
                        Show(Page::Temporary),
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
                            if tab.temporary() {
                                tr("Temporary session")
                            } else {
                                &tab.mark.name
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
                for p in &self.local {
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
                self.items.push(Item::new(
                    tr("New profile…"),
                    "",
                    Some(Icon::Plus),
                    Some(NewProfile),
                ));
            }
            Some(Page::Ssh) => {
                self.items.push(Item::new(
                    tr("Quick connect…"),
                    "user@host:port",
                    Some(Icon::Plus),
                    Some(Show(Page::Temporary)),
                ));
                for host in &self.hosts {
                    if let Ok(profile) = profiles::ssh(host) {
                        self.items.push(Item::new(
                            host,
                            "~/.ssh/config",
                            Some(Icon::Globe),
                            Some(Start(profile)),
                        ));
                    }
                }
            }
            Some(Page::Sessions) => {
                for s in &self.sessions {
                    let (hint, action) = if tabs.iter().any(|t| t.mark.name == s.name) {
                        (tr("Switch"), Some(Select(s.name.clone())))
                    } else {
                        match s.status {
                            Status::Detached => (tr("Reconnect"), Some(Join(s.name.clone()))),
                            Status::Attached => (tr("In use"), None),
                            Status::Unavailable => (tr("Unavailable"), None),
                            Status::Exited => (tr("Exited · remove"), Some(Remove(s.name.clone()))),
                        }
                    };
                    let exe = s
                        .command
                        .first()
                        .and_then(|c| std::path::Path::new(c).file_stem())
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    self.items.push(Item::new(
                        &s.name,
                        format!("{exe}   {hint}"),
                        Some(icon(&s.command)),
                        action,
                    ));
                }
            }
            _ => {}
        }
    }

    /// `.pal-row`: icon, index badge, label, key chip and the right-hand meta.
    fn row(ui: &mut Ui<'_>, t: &Tokens, item: &Item, picked: bool, key: &str) -> Response {
        let live = item.action.is_some();
        let (_, hit) = kit::interactive_keyed(ui, key, Style::row().w_fill().mx(4.), |ui, over| {
            let background = if picked {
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
                    label.text_color(if live { t.text } else { t.muted });
                    if let Some(kbd) = &item.kbd {
                        kit::kbd(ui, t, kbd, picked);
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

    fn list(&mut self, ui: &mut Ui<'_>, t: &Tokens, page: Page) -> Option<Action> {
        let mut action = None;
        let composing = !ui.input().preedit.is_empty();
        let down = !composing && ui.take_key(Key::Down);
        let up = !composing && ui.take_key(Key::Up);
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
                    if search.changed() {
                        self.selected = 0;
                    }
                    if search.submitted() && !composing {
                        self.submitted = true;
                    }
                });
            });
        kit::hairline(ui, t);
        let query = self.query.trim().to_lowercase();
        let visible: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                query
                    .split_whitespace()
                    .all(|term| item.search.contains(term))
            })
            .map(|(index, _)| index)
            .collect();
        let count = visible.len();
        if count != 0 {
            self.selected = if up {
                (self.selected + count - 1) % count
            } else {
                (self.selected + usize::from(down)) % count
            };
        }
        let submitted = std::mem::take(&mut self.submitted);
        let height = (ui.window_size().1 * 0.52)
            .min(420.)
            .min((count.max(1) as f32 * (ui.theme().row_height + 2.) + 8.).max(44.));
        ui.scroll().w_fill().h(height).py(4.).children(|ui| {
            if count == 0 {
                ui.column().w_fill().py(16.).center().children(|ui| {
                    ui.text(tr("No matches"))
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                });
                return;
            }
            let mut group: Option<&str> = None;
            for (row, index) in visible.iter().enumerate() {
                let item = &self.items[*index];
                if item.group.is_some() && item.group != group {
                    group = item.group;
                    ui.column().px(12.).pt(8.).pb(4.).children(|ui| {
                        kit::group_title(ui, group.unwrap_or_default(), t.faint);
                    });
                }
                let picked = self.selected == row;
                let hit = Self::row(ui, t, item, picked, &index.to_string());
                if picked && (down || up) {
                    ui.scroll_into_view(&hit);
                }
                if hit.clicked() || (picked && submitted) {
                    action = item.action.clone();
                }
            }
        });
        if page == Page::Local {
            kit::hairline(ui, t);
            ui.row()
                .w_fill()
                .items_center()
                .gap(6.)
                .px(12.)
                .py(8.)
                .children(|ui| {
                    if kit::button(
                        ui,
                        t,
                        "SSH",
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::Globe),
                        false,
                    ) {
                        action = Some(Action::Show(Page::Ssh));
                    }
                    if kit::button(
                        ui,
                        t,
                        tr("Serial"),
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::Usb),
                        false,
                    ) {
                        action = Some(Action::Show(Page::Serial));
                    }
                    ui.spacer();
                    if kit::button(
                        ui,
                        t,
                        tr("Open folder…"),
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::FolderOpen),
                        false,
                    ) {
                        action = Some(Action::OpenFolder);
                    }
                });
        } else if page == Page::Sessions {
            kit::hairline(ui, t);
            ui.row()
                .w_fill()
                .items_center()
                .px(12.)
                .py(8.)
                .children(|ui| {
                    if kit::button(
                        ui,
                        t,
                        tr("Refresh"),
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::Refresh),
                        false,
                    ) {
                        action = Some(Action::Show(page));
                    }
                });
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
                Page::Temporary => {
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
                    if tab.temporary() {
                        ui.text(tr("Temporary · no auto-restore"))
                            .text_size(FS_LABEL)
                            .text_color(t.warn);
                    }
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
                    ui.text(tr("Regular sessions will detach. Temporary sessions won’t reopen automatically. End them now?"))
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
                Page::Forget => {
                    ui.text(&self.target).font(CHROME_MONO).text_color(t.text);
                    ui.text(tr("Deletes the registry record and its credentials. Only a session confirmed exited can be removed."))
                        .text_size(FS_BODY)
                        .w_fill()
                        .line_height(20.)
                        .text_color(t.text);
                }
                _ => {}
            });
        if !self.error.is_empty() {
            ui.column().w_fill().px(20.).pb(12.).children(|ui| {
                ui.text(&self.error).text_size(FS_LABEL).text_color(t.bad);
            });
        }
        kit::dialog_footer(ui, t, |ui| match page {
            Page::Temporary => {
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
                        tr("End temporary sessions")
                    } else {
                        tr("Abort")
                    },
                    ButtonKind::DangerFill,
                    0.,
                    None,
                    false,
                );
            }
            Page::Forget => {
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false);
                danger = kit::button(
                    ui,
                    t,
                    tr("Confirm removal"),
                    ButtonKind::DangerFill,
                    88.,
                    None,
                    false,
                );
            }
            _ => {}
        });
        match page {
            Page::Temporary if primary => {
                action = Some(Action::StartOnce(profiles::ssh(&self.query)?));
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
                action = current.map(|tab| Action::Stop(tab.mark.clone()));
            }
            Page::CloseWindow if primary => action = Some(Action::DetachAll),
            Page::CloseWindow if danger => action = Some(Action::EndTemporary),
            Page::Forget if danger => action = Some(Action::Forget(self.target.clone())),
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

    pub fn ui(&mut self, ui: &mut Ui<'_>, tabs: &[Tab], settings: &Settings) -> Option<Action> {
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
        let (w, h) = ui.window_size();
        let dialog = page.dialog();
        let panel_w = if dialog {
            (w - 48.).min(460. * ui.theme().text_scale.max(1.))
        } else {
            (w - 32.).min(560.)
        };
        let place = if dialog {
            Place::Center
        } else {
            Place::At(((w - panel_w) / 2.).max(0.), (h * 0.10).round())
        };
        let mut action = None;
        let mut dismiss = ui.take_key(Key::Escape);
        // `.pal-overlay` / `.cf-overlay`: the scrim; a press outside dismisses.
        // A float layer is a widget of its own, so it needs no hit area inside.
        let (_, scrim) = ui
            .overlay(Place::Fill)
            .bg(t.scrim)
            .children_with_response(|_| {});
        if scrim.clicked() {
            dismiss = true;
        }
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
                    action = self.list(ui, &t, page);
                    let footer = page.footer();
                    if !footer.is_empty() {
                        kit::hairline(ui, &t);
                        ui.row()
                            .w_fill()
                            .items_center()
                            .gap(18.)
                            .px(12.)
                            .pt(6.)
                            .pb(7.)
                            .rounded_b(t.radius_sm)
                            .children(|ui| {
                                for (key, label) in footer {
                                    ui.row().items_center().gap(5.).children(|ui| {
                                        ui.text(key).text_size(FS_LABEL).text_color(t.muted);
                                        ui.text(label).text_size(FS_CAPTION).text_color(t.muted);
                                    });
                                }
                            });
                    }
                }
            });
        if dismiss {
            self.close();
            return None;
        }
        action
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
