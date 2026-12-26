// SPDX-License-Identifier: GPL-3.0-or-later
//! Use the normal searchable launcher, but never feed a server choice to the local runtime.
use super::{Action, CHROME_MONO, FS_LABEL, Icon, Item, Key, Page, Palette, Tokens, Ui, kit, tr};
use crate::{
    remote::{
        self,
        catalog::{self, Catalog, Request},
    },
    ui::dashboard::Open,
};
use std::io;

#[derive(Clone)]
pub enum RemoteChoice {
    Shell(String),
    Browse(String),
    Serial(String),
    Enter(String),
    More(String),
    Here,
    Back,
}

pub(super) struct Launcher {
    target: Box<remote::Target>,
    request: Option<Request<Catalog>>,
    profile: Option<String>,
    serial: bool,
    path: String,
    parents: Vec<String>,
}

impl Launcher {
    pub(super) fn nested(&self) -> bool {
        self.profile.is_some()
    }

    fn launch(&self, alias: String, location: remote::Location, history_mib: u32) -> Action {
        Open {
            label: format!("{} · {alias}", self.target.host.alias),
            target: Some((*self.target).clone()),
            launch: remote::Launch::Profile {
                alias,
                location,
                history_mib,
            },
        }
        .action()
    }

    fn populate(&mut self, items: &mut Vec<Item>, result: io::Result<Catalog>) {
        use RemoteChoice::*;
        let mut push = |label: String, detail: String, icon: Icon, choice| {
            items.push(Item::new(
                label,
                detail,
                Some(icon),
                Some(Action::RemoteChoice(choice)),
            ))
        };
        if self.nested() {
            push(tr("Back").into(), String::new(), Icon::ChevronLeft, Back);
        }
        match result {
            Err(e) => items.push(Item::new(e.to_string(), "", Some(Icon::Lock), None)),
            Ok(Catalog::Profiles(profiles)) => {
                if profiles.is_empty() {
                    items.push(Item::new(
                        tr("No saved profiles on this host"),
                        "",
                        Some(Icon::Server),
                        None,
                    ));
                    return;
                }
                for p in profiles {
                    let (icon, detail, choice) =
                        if let Some(link) = crate::serial::from_command(&p.command) {
                            (
                                Icon::Usb,
                                crate::serial::profile(&link),
                                Serial(p.name.clone()),
                            )
                        } else {
                            let program = p.command[0]
                                .rsplit(['/', '\\'])
                                .next()
                                .unwrap_or_default()
                                .chars()
                                .filter(|c| !c.is_control())
                                .take(128)
                                .collect();
                            (Icon::Terminal, program, Shell(p.name.clone()))
                        };
                    push(p.name, detail, icon, choice);
                }
            }
            Ok(Catalog::Folders(page)) => {
                self.path = page.path;
                if !self.path.is_empty() {
                    push(
                        tr("Use this folder").into(),
                        self.path.clone(),
                        Icon::Check,
                        Here,
                    );
                }
                for entry in page.entries {
                    push(entry.name, String::new(), Icon::Folder, Enter(entry.path));
                }
                if let Some(next) = page.next {
                    push(
                        tr("More folders…").into(),
                        String::new(),
                        Icon::ChevronRight,
                        More(next),
                    );
                }
            }
        }
    }
}

impl Palette {
    pub fn new_remote(&mut self, ui: &Ui<'_>, target: Box<remote::Target>) -> io::Result<()> {
        let request = catalog::profiles(&target, ui.waker())?;
        self.begin(Page::Local);
        self.items.clear();
        self.launcher = Some(Launcher {
            target,
            request: Some(request),
            profile: None,
            serial: false,
            path: String::new(),
            parents: Vec::new(),
        });
        Ok(())
    }

    pub fn remote_choice(
        &mut self,
        ui: &mut Ui<'_>,
        pick: RemoteChoice,
        history_mib: u32,
    ) -> io::Result<Option<Action>> {
        use RemoteChoice::*;
        let picker = self.launcher.as_mut().unwrap();
        match pick {
            Shell(alias) => {
                return Ok(Some(picker.launch(
                    alias,
                    remote::Location::Shell(None),
                    history_mib,
                )));
            }
            Here => {
                let location = if picker.serial {
                    remote::Location::Serial(self.query.trim().into())
                } else {
                    remote::Location::Shell(Some(picker.path.clone()))
                };
                return Ok(Some(picker.launch(
                    picker.profile.clone().unwrap(),
                    location,
                    history_mib,
                )));
            }
            Browse(alias) => {
                picker.request = Some(catalog::folders(&picker.target, "", None, ui.waker())?);
                picker.profile = Some(alias);
            }
            Serial(alias) => {
                picker.profile = Some(alias);
                picker.serial = true;
            }
            Enter(path) => {
                picker.request = Some(catalog::folders(&picker.target, &path, None, ui.waker())?);
                picker
                    .parents
                    .push(std::mem::replace(&mut picker.path, path));
            }
            More(cursor) => {
                picker.request = Some(catalog::folders(
                    &picker.target,
                    &picker.path,
                    Some(&cursor),
                    ui.waker(),
                )?);
            }
            Back => {
                if let Some(parent) = picker.parents.last() {
                    picker.request =
                        Some(catalog::folders(&picker.target, parent, None, ui.waker())?);
                    picker.path = picker.parents.pop().unwrap();
                } else {
                    picker.request = Some(catalog::profiles(&picker.target, ui.waker())?);
                    picker.profile = None;
                    picker.serial = false;
                    picker.path.clear();
                }
            }
        }
        self.items.clear();
        self.query.clear();
        self.selected = 0;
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
        let picker = self.launcher.as_mut().unwrap();
        if let Some(req) = &mut picker.request
            && let Some(reply) = req.poll()
        {
            picker.request = None;
            picker.populate(&mut self.items, reply);
            self.selected = usize::from(
                picker.nested() && self.items.len() > 1 && self.items[1].action.is_some(),
            );
        }
        ui.row()
            .w_fill()
            .px(12.)
            .py(8.)
            .items_center()
            .gap(8.)
            .children(|ui| {
                ui.icon(Icon::Server).size(15.).text_color(t.muted);
                ui.text(format_args!(
                    "{} / {}",
                    picker.target.host.alias, picker.target.service
                ))
                .font_weight(super::WEIGHT_TITLE)
                .text_size(FS_LABEL)
                .text_color(t.text);
                if let Some(alias) = &picker.profile {
                    ui.text(alias).text_size(FS_LABEL).text_color(t.muted);
                }
                ui.text(&picker.path)
                    .font(CHROME_MONO)
                    .w_fill()
                    .truncate()
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
            });
        if picker.request.is_some() {
            ui.column().w_fill().p(14.).children(|ui| {
                ui.text(tr("Loading…"))
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
            });
            return None;
        }
        if picker.serial {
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
            return (launch && !self.query.trim().is_empty())
                .then_some(Action::RemoteChoice(RemoteChoice::Here));
        }
        self.list(ui, t, Page::Local, tabs)
    }
}
