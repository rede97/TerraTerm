// SPDX-License-Identifier: GPL-3.0-or-later
mod access;
mod transfer;

use super::{
    SPLIT_PANES, Tab,
    chrome::{
        self,
        groups::{DropTarget, Groups},
        taskbar::Taskbar,
    },
    folder::Picker,
    palette::{self, Action, Page, Palette, flyout::Flyout},
    pane::{self, Pane},
    settings::{Event as SettingsEvent, Page as SettingsPage, SettingsTarget},
    theme::BAR_H,
};
use crate::{
    activity,
    i18n::{self, tr},
    profiles::{self, Profile},
    recent::{self, Change, History},
    settings::{Bookmark, Layout, SavedGroup, Settings, Store},
    ssh,
    terminal::Terminal,
    workspace::{Event, Job, Launch, LaunchHistory, Options, StopTarget, Worker},
};
use cpui::{App, AppControl, Frame, Key, Rect, Ui, Window};
use reconsole::Runtime;
use std::{io, path::PathBuf, rc::Rc, time::Duration};
use winc_pty::protocol::Size;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Window,
    Zen,
    Full,
}

fn settings_window(owner: Window) -> Window {
    Window::named(("settings", owner))
}

/// Moving a tab transfers the live Pane between top-level windows. Neither
/// the ReConsole interactive seat nor a russh connection is ever released.
pub struct TerraTerm {
    windows: Vec<Workspace>,
    opening: Option<transfer::Opening>,
    focus: Option<Window>,
    handoffs: Vec<(u32, u32)>,
}

struct Workspace {
    window: Window,
    transfer: transfer::State,
    dashboard: super::dashboard::Dashboard,
    locate: Option<super::dashboard::Open>,
    runtime: Runtime,
    instance: String,
    store: Store,
    ssh_path: PathBuf,
    settings: Rc<Settings>,
    initial: Option<(Launch, Option<PathBuf>)>,
    worker: Option<Worker>,
    tabs: Vec<Tab>,
    groups: Groups,
    cards: Vec<Rect>,
    chrome: chrome::Chrome,
    active: String,
    recent: Vec<String>,
    // Linux-style primary selection, shared only by this window's terminals.
    primary_selection: String,
    mode: Mode,
    maximized: bool,
    palette: Palette,
    flyout: Flyout,
    page: Option<SettingsPage>,
    settings_target: Option<SettingsTarget>,
    profile_launch: Option<(Profile, bool)>,
    picker: Option<Picker>,
    close_pending: bool,
    taskbar: Taskbar,
    dirty: bool,
    restoring: Option<(Option<String>, Vec<SavedGroup>)>,
    message: Option<String>,
}

impl TerraTerm {
    pub fn new(options: Options) -> io::Result<Self> {
        let instance = options.instance.to_ascii_lowercase();
        // When the manager is installed separately it must trust exactly the
        // same host for launches and connections. Never discover it via PATH.
        let backend = match std::env::var_os("TERRATERM_RECONSOLE_DIR") {
            Some(dir) => reconsole::windows::WindowsBackend::with_host_directory(
                &instance,
                std::path::Path::new(&dir),
            )?,
            None => reconsole::windows::WindowsBackend::new(&instance)?,
        };
        let runtime = Runtime::from_backend_with_legacy_instances(
            backend,
            crate::workspace::legacy::generated,
        )?;
        let store = Store::open(&instance, matches!(options.launch, Launch::Restore))?;
        let mut settings = store.settings()?;
        i18n::set(settings.language);
        if !settings.profiles.is_empty() || settings.legacy_serial.is_some() {
            profiles::shared::migrate(&runtime, &mut settings)?;
            store.configure(&settings)?;
        }
        settings.replace_profiles(profiles::shared::load(&runtime)?);
        let mut root = Workspace::empty(Window::MAIN, instance, runtime, store, Rc::new(settings));
        root.initial = Some((options.launch, options.cwd));
        Ok(Self {
            windows: vec![root],
            opening: None,
            focus: None,
            handoffs: Vec::new(),
        })
    }

    pub fn window_options(&self) -> cpui::Options {
        self.windows[0].window_options()
    }
}

impl Workspace {
    fn empty(
        window: Window,
        instance: String,
        runtime: Runtime,
        store: Store,
        settings: Rc<Settings>,
    ) -> Self {
        Self {
            window,
            transfer: Default::default(),
            dashboard: super::dashboard::Dashboard::new(
                store.directory().join(format!("remote-{instance}.json")),
            ),
            locate: None,
            runtime,
            instance,
            ssh_path: store.directory().join("ssh.json"),
            store,
            page: None,
            settings_target: None,
            profile_launch: None,
            picker: None,
            settings,
            initial: None,
            worker: None,
            tabs: Vec::new(),
            groups: Groups::default(),
            cards: Vec::new(),
            chrome: chrome::Chrome::default(),
            active: String::new(),
            recent: Vec::new(),
            primary_selection: String::new(),
            mode: Mode::Window,
            maximized: false,
            palette: Palette::default(),
            flyout: Flyout::default(),
            close_pending: false,
            taskbar: Taskbar::default(),
            dirty: false,
            restoring: None,
            message: None,
        }
    }

    fn window_options(&self) -> cpui::Options {
        cpui::Options::new("TerraTerm · ReConsole")
            .app_id(recent::app_id(&self.instance))
            .size(980, 600)
            .min_size(720, 480)
            .centered()
            .decorations(false)
            .theme(self.settings.skin.ui())
            .text_scale(self.settings.ui_text_scale())
            .locale(i18n::locale())
            .fonts(pane::render::fonts(&self.settings.font_list()))
    }

    fn send(&mut self, job: Job) -> io::Result<()> {
        self.worker
            .as_mut()
            .ok_or_else(|| io::Error::other(tr("Cannot reach ReConsole")))?
            .send(job)
    }

