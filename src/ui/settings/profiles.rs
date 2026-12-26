// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    ButtonKind, FS_BODY, FS_CTRL, Icon, Page, SETTINGS_CONTROL_H, SETTINGS_INSET, Tokens,
    WEIGHT_TITLE, kit, tr,
};
use crate::{
    profiles::{CommandLine, Profile, custom},
    serial,
    settings::Settings,
    ui::{pane::render::CHROME_MONO, theme::FS_LABEL},
};
use cpui::{Theme, Ui};
use std::io;

const MODAL: &str = "terminal-profile";

#[derive(Default)]
pub(super) struct Profiles {
    dialog: Option<Dialog>,
    launch: Option<(Profile, bool)>,
}

enum Dialog {
    Edit(Editor),
    Serial(Editor, serial::Draft),
    Remove(Profile),
}

#[derive(Default)]
struct Editor {
    original: Option<Profile>,
    name: String,
    command: String,
    error: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Save,
    SaveAndStart,
    Once,
}

// Settings can be synchronized from the main window while a dialog is open.
// Never apply a pending edit or deletion to a replacement at the same index.
fn index(settings: &Settings, original: &Profile) -> io::Result<usize> {
    settings
        .profiles
        .iter()
        .position(|p| p == original)
        .ok_or_else(|| io::Error::other(tr("This profile has changed. Reopen it and try again.")))
}

fn remove(settings: &mut Settings, original: &Profile) -> io::Result<()> {
    let pos = index(settings, original)?;
    settings.profiles.remove(pos);
    if serial::from_command(&original.command).is_some() {
        if matches!(&settings.serial_profile.raw,serial::Choice::Shared(name) if name==&original.name)
        {
            settings.serial_profile.raw = serial::Choice::Log;
        }
    } else {
        settings.disabled.shells.remove(&original.name);
        if settings.default_profile == original.name.trim() {
            settings.default_profile.clear();
        }
    }
    Ok(())
}

impl Editor {
    fn edit(profile: &Profile) -> Self {
        Self {
            original: Some(profile.clone()),
            name: profile.name.clone(),
            command: CommandLine(&profile.command).to_string(),
            error: String::new(),
        }
    }

    fn submit(
        &self,
        settings: &mut Settings,
        local: &[Profile],
        action: Action,
        launch: &mut Option<(Profile, bool)>,
    ) -> io::Result<bool> {
        let profile = custom(&self.name, &self.command)?;
        if action == Action::Once {
            *launch = Some((profile, true));
            return Ok(false);
        }
        if action == Action::SaveAndStart {
            let changed = self.save(settings, local, profile.clone())?;
            *launch = Some((profile, false));
            Ok(changed)
        } else {
            self.save(settings, local, profile)
        }
    }

    fn save(
        &self,
        settings: &mut Settings,
        local: &[Profile],
        profile: Profile,
    ) -> io::Result<bool> {
        reconsole::Profile {
            name: profile.name.clone(),
            command: profile.command.clone(),
        }
        .validate()?;
        let pos = self
            .original
            .as_ref()
            .map(|p| index(settings, p))
            .transpose()?;
        let key = profile.name.to_lowercase();
        let matches = |p: &Profile| p.name.trim().to_lowercase() == key;
        // `local` includes saved profiles. A legacy custom profile can also
        // shadow an import: editing it under its existing name stays legal.
        if settings
            .profiles
            .iter()
            .enumerate()
            .any(|(i, p)| Some(i) != pos && matches(p))
            || (!self.original.as_ref().is_some_and(matches) && local.iter().any(matches))
        {
            return Err(io::Error::other(tr(
                "A profile with this name already exists.",
            )));
        }
        if let Some(pos) = pos {
            let old = &mut settings.profiles[pos];
            if *old == profile {
                return Ok(false);
            }
            if serial::from_command(&old.command).is_some() {
                if let serial::Choice::Shared(name) = &mut settings.serial_profile.raw
                    && *name == old.name
                {
                    name.clone_from(&profile.name);
                }
            } else {
                if settings.default_profile == old.name.trim() {
                    settings.default_profile.clone_from(&profile.name);
                }
                if settings.disabled.shells.remove(&old.name) {
                    settings.disabled.shells.insert(profile.name.clone());
                }
            }
            *old = profile;
        } else {
            settings.profiles.push(profile);
        }
        Ok(true)
    }

