// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    SPLIT_PANES, Tab,
    chrome::{
        self,
        groups::{DropTarget, Groups},
        taskbar::Taskbar,
    },
    palette::{self, Action, Page, Palette, flyout::Flyout},
    pane::{self, Pane},
    settings::{Event as SettingsEvent, Page as SettingsPage},
    theme::BAR_H,
};
use crate::{
    activity,
    i18n::{self, tr},
    profiles::{self, Profile},
    recent::{self, Change, Entry},
    settings::{Layout, SavedGroup, Settings, Store},
    workspace::{Event, Job, Launch, Lifetime, Options, Worker},
};
use cpui::{App, AppControl, FileDialog, Frame, Key, Rect, Ui, Window};
use reconsole::Runtime;
use std::{io, path::PathBuf, time::Duration};
use winc_pty::protocol::Size;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Window,
    Zen,
    Full,
}

const PICK_FOLDER: &str = "working-directory";

fn settings_window() -> Window {
    Window::named("settings")
}

/// The terminal workspace and settings window share a single model.
pub struct TerraTerm {
    instance: String,
    store: Store,
    settings: Settings,
    initial: Option<(Runtime, Launch, Option<PathBuf>)>,
    worker: Option<Worker>,
    tabs: Vec<Tab>,
    groups: Groups,
    cards: Vec<Rect>,
    chrome: chrome::Chrome,
    active: String,
    recent: Vec<String>,
    mode: Mode,
    maximized: bool,
    palette: Palette,
    flyout: Flyout,
    page: Option<SettingsPage>,
    new_profile: bool,
    profile_launch: Option<(Profile, bool)>,
    close_pending: bool,
    taskbar: Taskbar,
    dirty: bool,
    restoring: Option<(Option<String>, Vec<SavedGroup>)>,
    message: Option<String>,
}

impl TerraTerm {
    pub fn new(options: Options) -> io::Result<Self> {
        let instance = options.instance.to_ascii_lowercase();
        let runtime = Runtime::open(&instance)?;
        let store = Store::open(&instance, matches!(options.launch, Launch::Restore))?;
        let settings = store.settings(&instance)?;
        i18n::set(settings.language);
        Ok(Self {
            instance,
            store,
            page: None,
            new_profile: false,
            profile_launch: None,
            settings,
            initial: Some((runtime, options.launch, options.cwd)),
            worker: None,
            tabs: Vec::new(),
            groups: Groups::default(),
            cards: Vec::new(),
            chrome: chrome::Chrome::default(),
            active: String::new(),
            recent: Vec::new(),
            mode: Mode::Window,
            maximized: false,
            palette: Palette::default(),
            flyout: Flyout::default(),
            close_pending: false,
            taskbar: Taskbar::default(),
            dirty: false,
            restoring: None,
            message: None,
        })
    }

