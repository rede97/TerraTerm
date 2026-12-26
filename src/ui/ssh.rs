// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    kit::{self, ButtonKind},
    theme::{FS_BODY, FS_CAPTION, FS_LABEL, Tokens, WEIGHT_TITLE},
};
use crate::{
    i18n::tr,
    profiles::SshHost,
    ssh::{self, Connection, Direction, Forward, Host, Prompt},
};
use cpui::{IconName as Icon, Key, Place, Sizing, Ui};
use std::{io, path::Path};

fn message(ui: &mut Ui<'_>, t: &Tokens, text: &str) {
    ui.text(text).w_fill().text_size(FS_LABEL).text_color(t.bad);
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, input: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().items_center().gap(8.).children(|ui| {
        ui.text(label)
            .w(94.)
            .text_size(FS_LABEL)
            .text_color(t.muted);
        kit::editors(ui, input);
    });
}

#[derive(Default)]
struct ForwardEditor {
    draft: Forward,
    error: String,
}

impl ForwardEditor {
    fn ui(&mut self, ui: &mut Ui<'_>, t: &Tokens, rules: &[Forward]) -> Option<(Forward, bool)> {
        let mut change = None;
        ui.text(tr("Port forwarding"))
            .text_size(FS_BODY)
            .font_weight(WEIGHT_TITLE)
            .text_color(t.text);
        if !rules.is_empty() {
            ui.scroll()
                .w_fill()
                .h((rules.len().min(3) * 32) as f32)
                .children(|ui| {
                    for (i, rule) in rules.iter().enumerate() {
                        ui.key(i, |ui| {
                            ui.row()
                                .w_fill()
                                .h(32.)
                                .items_center()
                                .gap(8.)
                                .children(|ui| {
                                    let spec = rule.spec();
                                    let label = ui
                                        .text(format_args!("{} {}", rule.flag(), spec))
                                        .mono()
                                        .w_fill()
                                        .truncate()
                                        .text_size(FS_LABEL)
                                        .text_color(t.text)
                                        .response();
                                    ui.tooltip(&label, &spec);
                                    if kit::square_button(
                                        ui,
                                        t,
                                        Icon::Trash,
                                        25.,
                                        tr("Remove"),
                                        false,
                                    ) {
                                        change = Some((rule.clone(), false));
                                    }
                                })
                        });
                    }
                });
        }
        ui.row().w_fill().items_center().gap(6.).children(|ui| {
            kit::select(
                ui,
                &mut self.draft.kind,
                &[
                    (Direction::Local, tr("Local (-L)")),
                    (Direction::Remote, tr("Remote (-R)")),
                ],
                124.,
            );
            kit::editors(ui, |ui| {
                ui.text_input(&mut self.draft.listen_host)
                    .w_fill()
                    .placeholder(tr("Listen address"));
                ui.number_input(&mut self.draft.listen_port, 1..=u16::MAX)
                    .no_steppers()
                    .w(75.);
            });
        });
        ui.row().w_fill().items_center().gap(6.).children(|ui| {
            ui.text(tr("Target"))
                .text_size(FS_LABEL)
                .text_color(t.muted);
            kit::editors(ui, |ui| {
                ui.text_input(&mut self.draft.target_host)
                    .w_fill()
                    .placeholder(tr("Target host"));
                ui.number_input(&mut self.draft.target_port, 1..=u16::MAX)
                    .no_steppers()
                    .w(75.);
            });
            if kit::button(
                ui,
                t,
                tr("Add"),
                ButtonKind::Ghost,
                0.,
                Some(Icon::Plus),
                false,
            ) {
                if let Err(e) = self.draft.validate() {
                    self.error = e.to_string();
                } else if rules.iter().any(|f| f.conflicts(&self.draft)) {
                    self.error = tr("This listening port is already assigned.").into();
                } else {
                    change = Some((self.draft.clone(), true));
                }
            }
        });
        if change.is_some() {
            self.error.clear();
        }
        if !self.error.is_empty() {
            message(ui, t, &self.error);
        }
        change
    }
}

