// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    ButtonKind, FS_BODY, FS_CTRL, Icon, Page, SETTINGS_CONTROL_H, SETTINGS_INSET, Tokens,
    WEIGHT_TITLE, kit, tr,
};
use crate::{
    profiles::{CommandLine, Profile, custom},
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
    if settings.default_profile == original.name.trim() {
        settings.default_profile.clear();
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
        if action == Action::SaveAndStart {
            *launch = Some((profile.clone(), false));
        }
        if let Some(pos) = pos {
            let old = &mut settings.profiles[pos];
            if *old == profile {
                return Ok(false);
            }
            if settings.default_profile == old.name.trim() {
                settings.default_profile.clone_from(&profile.name);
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
        settings: &Settings,
        local: &[Profile],
    ) {
        Page::group(ui, t, tr("Custom profiles"), |ui| {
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
                kit::hairline(ui, t);
                ui.key(i, |ui| self.row(ui, t, profile, true));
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
                ui.key(&profile.name, |ui| self.row(ui, t, profile, false));
            }
        });
    }

    fn row(&mut self, ui: &mut Ui<'_>, t: &Tokens, profile: &Profile, saved: bool) {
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
                if button(ui, Icon::Play, tr("Start")) {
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
            });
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
