// SPDX-License-Identifier: GPL-3.0-or-later
//! A launcher is bound to one remote namespace. Its paths and argv never enter the local runtime.
use super::{
    Action, CHROME_MONO, FS_LABEL, Icon, Item, Key, Page, Palette, Surface, Tokens, Ui, kit,
    profile::{Edit, Editor},
    tr,
};
use crate::{
    remote::{
        self, Location,
        catalog::{self, Catalog, Folders, Profiles, Request},
    },
    ui::{action::RemoteChoice, session::Open},
};
use std::io;

// Snapshot indices: saved templates, then discovered programs, then login.
// Replace it only on the top-level page, never while picking a location.
enum View {
    Programs,
    Folders { shell: Option<usize>, path: String },
    Serial(usize),
    Editor(Editor),
}

pub(super) struct Launcher {
    client: remote::Client,
    target: Box<remote::Target>,
    request: Option<Request<Catalog>>,
    profiles: Profiles,
    view: View,
    location: Option<Location>,
    previous: (String, usize),
    select_after_save: Option<String>,
    show_serial: bool,
}

fn row(
    label: impl Into<String>,
    meta: impl Into<String>,
    icon: Icon,
    choice: RemoteChoice,
) -> Item {
    Item::new(label, meta, Some(icon), Some(Action::RemoteChoice(choice)))
}

fn programs(
    items: &mut Vec<Item>,
    profiles: &Profiles,
    location: Option<&Location>,
    show_serial: bool,
) {
    use RemoteChoice::*;
    items.clear();
    let port = matches!(location, Some(Location::Serial(_)));
    if !port && let Some(login) = &profiles.login {
        let index = profiles.saved.len() + profiles.discovered.len();
        items.push(
            row(&login.name, &login.command[0], Icon::Terminal, Shell(index))
                .group(tr("Default shell")),
        );
    }
    for (i, p) in profiles
        .saved
        .iter()
        .chain(&profiles.discovered)
        .enumerate()
    {
        let group = if i < profiles.saved.len() {
            tr("Custom profiles")
        } else {
            tr("Discovered profiles")
        };
        let item = if let Some(link) = crate::serial::from_command(&p.command) {
            // Explicitly choosing a serial history entry stays available even
            // when the general launcher hides serial connections.
            if !port && (!show_serial || location.is_some()) {
                continue;
            }
            row(&p.name, crate::serial::profile(&link), Icon::Usb, Serial(i))
        } else {
            if port {
                continue;
            }
            // Only the editor may display the argument list.
            let program: String = p.command[0]
                .chars()
                .filter(|&c| !remote::control(c))
                .take(512)
                .collect();
            row(&p.name, program, Icon::Terminal, Shell(i))
        };
        items.push(item.group(group));
    }
    if port {
        if items.is_empty() {
            items.push(Item::new(
                tr("No saved serial profiles on this host"),
                "",
                Some(Icon::Usb),
                None,
            ));
        }
        return;
    }
    let options = tr("Launch options");
    items.push(row(tr("New remote profile…"), "", Icon::Plus, Edit(None)).group(options));
    items.push(row(tr("Open folder…"), "", Icon::FolderOpen, Browse(None)).group(options));
}

// The empty path denotes the server's drive list, never a launch directory.
fn parent(path: &str) -> Option<&str> {
    let unix = path.starts_with('/');
    let sep = if unix { '/' } else { '\\' };
    let root = if unix { 1 } else { 3 };
    let path = path.trim_end_matches(sep);
    if path.len() < root {
        return (!unix && !path.is_empty()).then_some("");
    }
    let end = path.rfind(sep)?.max(root);
    path.get(..end)
}

fn typed_path(home: &str, input: &str) -> Option<String> {
    let input = input.trim();
    let unix = home.starts_with('/');
    if input == "~" {
        return Some(home.to_owned());
    }
    if let Some(rest) = input.strip_prefix("~/").or_else(|| {
        if unix {
            None
        } else {
            input.strip_prefix("~\\")
        }
    }) {
        let sep = if unix { '/' } else { '\\' };
        let path = format!("{}{sep}{rest}", home.trim_end_matches(sep));
        return Some(if unix { path } else { path.replace('/', "\\") });
    }
    if unix {
        return input.starts_with('/').then(|| input.to_owned());
    }
    if input.as_bytes().get(1) != Some(&b':') {
        return None;
    }
    let path = input.replace('/', "\\");
    catalog::absolute(&path).then_some(path)
}

