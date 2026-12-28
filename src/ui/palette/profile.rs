// SPDX-License-Identifier: GPL-3.0-or-later
//! Edit a server-side template without resolving names or paths on this PC.
use super::{ButtonKind, FS_BODY, Tokens, Ui, kit, tr};
use crate::{
    profiles::{CommandLine, literal_windows_arguments},
    remote::control,
};
use reconsole::{Profile, serial};

pub(super) enum Edit {
    Cancel,
    Save(Profile),
    Remove,
}

pub(super) struct Editor {
    original: Option<Profile>,
    unix: bool,
    name: String,
    command: String,
    error: String,
    confirming: bool,
}

fn unix_arguments(line: &str) -> Result<Vec<String>, String> {
    // A bare # starts a comment in shlex, but this is argv, not a script.
    // NUL cannot be in the input, and has no quoting semantics in shlex.
    let masked = line.contains('#').then(|| line.replace('#', "\0"));
    let mut args = shlex::split(masked.as_deref().unwrap_or(line))
        .ok_or_else(|| tr("Unclosed quote or incomplete escape").to_owned())?;
    if masked.is_some() {
        for arg in &mut args {
            if arg.contains('\0') {
                *arg = arg.replace('\0', "#");
            }
        }
    }
    if args.first().is_none_or(|s| s.trim().is_empty()) {
        return Err(tr("Enter an executable name").into());
    }
    Ok(args)
}

impl Editor {
    pub(super) fn new(original: Option<Profile>, unix: bool) -> Self {
        let mut editor = Self {
            original,
            unix,
            name: String::new(),
            command: String::new(),
            error: String::new(),
            confirming: false,
        };
        if let Some(profile) = &editor.original {
            editor.name.clone_from(&profile.name);
            if profile.command.iter().any(|arg| arg.contains(control)) {
                // Don't let a single-line widget silently rewrite a stored command.
                editor.error = tr("Enter a single command line").into();
            } else if unix {
                editor.command = shlex::try_join(profile.command.iter().map(String::as_str))
                    .expect("control-free arguments cannot contain NUL");
            } else {
                editor.command = CommandLine(&profile.command).to_string();
            }
        }
        editor
    }

    pub(super) fn original(&self) -> Option<&Profile> {
        self.original.as_ref()
    }

    pub(super) fn error(&mut self, message: String) {
        self.confirming = false;
        self.error = message;
    }

    fn profile(&self) -> Result<Profile, String> {
        let name = self.name.trim();
        if name.is_empty() || self.name.contains(control) {
            return Err(tr("Enter a profile name").into());
        }
        if self.command.trim().is_empty() || self.command.contains(control) {
            return Err(tr("Enter a single command line").into());
        }
        let command = if self.unix {
            unix_arguments(&self.command)?
        } else {
            literal_windows_arguments(&self.command).map_err(|e| e.to_string())?
        };
        let profile = Profile {
            name: name.into(),
            command,
        };
        profile.validate().map_err(|e| e.to_string())?;
        if serial::from_command(&profile.command).is_some() {
            return Err(tr("Serial commands are not allowed in shell profiles.").into());
        }
        Ok(profile)
    }

    pub(super) fn ui(&mut self, ui: &mut Ui<'_>, t: &Tokens) -> Option<Edit> {
        ui.column().w_fill().px(16.).py(12.).gap(8.).children(|ui| {
            if self.confirming
                && let Some(original) = &self.original
            {
                ui.text(tr("Remove profile?"))
                    .text_size(FS_BODY)
                    .text_color(t.text);
                kit::notice(ui, &original.name, t.muted);
                let (cancel, remove) = ui.row().w_fill().gap(8.).children(|ui| {
                    ui.spacer();
                    kit::confirm_actions(
                        ui,
                        t,
                        tr("Cancel"),
                        tr("Remove"),
                        ButtonKind::DangerFill,
                        80.,
                        false,
                    )
                });
                if cancel {
                    self.confirming = false;
                    ui.request_repaint();
                }
                return remove.then_some(Edit::Remove);
            }
            let submitted = kit::profile_fields(
                ui,
                t,
                &mut self.name,
                &mut self.command,
                if self.unix {
                    tr("Command line, for example bash -l, zsh or omp")
                } else {
                    tr("Command line, for example cmd.exe /d")
                },
                &mut self.error,
            );
            kit::notice(
                ui,
                tr("Saved on the remote host. Do not include passwords or tokens."),
                t.muted,
            );
            if !self.error.is_empty() {
                kit::notice(ui, &self.error, t.bad);
            }
            ui.row().w_fill().gap(8.).pt(6.).children(|ui| {
                if self.original.is_some()
                    && kit::button(ui, t, tr("Remove"), ButtonKind::Danger, 0., None, false)
                {
                    self.confirming = true;
                    ui.request_repaint();
                }
                ui.spacer();
                let (cancel, save) = kit::confirm_actions(
                    ui,
                    t,
                    tr("Cancel"),
                    tr("Save"),
                    ButtonKind::Primary,
                    80.,
                    false,
                );
                if cancel {
                    return Some(Edit::Cancel);
                }
                if save || submitted {
                    match self.profile() {
                        Ok(profile) => return Some(Edit::Save(profile)),
                        Err(message) => {
                            self.error(message);
                            ui.request_repaint();
                        }
                    }
                }
                None
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(unix: bool, line: &str) -> Editor {
        let mut editor = Editor::new(None, unix);
        editor.name = "远程".into();
        editor.command = line.into();
        editor
    }

    #[test]
    fn unix_quoting_preserves_literal_arguments_on_edit() {
        let line = r#""/opt/my tools/omp" '' 'a b' "don't" a\ b \" $HOME ~/tmp #abc | x\ "#;
        let profile = draft(true, line).profile().unwrap();
        assert_eq!(
            profile.command,
            [
                "/opt/my tools/omp",
                "",
                "a b",
                "don't",
                "a b",
                "\"",
                "$HOME",
                "~/tmp",
                "#abc",
                "|",
                "x "
            ]
        );
        let editor = Editor::new(Some(profile.clone()), true);
        assert_eq!(editor.profile().unwrap(), profile);
    }

    #[test]
    fn windows_quoting_keeps_remote_environment_and_backslashes() {
        let line = r#""D:\My Tools\app.exe" "" "%SystemRoot%" "a\"b" "x y\\" &"#;
        let profile = draft(false, line).profile().unwrap();
        assert_eq!(
            profile.command,
            [
                r"D:\My Tools\app.exe",
                "",
                "%SystemRoot%",
                "a\"b",
                r"x y\",
                "&"
            ]
        );
        let editor = Editor::new(Some(profile.clone()), false);
        assert_eq!(editor.profile().unwrap(), profile);
    }

    #[test]
    fn invalid_input_cannot_become_a_different_launch() {
        for line in ["bash 'unfinished", r"bash \", "'' arg"] {
            assert!(draft(true, line).profile().is_err());
        }
        assert!(draft(false, "\"C:\\not closed").profile().is_err());
        for unix in [false, true] {
            for line in [" ", "\napp", "app\0x", "app \u{1b}", "app \u{202e}abc"] {
                assert!(draft(unix, line).profile().is_err());
            }
            let mut editor = draft(unix, "bash -l");
            for name in ["\tname".to_owned(), "a".repeat(65)] {
                editor.name = name;
                assert!(editor.profile().is_err());
            }
            let serial = Profile {
                name: "COM".into(),
                command: serial::profile_command(&serial::Settings::default()).unwrap(),
            };
            assert!(Editor::new(Some(serial), unix).profile().is_err());
        }
    }
}