    fn form(&mut self, ui: &mut Ui<'_>, t: &Tokens, loading: bool) -> Option<Action> {
        let submitted = kit::editors(ui, |ui| {
            ui.text(tr("Profile name"))
                .text_size(FS_CTRL)
                .text_color(t.text);
            let name = ui
                .text_input(&mut self.name)
                .autofocus()
                .w_fill()
                .response();
            ui.text(tr("Command")).text_size(FS_CTRL).text_color(t.text);
            let command = ui
                .text_input(&mut self.command)
                .mono()
                .placeholder(tr("Command line, for example cmd.exe /d"))
                .w_fill()
                .response();
            if name.changed() || command.changed() {
                self.error.clear();
            }
            if name.submitted() {
                ui.focus(&command);
            }
            command.submitted()
        });
        ui.text(tr(
            "Arguments are written to the local registry; do not put passwords or tokens in them.",
        ))
        .w_fill()
        .text_size(FS_LABEL)
        .text_color(t.muted);
        if !self.error.is_empty() {
            ui.text(&self.error)
                .w_fill()
                .text_size(FS_CTRL)
                .text_color(t.bad);
        } else if loading {
            ui.text(tr("Loading profiles…"))
                .text_size(FS_CTRL)
                .text_color(t.muted);
        }
        ui.row()
            .w_fill()
            .items_center()
            .gap(8.)
            .pt(6.)
            .children(|ui| {
                if kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 0., None, false) {
                    ui.close_dialog(MODAL);
                    return None;
                }
                ui.spacer();
                if self.original.is_none()
                    && kit::button(ui, t, tr("Just once"), ButtonKind::Ghost, 0., None, false)
                {
                    return Some(Action::Once);
                }
                if kit::button(
                    ui,
                    t,
                    tr("Save and start"),
                    ButtonKind::Link,
                    0.,
                    None,
                    loading,
                ) {
                    return Some(Action::SaveAndStart);
                }
                if kit::button(ui, t, tr("Save"), ButtonKind::Primary, 80., None, loading)
                    || (submitted && !loading)
                {
                    return Some(Action::Save);
                }
                None
            })
    }
}

impl Profiles {
    pub(super) fn open(&self) -> bool {
        self.dialog.is_some()
    }

    pub(super) fn take_launch(&mut self) -> Option<(Profile, bool)> {
        self.launch.take()
    }

    fn show(&mut self, ui: &mut Ui<'_>, dialog: Dialog) {
        self.dialog = Some(dialog);
        ui.open_dialog(MODAL);
    }

    pub(super) fn new_profile(&mut self, ui: &mut Ui<'_>) {
        if !self.open() {
            self.show(ui, Dialog::Edit(Editor::default()));
        }
    }

    pub(super) fn section(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        settings: &mut Settings,
        local: &[Profile],
    ) -> bool {
        let mut changed = false;
        let hidden = &mut settings.disabled.shells;
        ui.text(tr(
            "Switch off a profile to hide it from the new tab menu and palette on this client.",
        ))
        .w_fill()
        .text_size(FS_LABEL)
        .text_color(t.muted);
        Page::group(ui, t, tr("Shared Shell profiles · ReConsole"), |ui| {
            ui.row().w_fill().px(SETTINGS_INSET).py(9.).children(|ui| {
                if kit::button(
                    ui,
                    t,
                    tr("New profile"),
                    ButtonKind::Primary,
                    0.,
                    Some(Icon::Plus),
                    false,
                ) {
                    self.new_profile(ui);
                }
            });
            for (i, profile) in settings.profiles.iter().enumerate() {
                if serial::from_command(&profile.command).is_some() {
                    continue;
                }
                kit::hairline(ui, t);
                changed |= ui.key(i, |ui| self.row(ui, t, profile, true, hidden));
            }
        });
        Page::group(ui, t, tr("Discovered profiles"), |ui| {
            if local.is_empty() {
                ui.text(tr("Loading profiles…"))
                    .text_size(FS_CTRL)
                    .text_color(t.muted);
            }
            let discovered = local.iter().filter(|p| {
                !settings
                    .profiles
                    .iter()
                    .any(|saved| saved.name.trim() == p.name)
            });
            for (i, profile) in discovered.enumerate() {
                if i != 0 {
                    kit::hairline(ui, t);
                }
                changed |= ui.key(&profile.name, |ui| self.row(ui, t, profile, false, hidden));
            }
        });
        changed
    }

