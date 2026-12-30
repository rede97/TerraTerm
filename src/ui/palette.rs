// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm command palette (`src/ui/kit/palette.css`) and its dialogs
//! (`src/ui/kit/confirm.css`), drawn as opaque CPUI overlays.
mod dialog;
pub(super) mod flyout;
mod forwards;
mod hosts;
mod inspect;
mod items;
mod launcher;
mod profile;
mod remote_history;
mod sessions;
use super::dashboard::{self, hosts::Board};
use launcher::Launcher;
use remote_history::History;

use super::{
    Catalog, SPLIT_PANES, Tab,
    action::{Action, RemoteChoice},
    choice,
    kit::{self, ButtonKind, white},
    pane::render::{CHROME_MONO, TAB_FONT},
    serial_editor,
    session::{Identity, Kind, Session},
    theme::{FS_BODY, FS_CAPTION, FS_LABEL, Tokens, WEIGHT_TITLE, WEIGHT_UI},
};
use crate::{
    i18n::tr,
    keymap::Command,
    profiles,
    recent::{Entry, folder_name, profile_name},
    remote::RecentKind,
    serial,
    settings::{Bookmark, Settings},
    workspace::StopTarget,
};
use cpui::{IconName as Icon, Key, Place, Response, Shortcut, Sizing, Style, Ui};
use reconsole::Status;
use std::{io, path::PathBuf, rc::Rc};

pub(super) fn icon(command: &[String]) -> Icon {
    if serial::from_command(command).is_some() {
        return Icon::Usb;
    }
    if profiles::openssh_host(command).is_some() {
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
    SessionActions,
    Inspect,
    Recent,
    RemoteHosts,
    HostActions,
    HostSessions,
    RemoteHistory,
    Local,
    Ssh,
    QuickSsh,
    Forwards,
    Serial,
    Terminate,
    CloseWindow,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Commands => tr("Command palette"),
            Self::Tabs => tr("Switch tab"),
            Self::Sessions => tr("ReConsole sessions"),
            Self::SessionActions => tr("Session actions"),
            Self::Inspect => tr("Session details"),
            Self::Recent => tr("Recent launches"),
            Self::RemoteHosts => tr("Remote hosts"),
            Self::HostActions => tr("Remote host actions"),
            Self::HostSessions => tr("Remote sessions"),
            Self::RemoteHistory => tr("Launch history"),
            Self::Local => tr("New local terminal"),
            Self::Ssh => tr("Local OpenSSH"),
            Self::QuickSsh => tr("Connect with local OpenSSH"),
            Self::Forwards => tr("Port forwarding"),
            Self::Serial => tr("New local serial terminal"),
            Self::Terminate => tr("Close tab?"),
            Self::CloseWindow => tr("Close window?"),
        }
    }

    /// Dialog pages use the confirm chrome; the others use the palette.
    fn dialog(self) -> bool {
        matches!(
            self,
            Self::QuickSsh | Self::Serial | Self::Terminate | Self::CloseWindow
        )
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Commands => tr("Type a command…"),
            Self::Tabs => tr("Jump to a tab — its number or name"),
            Self::Sessions => tr("Search running sessions…"),
            Self::Recent | Self::RemoteHistory => tr("Search launch history…"),
            Self::RemoteHosts => tr("Search remote hosts…"),
            Self::HostActions => tr("Search host actions…"),
            Self::SessionActions => tr("Search session actions…"),
            Self::HostSessions => tr("Search remote sessions…"),
            Self::Local => tr("Search terminals…"),
            Self::Ssh => tr("Search hosts…"),
            _ => tr("Search names or commands…"),
        }
    }
}

#[derive(Clone, Copy)]
enum SessionRow {
    Local(usize),
    Embedded(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Title(&'static str),
    History(usize),
}

enum LaunchRow {
    Local(usize, RecentKind),
    Remote(String, RecentKind),
}

struct Item {
    label: String,
    meta: String,
    icon: Option<Icon>,
    badge: Option<String>,
    kbd: Option<String>,
    group: Option<Group>,
    mono: bool,
    search: String,
    host_pid: Option<u32>,
    session: Option<SessionRow>,
    action: Option<Action>,
    launch: Option<LaunchRow>,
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
            session: None,
            action,
            launch: None,
        }
    }

    fn selectable(&self) -> bool {
        self.action.is_some() || self.launch.is_some()
    }