fn folders(items: &mut Vec<Item>, page: Folders, launch: bool) {
    use RemoteChoice::*;
    if !items.is_empty() {
        // A subsequent page replaces only the More row, keeping prior matches searchable.
        items.pop();
    } else if !page.path.is_empty() {
        let label = if launch {
            tr("Use this folder")
        } else {
            tr("Select this folder")
        };
        items.push(row(label, "", Icon::Check, Here));
        if let Some(up) = parent(&page.path) {
            items.push(row(
                "..",
                if up.is_empty() {
                    tr("Drives")
                } else {
                    tr("Parent folder")
                },
                Icon::ArrowUp,
                Enter(up.into()),
            ));
        }
    }
    for entry in page.entries {
        items.push(row(entry.name, "", Icon::Folder, Enter(entry.path)));
    }
    if let Some(next) = page.next {
        items.push(row(tr("More folders…"), "", Icon::ChevronRight, More(next)));
    }
}

impl Launcher {
    pub(super) fn serial_visibility(&mut self, show: bool, items: &mut Vec<Item>) {
        if self.show_serial != show {
            self.show_serial = show;
            if matches!(self.view, View::Programs) && self.request.is_none() {
                programs(items, &self.profiles, self.location.as_ref(), show);
            }
        }
    }

    fn destination(&self) -> &str {
        match &self.location {
            Some(Location::Shell(path) | Location::Serial(path)) => path,
            None => &self.profiles.home,
        }
    }

    pub(super) fn nested(&self) -> bool {
        !matches!(self.view, View::Programs)
    }

    pub(super) fn browsing(&self) -> bool {
        matches!(self.view, View::Folders { .. })
    }

    pub(super) fn jump(&self, query: &str) -> Option<String> {
        if !self.browsing() {
            return None;
        }
        typed_path(&self.profiles.home, query)
    }

    pub(super) fn editable_count(&self) -> usize {
        if self.nested() {
            0
        } else {
            self.profiles.saved.len()
        }
    }

    fn launch(&self, index: usize, location: Location) -> Action {
        Open {
            label: format!(
                "{} · {}",
                self.target.host.alias,
                self.profiles.get(index).name
            ),
            target: Some((*self.target).clone()),
            launch: self.profiles.launch(index, location),
            focus_only: false,
        }
        .action()
    }

    fn header(&self, ui: &mut Ui<'_>, t: &Tokens) -> Option<RemoteChoice> {
        let mut action = None;
        ui.row()
            .w_fill()
            .px(10.)
            .py(4.)
            .items_center()
            .gap(8.)
            .children(|ui| {
                if self.nested() {
                    if kit::chrome_button(ui, t, Icon::ChevronLeft, tr("Back"), "Esc") {
                        action = Some(RemoteChoice::Back);
                    }
                } else {
                    ui.icon(Icon::Server).size(15.).text_color(t.muted);
                }
                ui.column().max_w(146.).children(|ui| {
                    ui.text(&self.target.host.alias)
                        .font_weight(super::WEIGHT_TITLE)
                        .text_size(FS_LABEL)
                        .truncate()
                        .text_color(t.text);
                });
                kit::namespace(ui, t, &self.target.service);
                let detail = match &self.view {
                    View::Programs => self.destination(),
                    View::Folders { shell, path } => {
                        if let Some(index) = shell {
                            ui.text(&self.profiles.get(*index).name)
                                .text_size(FS_LABEL)
                                .text_color(t.muted);
                        }
                        if path.is_empty() { tr("Drives") } else { path }
                    }
                    View::Serial(index) => &self.profiles.get(*index).name,
                    View::Editor(editor) => {
                        if editor.original().is_some() {
                            tr("Edit profile")
                        } else {
                            tr("New profile")
                        }
                    }
                };
                let hit = ui
                    .text(detail)
                    .font(CHROME_MONO)
                    .w_fill()
                    .truncate()
                    .text_size(FS_LABEL)
                    .text_color(t.muted)
                    .response();
                ui.tooltip(&hit, detail);
                if self.browsing()
                    && detail != self.profiles.home
                    && kit::chrome_button(ui, t, Icon::FolderOpen, tr("Home directory"), "~")
                {
                    action = Some(RemoteChoice::Enter(self.profiles.home.clone()));
                }
                if !self.nested()
                    && self.request.is_none()
                    && (kit::chrome_button(ui, t, Icon::Refresh, tr("Refresh"), "F5")
                        || ui.input().preedit.is_empty() && ui.take_key(Key::F5))
                {
                    action = Some(RemoteChoice::Refresh);
                }
            });
        action
    }
}