pub(super) fn prompt(ui: &mut Ui<'_>, t: &Tokens, client: &mut Connection) -> bool {
    let Some(q) = &mut client.question else {
        return false;
    };
    let mut accept = false;
    let mut cancel = ui.input().preedit.is_empty() && ui.take_key(Key::Escape);
    ui.overlay(Place::Fill).bg(t.scrim).children(|_| {});
    let width = (ui.window_size().0 - 32.).min(485.);
    ui.overlay(Place::Center)
        .w(width)
        .rounded(t.radius_sm)
        .border(1., t.line_strong)
        .shadow(20., 8., t.shadow)
        .bg(t.well)
        .children(|ui| {
            kit::dialog_header(ui, t, "SSH · russh", None);
            ui.column()
                .w_fill()
                .gap(10.)
                .px(20.)
                .py(16.)
                .children(|ui| {
                    ui.text(&client.endpoint)
                        .w_fill()
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text);
                    match &q.kind {
                        Prompt::Trust(fp) => {
                            ui.text(tr(
                                "Verify the host key fingerprint before trusting this server.",
                            ))
                            .w_fill()
                            .text_size(FS_LABEL)
                            .text_color(t.warn);
                            ui.text(fp)
                                .mono()
                                .w_fill()
                                .text_size(FS_LABEL)
                                .text_color(t.text);
                        }
                        kind => {
                            match kind {
                                Prompt::Passphrase(path) => {
                                    ui.text(path.display())
                                        .w_fill()
                                        .truncate()
                                        .text_color(t.muted);
                                }
                                Prompt::Challenge(label) => {
                                    ui.text(label).w_fill().text_color(t.muted);
                                }
                                _ => {}
                            }
                            accept = kit::editors(ui, |ui| {
                                ui.text_input(&mut q.answer)
                                    .password()
                                    .autofocus()
                                    .placeholder(if matches!(kind, Prompt::Passphrase(_)) {
                                        tr("Key passphrase")
                                    } else {
                                        tr("Password")
                                    })
                                    .w_fill()
                                    .submitted()
                            });
                        }
                    }
                });
            kit::dialog_footer(ui, t, |ui| {
                cancel |= kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 80., None, false);
                accept |= kit::button(
                    ui,
                    t,
                    if matches!(q.kind, Prompt::Trust(_)) {
                        tr("Trust and save")
                    } else {
                        tr("Connect")
                    },
                    ButtonKind::Primary,
                    90.,
                    None,
                    false,
                );
            });
        });
    if accept
        && !cancel
        && let Some(q) = client.question.take()
    {
        let _ = q.reply.send(q.answer);
        ui.request_repaint();
    }
    cancel
}

const MODAL: &str = "ssh-profile";
struct Editor {
    original: Option<Host>,
    host: Host,
    remove: bool,
    forwards: ForwardEditor,
    error: String,
}

#[derive(Default)]
pub(super) struct Profiles {
    editor: Option<Editor>,
}

impl Profiles {
    pub fn open(&self) -> bool {
        self.editor.is_some()
    }
    fn show(&mut self, ui: &mut Ui<'_>, original: Option<Host>, host: Host, remove: bool) {
        self.editor = Some(Editor {
            original,
            host,
            remove,
            forwards: ForwardEditor::default(),
            error: String::new(),
        });
        ui.open_dialog(MODAL);
    }

    pub(super) fn new_host(&mut self, ui: &mut Ui<'_>) {
        self.show(ui, None, Host::default(), false);
    }