    pub(super) fn serial(&mut self, ui: &mut Ui<'_>, t: &Tokens, settings: &Settings) {
        for shared in [false, true] {
            if !shared && settings.serial_profile.mode == serial::Kind::Term {
                continue;
            }
            let title = if shared {
                tr("Shared RAW profiles · ReConsole")
            } else {
                tr("Built-in RAW profiles")
            };
            Page::group(ui, t, title, |ui| {
                if shared {
                    ui.row().w_fill().px(SETTINGS_INSET).py(9.).children(|ui| {
                        if kit::button(
                            ui,
                            t,
                            tr("New RAW profile"),
                            ButtonKind::Primary,
                            0.,
                            Some(Icon::Plus),
                            false,
                        ) {
                            let index = settings
                                .serials
                                .index(&settings.serial_profile.raw)
                                .unwrap_or(0);
                            self.show(
                                ui,
                                Dialog::Serial(
                                    Editor::default(),
                                    serial::Draft::from_preset(&settings.serials.0[index].1),
                                ),
                            );
                        }
                    });
                }
                for (i, preset) in settings
                    .serials
                    .0
                    .iter()
                    .filter(|(_, p)| p.source.is_some() == shared)
                {
                    if *i != 0 {
                        kit::hairline(ui, t);
                    }
                    ui.key(*i, |ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .px(SETTINGS_INSET)
                            .py(9.)
                            .gap(6.)
                            .children(|ui| {
                                ui.column().w_fill().gap(3.).children(|ui| {
                                    ui.text(preset.choice.name())
                                        .w_fill()
                                        .truncate()
                                        .font_weight(WEIGHT_TITLE)
                                        .text_size(FS_BODY)
                                        .text_color(t.text);
                                    if shared {
                                        ui.text(serial::profile(&preset.link))
                                            .w_fill()
                                            .text_size(FS_LABEL)
                                            .text_color(t.muted);
                                    } else {
                                        ui.text(serial::description(preset.link.mode))
                                            .w_fill()
                                            .text_size(FS_LABEL)
                                            .text_color(t.muted);
                                    }
                                });
                                let button = |ui: &mut Ui<'_>, icon, tip| {
                                    kit::square_button(ui, t, icon, SETTINGS_CONTROL_H, tip, false)
                                };
                                if let Some(index) = preset.source
                                    && button(ui, Icon::Edit, tr("Edit"))
                                {
                                    let p = &settings.profiles[index];
                                    let editor = Editor {
                                        name: p.name.clone(),
                                        original: Some(p.clone()),
                                        ..Default::default()
                                    };
                                    self.show(
                                        ui,
                                        Dialog::Serial(editor, serial::Draft::from_preset(preset)),
                                    );
                                }
                                if button(ui, Icon::Copy, tr("Copy as custom profile")) {
                                    self.show(
                                        ui,
                                        Dialog::Serial(
                                            Editor::default(),
                                            serial::Draft::from_preset(preset),
                                        ),
                                    );
                                }
                                if let Some(index) = preset.source
                                    && button(ui, Icon::Trash, tr("Remove"))
                                {
                                    self.show(ui, Dialog::Remove(settings.profiles[index].clone()));
                                }
                            })
                    });
                }
            });
        }
    }

    fn row(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        profile: &Profile,
        saved: bool,
        hidden: &mut std::collections::BTreeSet<String>,
    ) -> bool {
        ui.row()
            .w_fill()
            .items_center()
            .px(SETTINGS_INSET)
            .py(10.)
            .gap(6.)
            .children(|ui| {
                ui.column().w_fill().gap(3.).children(|ui| {
                    let name = ui
                        .text(&profile.name)
                        .w_fill()
                        .truncate()
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text)
                        .response();
                    ui.tooltip(&name, &profile.name);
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
                });
                let button = |ui: &mut Ui<'_>, icon, tip| {
                    kit::square_button(ui, t, icon, SETTINGS_CONTROL_H, tip, false)
                };
                if kit::square_button(
                    ui,
                    t,
                    Icon::Play,
                    SETTINGS_CONTROL_H,
                    tr("Start"),
                    hidden.contains(&profile.name),
                ) {
                    self.launch = Some((profile.clone(), false));
                }
                if saved && button(ui, Icon::Edit, tr("Edit")) {
                    self.show(ui, Dialog::Edit(Editor::edit(profile)));
                }
                if button(ui, Icon::Copy, tr("Copy as custom profile")) {
                    self.show(
                        ui,
                        Dialog::Edit(Editor {
                            command: CommandLine(&profile.command).to_string(),
                            ..Editor::default()
                        }),
                    );
                }
                if saved && button(ui, Icon::Trash, tr("Remove")) {
                    self.show(ui, Dialog::Remove(profile.clone()));
                }
                super::visibility(ui, t, hidden, &profile.name)
            })
    }

    pub(super) fn dialog(
        &mut self,
        ui: &mut Ui<'_>,
        settings: &mut Settings,
        local: &[Profile],
    ) -> bool {
        let Some(dialog) = &mut self.dialog else {
            return false;
        };
        let t = settings.skin.tokens();
        let theme = Theme {
            surface: t.well,
            border: t.line_strong,
            ..ui.theme()
        };
        let mut changed = false;
        ui.with_theme(theme, |ui| match dialog {
            Dialog::Edit(editor) => {
                let title = if editor.original.is_some() {
                    tr("Edit profile")
                } else {
                    tr("New profile")
                };
                // Discovery always supplies at least System cmd. Until it returns,
                // don't allow a new name to claim a discovered profile's slot.
                let action = ui
                    .dialog(MODAL)
                    .title(title)
                    .children(|ui| editor.form(ui, &t, local.is_empty()));
                if let Some(Some(action)) = action {
                    match editor.submit(settings, local, action, &mut self.launch) {
                        Ok(applied) => {
                            changed = applied;
                            ui.close_dialog(MODAL);
                        }
                        Err(error) => {
                            editor.error = error.to_string();
                            ui.request_repaint();
                        }
                    }
                }
            }
            Dialog::Serial(editor, draft) => {
                let title = if editor.original.is_some() {
                    tr("Edit RAW profile")
                } else {
                    tr("New RAW profile")
                };
                let save = ui.dialog(MODAL).title(title).children(|ui| {
                    kit::editors(ui, |ui| {
                        ui.text_input(&mut editor.name)
                            .w_fill()
                            .autofocus()
                            .placeholder(tr("Profile name"));
                    });
                    crate::ui::palette::Palette::link_fields(ui, &t, &mut draft.link);
                    kit::hairline(ui, &t);
                    crate::ui::palette::Palette::raw_fields(ui, &t, draft, &settings.serials);
                    if !editor.error.is_empty() {
                        ui.text(&editor.error).w_fill().text_color(t.bad);
                    }
                    ui.row().w_fill().gap(8.).children(|ui| {
                        ui.spacer();
                        if kit::button(ui, &t, tr("Cancel"), ButtonKind::Ghost, 80., None, false) {
                            ui.close_dialog(MODAL);
                        }
                        kit::button(ui, &t, tr("Save"), ButtonKind::Primary, 80., None, false)
                    })
                });
                if save == Some(true) {
                    let result =
                        reconsole::serial::profile_command(&draft.link).and_then(|command| {
                            editor.save(
                                settings,
                                local,
                                Profile {
                                    name: editor.name.trim().into(),
                                    command,
                                    cwd: None,
                                },
                            )
                        });
                    match result {
                        Ok(applied) => {
                            changed = applied;
                            ui.close_dialog(MODAL);
                        }
                        Err(e) => {
                            editor.error = e.to_string();
                            ui.request_repaint();
                        }
                    }
                }
            }
            Dialog::Remove(profile) => {
                if ui
                    .alert_dialog(MODAL, tr("Remove profile?"))
                    .description(&profile.name)
                    .cancel(tr("Cancel"))
                    .confirm(tr("Remove"))
                    .danger()
                    .confirmed()
                {
                    match remove(settings, profile) {
                        Ok(()) => changed = true,
                        Err(error) => {
                            ui.toast(error).danger();
                        }
                    }
                }
            }
        });
        if !ui.is_dialog_open(MODAL) {
            self.dialog = None;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_default_tracks_edits_without_capturing_a_device_or_shadowing_the_classic() {
        let mut settings = Settings::default();
        let link = serial::Settings {
            port: "COM41".into(),
            baud: 57600,
            mode: serial::Mode {
                newline: serial::Newline::CrLf,
                enter: serial::Enter::Lf,
                ..serial::Mode::LOG
            },
            ..Default::default()
        };
        let mut p = Profile {
            name: "Term".into(),
            command: reconsole::serial::profile_command(&link).unwrap(),
            cwd: None,
        };
        settings.replace_profiles(vec![p.clone()]);
        settings.serial_profile = serial::Defaults {
            mode: serial::Kind::Raw,
            raw: serial::Choice::Shared("Term".into()),
        };
        assert_eq!(
            settings
                .serials
                .for_device(&settings.serial_profile, "COM9".into())
                .unwrap(),
            serial::Settings {
                port: "COM9".into(),
                ..link
            }
        );
        let edit = Editor::edit(&p);
        p.name = "Board".into();
        edit.save(&mut settings, &[], p.clone()).unwrap();
        assert_eq!(settings.serial_profile.name(), "Board");
        remove(&mut settings, &p).unwrap();
        assert_eq!(settings.serial_profile.raw, serial::Choice::Log);
        assert_eq!(
            settings
                .serials
                .for_device(&settings.serial_profile, "COM7".into())
                .unwrap()
                .mode,
            serial::Mode::LOG
        );
        assert!(!serde_json::to_string(&settings).unwrap().contains("COM41"));
    }

    #[test]
    fn editing_keeps_order_and_default_and_never_overwrites_another_profile() {
        let a = custom("Shell", r#""C:\My Tools\shell.exe" "a b" """#).unwrap();
        let b = custom("Tools", "tools.exe").unwrap();
        let mut settings = Settings {
            default_profile: a.name.clone(),
            profiles: vec![a.clone(), b.clone()],
            ..Settings::default()
        };
        let local = [
            custom("Command Prompt", "cmd.exe").unwrap(),
            a.clone(),
            b.clone(),
        ];
        let mut editor = Editor::edit(&a);
        let mut launch = None;
        assert!(
            !editor
                .submit(&mut settings, &local, Action::Save, &mut launch)
                .unwrap()
        );
        for name in [" tools ", "COMMAND PROMPT"] {
            editor.name = name.into();
            assert!(
                editor
                    .submit(&mut settings, &local, Action::SaveAndStart, &mut launch)
                    .is_err()
            );
            assert!(launch.is_none());
        }
        editor.name = "Renamed".into();
        assert!(
            editor
                .submit(&mut settings, &local, Action::Save, &mut launch)
                .unwrap()
        );
        assert_eq!(settings.default_profile, "Renamed");
        assert_eq!(settings.profiles[0].command, a.command);
        assert_eq!(settings.profiles[1], b);
        assert!(remove(&mut settings, &a).is_err());
        let renamed = settings.profiles[0].clone();
        remove(&mut settings, &renamed).unwrap();
        assert!(settings.default_profile.is_empty());
        assert_eq!(settings.profiles, [b]);
    }

    #[test]
    fn once_does_not_persist_and_save_and_start_launches_the_saved_profile() {
        let mut settings = Settings::default();
        let local = [custom("Command Prompt", "cmd.exe").unwrap()];
        let editor = Editor {
            name: "Shell".into(),
            command: "cmd.exe /d".into(),
            ..Editor::default()
        };
        let mut launch = None;
        assert!(
            !editor
                .submit(&mut settings, &local, Action::Once, &mut launch)
                .unwrap()
        );
        let profile = custom("Shell", "cmd.exe /d").unwrap();
        assert_eq!(launch.take(), Some((profile.clone(), true)));
        assert!(settings.profiles.is_empty());
        assert!(
            editor
                .submit(&mut settings, &local, Action::SaveAndStart, &mut launch)
                .unwrap()
        );
        assert_eq!(settings.profiles, [profile.clone()]);
        assert_eq!(launch, Some((profile, false)));
    }
}
