// SPDX-License-Identifier: GPL-3.0-or-later
//! Build searchable rows from the current workspace snapshot.
use super::*;

impl Palette {
    pub fn populate(&mut self, tabs: &[Tab], settings: &Settings, catalog: &Catalog) {
        use Action::*;
        if let Surface::Remote(picker) = &mut self.surface {
            picker.serial_visibility(settings.show_serial, &mut self.items);
            return;
        }
        let Surface::Page(page) = self.surface else {
            return;
        };
        // These pages are populated from the pinned host identity, not local
        // terminal discovery events arriving while the picker is open.
        if matches!(
            page,
            Page::RemoteHosts | Page::HostActions | Page::HostSessions
        ) {
            return;
        }
        let keys = &settings.keybindings;
        self.confirm_stop = None;
        self.items.clear();
        match page {
            Page::Commands => {
                let session = tr("Session");
                let view = tr("View");
                let window = tr("Window");
                let current = self.current(tabs);
                let mut add = |label: &'static str, icon, group, action, key: &str| {
                    let mut item = Item::new(label, "", Some(icon), Some(action)).group(group);
                    if !key.is_empty() {
                        item = item.kbd(key);
                    }
                    self.items.push(item);
                };
                for (command, icon, group) in [
                    (Command::Choose, Icon::Terminal, session),
                    (Command::Recent, Icon::History, session),
                    (Command::OpenFolder, Icon::FolderOpen, session),
                    (Command::NewTab, Icon::Plus, session),
                    (Command::Ssh, Icon::Globe, session),
                    (Command::QuickSsh, Icon::ArrowUpRight, session),
                    (Command::Serial, Icon::Usb, session),
                    (Command::Sessions, Icon::Layers, session),
                    (Command::RemoteHosts, Icon::Server, session),
                    (Command::Tabs, Icon::List, session),
                    (Command::Details, Icon::Info, session),
                    (Command::CloseTab, Icon::Close, session),
                    (Command::Detach, Icon::Unlink, session),
                    (Command::Dashboard, Icon::Sidebar, view),
                    (Command::Find, Icon::Search, view),
                    (Command::Settings, Icon::Settings, view),
                    (Command::Fullscreen, Icon::Expand, view),
                    (Command::Zen, Icon::Shrink, view),
                    (Command::Forwards, Icon::ArrowLeftRight, session),
                    (Command::SerialSettings, Icon::Usb, session),
                ] {
                    if let Some(action) = command.action(current, &[]) {
                        add(command.label(), icon, group, action, keys.label(command));
                    }
                }
                add(tr("New profile…"), Icon::Plus, session, NewProfile, "");
                add(tr("New SSH host…"), Icon::Plus, session, NewSsh, "");
                add(tr("Add remote host"), Icon::Plus, session, AddRemote, "");
                add(
                    tr("Service settings"),
                    Icon::Server,
                    view,
                    ServiceSettings,
                    "",
                );
                add(tr("SSH settings"), Icon::Globe, view, SshSettings, "");
                use crate::ui::action::Sidebar as Panel;
                for (label, icon, command) in [
                    ("Show local sidebar", Icon::Laptop, Panel::Local),
                    ("Show remote sidebar", Icon::Server, Panel::Remote),
                    ("Refresh sidebar", Icon::Refresh, Panel::Refresh),
                    ("Pin or unpin sidebar", Icon::Pin, Panel::TogglePin),
                    ("Widen sidebar", Icon::ArrowRight, Panel::Wider),
                    ("Narrow sidebar", Icon::ArrowLeft, Panel::Narrower),
                    ("Reset sidebar width", Icon::Refresh, Panel::Reset),
                ] {
                    add(tr(label), icon, view, Sidebar(command), "");
                }
                if let Some(tab) = current {
                    sessions::tab_commands(tab, |label, icon, action| {
                        let group = if matches!(action, MoveToWindow(_)) {
                            window
                        } else {
                            session
                        };
                        add(label, icon, group, action, "");
                    });
                }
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
            Page::Tabs => {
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
            Page::Local => {
                for p in settings.disabled.shells(&catalog.local) {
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
                ] {
                    self.items
                        .push(Item::new(label, "", Some(icon), Some(action)));
                }
                if settings.show_serial {
                    self.items.push(Item::new(
                        tr("Local Serial"),
                        "",
                        Some(Icon::Usb),
                        Some(Show(Page::Serial)),
                    ));
                }
            }
            Page::Ssh => {
                self.items.push(Item::new(
                    tr("Connect by address…"),
                    "",
                    Some(Icon::ArrowUpRight),
                    Some(Show(Page::QuickSsh)),
                ));
                for (index, host) in settings.disabled.hosts(&catalog.hosts) {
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
            Page::Sessions => {
                for tab in tabs.iter().filter(|tab| tab.embedded()) {
                    let mut item = Item::new(
                        tab.label(),
                        tr("Temporary · russh"),
                        Some(Icon::Globe),
                        Some(Select(tab.mark.name.clone())),
                    );
                    item.host_pid = Some(tab.mark.pid);
                    item.session = Some(SessionRow::Embedded(tab.pane.id()));
                    item.search.push(' ');
                    item.search.push_str(
                        &crate::ui::session::Control::for_seat(Some(tab), true)
                            .label()
                            .to_lowercase(),
                    );
                    self.items.push(item);
                }
                for (index, s) in catalog.sessions.iter().enumerate() {
                    let host = s.host.as_ref();
                    let identity = host.map(|h| Identity::local(&s.name, h.pid));
                    let own = identity.and_then(|id| tabs.iter().find(|tab| id.owns(tab)));
                    let (hint, action) = match s.status {
                        Status::Attached if own.is_some() => {
                            (tr("Switch"), Some(Select(s.name.clone())))
                        }
                        Status::Attached => (
                            tr("Switch / view"),
                            identity.map(|id| id.open(&s.name, true).action()),
                        ),
                        Status::Detached => (
                            tr("Reconnect"),
                            identity.map(|id| id.open(&s.name, false).action()),
                        ),
                        Status::Exited | Status::Unavailable => continue,
                    };
                    let profile = profile_name(&catalog.local, &s.command);
                    let (label, detail) = if let Some(link) = serial::from_command(&s.command) {
                        let current = own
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
                    let mut item = Item::new(label, detail, Some(icon(&s.command)), action);
                    if let Some(host) = host {
                        item.session = Some(SessionRow::Local(index));
                        let control = crate::ui::session::Control::for_seat(own, host.attached);
                        item.search.push(' ');
                        item.search.push_str(&control.label().to_lowercase());
                        if own.is_some_and(|tab| !tab.resident) {
                            item.search.push(' ');
                            item.search.push_str(&tr("Temporary").to_lowercase());
                        }
                        if let Some(title) = own
                            .and_then(|tab| tab.pane.title())
                            .or_else(|| host.extra.get("title")?.as_str())
                        {
                            item.search.push(' ');
                            item.search.push_str(&title.to_lowercase());
                        }
                    }
                    if own.is_some() || s.status == Status::Detached {
                        item.host_pid = host.map(|h| h.pid);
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
            Page::Recent => Item::append_history(
                &mut self.items,
                catalog.entries.iter().enumerate().map(Item::launch),
            ),
            _ => {}
        }
    }
}