    fn toolbar(&mut self, ui: &mut Ui<'_>, t: &Tokens, path: &Path, invalid: bool) -> bool {
        let mut reload = false;
        ui.row()
            .w_fill()
            .items_center()
            .gap(8.)
            .px(12.)
            .py(10.)
            .children(|ui| {
                if kit::button(
                    ui,
                    t,
                    tr("New SSH host"),
                    ButtonKind::Primary,
                    0.,
                    Some(Icon::Plus),
                    invalid,
                ) {
                    self.new_host(ui);
                }
                ui.spacer();
                if kit::button(
                    ui,
                    t,
                    tr("Edit ssh.json"),
                    ButtonKind::Ghost,
                    0.,
                    Some(Icon::Edit),
                    false,
                ) && let Err(e) = open_json(path)
                {
                    ui.toast(e.to_string()).danger();
                }
                if kit::button(
                    ui,
                    t,
                    tr("Refresh"),
                    ButtonKind::Ghost,
                    0.,
                    Some(Icon::Refresh),
                    false,
                ) {
                    reload = true;
                }
            });
        reload
    }

    pub fn section(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        path: &Path,
        hosts: &[SshHost],
        error: Option<&str>,
        disabled: &mut crate::settings::Disabled,
        changed: &mut bool,
    ) -> bool {
        let mut reload = false;
        ui.text(tr(
            "Switch off a profile to hide it from the new tab menu and palette on this client.",
        ))
        .w_fill()
        .text_size(FS_LABEL)
        .text_color(t.muted);
        if let Some(error) = error {
            message(ui, t, error);
        }
        for imported in [false, true] {
            let title = if imported {
                tr("OpenSSH · read only")
            } else {
                "TerraTerm · ssh.json"
            };
            super::settings::Page::group(ui, t, title, |ui| {
                if !imported {
                    reload = self.toolbar(ui, t, path, error.is_some());
                }
                let mut any = false;
                for (i, h) in hosts
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| h.imported == imported)
                {
                    if any || !imported {
                        kit::hairline(ui, t);
                    }
                    any = true;
                    ui.key(i, |ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .px(12.)
                            .py(8.)
                            .gap(6.)
                            .children(|ui| {
                                ui.column().w_fill().gap(3.).children(|ui| {
                                    ui.text(&h.spec.alias)
                                        .w_fill()
                                        .truncate()
                                        .font_weight(WEIGHT_TITLE)
                                        .text_size(FS_BODY)
                                        .text_color(t.text);
                                    ui.text(&h.endpoint)
                                        .w_fill()
                                        .truncate()
                                        .mono()
                                        .text_size(FS_LABEL)
                                        .text_color(t.muted);
                                    for rule in &h.spec.forwards {
                                        ui.text(format_args!("{} {}", rule.flag(), rule.spec()))
                                            .w_fill()
                                            .truncate()
                                            .mono()
                                            .text_size(FS_CAPTION)
                                            .text_color(t.muted);
                                    }
                                });
                                if !imported
                                    && kit::square_button(ui, t, Icon::Edit, 28., tr("Edit"), false)
                                {
                                    self.show(ui, Some(h.spec.clone()), h.spec.clone(), false);
                                }
                                if kit::square_button(
                                    ui,
                                    t,
                                    Icon::Copy,
                                    28.,
                                    tr("Copy as custom profile"),
                                    error.is_some(),
                                ) {
                                    let mut host = h.spec.clone();
                                    if !imported {
                                        host.alias.push_str("-copy");
                                    }
                                    self.show(ui, None, host, false);
                                }
                                if !imported
                                    && kit::square_button(
                                        ui,
                                        t,
                                        Icon::Trash,
                                        28.,
                                        tr("Remove"),
                                        false,
                                    )
                                {
                                    self.show(ui, Some(h.spec.clone()), h.spec.clone(), true);
                                }
                                let hidden = if imported {
                                    &mut disabled.openssh
                                } else {
                                    &mut disabled.ssh
                                };
                                *changed |=
                                    super::settings::visibility(ui, t, hidden, &h.spec.alias);
                            })
                    });
                }
                if !any {
                    super::settings::Page::note(
                        ui,
                        t,
                        if imported {
                            tr("~/.ssh/config has no Host entries.")
                        } else {
                            tr(
                                "Add a host here to save it in ssh.json. OpenSSH config stays unchanged.",
                            )
                        },
                    );
                }
            });
        }
        ui.text(tr(
            "Hold Shift when connecting to use temporary russh instead of OpenSSH.",
        ))
        .w_fill()
        .text_size(FS_LABEL)
        .text_color(t.muted);
        reload
    }

    pub fn dialog(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        path: &Path,
        disabled: &mut crate::settings::Disabled,
        changed: &mut bool,
    ) -> bool {
        let Some(edit) = &mut self.editor else {
            return false;
        };
        let mut save = false;
        let mut reload = false;
        let title = if edit.remove {
            tr("Remove SSH host?")
        } else if edit.original.is_some() {
            tr("Edit SSH host")
        } else {
            tr("New SSH host")
        };
        ui.dialog(MODAL).title(title).children(|ui| {
            let host = &mut edit.host;
            if edit.remove {
                ui.text(&host.alias).text_color(t.text);
            } else {
                ui.column().w_fill().gap(8.).children(|ui| {
                    field(ui, t, tr("Alias"), |ui| {
                        ui.text_input(&mut host.alias).w_fill().autofocus();
                    });
                    field(ui, t, tr("Host name"), |ui| {
                        ui.text_input(&mut host.hostname)
                            .w_fill()
                            .placeholder("example.org");
                    });
                    field(ui, t, tr("User"), |ui| {
                        ui.text_input(&mut host.user).w_fill();
                        ui.text(tr("Port"))
                            .text_size(FS_CAPTION)
                            .text_color(t.muted);
                        ui.number_input(&mut host.port, 1..=u16::MAX)
                            .no_steppers()
                            .w(75.);
                    });
                    field(ui, t, tr("Identity file"), |ui| {
                        ui.text_input(&mut host.identity_file)
                            .placeholder(tr("Optional · ~/.ssh/id_ed25519"))
                            .w(Sizing::FILL);
                    });
                    kit::hairline(ui, t);
                    if let Some((rule, add)) = edit.forwards.ui(ui, t, &host.forwards) {
                        if add {
                            host.forwards.push(rule);
                        } else {
                            host.forwards.retain(|r| r != &rule);
                        }
                    }
                });
            }
            if !edit.error.is_empty() {
                message(ui, t, &edit.error);
            }
            ui.row().w_fill().gap(6.).pt(10.).children(|ui| {
                ui.spacer();
                if kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 80., None, false) {
                    ui.close_dialog(MODAL);
                }
                save = kit::button(
                    ui,
                    t,
                    if edit.remove {
                        tr("Remove")
                    } else {
                        tr("Save")
                    },
                    if edit.remove {
                        ButtonKind::DangerFill
                    } else {
                        ButtonKind::Primary
                    },
                    80.,
                    None,
                    false,
                );
            });
        });
        if save {
            match ssh::edit(
                path,
                edit.original.as_ref(),
                (!edit.remove).then_some(&edit.host),
            ) {
                Ok(()) => {
                    if let Some(old) = &edit.original
                        && (edit.remove || old.alias != edit.host.alias)
                        && disabled.ssh.remove(&old.alias)
                    {
                        if !edit.remove {
                            disabled.ssh.insert(edit.host.alias.clone());
                        }
                        *changed = true;
                    }
                    reload = true;
                    ui.close_dialog(MODAL);
                }
                Err(e) => edit.error = e.to_string(),
            }
        }
        if !ui.is_dialog_open(MODAL) {
            self.editor = None;
        }
        reload
    }
}

fn open_json(path: &Path) -> io::Result<()> {
    use std::io::Write;
    if !path.try_exists()? {
        std::fs::File::create_new(path)?.write_all(b"{\n  \"hosts\": []\n}\n")?;
    }
    std::process::Command::new(crate::profiles::system_directory()?.join("notepad.exe"))
        .arg(path)
        .spawn()?;
    Ok(())
}
