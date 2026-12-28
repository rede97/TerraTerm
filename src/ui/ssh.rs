// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    kit::{self, ButtonKind},
    settings::{
        Page,
        profile_row::{self, ProfileRow},
    },
    theme::{FS_BODY, FS_CAPTION, FS_LABEL, SETTINGS_INSET, Tokens, WEIGHT_TITLE},
};
use crate::{
    i18n::tr,
    profiles::SshHost,
    remote,
    ssh::{self, Connection, Direction, Forward, Host, Prompt, Question},
};
use cpui::{IconName as Icon, Key, Place, Sizing, Ui};
use std::{cell::OnceCell, io, path::Path};
use tokio::sync::mpsc::UnboundedReceiver;

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, input: impl FnOnce(&mut Ui<'_>)) {
    kit::field(ui, t, label, 94., FS_LABEL, |ui| kit::editors(ui, input));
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
            kit::notice(ui, &self.error, t.bad);
        }
        change
    }
}

// Windows share SSH connections, but never credential input or modal state.
pub(super) struct Remote {
    pub pool: remote::Pool,
    route: OnceCell<(remote::Client, UnboundedReceiver<remote::Prompt>)>,
    pending: Option<remote::Prompt>,
    generation: u64,
}

impl Remote {
    pub fn new(pool: remote::Pool) -> Self {
        Self {
            pool,
            route: OnceCell::new(),
            pending: None,
            generation: 0,
        }
    }

    pub fn client(&self, ui: &Ui<'_>) -> &remote::Client {
        &self.route.get_or_init(|| self.pool.client(ui.waker())).0
    }

    pub fn poll(&mut self) -> bool {
        let Some((_, inbox)) = self.route.get_mut() else {
            return false;
        };
        while self
            .pending
            .as_ref()
            .is_none_or(|p| p.question.reply.is_closed())
        {
            self.pending = inbox.try_recv().ok();
            if self.pending.is_none() {
                return false;
            }
            self.generation = self.generation.wrapping_add(1);
        }
        true
    }

    pub fn asking(&self) -> bool {
        self.pending.is_some()
    }

    // While enrolling, use the *existing* modal. A second overlay underneath
    // it would not have keyboard focus and Escape could cancel the wrong task.
    pub fn prompt(&mut self, ui: &mut Ui<'_>, t: &Tokens, dialog: Option<&'static str>) {
        let Some(pending) = &mut self.pending else {
            return;
        };
        let result = ui.key(("remote-login", self.generation), |ui| {
            if let Some(key) = dialog {
                ui.open_dialog(key);
                let answer = ui
                    .dialog(key)
                    .title("SSH · russh")
                    .children(|ui| question(ui, t, &pending.endpoint, &mut pending.question))
                    .flatten();
                if ui.dialog_dismissed(key) {
                    Some(false)
                } else {
                    answer
                }
            } else {
                overlay(ui, t, &pending.endpoint, &mut pending.question)
            }
        });
        if let Some(accept) = result {
            let q = self.pending.take().unwrap().question;
            if accept {
                let _ = q.reply.send(q.answer);
            }
            ui.request_repaint();
        }
    }
}

fn question(ui: &mut Ui<'_>, t: &Tokens, endpoint: &str, q: &mut Question) -> Option<bool> {
    let mut accept = false;
    let mut cancel = false;
    ui.column()
        .w_fill()
        .gap(10.)
        .px(20.)
        .py(16.)
        .children(|ui| {
            ui.text(endpoint)
                .w_fill()
                .text_size(FS_BODY)
                .font_weight(WEIGHT_TITLE)
                .text_color(t.text);
            match &q.kind {
                Prompt::Trust(fp) => {
                    kit::notice(
                        ui,
                        tr("Verify the host key fingerprint before trusting this server."),
                        t.warn,
                    );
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
    (cancel || accept).then_some(accept && !cancel)
}

fn overlay(ui: &mut Ui<'_>, t: &Tokens, endpoint: &str, q: &mut Question) -> Option<bool> {
    let escape = ui.input().preedit.is_empty() && ui.take_key(Key::Escape);
    ui.overlay(Place::Fill).bg(t.scrim).children(|_| {});
    let width = (ui.window_size().0 - 32.).min(485.);
    let answer = ui
        .overlay(Place::Center)
        .w(width)
        .rounded(t.radius_sm)
        .border(1., t.line_strong)
        .shadow(20., 8., t.shadow)
        .bg(t.well)
        .children(|ui| {
            kit::dialog_header(ui, t, "SSH · russh", None);
            question(ui, t, endpoint, q)
        });
    if escape { Some(false) } else { answer }
}

pub(super) fn prompt(ui: &mut Ui<'_>, t: &Tokens, client: &mut Connection) -> bool {
    let Some(q) = &mut client.question else {
        return false;
    };
    let Some(accept) = overlay(ui, t, &client.endpoint, q) else {
        return false;
    };
    let q = client.question.take().unwrap();
    if accept {
        let _ = q.reply.send(q.answer);
    }
    ui.request_repaint();
    !accept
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
            .px(SETTINGS_INSET)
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
        profile_row::visibility_hint(ui, t);
        if let Some(error) = error {
            kit::notice(ui, error, t.bad);
        }
        for imported in [false, true] {
            let title = if imported {
                tr("OpenSSH · read only")
            } else {
                "TerraTerm · ssh.json"
            };
            Page::group(ui, t, title, |ui| {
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
                        let hidden = if imported {
                            &mut disabled.openssh
                        } else {
                            &mut disabled.ssh
                        };
                        let actions = ProfileRow::Ssh {
                            host: h,
                            invalid: error.is_some(),
                        }
                        .show(ui, t, Some(hidden));
                        if actions.edit {
                            self.show(ui, Some(h.spec.clone()), h.spec.clone(), false);
                        }
                        if actions.copy {
                            let mut host = h.spec.clone();
                            if !imported {
                                host.alias.push_str("-copy");
                            }
                            self.show(ui, None, host, false);
                        }
                        if actions.remove {
                            self.show(ui, Some(h.spec.clone()), h.spec.clone(), true);
                        }
                        *changed |= actions.visibility_changed;
                    });
                }
                if !any {
                    Page::note(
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
        kit::notice(
            ui,
            tr("Hold Shift when connecting to use temporary russh instead of OpenSSH."),
            t.muted,
        );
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
                kit::notice(ui, &edit.error, t.bad);
            }
            ui.row().w_fill().gap(6.).pt(10.).children(|ui| {
                ui.spacer();
                let (label, kind) = if edit.remove {
                    (tr("Remove"), ButtonKind::DangerFill)
                } else {
                    (tr("Save"), ButtonKind::Primary)
                };
                let (cancel, accept) =
                    kit::confirm_actions(ui, t, tr("Cancel"), label, kind, 80., false);
                if cancel {
                    ui.close_dialog(MODAL);
                }
                save = accept;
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