    fn local_entry<'a>(&self, entries: &'a [Entry]) -> Option<&'a Entry> {
        match self.launch {
            Some(LaunchRow::Local(index, _)) => entries.get(index),
            _ => None,
        }
    }

    fn history_kind(&self) -> Option<RecentKind> {
        match self.launch.as_ref()? {
            LaunchRow::Local(_, kind) | LaunchRow::Remote(_, kind) => Some(*kind),
        }
    }

    fn shell(&self) -> bool {
        matches!(
            self.action,
            Some(Action::Start(_) | Action::RemoteChoice(RemoteChoice::Shell(_)))
        )
    }

    fn group(mut self, group: &'static str) -> Self {
        self.group = Some(Group::Title(group));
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

    fn launch((index, entry): (usize, &Entry)) -> Self {
        let (location, kind) = match &entry.serial {
            Some(link) => (link.port.as_str().into(), RecentKind::Serial),
            None => (entry.directory.to_string_lossy(), RecentKind::Shell),
        };
        let mut item = Self::new(&entry.profile, location, None, None);
        item.launch = Some(LaunchRow::Local(index, kind));
        item.search.push(' ');
        item.search.push_str(&entry.command.to_lowercase());
        item
    }

    // Both snapshots are newest first. Rank each location by its first launch,
    // keeping ties stable and retaining the original index or opaque remote ID.
    fn append_history(items: &mut Vec<Self>, rows: impl Iterator<Item = Self>) {
        items.extend(rows);
        let mut first = std::collections::HashMap::new();
        for (index, item) in items.iter_mut().enumerate() {
            let key = (
                item.history_kind() == Some(RecentKind::Serial),
                item.meta.as_str(),
            );
            item.group = Some(Group::History(*first.entry(key).or_insert(index)));
        }
        if first.len() < items.len() {
            items.sort_by_key(|item| item.group);
        }
    }

    fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

enum Pick {
    Replay,
    Choose,
    Remove,
}

impl Item {
    fn history_heading(&self, ui: &mut Ui<'_>, t: &Tokens, kind: RecentKind) {
        let icon = if kind == RecentKind::Serial {
            Icon::Usb
        } else {
            Icon::Folder
        };
        let height = Palette::row_height(ui);
        let location = if self.meta.is_empty() {
            tr("Not reported")
        } else {
            &self.meta
        };
        let (_, heading) = ui
            .row()
            .w_fill()
            .h(height)
            .px(14.)
            .gap(8.)
            .items_center()
            .children_with_response(|ui| {
                ui.icon(icon).size(16.).text_color(t.muted);
                ui.text(location)
                    .w_fill()
                    .truncate()
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.text);
            });
        ui.tooltip(&heading, location);
    }

    fn history_row(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        alternative: Option<&str>,
        selected: bool,
    ) -> Option<Pick> {
        use kit::IconButton;
        let height = Palette::row_height(ui);
        ui.row()
            .w_fill()
            .ml(30.)
            .mr(6.)
            .gap(3.)
            .px(2.)
            .items_center()
            .rounded(t.radius_ctrl)
            .bg(choice::background(t, false, selected, false))
            .hover(|s| s.bg(choice::background(t, false, selected, true)))
            .children(|ui| {
                let (_, body) =
                    kit::interactive_keyed(ui, "history", Style::row().w_fill(), |ui, _| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .pl(6.)
                            .gap(8.)
                            .h(height)
                            .children(|ui| {
                                ui.icon(Icon::History).size(15.).text_color(t.muted);
                                ui.text(&self.label)
                                    .w_fill()
                                    .truncate()
                                    .text_size(FS_BODY)
                                    .text_color(t.text);
                            });
                    });
                ui.tooltip(&body, format_args!("{}\n{}", self.label, self.meta));
                let choose = alternative.is_some_and(|tip| {
                    kit::icon_button(
                        ui,
                        t,
                        Icon::ChevronRight,
                        IconButton::Tool(false),
                        tip,
                        false,
                    )
                    .clicked()
                });
                let remove = kit::icon_button(
                    ui,
                    t,
                    Icon::Close,
                    IconButton::Remove,
                    tr("Remove from history"),
                    false,
                )
                .clicked();
                if remove {
                    Some(Pick::Remove)
                } else if choose {
                    Some(Pick::Choose)
                } else {
                    body.clicked().then_some(Pick::Replay)
                }
            })
    }
}

#[derive(Default)]
enum Surface {
    #[default]
    Closed,
    Page(Page),
    Remote(Box<Launcher>),
    RemoteHistory(Box<History>),
    SessionActions(sessions::Menu),
    Inspect(inspect::Inspector),
    Forwards(forwards::State),
    Serial(Box<serial_editor::Editor>),
    QuickSsh(bool),
}

impl Surface {
    fn page(&self) -> Option<Page> {
        Some(match self {
            Self::Closed => return None,
            Self::Page(page) => *page,
            Self::Remote(_) => Page::Local,
            Self::RemoteHistory(_) => Page::RemoteHistory,
            Self::SessionActions(_) => Page::SessionActions,
            Self::Inspect(_) => Page::Inspect,
            Self::Forwards(_) => Page::Forwards,
            Self::Serial(_) => Page::Serial,
            Self::QuickSsh(_) => Page::QuickSsh,
        })
    }
}

#[derive(Default)]
pub struct Palette {
    surface: Surface,
    items: Vec<Item>,
    query: String,
    selected: usize,
    visible: Vec<usize>,
    focus_search: bool,
    confirm_clear: bool,
    confirm_stop: Option<StopTarget>,
    delete_held: bool,
    parent: Option<Box<Palette>>,
    folder: Option<PathBuf>,
    host_label: Option<Box<crate::remote::pins::Pin>>,
    target: Option<u32>,
    error: String,
}

impl Palette {
    pub fn open(&self) -> bool {
        !matches!(self.surface, Surface::Closed)
    }

    fn begin(&mut self, surface: Surface) {
        self.focus_search = surface.page().is_some_and(|p| !p.dialog());
        self.surface = surface;
        self.items.clear();
        self.visible.clear();
        self.confirm_stop = None;
        self.parent = None;
        self.folder = None;
        self.host_label = None;
        self.confirm_clear = false;
        self.query.clear();
        self.error.clear();
        self.selected = 0;
    }

    pub fn show(&mut self, page: Page, tabs: &[Tab], settings: &Settings, catalog: &Catalog) {
        if page == Page::Serial {
            let link = settings
                .serials
                .for_device(&settings.serial_profile, String::new())
                .unwrap_or_else(|_| serial::Settings {
                    port: String::new(),
                    mode: serial::Mode::LOG,
                    ..Default::default()
                });
            self.edit_serial(settings.serials.draft(&settings.serial_profile, link), None);
            return;
        }
        self.begin(if page == Page::Forwards {
            Surface::Forwards(Default::default())
        } else {
            Surface::Page(page)
        });
        self.populate(tabs, settings, catalog);
    }

