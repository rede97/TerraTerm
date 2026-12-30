// SPDX-License-Identifier: GPL-3.0-or-later
//! Translate UI actions into workspace jobs; the views never own the registry.
use super::*;
use crate::ui::{
    action::{HostCommand, Sidebar},
    session::Session,
};

impl Workspace {
    fn target_index(&self, name: &str) -> Option<usize> {
        if name.is_empty() {
            self.current()
        } else {
            self.tabs.iter().position(|tab| tab.mark.name == name)
        }
    }

    fn tab_dialog(&mut self, name: &str, page: Page) {
        if let Some(index) = self.target_index(name) {
            self.palette.target(Some(self.tabs[index].pane.id()));
            self.palette
                .show(page, &self.tabs, &self.settings, &self.catalog);
        }
    }

    fn load_hosts(&mut self) -> io::Result<()> {
        self.dashboard.hosts.reload();
        self.send(Job::Ssh(self.ssh_path.clone()))
    }

    fn show_page(&mut self, page: Page, shift: bool) -> io::Result<()> {
        match page {
            Page::Commands => self
                .palette
                .target(self.current().map(|i| self.tabs[i].pane.id())),
            Page::Sessions => {
                self.send(Job::Sessions)?;
                self.send(Job::History(Change::Refresh))?;
            }
            Page::Recent => self.send(Job::History(Change::Refresh))?,
            Page::RemoteHosts => {
                self.load_hosts()?;
                self.palette.remote_hosts(self.dashboard.hosts.pins());
                return Ok(());
            }
            Page::Local => self.send(Job::Local)?,
            Page::Ssh | Page::QuickSsh => self.send(Job::Ssh(self.ssh_path.clone()))?,
            Page::Serial => {
                self.send(Job::Local)?;
                self.send(Job::Ports)?;
            }
            _ => {}
        }
        if page == Page::QuickSsh {
            self.palette.quick_ssh(shift);
        } else {
            self.palette
                .show(page, &self.tabs, &self.settings, &self.catalog);
        }
        Ok(())
    }