impl Palette {
    pub fn new_remote(
        &mut self,
        client: &remote::Client,
        target: Box<remote::Target>,
        location: Option<Location>,
        show_serial: bool,
    ) -> io::Result<()> {
        let request = catalog::profiles(&target, client)?;
        self.begin(Surface::Remote(Box::new(Launcher {
            client: client.clone(),
            target,
            request: Some(request),
            profiles: Profiles::default(),
            view: View::Programs,
            location,
            previous: Default::default(),
            select_after_save: None,
            show_serial,
        })));
        Ok(())
    }

    pub fn remote_choice(
        &mut self,
        ui: &mut Ui<'_>,
        pick: RemoteChoice,
    ) -> io::Result<Option<Action>> {
        use RemoteChoice::*;
        let Surface::Remote(picker) = &mut self.surface else {
            unreachable!()
        };
        if matches!(pick, Browse(_) | Serial(_) | Edit(_)) {
            picker.previous = (std::mem::take(&mut self.query), self.selected);
        }
        let mut restore = false;
        match pick {
            Shell(i) => {
                return Ok(Some(
                    picker.launch(i, Location::Shell(picker.destination().to_owned())),
                ));
            }
            Here => match &picker.view {
                View::Serial(i) => {
                    return Ok(Some(
                        picker.launch(*i, Location::Serial(self.query.trim().into())),
                    ));
                }
                View::Folders {
                    shell: Some(i),
                    path,
                } => {
                    return Ok(Some(picker.launch(*i, Location::Shell(path.clone()))));
                }
                View::Folders { shell: None, path } => {
                    picker.location = Some(Location::Shell(path.clone()));
                    picker.view = View::Programs;
                    programs(
                        &mut self.items,
                        &picker.profiles,
                        picker.location.as_ref(),
                        picker.show_serial,
                    );
                }
                _ => unreachable!(),
            },
            Browse(shell) => {
                picker.request = Some(catalog::folders(
                    &picker.target,
                    picker.destination(),
                    None,
                    &picker.client,
                )?);
                picker.view = View::Folders {
                    shell,
                    path: picker.destination().to_owned(),
                };
                self.items.clear();
            }
            Serial(i) => {
                if let Some(Location::Serial(port)) = &picker.location {
                    return Ok(Some(picker.launch(i, Location::Serial(port.clone()))));
                }
                picker.view = View::Serial(i);
            }
            Edit(index) => {
                let original = index.map(|i| picker.profiles.saved[i].clone());
                picker.view =
                    View::Editor(Editor::new(original, picker.profiles.home.starts_with('/')));
            }
            Enter(path) => {
                let View::Folders { path: here, .. } = &mut picker.view else {
                    unreachable!()
                };
                picker.request = Some(catalog::folders(
                    &picker.target,
                    &path,
                    None,
                    &picker.client,
                )?);
                *here = path;
                self.items.clear();
            }
            More(cursor) => {
                let View::Folders { path, .. } = &picker.view else {
                    unreachable!()
                };
                picker.request = Some(catalog::folders(
                    &picker.target,
                    path,
                    Some(&cursor),
                    &picker.client,
                )?);
                self.focus_search = true;
                self.error.clear();
                ui.request_repaint();
                return Ok(None);
            }
            Refresh => {
                picker.request = Some(catalog::profiles(&picker.target, &picker.client)?);
                picker.view = View::Programs;
                self.items.clear();
            }
            Back => {
                if picker.request.is_some() && matches!(picker.view, View::Editor(_)) {
                    return Ok(None);
                }
                picker.request = None;
                picker.select_after_save = None;
                picker.view = View::Programs;
                programs(
                    &mut self.items,
                    &picker.profiles,
                    picker.location.as_ref(),
                    picker.show_serial,
                );
                restore = true;
            }
        }
        self.error.clear();
        if restore {
            (self.query, self.selected) = std::mem::take(&mut picker.previous);
        } else {
            self.query.clear();
            self.selected = 0;
        }
        self.focus_search = true;
        ui.request_repaint();
        Ok(None)
    }