    pub fn quick_ssh(&mut self, embedded: bool) {
        self.begin(Surface::QuickSsh(embedded));
    }

    pub fn edit_serial(&mut self, draft: serial::Draft, live: Option<Bookmark>) {
        self.begin(Surface::Serial(Box::new(serial_editor::Editor {
            draft,
            live,
        })));
    }

    pub fn show_folder(
        &mut self,
        folder: PathBuf,
        tabs: &[Tab],
        settings: &Settings,
        catalog: &Catalog,
    ) {
        let parent =
            (self.surface.page() == Some(Page::Recent)).then(|| Box::new(std::mem::take(self)));
        self.begin(Surface::Page(Page::Local));
        self.parent = parent;
        self.folder = Some(folder);
        self.populate(tabs, settings, catalog);
    }

    // Keep only drill-downs, not a stack of unrelated shortcut switches.
    // Moving the picker preserves its identity, search and selection without
    // copying rows or starting a second monitor for the same host.
    pub(in crate::ui) fn take_parent(&mut self, action: &Action) -> Option<Box<Self>> {
        use super::action::HostCommand::*;
        let page = self.surface.page()?;
        if page == Page::Inspect && matches!(action, Action::Inspect(..)) {
            return self.parent.take();
        }
        let child = match action {
            Action::Host(_, Configure | History | Sessions | NewSession) => {
                matches!(page, Page::RemoteHosts)
                    || page == Page::HostActions && !matches!(action, Action::Host(_, Configure))
                    || page == Page::HostSessions
                        && matches!(action, Action::Host(_, NewSession | History))
            }
            Action::NewRemote(_, Some(_)) => page == Page::RemoteHistory,
            Action::SessionActions(_) => {
                matches!(page, Page::Tabs | Page::Sessions | Page::HostSessions)
            }
            Action::Inspect(..) => matches!(
                page,
                Page::Sessions | Page::HostSessions | Page::SessionActions
            ),
            Action::Forwards(_) => page == Page::SessionActions,
            _ => false,
        };
        child.then(|| Box::new(std::mem::take(self)))
    }

    pub(in crate::ui) fn return_to(&mut self, parent: Box<Self>) {
        self.parent = Some(parent);
    }

    pub fn can_switch(&self) -> bool {
        !self.confirm_clear
            && !matches!(self.surface, Surface::Inspect(_))
            && self.surface.page().is_none_or(|page| !page.dialog())
    }

    pub(in crate::ui) fn inspect(
        &mut self,
        ui: &Ui<'_>,
        runtime: &reconsole::Runtime,
        client: &crate::remote::Client,
        instance: &str,
        tabs: &[Tab],
        session: Rc<Session>,
        confirm: bool,
    ) {
        let tab = session
            .pane
            .and_then(|id| tabs.iter().find(|tab| tab.pane.id() == id));
        let menu = sessions::Menu::new(session, instance, tab);
        self.begin(Surface::Inspect(inspect::Inspector::new(
            ui, runtime, client, menu, confirm,
        )));
    }

    fn finish_clear(&mut self, confirmed: bool) -> Option<Action> {
        self.confirm_clear = false;
        self.focus_search = true;
        if !confirmed {
            return None;
        }
        if let Surface::RemoteHistory(history) = &mut self.surface {
            history.edit(crate::remote::catalog::Edit::Clear, &mut self.items);
            return None;
        }
        Some(Action::ClearRecent)
    }

    pub fn showing_sessions(&self) -> bool {
        self.surface.page() == Some(Page::Sessions)
    }

    pub fn close(&mut self) {
        self.begin(Surface::Closed);
    }

    fn current_index(&self, tabs: &[Tab]) -> Option<usize> {
        let id = self.target?;
        tabs.iter().position(|tab| tab.pane.id() == id)
    }