    pub fn window_options(&self) -> cpui::Options {
        cpui::Options::new("TerraTerm · ReConsole")
            .app_id(recent::app_id(&self.instance))
            .size(980, 600)
            .min_size(540, 410)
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

    fn start(&mut self, mut p: Profile, lifetime: Lifetime, size: Size) -> io::Result<()> {
        if let Some(cwd) = p.cwd {
            p.cwd = Some(std::path::absolute(cwd)?);
        }
        self.send(Job::Start(
            p,
            lifetime,
            (self.settings.history_mib as usize) << 20,
            size,
        ))
    }

    fn local_profile(&mut self, specified: Option<&str>) -> io::Result<Profile> {
        if self.palette.local.is_empty() {
            self.palette.local = profiles::local(&self.settings.profiles);
        }
        let name = specified.unwrap_or(&self.settings.default_profile);
        if name.is_empty() {
            return Ok(self.palette.local[0].clone());
        }
        self.palette
            .local
            .iter()
            .find(|p| p.name == name)
            .cloned()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{}: {name}", tr("Profile not found")),
                )
            })
    }

    fn initialize(&mut self, ui: &Ui<'_>, size: Size) -> io::Result<()> {
        let Some((runtime, launch, cwd)) = self.initial.take() else {
            return Ok(());
        };
        self.worker = Some(Worker::new(
            runtime,
            ui.waker(),
            self.store.history(&self.instance),
        )?);
        match launch {
            Launch::Attach(name) => self.send(Job::Join(name, None, size)),
            Launch::Local(command) => {
                let name = command
                    .first()
                    .and_then(|p| std::path::Path::new(p).file_stem())
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| io::Error::other(tr("The program name is missing")))?
                    .to_owned();
                self.start(Profile { name, command, cwd }, Lifetime::Temporary, size)
            }
            Launch::Ssh(dest) => self.start(profiles::ssh(&dest)?, Lifetime::Temporary, size),
            Launch::Restore | Launch::New | Launch::Profile(_) => {
                if matches!(launch, Launch::Restore) && self.settings.restore {
                    let layout = self.store.layout()?;
                    if !layout.tabs.is_empty() {
                        self.restoring = Some((layout.active, layout.groups));
                        self.dirty = true;
                        for mark in layout.tabs.into_iter().filter(|m| !m.temporary()) {
                            self.send(Job::Join(mark.name.clone(), Some(mark), size))?;
                        }
                        return Ok(());
                    }
                }
                let requested = match &launch {
                    Launch::Profile(name) => Some(name.as_str()),
                    _ => None,
                };
                let mut profile = self.local_profile(requested)?;
                if cwd.is_some() {
                    profile.cwd = cwd;
                }
                self.start(profile, Lifetime::Regular, size)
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

    fn remove(&mut self, index: usize) {
        self.chrome.reset();
        let group = self.groups.group(index);
        let keep_column = self.groups.range(group).len() > 1;
        self.groups.remove(index);
        let mut tab = self.tabs.remove(index);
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
    }

    fn persist(&mut self) -> io::Result<()> {
        // A divider drag can resize every frame. Save its final geometry only.
        if !self.dirty || self.restoring.is_some() || self.chrome.captured() {
            return Ok(());
        }
        let layout = if self.settings.restore {
            let mut layout = Layout::capture(self.tabs.iter().map(|tab| &tab.mark), &self.recent);
            if self.groups.len() > 1 {
                let names: Vec<_> = self.tabs.iter().map(|t| t.mark.name.as_str()).collect();
                layout.groups = self.groups.save(&names, |i| !self.tabs[i].temporary());
            }
            layout
        } else {
            Layout::default()
        };
        self.store.remember(&layout)?;
        self.dirty = false;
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
                    mut mark,
                    view,
                    size,
                    directory,
                }) => {
                    let mut pane = Pane::new(view, size, ui.waker())?;
                    pane.set_appearance(self.settings.skin, self.settings.colors());
                    if let Some(directory) = directory {
                        let entry = Entry {
                            directory,
                            profile: mark.label,
                        };
                        mark.label = format!("{} - {}", entry.folder_name(), entry.profile);
                        self.send(Job::History(Change::Opened(entry)))?;
                    }
                    let name = mark.name.clone();
                    self.chrome.reset();
                    let index = self.groups.insert(self.current());
                    self.tabs.insert(
                        index,
                        Tab {
                            mark,
                            pane,
                            unread: false,
                        },
                    );
                    self.select(&name);
                    true
                }
                Ok(Event::Local(local)) => {
                    self.palette.local = local;
                    true
                }
                Ok(Event::Folders(folders)) => {
                    self.flyout.folders = folders;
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
                Ok(Event::Ssh(hosts)) => {
                    self.palette.hosts = hosts;
                    true
                }
                Ok(Event::Stopping(mark)) => {
                    // Host acknowledged termination. EOF may already have
                    // removed this pane; never remove the new active tab.
                    if let Some(index) = self.tabs.iter().position(|tab| tab.mark == mark) {
                        self.remove(index);
                    }
                    true
                }
            };
            if refresh && self.palette.open() {
                self.palette
                    .populate(&self.tabs, &self.settings.keybindings);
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
                    self.message = Some(format!("{} · {e}", t.mark.name));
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
        if let Err(e) = self.store.configure(&settings) {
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
            self.send(Job::History(Change::Language))?;
        }
        if settings.language != self.settings.language
            || settings.keybindings != self.settings.keybindings
        {
            if self.palette.open() {
                self.palette.populate(&self.tabs, &settings.keybindings);
            }
            ui.waker().wake();
        }
        if settings.terminal_layout != self.settings.terminal_layout
            || settings.size != self.settings.size
        {
            ui.waker().wake();
        }
        if settings.ui_font_size != self.settings.ui_font_size {
            ui.set_text_scale(settings.ui_text_scale());
        }
        if settings.skin != self.settings.skin {
            ui.set_theme(settings.skin.ui());
        }
        let colors = settings.colors();
        if settings.skin != self.settings.skin || colors != self.settings.colors() {
            for tab in &mut self.tabs {
                tab.pane.set_appearance(settings.skin, colors);
            }
            ui.waker().wake();
        }
        let profiles_changed = settings.profiles != self.settings.profiles;
        if profiles_changed
            && let Some(edit) = Change::profile_edit(&self.settings.profiles, &settings.profiles)
        {
            self.send(Job::History(edit))?;
        }
        self.dirty |= settings.restore != self.settings.restore;
        self.settings = settings;
        if ui.window() == Window::MAIN
            && let Some(page) = &mut self.page
        {
            page.sync(&self.settings);
        }
        if profiles_changed {
            self.palette.local.clear();
            self.send(Job::Local(self.settings.profiles.clone()))?;
        }
        Ok(())
    }

    fn settings_frame(&mut self, ui: &mut Ui<'_>) -> io::Result<()> {
        // The independently minimized terminal may not receive frames.
        self.receive(ui)?;
        ui.set_title(format_args!("{} — TerraTerm", tr("Settings")));
        let page = self.page.get_or_insert_with(|| {
            chrome::taskbar::set_icon(ui);
            SettingsPage::new(&self.settings)
        });
        if std::mem::take(&mut self.new_profile) {
            page.new_profile(ui);
        }
        let event = ui.column().fill().gap(0.).children(|ui| {
            chrome::settings_bar(ui, self.settings.skin);
            page.ui(
                ui,
                self.settings.skin,
                &self.palette.local,
                &self.palette.hosts,
                &self.palette.ports,
            )
        });
        let launch = page.take_launch();
        match event {
            SettingsEvent::None => {}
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
        self.palette.close();
        self.flyout.open = false;
        ui.request_repaint();
        match action {
            Action::Show(page) => {
                match page {
                    Page::Sessions => {
                        self.palette.sessions.clear();
                        self.send(Job::Sessions)?;
                    }
                    Page::Local => self.send(Job::Local(self.settings.profiles.clone()))?,
                    Page::Ssh => self.send(Job::Ssh)?,
                    Page::Serial => self.send(Job::Ports)?,
                    _ => {}
                }
                self.palette.show(page, &self.tabs, &self.settings);
            }
            Action::OpenFolder => {
                let mut picker = FileDialog::open_folder().title(tr("Open folder…"));
                if let Some(last) = self.flyout.folders.first() {
                    picker = picker.directory(&last.directory);
                } else if let Ok(cwd) = std::env::current_dir() {
                    picker = picker.directory(cwd);
                }
                ui.show_file_dialog(PICK_FOLDER, picker);
            }
            Action::ForgetFolder(dir) => self.send(Job::History(Change::Forget(dir)))?,
            Action::Flyout => {
                self.send(Job::Local(self.settings.profiles.clone()))?;
                self.send(Job::Ssh)?;
                self.send(Job::Ports)?;
                self.send(Job::History(Change::Refresh))?;
                self.flyout.show(None);
            }
            Action::Settings | Action::NewProfile => {
                self.new_profile = matches!(action, Action::NewProfile);
                if self.page.is_none() {
                    self.send(Job::Local(self.settings.profiles.clone()))?;
                    self.send(Job::Ssh)?;
                    self.send(Job::Ports)?;
                }
                // CPUI only allows top-level windows to minimize independently.
                let height = ui.window_monitor().map_or(724., |monitor| {
                    (monitor.work_area.h - BAR_H).clamp(510. + BAR_H, 724.)
                });
                ui.open_window(
                    settings_window(),
                    cpui::Options::new(tr("Settings"))
                        .decorations(false)
                        .size(900, height)
                        .min_size(780, 510. + BAR_H)
                        .centered(),
                );
            }
            Action::Start(profile) => self.start(profile, Lifetime::Regular, size)?,
            Action::StartOnce(profile) => self.start(profile, Lifetime::Temporary, size)?,
            Action::Default | Action::Temporary => {
                let p = self.local_profile(None)?;
                let lifetime = if matches!(action, Action::Temporary) {
                    Lifetime::Temporary
                } else {
                    Lifetime::Regular
                };
                self.start(p, lifetime, size)?;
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
            Action::CloseTab(name) => self.tab_dialog(name, Page::Terminate),
            Action::Detach(name) => {
                if let Some(i) = if name.is_empty() {
                    self.current()
                } else {
                    self.tabs.iter().position(|t| t.mark.name == name)
                } {
                    self.remove(i);
                    ui.toast(tr("Detached · reconnect from Sessions"));
                }
            }
            Action::Find => {
                if let Some(i) = self.current() {
                    self.tabs[i].pane.find();
                }
            }
            Action::Fullscreen => self.mode(ui, Mode::Full),
            Action::Zen => self.mode(ui, Mode::Zen),
            Action::ConnectSerial(profile) => {
                let mut settings = self.settings.clone();
                settings.serial = self.palette.serial.clone();
                self.configure(ui, settings)?;
                self.start(profile, Lifetime::Temporary, size)?;
            }
            Action::Remove(name) => {
                self.palette.target(name);
                self.palette.show(Page::Forget, &self.tabs, &self.settings);
            }
            Action::Forget(name) => {
                self.send(Job::Forget(name))?;
                self.palette.sessions.clear();
                self.palette
                    .show(Page::Sessions, &self.tabs, &self.settings);
            }
            Action::Stop(mark) => self.send(Job::Terminate(mark))?,
            Action::Window => {
                std::process::Command::new(std::env::current_exe()?)
                    .args(["--instance", &self.instance, "--new"])
                    .spawn()?;
            }
            Action::Close => ui.request_close(),
            Action::DetachAll => {
                self.persist()?;
                ui.close_window();
            }
            Action::EndTemporary => {
                for i in 0..self.tabs.len() {
                    if self.tabs[i].temporary() {
                        self.send(Job::Terminate(self.tabs[i].mark.clone()))?;
                    }
                }
                self.close_pending = true;
            }
        }
        Ok(())
    }

    fn frame(&mut self, ui: &mut Ui<'_>) -> io::Result<()> {
        #[cfg(feature = "perf-counters")]
        crate::perf::frame(ui);
        self.taskbar.bind(ui);
        let (w, h) = ui.window_size();
        let top = if self.mode == Mode::Window { BAR_H } else { 0. };
        let rect = Rect::new(0., top, w, (h - top).max(1.));
        let layout = pane::render::Layout::new(ui, rect, &self.settings);
        let size = layout.size;
        if self.initial.is_some() {
            self.initialize(ui, size)?;
            self.send(Job::History(Change::Refresh))?;
        }
        self.receive(ui)?;
        if let Some((profile, temporary)) = self.profile_launch.take() {
            ui.focus_window();
            self.start(
                profile,
                if temporary {
                    Lifetime::Temporary
                } else {
                    Lifetime::Regular
                },
                size,
            )?;
        }
        if let Some([dir]) = ui.file_dialog_result(PICK_FOLDER) {
            self.send(Job::Local(self.settings.profiles.clone()))?;
            self.send(Job::History(Change::Refresh))?;
            self.flyout.show(Some(dir.clone()));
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
            if self.tabs.iter().any(Tab::temporary) {
                self.flyout.open = false;
                self.palette
                    .show(Page::CloseWindow, &self.tabs, &self.settings);
            } else {
                self.persist()?;
                ui.close_window();
                return Ok(());
            }
        }
        self.groups.cards(rect, &mut self.cards);
        let locked = self.palette.open()
            || self.flyout.open
            || self.close_pending
            || self.restoring.is_some();
        let cancelled =
            (self.chrome.captured() || self.chrome.confirming()) && ui.take_key(Key::Escape);
        if locked || cancelled || ui.input().cancel || !ui.window_focused() {
            self.chrome.cancel();
        }
        let mut action = None;
        if !locked && !cancelled && !self.chrome.captured() {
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
            action = self
                .settings
                .keybindings
                .pressed(ui.input())
                .and_then(|command| palette::shortcut(command, &self.recent));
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
                    &mut self.flyout.anchor,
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
                        && !cancelled
                        && !self.chrome.captured()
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
                                let result = tab.pane.ui(ui, grid, &self.settings, interactive);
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
        self.dirty |=
            self.chrome
                .finish_drag(ui, &mut self.tabs, &mut self.groups, &self.cards, skin);
        let picked = self.palette.ui(ui, &self.tabs, &self.settings);
        let flown = self.flyout.ui(
            ui,
            self.settings.skin,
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
        let result = if ui.window() == Window::MAIN {
            self.frame(ui)
        } else {
            self.settings_frame(ui)
        };
        if let Err(e) = result {
            ui.toast(e).danger();
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window != Window::MAIN
            || (!self.dirty
                && self.worker.as_ref().is_none_or(|w| w.pending == 0)
                && !self.tabs.iter().any(Tab::temporary))
        {
            return true;
        }
        self.close_pending = true;
        false
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !app.windows().contains(&Window::MAIN) {
            app.quit();
            return;
        }
        if self.profile_launch.is_some() && app.is_window_minimized(Window::MAIN) {
            app.focus_window(Window::MAIN);
        }
        if self.page.is_some() && !app.windows().contains(&settings_window()) {
            self.page = None;
        }
        // Visible windows drain once in frame(), not again on every reader
        // wake. Hidden terminals must still answer VT queries and release buffers.
        if !app.is_window_visible(Window::MAIN) || app.is_window_minimized(Window::MAIN) {
            self.update_tabs();
        }
    }
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        let id = tag & !pane::BACKGROUND;
        if let Some(tab) = self.tabs.iter().find(|tab| tab.pane.id() == id) {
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