    fn start(&mut self, mut p: Profile, history: LaunchHistory, size: Size) -> io::Result<()> {
        if let Some(cwd) = p.cwd {
            p.cwd = Some(std::path::absolute(cwd)?);
        }
        self.send(Job::Start(
            p,
            history,
            (self.settings.history_mib as usize) << 20,
            size,
        ))
    }

    fn start_shell(
        &mut self,
        ui: &mut Ui<'_>,
        specified: Option<&str>,
        cwd: Option<PathBuf>,
        size: Size,
    ) -> io::Result<()> {
        if self.palette.local.is_empty() {
            self.palette.local = profiles::local(&self.settings.profiles).into();
        }
        // Explicit --profile is independent of menu visibility, as is replay.
        let mut p = if let Some(name) = specified {
            self.palette
                .local
                .iter()
                .find(|p| p.name == name)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("{}: {name}", tr("Profile not found")),
                    )
                })?
        } else if let Some(p) = self.settings.default_shell(&self.palette.local) {
            p
        } else {
            self.settings_target = Some(SettingsTarget::Manage);
            return self.action(ui, Action::Settings, size);
        }
        .clone();
        if cwd.is_some() {
            p.cwd = cwd;
        }
        self.start(p, LaunchHistory::Record, size)
    }

    fn connect(&mut self, ui: &Ui<'_>) -> io::Result<()> {
        self.worker = Some(Worker::new(
            self.runtime.clone(),
            ui.waker(),
            History::new(self.instance.clone(), self.palette.local.clone()),
        )?);
        Ok(())
    }

    fn initialize(&mut self, ui: &mut Ui<'_>, size: Size) -> io::Result<()> {
        let Some((launch, cwd)) = self.initial.take() else {
            return Ok(());
        };
        self.palette.local = profiles::local(&self.settings.profiles).into();
        self.connect(ui)?;
        match launch {
            Launch::Recent(id) => self.send(Job::Replay(id, size)),
            Launch::Attach(name) => self.send(Job::Join(name, None, size)),
            Launch::Local(command) => {
                let name = command
                    .first()
                    .and_then(|p| std::path::Path::new(p).file_stem())
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| io::Error::other(tr("The program name is missing")))?
                    .to_owned();
                self.start(Profile { name, command, cwd }, LaunchHistory::Skip, size)
            }
            Launch::Ssh(dest) => self.start(profiles::ssh(&dest)?, LaunchHistory::Skip, size),
            Launch::Restore | Launch::New | Launch::Profile(_) => {
                if matches!(launch, Launch::Restore) && self.settings.restore {
                    let layout = self.store.layout()?;
                    if !layout.tabs.is_empty() {
                        self.restoring = Some((layout.active, layout.groups));
                        self.dirty = true;
                        for mark in layout.tabs {
                            self.send(Job::Join(mark.name.clone(), Some(mark), size))?;
                        }
                        return Ok(());
                    }
                }
                let requested = match &launch {
                    Launch::Profile(name) => Some(name.as_str()),
                    _ => None,
                };
                self.start_shell(ui, requested, cwd, size)
            }
        }
    }

    fn current(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.mark.name == self.active)
    }

    fn select(&mut self, name: &str) {
        let Some(index) = self.tabs.iter().position(|t| t.mark.name == name) else {
            return;
        };
        self.groups.select(index);
        if self.active == name {
            return;
        }
        if let Some(i) = self.current()
            && let Err(e) = self.tabs[i].pane.blur()
        {
            self.message = Some(e.to_string());
        }
        self.active.clear();
        self.active.push_str(name);
        self.recent.retain(|n| n != name);
        self.recent.push(name.into());
        self.dirty = true;
    }

    fn remove(&mut self, index: usize) -> Tab {
        self.chrome.reset();
        let group = self.groups.group(index);
        let keep_column = self.groups.range(group).len() > 1;
        self.groups.remove(index);
        let mut tab = self.tabs.remove(index);
        if self.palette.showing_sessions() {
            self.palette.sessions.retain(|s| s.name != tab.mark.name);
            self.palette.populate(&self.tabs, &self.settings);
        }
        let _ = tab.pane.blur();
        self.recent.retain(|n| *n != tab.mark.name);
        if self.active == tab.mark.name {
            let next = if keep_column && self.groups.len() > 1 {
                Some(self.tabs[self.groups.active(group)].mark.name.clone())
            } else {
                self.recent.last().cloned()
            };
            self.active.clear();
            if let Some(name) = next {
                self.select(&name);
            }
        }
        self.dirty = true;
        tab
    }

    fn persist(&mut self) -> io::Result<()> {
        // A divider drag can resize every frame. Save its final geometry only.
        if !self.dirty || self.restoring.is_some() || self.chrome.captured() {
            return Ok(());
        }
        let layout = if self.settings.restore {
            let mut layout = Layout::capture(
                self.tabs.iter().map(|tab| (&tab.mark, tab.resident)),
                &self.recent,
            );
            if self.groups.len() > 1 {
                let names: Vec<_> = self.tabs.iter().map(|t| t.mark.name.as_str()).collect();
                layout.groups = self.groups.save(&names, |i| self.tabs[i].resident);
            }
            layout
        } else {
            Layout::default()
        };
        self.store.remember(&layout)?;
        self.dirty = false;
        Ok(())
    }

    fn insert(
        &mut self,
        mark: Bookmark,
        mut pane: Pane,
        resident: bool,
        serial: Option<crate::serial::Settings>,
    ) {
        pane.set_appearance(self.settings.skin, self.settings.colors());
        self.add_tab(Tab {
            mark,
            pane,
            resident,
            serial: serial.map(|link| {
                self.settings
                    .serials
                    .draft(&self.settings.serial_profile, link)
            }),
            unread: false,
        });
    }

    fn add_tab(&mut self, tab: Tab) {
        let name = tab.mark.name.clone();
        self.chrome.reset();
        let index = self.groups.insert(self.current());
        self.tabs.insert(index, tab);
        self.select(&name);
    }

    fn embedded(&mut self, ui: &Ui<'_>, host: ssh::Host, size: Size) -> io::Result<()> {
        let label = format!("{} · russh", host.alias);
        let conn = ssh::Connection::open(
            host,
            self.store.directory().join("ssh_known_hosts"),
            size.cols,
            size.rows,
            ui.waker(),
        )?;
        let pane = Pane::new(Terminal::embedded(conn, size), size);
        // ':' is not a legal ReConsole session name. Never use an embedded
        // tab ID to look up, restore or stop a host in the registry.
        let mark = Bookmark {
            name: format!("russh:{}", pane.id()),
            label,
            pid: 0,
            session_id: None,
        };
        self.insert(mark, pane, false, None);
        Ok(())
    }

    fn receive(&mut self, ui: &mut Ui<'_>) -> io::Result<()> {
        while let Some(event) = self.worker.as_mut().and_then(|w| w.events.try_recv().ok()) {
            let worker = self.worker.as_mut().unwrap();
            worker.pending -= 1;
            let refresh = match event {
                Err(e) => {
                    self.close_pending = false;
                    self.message = Some(e.to_string());
                    false
                }
                Ok(Event::Joined {
                    mark,
                    view,
                    size,
                    resident,
                    serial,
                    refresh_recent,
                }) => {
                    let pane = Pane::new(Terminal::open(view, size, ui.waker())?, size);
                    if resident
                        && let Some(i) = self.tabs.iter().position(|t| {
                            t.pane.shared().and_then(|p| p.session())
                                == Some((None, mark.name.as_str(), mark.pid))
                        })
                    {
                        self.remove(i);
                    }
                    self.insert(mark, pane, resident, serial);
                    self.dashboard.next_sample = None;
                    if refresh_recent {
                        self.send(Job::History(Change::Refresh))?;
                    }
                    true
                }
                Ok(Event::SerialChanged(mark, settings)) => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.mark.name == mark.name && t.mark.pid == mark.pid)
                    {
                        tab.mark.label = crate::serial::title(&settings.link);
                        tab.serial = Some(settings);
                        self.dirty = true;
                    }
                    true
                }
                Ok(Event::Local(shared, local)) => {
                    if self.settings.profiles != shared {
                        Rc::make_mut(&mut self.settings).replace_profiles(shared);
                        if let Some(page) = &mut self.page {
                            page.sync(&self.settings);
                        }
                    }
                    self.palette.local = local;
                    true
                }
                Ok(Event::Recent(entries)) => {
                    self.palette.entries = entries;
                    true
                }
                Ok(Event::Dashboard(result)) => {
                    match result {
                        Ok((rows, entries)) => {
                            self.dashboard.error = None;
                            self.palette.sessions = rows;
                            self.palette.entries = entries;
                        }
                        Err(e) => self.dashboard.error = Some(e.to_string()),
                    }
                    false
                }
                Ok(Event::Sessions(sessions)) => {
                    self.palette.sessions = sessions;
                    true
                }
                Ok(Event::Ports(ports)) => {
                    self.palette.ports(ports);
                    false
                }
                Ok(Event::Ssh(hosts, error)) => {
                    self.palette.ssh_error = error;
                    self.palette.hosts = hosts;
                    true
                }
                Ok(Event::Stopping(target)) => {
                    self.palette.sessions.retain(|info| !target.matches(info));
                    self.dashboard.next_sample = None;
                    // EOF may have removed the tab before the acknowledgement.
                    if let StopTarget::Tab(mark) = target
                        && let Some(index) = self.tabs.iter().position(|tab| tab.mark == mark)
                    {
                        self.remove(index);
                    }
                    true
                }
            };
            if refresh && self.palette.open() {
                self.palette.populate(&self.tabs, &self.settings);
            }
        }
        if self.worker.as_ref().is_some_and(|w| w.pending == 0)
            && let Some((active, saved)) = self.restoring.take()
        {
            if SPLIT_PANES && !saved.is_empty() {
                let names: Vec<_> = self.tabs.iter().map(|t| t.mark.name.as_str()).collect();
                self.groups.restore(&names, &saved);
            }
            if let Some(name) = active {
                self.select(&name);
            }
            if let Some(i) = self.current() {
                self.groups.select(i);
            }
            self.chrome.reset();
        }
        Ok(())
    }

    fn update_tabs(&mut self) -> Option<Duration> {
        let mut delay: Option<Duration> = None;
        let mut notify = false;
        for index in (0..self.tabs.len()).rev() {
            let t = &mut self.tabs[index];
            match t.pane.update() {
                Err(e) => {
                    self.message = Some(format!("{} · {e}", t.label()));
                    self.remove(index);
                    continue;
                }
                Ok(Some(d)) => delay = Some(delay.map_or(d, |old| old.min(d))),
                Ok(None) => {}
            }
            if t.pane.closed() {
                self.remove(index);
                continue;
            }
            if t.pane.take_notify() {
                t.unread = true;
                notify = true;
            }
        }
        let activity = self
            .current()
            .map(|i| self.tabs[i].pane.activity())
            .unwrap_or(activity::IDLE);
        self.taskbar.set(activity, notify);
        delay
    }

    fn mode(&mut self, ui: &mut Ui<'_>, mode: Mode) {
        let next = if mode == self.mode {
            Mode::Window
        } else {
            mode
        };
        if self.mode == Mode::Window {
            self.maximized = ui.window_maximized();
        }
        if self.mode == Mode::Full || next == Mode::Full {
            ui.set_fullscreen(next == Mode::Full);
        }
        if next != Mode::Full {
            ui.set_window_maximized(next == Mode::Zen || self.maximized);
        }
        self.mode = next;
    }

    fn tab_dialog(&mut self, name: String, page: Page) {
        let target = if name.is_empty() {
            self.active.clone()
        } else {
            name
        };
        if self.tabs.iter().any(|tab| tab.mark.name == target) {
            self.palette.target(target);
            self.palette.show(page, &self.tabs, &self.settings);
        }
    }

    fn configure(&mut self, ui: &mut Ui<'_>, settings: Settings) -> io::Result<()> {
        let profiles_changed = settings.profiles != self.settings.profiles;
        if profiles_changed
            && let Err(e) =
                profiles::shared::apply(&self.runtime, &self.settings.profiles, &settings.profiles)
        {
            if let Some(page) = &mut self.page {
                page.sync(&self.settings);
            }
            self.send(Job::Local)?;
            return Err(e);
        }
        if let Err(e) = self.store.configure(&settings) {
            if profiles_changed {
                self.send(Job::Local)?;
            }
            if let Some(page) = &mut self.page {
                page.sync(&self.settings);
            }
            return Err(e);
        }
        if settings.fonts != self.settings.fonts {
            if let Err(error) = pane::render::apply_fonts(ui.font_system(), &settings.font_list()) {
                if let Some(page) = &mut self.page {
                    page.sync(&self.settings);
                }
                self.store.configure(&self.settings)?;
                return Err(io::Error::other(error.to_string()));
            }
            ui.waker().wake();
        }
        if settings.language != self.settings.language {
            i18n::set(settings.language);
            ui.set_locale(i18n::locale());
        }
        if settings.ui_font_size != self.settings.ui_font_size {
            ui.set_text_scale(settings.ui_text_scale());
        }
        if settings.skin != self.settings.skin {
            ui.set_theme(settings.skin.ui());
        }
        self.adopt_settings(ui, Rc::new(settings))
    }

    fn adopt_settings(&mut self, ui: &Ui<'_>, settings: Rc<Settings>) -> io::Result<()> {
        let profiles_changed = settings.profiles != self.settings.profiles;
        if settings.language != self.settings.language {
            self.send(Job::History(Change::Language))?;
        }
        if settings.language != self.settings.language
            || settings.keybindings != self.settings.keybindings
            || settings.disabled != self.settings.disabled
        {
            if self.palette.open() {
                self.palette.populate(&self.tabs, &settings);
            }
            ui.waker().wake();
        }
        if settings.terminal_layout != self.settings.terminal_layout
            || settings.size != self.settings.size
        {
            ui.waker().wake();
        }
        let colors = settings.colors();
        if settings.skin != self.settings.skin || colors != self.settings.colors() {
            for tab in &mut self.tabs {
                tab.pane.set_appearance(settings.skin, colors);
            }
            ui.waker().wake();
        }
        self.dirty |= settings.restore != self.settings.restore;
        if !settings.keybindings.uses_selection() {
            self.primary_selection = String::new();
        }
        self.settings = settings;
        if ui.window() != settings_window(self.window)
            && let Some(page) = &mut self.page
        {
            page.sync(&self.settings);
        }
        if profiles_changed {
            self.palette.local = Default::default();
            self.send(Job::Local)?;
            self.send(Job::History(Change::Refresh))?;
        }
        Ok(())
    }

    fn settings_frame(&mut self, ui: &mut Ui<'_>) -> io::Result<()> {
        // The independently minimized terminal may not receive frames.
        self.receive(ui)?;
        ui.set_title(format_args!("{} — TerraTerm", tr("Settings")));
        let page = self.page.get_or_insert_with(|| {
            chrome::taskbar::configure_window(ui);
            SettingsPage::new(&self.settings, &self.instance)
        });
        if let Some(panel) = self.settings_target.take() {
            page.show_target(ui, panel);
        }
        let event = ui.column().fill().gap(0.).children(|ui| {
            chrome::settings_bar(ui, self.settings.skin);
            page.ui(
                ui,
                self.settings.skin,
                &self.palette.local,
                &self.palette.hosts,
                &self.ssh_path,
                self.palette.ssh_error.as_deref(),
            )
        });
        let launch = page.take_launch();
        match event {
            SettingsEvent::None => {}
            SettingsEvent::ReloadSsh(next) => {
                self.send(Job::Ssh(self.ssh_path.clone()))?;
                if let Some(settings) = next {
                    self.configure(ui, settings)?;
                }
            }
            SettingsEvent::Close => ui.close_window(),
            SettingsEvent::Apply(settings) => self.configure(ui, settings)?,
        }
        if launch.is_some() {
            self.profile_launch = launch;
            ui.waker().wake();
        }
        Ok(())
    }

    fn action(&mut self, ui: &mut Ui<'_>, action: Action, size: Size) -> io::Result<()> {
        if !matches!(
            action,
            Action::ForgetRecent(_)
                | Action::ClearRecent
                | Action::RemoteChoice(_)
                | Action::OpenWith(_)
                | Action::Forward(..)
        ) && !(matches!(action, Action::Stop(_)) && self.palette.showing_sessions())
        {
            self.palette.close();
        }
        self.flyout.open = false;
        ui.request_repaint();
        if !matches!(
            action,
            Action::Dashboard
                | Action::LoadHosts
                | Action::ConfirmClear(_)
                | Action::Share
                | Action::Inspect(..)
                | Action::Stop(_)
                | Action::ForgetRecent(_)
                | Action::EditRemote(..)
                | Action::ClearRecent
        ) {
            self.dashboard.dismiss_float();
        }
        match action {
            Action::Dashboard => {
                self.dashboard.toggle();
                if self.dashboard.remote && self.dashboard.open {
                    self.dashboard.hosts.reload();
                    self.send(Job::Ssh(self.ssh_path.clone()))?;
                }
            }
            Action::LoadHosts => {
                self.dashboard.hosts.reload();
                self.send(Job::Ssh(self.ssh_path.clone()))?;
            }
            Action::NewRemote(target) => self.palette.new_remote(ui, target)?,
            Action::RemoteChoice(choice) => {
                if let Some(next) =
                    self.palette
                        .remote_choice(ui, choice, self.settings.history_mib)?
                {
                    self.action(ui, next, size)?;
                }
            }
            Action::ConfirmClear(target) => self.palette.confirm_history(target),
            Action::Share => self.palette.share(&self.instance),
            Action::Inspect(session, confirm) => self.palette.inspect(ui, session, confirm)?,
            Action::EditRemote(target, edit) => self.dashboard.hosts.edit(target, edit, ui)?,
            Action::Access(open) => self.locate = Some(*open),
            Action::Claim(id) => {
                let id = if id.is_empty() { &self.active } else { &id };
                if let Some(tab) = self.tabs.iter().find(|tab| tab.mark.name == *id)
                    && let Some(peer) = tab.pane.shared()
                    && peer.read_only()
                    && let Some((target, name, pid)) = peer.session()
                {
                    self.locate = Some(super::dashboard::Open {
                        target: target.cloned(),
                        launch: crate::remote::Launch::Attach {
                            name: name.into(),
                            pid,
                        },
                        label: tab
                            .mark
                            .label
                            .strip_prefix(&format!("{} · ", tr("Read only")))
                            .unwrap_or(&tab.mark.label)
                            .into(),
                    });
                }
            }
            Action::Show(page) => {
                match page {
                    Page::Commands => self.palette.target(self.active.clone()),
                    Page::Sessions => {
                        self.palette.sessions.clear();
                        self.palette.entries = Default::default();
                        self.send(Job::Sessions)?;
                        self.send(Job::History(Change::Refresh))?;
                    }
                    Page::Recent => self.send(Job::History(Change::Refresh))?,
                    Page::Local => self.send(Job::Local)?,
                    Page::Ssh | Page::QuickSsh => self.send(Job::Ssh(self.ssh_path.clone()))?,
                    Page::Serial => {
                        self.send(Job::Local)?;
                        self.send(Job::Ports)?;
                    }
                    _ => {}
                }
                self.palette.show(page, &self.tabs, &self.settings);
                if page == Page::QuickSsh {
                    self.palette.embedded = ui.input().shift;
                }
            }
            Action::OpenFolder(profile) => {
                let initial = self
                    .palette
                    .entries
                    .iter()
                    .find(|entry| entry.serial.is_none())
                    .map(|last| last.directory.clone())
                    .or_else(|| std::env::current_dir().ok());
                self.picker = Some(Picker::open(ui, profile, initial)?);
            }
            Action::OpenWith(folder) => {
                self.palette.show_folder(folder, &self.tabs, &self.settings);
            }
            Action::Replay(id) => self.send(Job::Replay(id, size))?,
            Action::ForgetRecent(id) => self.send(Job::History(Change::Forget(id)))?,
            Action::ClearRecent => self.send(Job::History(Change::Clear))?,
            Action::Flyout => {
                self.send(Job::Local)?;
                self.send(Job::Ssh(self.ssh_path.clone()))?;
                self.send(Job::Ports)?;
                self.send(Job::History(Change::Refresh))?;
                self.flyout.open = true;
            }
            Action::Settings | Action::ServiceSettings | Action::NewProfile | Action::NewSsh => {
                match action {
                    Action::ServiceSettings => self.settings_target = Some(SettingsTarget::Service),
                    Action::NewProfile => self.settings_target = Some(SettingsTarget::NewShell),
                    Action::NewSsh => self.settings_target = Some(SettingsTarget::NewSsh),
                    _ => {}
                }
                if self.page.is_none() {
                    self.send(Job::Local)?;
                    self.send(Job::Ssh(self.ssh_path.clone()))?;
                }
                // CPUI only allows top-level windows to minimize independently.
                let height = ui.window_monitor().map_or(724., |monitor| {
                    (monitor.work_area.h - BAR_H).clamp(510. + BAR_H, 724.)
                });
                ui.open_window(
                    settings_window(self.window),
                    cpui::Options::new(tr("Settings"))
                        .decorations(false)
                        .size(900, height)
                        .min_size(780, 510. + BAR_H)
                        .centered(),
                );
            }
            Action::Start(profile) => self.start(profile, LaunchHistory::Record, size)?,
            Action::StartSsh(index) => {
                let host = &self.palette.hosts[index];
                if ui.input().shift {
                    self.embedded(ui, host.spec.clone(), size)?;
                } else {
                    self.start(host.openssh()?, LaunchHistory::Skip, size)?;
                }
            }
            Action::OpenSsh(profile) => self.start(profile, LaunchHistory::Skip, size)?,
            Action::Embedded(host) => self.embedded(ui, *host, size)?,
            Action::Forwards(name) => self.tab_dialog(name, Page::Forwards),
            Action::Forward(name, rule, add) => {
                if let Some(client) = self
                    .tabs
                    .iter_mut()
                    .find(|t| t.mark.name == name)
                    .and_then(|t| t.pane.ssh_mut())
                {
                    client.change(rule, add)?;
                }
            }
            Action::Default => self.start_shell(ui, None, None, size)?,
            Action::MoveToWindow(id) => self.move_to_window(id),
            Action::Duplicate(id) => {
                let Some(tab) = self.tabs.iter().find(|tab| tab.pane.id() == id) else {
                    return Ok(());
                };
                if tab.shared() {
                    self.tab_dialog(tab.mark.name.clone(), Page::Details);
                } else if let Some(ssh) = tab.pane.ssh() {
                    self.embedded(ui, (*ssh.destination).clone(), size)?;
                } else if let Some(draft) = &tab.serial {
                    let mut draft = draft.clone();
                    draft.link.port.clear();
                    self.send(Job::Ports)?;
                    self.palette.show(Page::Serial, &self.tabs, &self.settings);
                    self.palette.serial = draft;
                } else {
                    self.send(Job::Duplicate(
                        tab.mark.clone(),
                        (self.settings.history_mib as usize) << 20,
                        size,
                    ))?;
                }
            }
            Action::ToggleResident(index) => {
                if self.tabs[index].shared() {
                    self.tab_dialog(self.tabs[index].mark.name.clone(), Page::Details);
                } else if self.tabs[index].embedded() {
                    self.tab_dialog(self.tabs[index].mark.name.clone(), Page::Forwards);
                } else {
                    let tab = &mut self.tabs[index];
                    tab.resident = !tab.resident;
                    self.dirty = true;
                }
            }
            Action::Join(name) => self.send(Job::Join(name, None, size))?,
            Action::Select(name) => {
                self.chrome.reset();
                self.select(&name);
            }
            Action::Split => {
                if let Some(i) = self.current() {
                    let group = self.groups.group(i);
                    if self.groups.range(group).len() < 2 {
                        ui.toast(tr("This column has only one tab"));
                    } else if !self.groups.can_split(ui.window_size().0) {
                        ui.toast(tr("The window is too narrow for another column"));
                    } else {
                        self.dirty |= self.groups.move_tabs(
                            &mut self.tabs,
                            &[i],
                            i,
                            DropTarget::New(group + 1),
                        );
                        self.chrome.reset();
                    }
                }
            }
            Action::Merge => {
                if self.groups.len() > 1
                    && let Some(i) = self.current()
                {
                    self.groups.merge(i);
                    self.chrome.reset();
                    self.dirty = true;
                }
            }
            Action::Details(name) => self.tab_dialog(name, Page::Details),
            Action::CloseTab(name) => {
                let target = if name.is_empty() { &self.active } else { &name };
                if let Some(i) = self
                    .tabs
                    .iter()
                    .position(|t| t.shared() && t.mark.name == *target)
                {
                    self.remove(i);
                } else {
                    self.tab_dialog(name, Page::Terminate);
                }
            }
            Action::Detach(name) => {
                if let Some(i) = if name.is_empty() {
                    self.current()
                } else {
                    self.tabs.iter().position(|t| t.mark.name == name)
                } {
                    if self.tabs[i].shared() {
                        self.remove(i);
                    } else if self.tabs[i].embedded() {
                        ui.toast(tr("Built-in SSH is temporary and cannot detach."));
                    } else {
                        self.remove(i);
                        ui.toast(tr("Detached · reconnect from Sessions"));
                    }
                }
            }
            Action::Find => {
                if let Some(i) = self.current() {
                    self.tabs[i].pane.find();
                }
            }
            Action::Fullscreen => self.mode(ui, Mode::Full),
            Action::Zen => self.mode(ui, Mode::Zen),
            Action::SerialPort(port) => {
                let link = self
                    .settings
                    .serials
                    .for_device(&self.settings.serial_profile, port)?;
                self.send(Job::Serial(
                    link,
                    (self.settings.history_mib as usize) << 20,
                    size,
                ))?;
            }
            Action::SerialRecipe(recipe) => {
                self.send(Job::Ports)?;
                self.palette.show(Page::Serial, &self.tabs, &self.settings);
                self.palette.serial = self
                    .settings
                    .serials
                    .draft(&self.settings.serial_profile, recipe);
            }
            Action::SerialEdit(name) => {
                let target = if name.is_empty() { &self.active } else { &name };
                if let Some(tab) = self.tabs.iter().find(|t| &t.mark.name == target)
                    && let Some(link) = &tab.serial
                {
                    self.palette.show(Page::Serial, &self.tabs, &self.settings);
                    self.palette.serial = link.clone();
                    self.palette.live_serial = Some(tab.mark.clone());
                }
            }
            Action::ConnectSerial => {
                let draft = std::mem::take(&mut self.palette.serial);
                if let Some(mark) = self.palette.live_serial.take() {
                    self.send(Job::ConfigureSerial(mark, draft))?;
                } else {
                    self.send(Job::Serial(
                        draft.link,
                        (self.settings.history_mib as usize) << 20,
                        size,
                    ))?;
                }
            }
            Action::Stop(StopTarget::Tab(mark))
                if self.tabs.iter().any(|t| !t.hosted() && t.mark == mark) =>
            {
                if let Some(i) = self.tabs.iter().position(|t| t.mark == mark) {
                    self.remove(i);
                }
            }
            Action::Stop(target) => self.send(Job::Terminate(target))?,
            Action::Window => self.new_window(),
            Action::Close => ui.request_close(),
            Action::DetachAll => {
                for tab in &mut self.tabs {
                    tab.resident = tab.hosted();
                }
                self.dirty = true;
                self.persist()?;
                ui.close_window();
            }
            Action::EndUnmarked => {
                for i in (0..self.tabs.len()).rev() {
                    if !self.tabs[i].hosted() {
                        self.remove(i);
                    } else if !self.tabs[i].resident {
                        self.send(Job::Terminate(StopTarget::Tab(self.tabs[i].mark.clone())))?;
                    }
                }
                self.close_pending = true;
            }
        }
        Ok(())
    }

    fn viewport(&self, ui: &Ui<'_>) -> Rect {
        let top = if self.mode == Mode::Window { BAR_H } else { 0. };
        self.dashboard.viewport(ui, top)
    }

    fn frame(&mut self, ui: &mut Ui<'_>) -> io::Result<()> {
        #[cfg(feature = "perf-counters")]
        crate::perf::frame(ui);
        self.taskbar.bind(ui);
        let visible = self.dashboard.animate(ui);
        let rect = self.viewport(ui);
        let top = rect.y;
        let layout = pane::render::Layout::new(ui, rect, &self.settings);
        let size = layout.size;
        if self.initial.is_some() {
            self.initialize(ui, size)?;
            self.send(Job::History(Change::Refresh))?;
        }
        self.receive(ui)?;
        if let Some((profile, run_once)) = self.profile_launch.take() {
            ui.focus_window();
            self.start(
                profile,
                if run_once {
                    LaunchHistory::Skip
                } else {
                    LaunchHistory::Record
                },
                size,
            )?;
        }
        if let Some(picker) = &self.picker
            && let Ok(outcome) = picker.result.try_recv()
        {
            let selected = self.picker.take().unwrap().profile;
            match outcome {
                Ok(Some(dir)) => {
                    if let Some(mut profile) = selected {
                        profile.cwd = Some(dir);
                        self.start(profile, LaunchHistory::Record, size)?;
                    } else {
                        self.send(Job::Local)?;
                        self.palette.show_folder(dir, &self.tabs, &self.settings);
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    ui.toast(format!("{}: {e}", tr("Could not open the folder picker")))
                        .danger();
                }
            }
        }
        if let Some(d) = self.update_tabs() {
            ui.request_repaint_after(d);
        }
        if let Some(message) = self.message.take() {
            ui.toast(message).danger();
        }
        // System close, Alt+F4 and the caption button all come through here.
        // Drain in-flight starts/stops before deciding which tabs will remain.
        if self.close_pending && self.worker.as_ref().is_none_or(|w| w.pending == 0) {
            self.close_pending = false;
            self.chrome.cancel();
            if self.tabs.iter().any(|tab| !tab.resident && !tab.shared()) {
                self.flyout.open = false;
                self.palette
                    .show(Page::CloseWindow, &self.tabs, &self.settings);
            } else {
                self.persist()?;
                ui.close_window();
                return Ok(());
            }
        }
        let idle = self.worker.as_ref().is_none_or(|w| w.pending == 0)
            && !self.close_pending
            && !self.chrome.captured()
            && !self.palette.open();
        if self.dashboard.sample_due(ui, idle) {
            self.send(Job::Dashboard)?;
        }
        self.dashboard.hosts.finish_edits(ui);
        self.groups.cards(rect, &mut self.cards);
        let authenticating = !self.palette.open()
            && !self.flyout.open
            && self
                .current()
                .and_then(|i| self.tabs[i].pane.ssh())
                .is_some_and(|client| client.question.is_some());
        let locked = self.palette.open()
            || self.dashboard.modal()
            || authenticating
            || self.picker.is_some()
            || self.flyout.open
            || self.close_pending
            || self.restoring.is_some();
        let over_board = visible > 0. && ui.pointer().is_some_and(|(x, y)| y >= top && x < visible);
        let dismiss = !locked
            && self.dashboard.open
            && !self.dashboard.pinned
            && !self.chrome.menu_open()
            && (ui.take_key(Key::Escape)
                || (!over_board
                    && ui.input().pressed
                    && ui.pointer().is_some_and(|(_, y)| y >= top)));
        if dismiss {
            self.dashboard.toggle();
            ui.request_repaint();
        }
        let cancelled = dismiss
            || ((self.chrome.captured() || self.chrome.confirming()) && ui.take_key(Key::Escape));
        if locked || cancelled || ui.input().cancel || !ui.window_focused() {
            self.chrome.cancel();
        }
        let mut action = None;
        if !over_board
            && !locked
            && !cancelled
            && !self.chrome.captured()
            && !self.chrome.menu_open()
        {
            let input = ui.input();
            if (input.pressed || input.secondary || input.middle_pressed)
                && let Some((x, y)) = input.pointer
                && let Some(g) = self.cards.iter().position(|r| r.contains(x, y))
            {
                let i = self.groups.active(g);
                if self.active != self.tabs[i].mark.name {
                    let name = self.tabs[i].mark.name.clone();
                    self.select(&name);
                    ui.request_repaint();
                }
                self.chrome.reset();
            }
        }
        if !cancelled
            && !authenticating
            && !self.chrome.captured()
            && self.picker.is_none()
            && !self.close_pending
            && self.restoring.is_none()
            && !self.chrome.menu_open()
            && let Some(command) = self.settings.keybindings.pressed(ui.input())
            && (command != crate::keymap::Command::Forwards
                || self.current().is_some_and(|i| self.tabs[i].embedded()))
            && (!locked || self.palette.can_switch() && palette::is_picker(command))
        {
            action = palette::shortcut(command, &self.recent);
        }
        let skin = self.settings.skin;
        let t = skin.tokens();
        ui.column().fill().gap(0).children(|ui| -> io::Result<()> {
            if top > 0. {
                let clicked = self.chrome.bar(
                    ui,
                    &self.tabs,
                    &self.groups,
                    self.current(),
                    &self.settings,
                    !locked && !cancelled && ui.window_focused(),
                    &mut self.flyout,
                );
                match clicked {
                    Some(Action::Select(name)) => {
                        // A strip press keeps its anchor and selection until release.
                        self.select(&name);
                        ui.request_repaint();
                    }
                    other => action = action.take().or(other),
                }
            }
            ui.column()
                .absolute()
                .left(rect.x)
                .top(rect.y)
                .size(rect.w, rect.h)
                .gap(0.)
                .children(|ui| -> io::Result<()> {
                    let Some(current) = self.current() else {
                        ui.set_title(format_args!("TerraTerm · ReConsole / {}", self.instance));
                        chrome::home(ui);
                        return Ok(());
                    };
                    let focused = self.groups.group(current);
                    let focused_layout = if self.cards[focused] == rect {
                        layout
                    } else {
                        pane::render::Layout::new(ui, self.cards[focused], &self.settings)
                    };
                    let size = focused_layout.size;
                    let tab = &mut self.tabs[current];
                    if ui.window_focused() {
                        tab.unread = false;
                    }
                    ui.set_title(format_args!(
                        "{}{}  ·  {} / {}  ·  {} × {}  {}  — TerraTerm",
                        activity::Label(tab.pane.activity()),
                        tab.label(),
                        self.instance,
                        tab.mark.name,
                        size.cols,
                        size.rows,
                        tab.pane.status().unwrap_or("")
                    ));
                    ui.row().fill().gap(0.).children(|ui| -> io::Result<()> {
                        for g in 0..self.groups.len() {
                            let index = self.groups.active(g);
                            let card = self.cards[g];
                            let tab = &mut self.tabs[index];
                            let interactive = index == current
                                && !locked
                                && (self.dashboard.pinned || !over_board)
                                && !cancelled
                                && !self.chrome.captured()
                                && !self.chrome.menu_open()
                                && action.is_none();
                            let result = ui.key(("pane", tab.pane.id()), |ui| {
                                ui.column()
                                    .size(card.w, card.h)
                                    .overflow_hidden()
                                    .children(|ui| {
                                        let grid = if g == focused {
                                            focused_layout
                                        } else {
                                            pane::render::Layout::new(ui, card, &self.settings)
                                        };
                                        let result = tab.pane.ui(
                                            ui,
                                            grid,
                                            &self.settings,
                                            interactive,
                                            &mut self.primary_selection,
                                        );
                                        if self.cards.len() > 1 && g == focused {
                                            ui.row()
                                                .absolute()
                                                .top(0.)
                                                .left(0.)
                                                .right(0.)
                                                .h(1.)
                                                .bg(t.accent)
                                                .children(|_| {});
                                        }
                                        result
                                    })
                            });
                            if let Err(e) = result {
                                self.remove(index);
                                return Err(e);
                            }
                            if g + 1 < self.cards.len()
                                && self.chrome.divider(
                                    ui,
                                    g,
                                    &self.cards,
                                    &mut self.groups,
                                    &t,
                                    !locked && !cancelled,
                                )
                            {
                                self.dirty = true;
                                ui.request_repaint();
                            }
                        }
                        Ok(())
                    })?;
                    Ok(())
                })?;
            if visible > 0. {
                let width = self.dashboard.width(ui);
                let pick = ui
                    .column()
                    .absolute()
                    .left(visible - width)
                    .top(top)
                    .size(width, rect.h)
                    .disabled(!self.dashboard.open)
                    .children(|ui| {
                        self.dashboard.draw(
                            ui,
                            &self.settings,
                            &self.instance,
                            &self.tabs,
                            &self.active,
                            &self.palette,
                        )
                    });
                if !locked && self.dashboard.open {
                    action = action.take().or(pick);
                }
            }
            Ok(())
        })?;
        self.dirty |=
            self.chrome
                .finish_drag(ui, &mut self.tabs, &mut self.groups, &self.cards, skin);
        if authenticating
            && let Some(i) = self.current()
            && let Some(client) = self.tabs[i].pane.ssh_mut()
            && super::ssh::prompt(ui, &t, client)
        {
            self.remove(i);
            ui.request_repaint();
        }
        let picked = self
            .palette
            .ui(ui, &self.tabs, &self.settings, &self.flyout, top);
        let flown = self.flyout.ui(
            ui,
            &self.settings,
            &self.palette.local,
            &self.palette.hosts,
            &self.palette.ports,
        );
        if !self.close_pending
            && let Some(a) = picked.or(flown).or(action)
        {
            self.action(ui, a, size)?;
        }
        self.persist()
    }
}

