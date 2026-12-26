// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    FS_BODY, FS_CAPTION, FS_LABEL, Icon, SETTINGS_CONTROL_H, SETTINGS_INSET, Tokens, WEIGHT_TITLE,
    kit, tr,
};
use crate::{
    profiles::{CommandLine, Profile, SshHost},
    serial,
    ui::pane::render::CHROME_MONO,
};
use cpui::Ui;
use std::collections::BTreeSet;

pub fn visibility_hint(ui: &mut Ui<'_>, t: &Tokens) {
    kit::notice(
        ui,
        tr("Switch off a profile to hide it from the new tab menu and palette on this client."),
        t.muted,
    );
}

#[derive(Clone, Copy)]
pub enum ProfileRow<'a> {
    Shell { profile: &'a Profile, saved: bool },
    Serial(&'a serial::Preset),
    Ssh { host: &'a SshHost, invalid: bool },
}

pub struct Actions {
    pub start: bool,
    pub edit: bool,
    pub copy: bool,
    pub remove: bool,
    pub visibility_changed: bool,
}

impl ProfileRow<'_> {
    pub fn show(
        self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        hidden: Option<&mut BTreeSet<String>>,
    ) -> Actions {
        let (name, editable, padding) = match self {
            Self::Shell { profile, saved } => (profile.name.as_str(), saved, 10.),
            Self::Serial(preset) => (preset.choice.name(), preset.source.is_some(), 9.),
            Self::Ssh { host, .. } => (host.spec.alias.as_str(), !host.imported, 8.),
        };
        ui.row()
            .w_fill()
            .items_center()
            .px(SETTINGS_INSET)
            .py(padding)
            .gap(6.)
            .children(|ui| {
                ui.column().w_fill().gap(3.).children(|ui| {
                    let title = ui
                        .text(name)
                        .w_fill()
                        .truncate()
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text)
                        .response();
                    if matches!(self, Self::Shell { .. }) {
                        ui.tooltip(&title, name);
                    }
                    self.details(ui, t);
                });
                let mut shown = !hidden.as_ref().is_some_and(|set| set.contains(name));
                let mut button = |icon, tip, disabled| {
                    kit::square_button(ui, t, icon, SETTINGS_CONTROL_H, tip, disabled)
                };
                let start =
                    matches!(self, Self::Shell { .. }) && button(Icon::Play, tr("Start"), !shown);
                let edit = editable && button(Icon::Edit, tr("Edit"), false);
                let copy = button(
                    Icon::Copy,
                    tr("Copy as custom profile"),
                    matches!(self, Self::Ssh { invalid: true, .. }),
                );
                let remove = editable && button(Icon::Trash, tr("Remove"), false);
                let visibility_changed = hidden.is_some_and(|set| {
                    if !kit::switch(ui, t, &mut shown, name) {
                        return false;
                    }
                    if shown {
                        set.remove(name);
                    } else {
                        set.insert(name.to_owned());
                    }
                    true
                });
                Actions {
                    start,
                    edit,
                    copy,
                    remove,
                    visibility_changed,
                }
            })
    }

    fn details(self, ui: &mut Ui<'_>, t: &Tokens) {
        match self {
            Self::Shell { profile, saved } => {
                let command = CommandLine(&profile.command);
                let label = ui
                    .text(&command)
                    .font(CHROME_MONO)
                    .text_size(FS_LABEL)
                    .w_fill()
                    .truncate()
                    .text_color(t.muted)
                    .response();
                ui.tooltip(&label, command);
                if !saved && let Some(cwd) = &profile.cwd {
                    let path = ui
                        .text(cwd.display())
                        .text_size(FS_LABEL)
                        .w_fill()
                        .truncate()
                        .text_color(t.muted)
                        .response();
                    ui.tooltip(&path, cwd.display());
                }
            }
            Self::Serial(preset) => {
                if preset.source.is_some() {
                    kit::notice(ui, &serial::profile(&preset.link), t.muted);
                } else {
                    kit::notice(ui, serial::description(preset.link.mode), t.muted);
                }
            }
            Self::Ssh { host, .. } => {
                ui.text(&host.endpoint)
                    .w_fill()
                    .truncate()
                    .mono()
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                for rule in &host.spec.forwards {
                    ui.text(format_args!("{} {}", rule.flag(), rule.spec()))
                        .w_fill()
                        .truncate()
                        .mono()
                        .text_size(FS_CAPTION)
                        .text_color(t.muted);
                }
            }
        }
    }
}