    pub(super) fn remote_list(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        tabs: &[super::Tab],
    ) -> Option<Action> {
        let Surface::Remote(picker) = &mut self.surface else {
            unreachable!()
        };
        if let Some(reply) = picker.request.as_mut().and_then(Request::poll) {
            picker.request = None;
            match reply {
                Ok(Catalog::Changed) => return Some(Action::RemoteChoice(RemoteChoice::Refresh)),
                Ok(Catalog::Profiles(profiles)) => {
                    programs(
                        &mut self.items,
                        &profiles,
                        picker.location.as_ref(),
                        picker.show_serial,
                    );
                    self.selected = picker
                        .select_after_save
                        .take()
                        .and_then(|name| {
                            self.items.iter().position(|item| {
                                matches!(item.action,
                            Some(Action::RemoteChoice(RemoteChoice::Shell(i)))
                            if profiles.saved.get(i).is_some_and(|p| p.matches(&name)))
                            })
                        })
                        .unwrap_or(0);
                    picker.profiles = profiles;
                }
                Ok(Catalog::Folders(page)) => {
                    let View::Folders { shell, path } = &picker.view else {
                        unreachable!()
                    };
                    if page.path == *path {
                        folders(&mut self.items, page, shell.is_some());
                    } else {
                        self.error = tr("Invalid ReConsole service reply").into();
                    }
                }
                Err(error) => match &mut picker.view {
                    View::Editor(editor) => editor.error(error.to_string()),
                    _ => self.error = error.to_string(),
                },
            }
            self.focus_search = true;
        }
        if let Some(choice) = picker.header(ui, t) {
            return Some(Action::RemoteChoice(choice));
        }
        if picker.request.is_some() {
            let label = if matches!(picker.view, View::Editor(_)) {
                tr("Saving…")
            } else {
                tr("Loading…")
            };
            ui.column()
                .w_fill()
                .p(14.)
                .children(|ui| kit::notice(ui, label, t.muted));
            return None;
        }
        if !self.error.is_empty() {
            ui.column()
                .w_fill()
                .px(12.)
                .py(8.)
                .children(|ui| kit::notice(ui, &self.error, t.bad));
            if !picker.nested() {
                return None;
            }
        }
        match &mut picker.view {
            View::Editor(editor) => {
                let mut new = match editor.ui(ui, t)? {
                    Edit::Cancel => return Some(Action::RemoteChoice(RemoteChoice::Back)),
                    Edit::Save(profile) => Some(profile),
                    Edit::Remove => None,
                };
                // A service's PATH can be narrower than an SSH login's. Bind a new
                // bare program to its detected executable, never rewrite existing argv.
                if let Some(p) = &mut new
                    && editor
                        .original()
                        .is_none_or(|old| old.command[0] != p.command[0])
                    && let Some(exe) = picker
                        .profiles
                        .discovered
                        .iter()
                        .chain(&picker.profiles.login)
                        .map(|p| &p.command[0])
                        .find(|exe| exe.rsplit(['/', '\\']).next() == Some(p.command[0].as_str()))
                {
                    p.command[0].clone_from(exe);
                }
                match catalog::change_profile(
                    &picker.target,
                    &picker.client,
                    editor.original(),
                    new.as_ref(),
                ) {
                    Ok(request) => {
                        picker.select_after_save = new.map(|p| p.name);
                        picker.request = Some(request);
                    }
                    Err(error) => editor.error(error.to_string()),
                }
                ui.request_repaint();
                None
            }
            View::Serial(_) => {
                let mut launch = ui.input().preedit.is_empty() && ui.take_key(Key::Enter);
                ui.row()
                    .w_fill()
                    .items_center()
                    .gap(8.)
                    .p(12.)
                    .children(|ui| {
                        ui.text(tr("Device"))
                            .text_size(FS_LABEL)
                            .text_color(t.muted);
                        kit::editors(ui, |ui| {
                            ui.text_input(&mut self.query)
                                .placeholder("COM4")
                                .w_fill()
                                .autofocus();
                        });
                        launch |= kit::button(
                            ui,
                            t,
                            tr("Open"),
                            kit::ButtonKind::Primary,
                            72.,
                            None,
                            self.query.trim().is_empty(),
                        );
                    });
                (launch && !self.query.trim().is_empty())
                    .then_some(Action::RemoteChoice(RemoteChoice::Here))
            }
            View::Folders { .. } | View::Programs => {
                if !picker.nested() && picker.profiles.legacy {
                    ui.column().w_fill().px(12.).pb(6.).children(|ui| {
                        kit::notice(
                            ui,
                            tr("Update remote ReConsole for automatic profile discovery."),
                            t.muted,
                        )
                    });
                }
                let browsing = picker.browsing();
                ui.key(browsing, |ui| self.list(ui, t, Page::Local, tabs, None))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn enter_defaults_to_account_shell_even_if_a_saved_alias_matches() {
        let profiles: Profiles = serde_json::from_value(json!({
            "home":"/home/a", "history":false,
            "login":{"name":"Bash","command":["/bin/bash"]},
            "saved":[{"name":"Bash","command":["/srv/different", "--secret-argument"]}],
            "discovered":[{"name":"Zsh","command":["/usr/bin/zsh"]}]
        }))
        .unwrap();
        let mut items = Vec::new();
        programs(&mut items, &profiles, None, false);
        let selected = |n: usize| {
            let Some(Action::RemoteChoice(RemoteChoice::Shell(index))) = items[n].action else {
                panic!()
            };
            profiles.get(index).command[0].as_str()
        };
        assert_eq!(selected(0), "/bin/bash");
        assert_eq!(selected(1), "/srv/different");
        assert!(!items[1].search.contains("secret-argument"));
        assert_eq!(selected(2), "/usr/bin/zsh");
    }

    #[test]
    fn history_chooses_only_compatible_profiles_and_preserves_catalog_indices() {
        let profiles: Profiles = serde_json::from_value(json!({
            "home":"D:\\home", "history":true,
            "saved":[
                {"name":"board","command":reconsole::serial::profile_command(&Default::default()).unwrap()},
                {"name":"work","command":["cmd.exe"]}
            ],
            "discovered":[{"name":"tools","command":["D:\\bin\\tools.exe"]}]
        })).unwrap();
        let mut items = Vec::new();
        programs(&mut items, &profiles, None, false);
        assert!(matches!(
            items[0].action,
            Some(Action::RemoteChoice(RemoteChoice::Shell(1)))
        ));
        assert!(!items.iter().any(|i| i.label == "board"));
        programs(&mut items, &profiles, None, true);
        assert!(matches!(
            items[0].action,
            Some(Action::RemoteChoice(RemoteChoice::Serial(0)))
        ));
        programs(
            &mut items,
            &profiles,
            Some(&Location::Shell(r"D:\src".into())),
            true,
        );
        assert!(matches!(
            items[0].action,
            Some(Action::RemoteChoice(RemoteChoice::Shell(1)))
        ));
        assert!(matches!(
            items[1].action,
            Some(Action::RemoteChoice(RemoteChoice::Shell(2)))
        ));
        assert!(!items.iter().any(|i| matches!(
            i.action,
            Some(Action::RemoteChoice(RemoteChoice::Serial(_)))
        )));
        programs(
            &mut items,
            &profiles,
            Some(&Location::Serial("COM9".into())),
            false,
        );
        assert_eq!(items.len(), 1);
        assert!(matches!(
            items[0].action,
            Some(Action::RemoteChoice(RemoteChoice::Serial(0)))
        ));
    }

    #[test]
    fn navigation_keeps_remote_roots_and_unix_backslashes_intact() {
        assert_eq!(parent("/home/alice"), Some("/home"));
        assert_eq!(parent(r"/a\b/c"), Some(r"/a\b"));
        assert_eq!(parent("/tmp/"), Some("/"));
        assert_eq!(parent("/"), None);
        assert_eq!(parent(r"D:\work"), Some(r"D:\"));
        assert_eq!(parent(r"D:\"), Some(""));
        assert_eq!(parent(""), None);
        assert_eq!(
            typed_path("/home/a", "~/项目 A").as_deref(),
            Some("/home/a/项目 A")
        );
        assert_eq!(typed_path("/", "~/tmp").as_deref(), Some("/tmp"));
        assert_eq!(
            typed_path(r"C:\Users\A", "D:/src").as_deref(),
            Some(r"D:\src")
        );
        assert_eq!(typed_path("/home/a", "D:/src"), None);
        assert_eq!(typed_path(r"C:\Users\A", "/tmp"), None);
    }
}