    fn current<'a>(&self, tabs: &'a [Tab]) -> Option<&'a Tab> {
        self.current_index(tabs).map(|i| &tabs[i])
    }

    // The viewport and the actual row must agree at every text scale. Even a
    // few pixels of overflow make arrow navigation scroll an otherwise full list.
    fn row_height(ui: &Ui<'_>) -> f32 {
        ui.theme().row_height + 4.
    }

    /// `.pal-row`: icon, index badge, label, key chip and the right-hand meta.
    fn row(ui: &mut Ui<'_>, t: &Tokens, item: &Item, picked: bool, armed: bool) -> Response {
        let live = item.selectable();
        let danger = matches!(item.action, Some(Action::Inspect(_, true)));
        let height = Self::row_height(ui);
        let (_, hit) =
            kit::interactive_keyed(ui, &item.label, Style::row().w_fill().mx(4.), |ui, over| {
                let background = choice::background(t, armed, picked, over);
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
                    .h(height)
                    .children(|ui| {
                        if let Some(icon) = item.icon {
                            ui.icon(icon).size(15.).text_color(if danger {
                                t.bad
                            } else if picked && live {
                                t.text
                            } else {
                                t.muted
                            });
                        }
                        if let Some(badge) = &item.badge {
                            kit::badge(ui, t, badge, picked);
                        }
                        if matches!(item.action, Some(Action::StartSsh(_))) {
                            choice::launch_text(
                                ui,
                                t,
                                &item.label,
                                &item.meta,
                                choice::RowStyle::Palette(picked),
                            );
                            return;
                        }
                        let label = ui.text(&item.label).w_fill().truncate().text_size(FS_BODY);
                        let label = if item.mono {
                            label.font(CHROME_MONO)
                        } else {
                            label.font_weight(WEIGHT_UI)
                        };
                        label.text_color(if armed {
                            white(1.)
                        } else if danger {
                            t.bad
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
                                .text_color(if picked { t.text.alpha(0.75) } else { t.muted });
                        }
                    });
            });
        hit
    }

    fn search(&mut self, ui: &mut Ui<'_>, t: &Tokens, page: Page, browsing: bool) -> bool {
        let mut scroll = std::mem::take(&mut self.focus_search);
        ui.row()
            .w_fill()
            .items_center()
            .px(12.)
            .py(7.)
            .children(|ui| {
                if page == Page::Commands {
                    ui.text(">")
                        .font(CHROME_MONO)
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .mr(8.)
                        .text_color(t.accent);
                }
                kit::editors_on(ui, t.well, |ui| {
                    let search = ui
                        .text_input(&mut self.query)
                        .placeholder(if browsing {
                            tr("Search folders or enter a path…")
                        } else {
                            page.placeholder()
                        })
                        .autofocus()
                        .w_fill()
                        .response();
                    if scroll {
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
        scroll
    }

    fn filter(&mut self, jumping: bool) -> usize {
        self.visible.clear();
        if jumping {
            return 0;
        }
        let query = self.query.trim().to_lowercase();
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
        groups
    }

    fn navigate(&mut self, up: bool, down: bool) {
        let count = self.visible.len();
        choice::advance(&mut self.selected, count, up, down);
        for step in 0..count {
            if step != 0 {
                choice::advance(&mut self.selected, count, up, !up);
            }
            if self.items[self.visible[self.selected]].selectable() {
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

    fn delete_selected(&mut self, tabs: &[Tab]) -> Option<Action> {
        let item = &self.items[*self.visible.get(self.selected)?];
        let action = item.action.as_ref()?;
        let pid = item.host_pid?;
        let target = match action {
            Action::Access(open) => open.detached_target()?,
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

    fn list(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        page: Page,
        tabs: &[Tab],
        catalog: Option<&Catalog>,
    ) -> Option<Action> {
        let sessions = page == Page::Sessions;
        let history_page = matches!(page, Page::Recent | Page::RemoteHistory);
        let refreshable = sessions || history_page;
        let details = matches!(page, Page::Sessions | Page::Tabs | Page::SessionActions)
            && ui.input().preedit.is_empty()
            && ui.take_key(Key::F2);
        if details && let Surface::SessionActions(menu) = &self.surface {
            return Some(Action::Inspect(menu.session.clone(), false));
        }
        let composing = !ui.input().preedit.is_empty();
        let ctrl = ui.input().command;
        let shift = ui.input().shift;
        let enter = !composing && ui.take_key(Key::Enter);
        if self.confirm_clear {
            let mut clear = enter;
            let mut cancel = false;
            kit::dialog_header(ui, t, tr("Clear history"), None);
            ui.column().w_fill().px(16.).py(8.).gap(5.).children(|ui| {
                if !matches!(self.surface, Surface::RemoteHistory(_)) {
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
                let (dismiss, confirmed) = kit::confirm_actions(
                    ui,
                    t,
                    tr("Cancel"),
                    tr("Confirm clear"),
                    ButtonKind::DangerFill,
                    88.,
                    false,
                );
                cancel = dismiss;
                clear |= confirmed;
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
        let has_entries = history_page && !self.items.is_empty();
        let keyboard = !composing && ui.window_focused();
        let plain_delete = ui.input().shortcuts.contains(&Shortcut::new(Key::Delete));
        let delete = refreshable && keyboard && self.delete_pressed(ui);
        let remote = match &self.surface {
            Surface::Remote(launcher) => Some(launcher.as_ref()),
            _ => None,
        };
        let browsing = remote.is_some_and(Launcher::browsing);
        let saved = remote.map_or(0, Launcher::editable_count);
        let edit = saved != 0 && !composing && ui.take_key(Key::F2);
        let can_pick_folder = page == Page::Local && self.folder.is_none() && !browsing;
        let tab = (history_page || can_pick_folder)
            && keyboard
            && !ctrl
            && !shift
            && ui.take_key(Key::Tab);
        let mut clear = has_entries && delete && ctrl && shift;
        if up || down || !keyboard || ui.input().pressed || delete && !plain_delete {
            self.confirm_stop = None;
        }
        let mut refresh = !composing && refreshable && ui.take_key(Key::F5);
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
        scroll |= self.search(ui, t, page, browsing);
        let jump = match &self.surface {
            Surface::Remote(launcher) => launcher.jump(&self.query),
            _ => None,
        };
        let groups = self.filter(jump.is_some());
        self.navigate(up, down);
        let mut history_pick = None;
        let count = self.visible.len();
        let content = if sessions {
            if delete && plain_delete && !ctrl && !shift && !up && !down {
                action = self.delete_selected(tabs);
            }
            let header = ui
                .column()
                .w_fill()
                .px(8.)
                .children(|ui| dashboard::session_header(ui, t, self.items.len(), None));
            action = action.or(header);
            dashboard::timeline_height(ui, count)
        } else if history_page {
            (count + groups) as f32 * Self::row_height(ui)
        } else {
            count as f32 * Self::row_height(ui) + groups as f32 * 30.
        } + 10.;
        let height = (ui.window_size().1 * 0.58).min(420.).min(content.max(52.));
        ui.scroll().w_fill().h(height).py(4.).children(|ui| {
            if let Some(path) = jump {
                let item = Item::new(
                    tr("Go to folder"),
                    &path,
                    Some(Icon::FolderOpen),
                    Some(Action::RemoteChoice(RemoteChoice::Enter(path.clone()))),
                );
                if Self::row(ui, t, &item, true, false).clicked() || enter {
                    action = item.action;
                }
                return;
            }
            if count == 0 {
                ui.column().w_fill().py(16.).center().children(|ui| {
                    ui.text(match page {
                        Page::Sessions if self.items.is_empty() => tr("No running sessions"),
                        Page::Recent if !has_entries => tr("No recent local launches"),
                        Page::RemoteHistory if !has_entries => tr("No recent launches"),
                        _ => tr("No matches"),
                    })
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                });
                return;
            }
            let mut group = None;
            for (row, &index) in self.visible.iter().enumerate() {
                let item = &self.items[index];
                let heading = item.group.is_some() && item.group != group;
                group = item.group;
                if heading && let Some(Group::Title(title)) = group {
                    ui.column().px(12.).pt(8.).pb(4.).children(|ui| {
                        kit::group_title(ui, title, t.faint);
                    });
                }
                let picked = self.selected == row && item.selectable();
                let local = catalog.and_then(|c| item.local_entry(&c.entries));
                let id = match &item.launch {
                    Some(LaunchRow::Remote(id, _)) => Some(id),
                    _ => local.map(|e| &e.id),
                };
                ui.key((index, id, item.host_pid), |ui| {
                    let armed = picked && self.confirm_stop.is_some();
                    let alternate = picked && (tab || ctrl && enter);
                    if let Some(kind) = item.history_kind() {
                        let tip = match kind {
                            RecentKind::Serial if local.is_some() => Some(tr("Configure port…")),
                            RecentKind::ReplayOnly => None,
                            _ => Some(tr("Open with profile…")),
                        };
                        // Reveal the path with its first matching child, including
                        // when filtering hides the group's most recent launch.
                        let (click, hit) = ui.column().w_fill().children_with_response(|ui| {
                            if heading {
                                item.history_heading(ui, t, kind);
                            }
                            item.history_row(ui, t, tip, picked)
                        });
                        if picked && scroll {
                            ui.scroll_into_view(&hit);
                        }
                        let pick = if delete {
                            (picked && !clear && (plain_delete || ctrl) && !up && !down)
                                .then_some(Pick::Remove)
                        } else if alternate {
                            tip.map(|_| Pick::Choose)
                        } else if picked && enter {
                            Some(Pick::Replay)
                        } else {
                            click
                        };
                        if let Some(pick) = pick {
                            if let Some(entry) = local {
                                action = Some(match pick {
                                    Pick::Replay => Action::Replay(entry.id.clone()),
                                    Pick::Choose => Action::choose_recent(entry),
                                    Pick::Remove => {
                                        self.focus_search = true;
                                        Action::ForgetRecent(entry.id.clone())
                                    }
                                });
                            } else {
                                history_pick = Some((index, pick));
                            }
                        }
                        return;
                    }
                    if !armed && let (Some(source), Some(catalog)) = (item.session, catalog) {
                        let key = if picked && !delete {
                            if details {
                                Some(dashboard::Pick::Info)
                            } else if enter {
                                Some(dashboard::Pick::Open)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let (hit, choice) = match source {
                            SessionRow::Local(n) => {
                                let Some(session) =
                                    catalog.sessions.get(n).filter(|s| s.host.is_some())
                                else {
                                    return;
                                };
                                dashboard::local_row(
                                    ui,
                                    t,
                                    session,
                                    tabs,
                                    catalog,
                                    picked,
                                    row == 0,
                                    row + 1 == count,
                                    key,
                                )
                            }
                            SessionRow::Embedded(id) => {
                                let Some(tab) = tabs.iter().find(|tab| tab.pane.id() == id) else {
                                    return;
                                };
                                dashboard::embedded_row(
                                    ui,
                                    t,
                                    tab,
                                    picked,
                                    row == 0,
                                    row + 1 == count,
                                    key,
                                )
                            }
                        };
                        if picked && scroll {
                            ui.scroll_into_view(&hit);
                        }
                        if !delete && choice.is_some() {
                            action = choice;
                        }
                        return;
                    }
                    ui.row().w_fill().pr(4.).items_center().children(|ui| {
                        let hit = Self::row(ui, t, item, picked, armed);
                        if page == Page::Ssh && !item.meta.is_empty() {
                            ui.tooltip(&hit, format_args!("{}\n{}", item.label, item.meta));
                        }
                        if picked && scroll {
                            ui.scroll_into_view(&hit);
                        }
                        if page == Page::Tabs
                            && (hit.secondary_clicked() || picked && details)
                            && let Some(Action::Select(name)) = &item.action
                            && let Some(tab) = tabs.iter().find(|tab| tab.mark.name == *name)
                        {
                            action = Some(Session::tab(tab).actions());
                        } else if !armed && !delete && (hit.clicked() || (picked && enter)) {
                            action = item.action.clone();
                        }
                        if let Some(Action::RemoteChoice(RemoteChoice::Shell(i))) = &item.action
                            && *i < saved
                            && (kit::chrome_button(ui, t, Icon::Edit, tr("Edit profile"), "F2")
                                || picked && edit)
                        {
                            action = Some(Action::RemoteChoice(RemoteChoice::Edit(Some(*i))));
                        }
                        if can_pick_folder && matches!(item.action, Some(Action::OpenFolder(None)))
                        {
                            if kit::chrome_button(
                                ui,
                                t,
                                Icon::ChevronRight,
                                tr("Launch history"),
                                "Tab",
                            ) || picked && (tab || ctrl && enter)
                            {
                                action = Some(Action::Show(Page::Recent));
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
                                Some(Action::RemoteChoice(RemoteChoice::Shell(i))) => {
                                    Some(Action::RemoteChoice(RemoteChoice::Browse(Some(*i))))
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
                let index = self.visible.get(self.selected).copied();
                let selected = index.map(|i| &self.items[i]);
                let history = selected.and_then(Item::history_kind);
                let hint = |ui: &mut Ui<'_>, key: &str, icon, label: &str| {
                    kit::divider(ui, t);
                    choice::hint(ui, t, key, icon, label);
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
                    if page == Page::Tabs {
                        hint(ui, "F2", Some(Icon::Info), tr("Session actions"));
                    } else if let Some(kind) = history {
                        match kind {
                            RecentKind::Serial => hint(ui, "Tab", None, tr("Serial")),
                            RecentKind::Shell => hint(ui, "Tab", None, "Shell"),
                            RecentKind::ReplayOnly => {}
                        }
                        hint(ui, "Del", None, tr("Remove"));
                    } else if can_pick_folder && selected.is_some_and(Item::shell) {
                        hint(ui, "Tab", Some(Icon::FolderOpen), tr("Choose folder"));
                    } else if can_pick_folder
                        && selected.is_some_and(|item| {
                            matches!(item.action, Some(Action::OpenFolder(None)))
                        })
                    {
                        hint(ui, "Tab", Some(Icon::History), tr("Launch history"));
                    } else if let Some(item) = selected.filter(|item| item.session.is_some()) {
                        hint(ui, "F2", None, tr("Session details"));
                        if item.host_pid.is_some() {
                            hint(ui, "Del", None, tr("Abort"));
                        }
                    }
                }
                if history.is_none()
                    && (self.confirm_stop.is_some()
                        || !selected.is_some_and(|i| i.session.is_some()))
                {
                    hint(
                        ui,
                        "Esc",
                        Some(Icon::Close),
                        if browsing { tr("Back") } else { tr("Cancel") },
                    );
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
                if refreshable {
                    refresh |= kit::chrome_button(ui, t, Icon::Refresh, tr("Refresh"), "F5");
                    if has_entries {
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
        if clear && has_entries {
            self.confirm_clear = true;
            ui.request_repaint();
            return None;
        }
        if let Surface::RemoteHistory(history) = &mut self.surface {
            let changed = history_pick.is_some();
            if refresh {
                history.refresh(&mut self.items);
            } else if let Some((index, pick)) = history_pick {
                action = history.pick(&mut self.items, index, pick);
            }
            if refresh || changed {
                ui.request_repaint();
            }
            return action;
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

    pub fn target(&mut self, pane: Option<u32>) {
        self.target = pane;
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        tabs: &[Tab],
        settings: &Settings,
        catalog: &Catalog,
        hosts: &Board,
        flyout: &flyout::Flyout,
        top: f32,
    ) -> Option<Action> {
        let page = self.surface.page()?;
        if page == Page::Tabs
            && (tabs.len() != self.items.len() || self.items.iter().zip(tabs).any(|(item, tab)| {
                item.label != tab.label()
                    || !matches!(&item.action, Some(Action::Select(name)) if *name == tab.mark.name)
            }))
        {
            self.populate(tabs, settings, catalog);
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
        if dismiss && matches!(&self.surface, Surface::Remote(launcher) if launcher.nested()) {
            return Some(Action::RemoteChoice(RemoteChoice::Back));
        }
        if dismiss
            && let Surface::Forwards(state) = &mut self.surface
            && state.cancel_remove()
        {
            dismiss = false;
            self.focus_search = true;
        } else if dismiss && self.confirm_stop.take().is_some() {
            dismiss = false;
            self.focus_search = true;
        } else if dismiss && self.confirm_clear {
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
                    Page::QuickSsh if matches!(self.surface,Surface::QuickSsh(true)) => tr("Built-in SSH · temporary"),
                    Page::Serial if matches!(&self.surface, Surface::Serial(editor) if editor.live.is_some()) => tr("Serial link settings"),
                        _ => page.title(),
                    };
                    kit::dialog_header(ui, &t, title, None);
                match self.dialog(ui, &t, page, tabs, settings, catalog) {
                        Ok(Some(a)) => action = Some(a),
                        Ok(None) => {}
                        Err(e) => {
                            self.error = e.to_string();
                            ui.request_repaint();
                        }
                    }
                } else if let Surface::SessionActions(menu) = &self.surface {
                    if menu.alive(tabs) {
                        menu.header(ui, &t);
                        if !dismiss {
                            let detach = ui.input().preedit.is_empty()
                                && settings.keybindings.pressed(ui.input()) == Some(Command::Detach);
                            let pick = ui.key(page, |ui| self.list(ui, &t, page, tabs, None));
                            action = if detach {
                                self.items.iter().find_map(|item| match &item.action {
                                    Some(a @ Action::Detach(_)) => Some(a.clone()),
                                    _ => None,
                                })
                            } else {
                                pick
                            };
                        }
                    } else {
                        dismiss = true;
                    }
                } else if let Surface::Inspect(panel) = &mut self.surface {
                    action = ui.key(page, |ui| panel.ui(ui, &t, catalog, tabs, &mut dismiss));
            } else if matches!(self.surface, Surface::Remote(_)) {
                    action = ui.key("host-launcher", |ui| self.remote_list(ui, &t, tabs));
                } else if matches!(page, Page::RemoteHosts | Page::HostSessions) {
                    if !dismiss {
                        action = ui.key(page, |ui| self.host_list(ui, &t, page, hosts, tabs));
                    }
                } else if matches!(self.surface, Surface::RemoteHistory(_)) {
                    if !dismiss {
                        self.host_header(ui, &t);
                        action = ui.key(page, |ui| self.history_list(ui, &t, settings, catalog));
                    }
                } else if page == Page::Forwards {
                if let Some(tab) = self.current(tabs) && let Some(client) = tab.pane.ssh() {
                    action = ui.key(page, |ui| self.forward_list(ui, &t, &tab.mark.name, client));
                    } else {
                        dismiss = true;
                    }
                } else {
                    if page == Page::HostActions {
                        self.host_header(ui, &t);
                    }
                    action = ui.key(page, |ui| self.list(ui, &t, page, tabs, Some(catalog)));
                }
            });
        if dismiss {
            if !scrim.clicked()
                && let Some(parent) = self.parent.take()
            {
                *self = *parent;
                self.focus_search = true;
                self.populate(tabs, settings, catalog);
                ui.request_repaint();
                return None;
            }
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
    use reconsole::{HostInfo, SessionInfo};
    use std::sync::Arc;

    #[test]
    fn arrow_keys_move_only_the_highlight_in_a_two_tab_picker() {
        struct Picker(Palette);
        impl cpui::App for Picker {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let mut t = Settings::default().skin.tokens();
                t.selected = cpui::Color::hex(0x2384ad);
                self.0.list(ui, &t, Page::Tabs, &[], None);
            }
        }
        // Read the highlighted row's vertical span away from the label and badge.
        fn highlight(screen: &cpui::Offscreen) -> std::ops::Range<usize> {
            let image = screen.snapshot();
            let w = image.width as usize;
            let mut rows = image
                .pixels
                .chunks_exact(w)
                .enumerate()
                .filter_map(|(y, line)| (line[w / 2] & 0xffffff == 0x2384ad).then_some(y));
            rows.next().unwrap()..rows.next_back().unwrap() + 1
        }
        let mut picker = Picker(Palette::default());
        picker.0.begin(Surface::Page(Page::Tabs));
        for (badge, name) in [("1", "one"), ("2", "two")] {
            picker.0.items.push(
                Item::new(name, "", None, Some(Action::Select(name.into())))
                    .mono()
                    .badge(badge.into()),
            );
        }
        let mut ctx = cpui::Context::new(Settings::default().skin.ui());
        ctx.set_text_scale(cpui::TextScale::Fixed(16. / FS_BODY));
        ctx.set_window_focused(true);
        let fonts = crate::ui::pane::render::fonts(&Settings::default().font_list());
        let mut screen = cpui::Offscreen::with_fonts(560., 480., 1., &fonts).unwrap();
        ctx.frame(&mut screen, &mut picker);
        let first = highlight(&screen);
        ctx.input.push_key(Key::Down);
        ctx.frame(&mut screen, &mut picker);
        let second = highlight(&screen);
        assert_eq!(first.end, second.start, "first row scrolled out of place");
        ctx.input.push_key(Key::Up);
        ctx.frame(&mut screen, &mut picker);
        assert_eq!(highlight(&screen), first);
    }

    #[test]
    fn delete_requires_the_same_host_twice() {
        let mut palette = Palette::default();
        let session = |pid| {
            let open = Identity::local("run-a", pid).open("cmd", false);
            let mut item = Item::new("cmd", "", None, Some(open.action()));
            item.host_pid = Some(pid);
            item
        };
        palette.items.push(session(10));
        palette.visible.push(0);
        assert!(palette.delete_selected(&[]).is_none());
        palette.items[0] = session(20);
        assert!(palette.delete_selected(&[]).is_none());
        assert!(matches!(palette.delete_selected(&[]),
            Some(Action::Stop(StopTarget::Session { name, pid: 20, attached:false })) if name == "run-a"));
        assert!(palette.confirm_stop.is_none());
    }

    #[test]
    fn serial_launchers_are_opt_in_without_disabling_direct_access() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        let mut palette = Palette::default();
        let catalog = Catalog::default();
        let has_serial = |p: &Palette| {
            p.items
                .iter()
                .any(|item| matches!(item.action, Some(Action::Show(Page::Serial))))
        };
        palette.show(Page::Local, &[], &settings, &catalog);
        assert!(!has_serial(&palette));
        settings.show_serial = true;
        let mut loaded =
            serde_json::from_slice::<Settings>(&serde_json::to_vec(&settings).unwrap()).unwrap();
        palette.populate(&[], &loaded, &catalog);
        assert!(has_serial(&palette));
        loaded.show_serial = false;
        palette.populate(&[], &loaded, &catalog);
        assert!(!has_serial(&palette));
        palette.show(Page::Serial, &[], &loaded, &catalog);
        assert!(matches!(palette.surface, Surface::Serial(_)));
    }

    #[test]
    fn tab_on_a_filtered_shell_picks_its_directory_instead_of_launching_it() {
        struct Launcher {
            palette: Palette,
            catalog: Catalog,
            settings: Settings,
            action: Option<Action>,
        }
        impl cpui::App for Launcher {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                if let Some(action) = self.palette.ui(
                    ui,
                    &[],
                    &self.settings,
                    &self.catalog,
                    &Board::default(),
                    &flyout::Flyout::default(),
                    32.,
                ) {
                    self.action = Some(action);
                }
            }
        }
        let mut launcher = Launcher {
            palette: Palette::default(),
            catalog: Catalog::default(),
            settings: Settings::default(),
            action: None,
        };
        let selected = profiles::custom("tools", "cmd.exe /d").unwrap();
        launcher.catalog.local = [
            profiles::custom("regular", "cmd.exe").unwrap(),
            selected.clone(),
        ]
        .into();
        launcher
            .palette
            .show(Page::Local, &[], &launcher.settings, &launcher.catalog);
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
        assert!(matches!(launcher.action.take(),Some(Action::Start(p)) if p==selected));

        launcher.palette.query = tr("Open folder…").to_owned();
        ctx.input.push_key(Key::Tab);
        ctx.frame(&mut surface, &mut launcher);
        assert!(matches!(
            launcher.action.take(),
            Some(Action::Show(Page::Recent))
        ));
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut launcher);
        assert!(matches!(
            launcher.action.take(),
            Some(Action::OpenFolder(None))
        ));

        let directory = PathBuf::from(r"D:\work A\项目\src");
        launcher.catalog.entries = [Entry {
            id: "original".into(),
            directory: directory.clone(),
            profile: "regular".into(),
            command: "cmd.exe".into(),
            serial: None,
        }]
        .into();
        launcher
            .palette
            .show(Page::Recent, &[], &launcher.settings, &launcher.catalog);
        ctx.frame(&mut surface, &mut launcher);
        ctx.input.push_key(Key::Tab);
        ctx.frame(&mut surface, &mut launcher);
        let Some(Action::OpenWith(folder)) = launcher.action.take() else {
            panic!("history Tab must open the shell picker");
        };
        launcher
            .palette
            .show_folder(folder, &[], &launcher.settings, &launcher.catalog);
        ctx.frame(&mut surface, &mut launcher);
        ctx.input.push_key(Key::Down);
        ctx.frame(&mut surface, &mut launcher);
        ctx.input.push_key(Key::Enter);
        ctx.frame(&mut surface, &mut launcher);
        assert!(matches!(launcher.action.take(), Some(Action::Start(p))
            if p.name == "tools" && p.cwd.as_ref() == Some(&directory)));
    }

    #[test]
    fn hidden_shells_and_ssh_sources_keep_their_identity_after_filtering() {
        let mut settings = Settings::default();
        let mut palette = Palette::default();
        let mut catalog = Catalog::default();
        catalog.local = [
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
        catalog.hosts = vec![
            profiles::SshHost::new(host.clone(), false),
            profiles::SshHost::new(host, true),
        ];
        settings.disabled.ssh.insert("router".into());
        let mut loaded: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(loaded.default_shell(&catalog.local).unwrap().name, "tools");
        palette.show_folder("D:/work".into(), &[], &loaded, &catalog);
        assert_eq!(palette.items.len(), 1);
        assert_eq!(palette.items[0].label, "tools");
        loaded.disabled.shells.insert("tools".into());
        assert!(loaded.default_shell(&catalog.local).is_none());
        let listed = |p: &Palette| {
            p.items
                .iter()
                .filter_map(|item| match &item.action {
                    Some(Action::StartSsh(i)) => Some(*i),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        palette.show(Page::Ssh, &[], &loaded, &catalog);
        assert_eq!(listed(&palette), [1]);
        loaded.disabled.ssh.clear();
        loaded.disabled.openssh.insert("router".into());
        palette.populate(&[], &loaded, &catalog);
        assert_eq!(listed(&palette), [0]);
        loaded.disabled.ssh.insert("router".into());
        palette.populate(&[], &loaded, &catalog);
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
    fn sessions_and_history_search_separate_catalogs() {
        let settings = Settings::default();
        let mut palette = Palette::default();
        let mut catalog = Catalog::default();
        for (name, status) in [
            ("closed", Status::Exited),
            ("unknown", Status::Unavailable),
            ("busy", Status::Attached),
            ("free", Status::Detached),
            ("no-host", Status::Detached),
        ] {
            catalog.sessions.push(SessionInfo {
                name: name.into(),
                status,
                auto_remove: false,
                remember: false,
                cwd: None,
                command: vec!["cmd.exe".into()],
                host: (name == "free").then(|| HostInfo {
                    pid: 123,
                    cols: 80,
                    rows: 24,
                    attached: false,
                    extra: Default::default(),
                }),
                error: None,
            });
        }
        catalog.entries = Arc::from([Entry {
            id: "saved".into(),
            serial: None,
            directory: "work".into(),
            profile: "cmd".into(),
            command: "cmd /d".into(),
        }]);
        palette.show(Page::Sessions, &[], &settings, &catalog);
        assert_eq!(palette.items.len(), 3);
        assert_eq!(palette.items[0].label, "busy");
        assert!(palette.items[0].action.is_none());
        let Some(Action::Access(open)) = &palette.items[1].action else {
            panic!("detached host must reconnect")
        };
        assert!(
            matches!(&open.launch,crate::remote::Launch::Attach{name,pid:123} if name == "free")
        );
        assert!(palette.items[2].action.is_none());
        palette.filter(false);
        palette.navigate(false, false);
        assert_eq!(palette.selected, 1);
        palette.navigate(true, false);
        assert_eq!(palette.selected, 1);
        palette.query = "cmd /d".into();
        palette.filter(false);
        assert!(palette.visible.is_empty());
        palette.show(Page::Recent, &[], &settings, &catalog);
        palette.query = "free".into();
        palette.filter(false);
        assert!(palette.visible.is_empty());
        palette.query = "cmd /d".into();
        palette.filter(false);
        assert_eq!(palette.visible.len(), 1);
        let history = &palette.items[palette.visible[0]];
        assert_eq!(history.local_entry(&catalog.entries).unwrap().id, "saved");
    }
}