    fn open_settings(&mut self, ui: &mut Ui<'_>, action: Action) -> io::Result<()> {
        match action {
            Action::ServiceSettings => self.settings_target = Some(SettingsTarget::Service),
            Action::SshSettings => self.settings_target = Some(SettingsTarget::Ssh),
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
        Ok(())
    }

    fn duplicate(&mut self, ui: &mut Ui<'_>, id: u32, size: Size) -> io::Result<()> {
        let Some(tab) = self.tabs.iter().find(|tab| tab.pane.id() == id) else {
            return Ok(());
        };
        if !tab.kind().can_duplicate() {
            self.action(ui, Session::tab(tab).actions(), size)?;
        } else if let Some(ssh) = tab.pane.ssh() {
            self.embedded(ui, (*ssh.destination).clone(), size)?;
        } else if let Some(draft) = &tab.serial {
            let mut draft = draft.clone();
            draft.link.port.clear();
            self.send(Job::Ports)?;
            self.palette.edit_serial(draft, None);
        } else {
            self.send(Job::Duplicate(tab.mark.clone(), size))?;
        }
        Ok(())
    }

    fn detach(&mut self, ui: &mut Ui<'_>, name: &str) {
        let Some(index) = self.target_index(name) else {
            return;
        };
        match self.tabs[index].kind() {
            Kind::Viewer | Kind::Controller => {
                crate::diagnostics::event("shared.detach");
                self.remove(index);
            }
            Kind::Russh => {
                ui.toast(tr("Built-in SSH is temporary and cannot detach."));
            }
            Kind::Shell | Kind::Serial => {
                crate::diagnostics::event("local.detach");
                self.remove(index);
                ui.toast(tr("Detached · reconnect from Sessions"));
            }
        }
    }

    fn host_command(
        &mut self,
        ui: &mut Ui<'_>,
        pin: Box<crate::remote::pins::Pin>,
        command: HostCommand,
    ) -> io::Result<()> {
        let state = self
            .dashboard
            .hosts
            .state(&pin)
            .ok_or_else(|| io::Error::other(tr("SSH profile missing, changed or disabled")))?;
        match command {
            HostCommand::Configure => self.palette.host_actions(&pin, state),
            HostCommand::Sessions => {
                if !state.connected {
                    self.dashboard.hosts.apply(
                        ui,
                        &pin,
                        HostCommand::Connect,
                        &self.settings,
                        &self.catalog,
                        self.remote.client(ui),
                    )?;
                }
                self.palette.host_sessions(pin);
            }
            HostCommand::NewSession => {
                let target = pin.target(&self.settings, &self.catalog.hosts)?;
                self.palette.new_remote(
                    self.remote.client(ui),
                    Box::new(target),
                    None,
                    self.settings.show_serial,
                )?;
            }
            HostCommand::History => {
                if !state.recent {
                    return Err(io::Error::other(tr("Unavailable on this service")));
                }
                let target = pin.target(&self.settings, &self.catalog.hosts)?;
                self.palette
                    .host_history(pin, target, self.remote.client(ui))?;
            }
            other => {
                // Keyboard actions also work before the sidebar has ever opened.
                // Keep dialogs anchored to their host, not to a local terminal.
                self.dashboard.open = true;
                self.dashboard.remote = true;
                self.dashboard.hosts.apply(
                    ui,
                    &pin,
                    other,
                    &self.settings,
                    &self.catalog,
                    self.remote.client(ui),
                )?;
            }
        }
        Ok(())
    }

    fn sidebar_action(&mut self, ui: &mut Ui<'_>, command: Sidebar) -> io::Result<()> {
        let load = !self.dashboard.open || !self.dashboard.remote;
        self.dashboard.open = true;
        match command {
            Sidebar::Remote | Sidebar::Local => {
                self.dashboard.remote = matches!(command, Sidebar::Remote);
                self.dashboard.next_sample = None;
            }
            Sidebar::Refresh if self.dashboard.remote => {
                self.load_hosts()?;
                self.dashboard.hosts.refresh_connected();
                return Ok(());
            }
            Sidebar::Refresh => self.dashboard.next_sample = None,
            Sidebar::TogglePin => self.dashboard.pinned = !self.dashboard.pinned,
            Sidebar::Wider | Sidebar::Narrower | Sidebar::Reset => {
                let mut preferred = self.settings.sidebar_width;
                self.dashboard.adjust(ui, command, &mut preferred);
                self.save_sidebar_width(ui, preferred)?;
            }
        }
        if load && self.dashboard.remote {
            self.load_hosts()?;
        }
        Ok(())
    }

    pub(super) fn action(&mut self, ui: &mut Ui<'_>, action: Action, size: Size) -> io::Result<()> {
        if let Action::Host(pin, command @ (HostCommand::Connect | HostCommand::Disconnect)) =
            &action
            && self.palette.resume_host_list()
        {
            ui.request_repaint();
            return self.dashboard.hosts.apply(
                ui,
                pin,
                *command,
                &self.settings,
                &self.catalog,
                self.remote.client(ui),
            );
        }
        let parent = self.palette.take_parent(&action);
        if !action.keeps_palette(self.palette.showing_sessions()) {
            self.palette.close();
        }
        self.flyout.open = false;
        ui.request_repaint();
        if !action.keeps_dashboard() {
            self.dashboard.dismiss_float();
        }
        match action {
            Action::Dashboard => {
                self.dashboard.toggle();
                if self.dashboard.remote && self.dashboard.open {
                    self.load_hosts()?;
                }
            }
            Action::Sidebar(command) => self.sidebar_action(ui, command)?,
            Action::LoadHosts => self.load_hosts()?,
            Action::AddRemote => {
                self.dashboard.open = true;
                self.dashboard.remote = true;
                self.dashboard.hosts.add(ui, &self.instance);
                self.send(Job::Ssh(self.ssh_path.clone()))?;
            }
            Action::Host(pin, command) => self.host_command(ui, pin, command)?,
            Action::NewRemote(target, location) => self.palette.new_remote(
                self.remote.client(ui),
                target,
                location,
                self.settings.show_serial,
            )?,
            Action::RemoteChoice(choice) => {
                if let Some(next) = self.palette.remote_choice(ui, choice)? {
                    self.action(ui, next, size)?;
                }
            }
            Action::SessionActions(session) => {
                self.palette
                    .session_actions(session, &self.instance, &self.tabs, &self.settings);
            }
            Action::Inspect(session, confirm) => {
                self.palette.inspect(
                    ui,
                    &self.runtime,
                    self.remote.client(ui),
                    &self.instance,
                    &self.tabs,
                    session,
                    confirm,
                );
            }
            Action::EditRemote(target, edit) => {
                self.dashboard
                    .hosts
                    .edit(target, edit, self.remote.client(ui))?
            }
            Action::Access(open) => self.locate = Some(*open),
            Action::Claim(id) => {
                if let Some(index) = self.target_index(&id) {
                    let tab = &self.tabs[index];
                    if tab.kind() == Kind::Viewer
                        && let Some(identity) = Identity::of(tab)
                    {
                        let label = tab
                            .mark
                            .label
                            .strip_prefix(&format!("{} · ", tr("Read only")))
                            .unwrap_or(&tab.mark.label);
                        self.locate = Some(identity.open(label, false));
                    }
                }
            }
            Action::Show(page) => self.show_page(page, ui.input().shift)?,
            Action::OpenFolder(profile) => {
                let initial = self
                    .catalog
                    .entries
                    .iter()
                    .find(|entry| entry.serial.is_none())
                    .map(|last| last.directory.clone())
                    .or_else(|| std::env::current_dir().ok());
                self.picker = Some(Picker::open(ui, profile, initial)?);
            }
            Action::OpenWith(folder) => {
                self.send(Job::Local)?;
                self.palette
                    .show_folder(folder, &self.tabs, &self.settings, &self.catalog);
            }
            Action::Replay(id) => self.send(Job::Replay(id, size))?,
            Action::ForgetRecent(id) => self.send(Job::History(Change::Forget(id)))?,
            Action::ClearRecent => self.send(Job::History(Change::Clear))?,
            Action::Flyout => {
                self.send(Job::Local)?;
                self.send(Job::Ssh(self.ssh_path.clone()))?;
                if self.settings.show_serial {
                    self.send(Job::Ports)?;
                }
                self.send(Job::History(Change::Refresh))?;
                self.flyout.open = true;
            }
            Action::Settings
            | Action::ServiceSettings
            | Action::SshSettings
            | Action::NewProfile
            | Action::NewSsh => self.open_settings(ui, action)?,
            Action::Start(profile) => self.start(profile, LaunchHistory::Record, size)?,
            Action::StartSsh(index) => {
                let host = &self.catalog.hosts[index];
                if ui.input().shift {
                    self.embedded(ui, host.spec.clone(), size)?;
                } else {
                    self.start(host.openssh()?, LaunchHistory::Skip, size)?;
                }
            }
            Action::OpenSsh(profile) => self.start(profile, LaunchHistory::Skip, size)?,
            Action::Embedded(host) => self.embedded(ui, *host, size)?,
            Action::Forwards(name) => self.tab_dialog(&name, Page::Forwards),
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
            Action::Duplicate(id) => self.duplicate(ui, id, size)?,
            Action::ToggleResident(id) => {
                if let Some(tab) = self
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.pane.id() == id && tab.hosted())
                {
                    tab.resident = !tab.resident;
                    self.dirty = true;
                }
            }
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
            Action::Details(name) => {
                if let Some(index) = self.target_index(&name) {
                    let session = Session::tab(&self.tabs[index]);
                    self.palette.inspect(
                        ui,
                        &self.runtime,
                        self.remote.client(ui),
                        &self.instance,
                        &self.tabs,
                        session.into(),
                        false,
                    );
                }
            }
            Action::CloseTab(name) => {
                if let Some(index) = self.target_index(&name)
                    && self.tabs[index].shared()
                {
                    self.remove(index);
                } else {
                    self.tab_dialog(&name, Page::Terminate);
                }
            }
            Action::Detach(name) => self.detach(ui, &name),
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
                self.send(Job::Serial(link, size))?;
            }
            Action::SerialRecipe(recipe) => {
                self.send(Job::Ports)?;
                let draft = self
                    .settings
                    .serials
                    .draft(&self.settings.serial_profile, recipe);
                self.palette.edit_serial(draft, None);
            }
            Action::SerialEdit(name) => {
                if let Some(i) = self.target_index(&name)
                    && let Some(link) = &self.tabs[i].serial
                {
                    self.palette
                        .edit_serial(link.clone(), Some(self.tabs[i].mark.clone()));
                }
            }
            Action::ConnectSerial(mark, draft) => self.send(match mark {
                Some(mark) => Job::ConfigureSerial(mark, *draft),
                None => Job::Serial(draft.link, size),
            })?,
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
                if self.exporting() {
                    self.close_pending = true;
                } else {
                    ui.close_window();
                }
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
        if let Some(parent) = parent {
            self.palette.return_to(parent);
        }
        Ok(())
    }
}
