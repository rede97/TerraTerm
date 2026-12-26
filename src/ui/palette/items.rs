// SPDX-License-Identifier: GPL-3.0-or-later
//! Build searchable rows from the current workspace snapshot.
use super::*;

impl Palette {
    pub fn populate(&mut self, tabs: &[Tab], settings: &Settings, catalog: &Catalog) {
        use Action::*;
        let Surface::Page(page) = self.surface else {
            return;
        };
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
                    (tr("Local Serial"), Icon::Usb, Show(Page::Serial)),
                ] {
                    self.items
                        .push(Item::new(label, "", Some(icon), Some(action)));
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
                    )
                    .group(tr("Running sessions"));
                    item.host_pid = Some(tab.mark.pid);
                    self.items.push(item);
                }
                for s in &catalog.sessions {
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
                    let mut item = Item::new(label, detail, Some(icon(&s.command)), action)
                        .group(tr("Running sessions"));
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
            _ => {}
        }
        if page.has_history() {
            self.items.extend(catalog.entries.iter().map(Item::launch));
        }
    }
}