impl App for TerraTerm {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let window = ui.window();
        if !self.prepare_window(ui) {
            return;
        }
        let Some(index) = self
            .windows
            .iter()
            .position(|w| w.window == window || settings_window(w.window) == window)
        else {
            return;
        };
        let current = &mut self.windows[index];
        let result = if current.window == window {
            current.frame(ui)
        } else {
            current.settings_frame(ui)
        };
        if let Err(e) = result {
            ui.toast(e).danger();
        }
        if let Some(open) = current.locate.take()
            && let Err(e) = self.locate(ui, index, open)
        {
            ui.toast(e).danger();
        }
        self.finish_handoffs();
        self.transfer_frame(ui, index);
        if self.windows.len() > 1 {
            let settings = self.windows[index].settings.clone();
            for workspace in &mut self.windows {
                if !Rc::ptr_eq(&workspace.settings, &settings)
                    && let Err(e) = workspace.adopt_settings(ui, settings.clone())
                {
                    workspace.message = Some(e.to_string());
                }
            }
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        let Some(workspace) = self.windows.iter_mut().find(|w| w.window == window) else {
            return true;
        };
        if workspace.picker.is_some() {
            return false;
        }
        if !workspace.dirty
            && workspace.worker.as_ref().is_none_or(|w| w.pending == 0)
            && workspace
                .tabs
                .iter()
                .all(|tab| tab.resident || tab.shared())
        {
            return true;
        }
        workspace.close_pending = true;
        false
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.update_transfers(app);
        if let Some(window) = self.focus.take()
            && app.windows().contains(&window)
        {
            app.focus_window(window);
        }
        self.windows.retain_mut(|w| {
            let settings = settings_window(w.window);
            if !app.windows().contains(&w.window) {
                if app.windows().contains(&settings) {
                    app.close_window(settings);
                }
                return false;
            }
            if w.profile_launch.is_some() && app.is_window_minimized(w.window) {
                app.focus_window(w.window);
            }
            if w.page.is_some() && !app.windows().contains(&settings) {
                w.page = None;
            }
            // Hidden terminals must still answer VT queries and release buffers.
            if !app.is_window_visible(w.window) || app.is_window_minimized(w.window) {
                w.update_tabs();
            }
            true
        });
        if self.windows.is_empty() {
            app.quit();
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        let id = tag & !pane::BACKGROUND;
        if let Some(tab) = self
            .windows
            .iter()
            .flat_map(|w| &w.tabs)
            .find(|tab| tab.pane.id() == id)
        {
            tab.pane.paint(tag, frame, rect);
        }
    }
}

pub fn run(options: Options) -> io::Result<()> {
    let app = TerraTerm::new(options)?;
    let result = cpui::run(app.window_options(), app).map_err(|e| io::Error::other(e.to_string()));
    #[cfg(feature = "perf-counters")]
    crate::perf::flush();
    result
}
