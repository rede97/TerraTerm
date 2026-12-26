// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::ui::kit::ButtonKind;
use crate::ui::pane::render::CHROME_MONO;
use cpui::{Align, Key};
use reconsole_platform_windows::device::Identity;
use std::{
    sync::mpsc::{self, Receiver},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

pub(super) const DIALOG: &str = "remote-enrollment";

pub(super) struct Form {
    selected: Option<Source>,
    filter: String,
    cursor: usize,
    service: String,
    existing: bool,
    invite: Zeroizing<String>,
    key: String,
    pending: Option<(Pin, Receiver<io::Result<String>>)>,
    confirmation: Option<(String, PathBuf)>,
    error: Option<String>,
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, body: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().items_center().gap(8.).children(|ui| {
        ui.text(label)
            .text_size(FS_LABEL)
            .text_color(t.muted)
            .w(92.);
        kit::editors(ui, body);
    });
}

fn host_line(ui: &mut Ui<'_>, t: &Tokens, alias: &str, endpoint: &str, imported: bool) {
    ui.icon(if imported {
        Icon::FileShell
    } else {
        Icon::Globe
    })
    .size(15.)
    .text_color(t.muted);
    // Leave unused name space to the endpoint, including its port.
    ui.column().max_w(208.).children(|ui| {
        ui.text(alias)
            .font(CHROME_MONO)
            .text_size(FS_BODY)
            .truncate()
            .text_color(t.text);
    });
    ui.text(endpoint)
        .font(CHROME_MONO)
        .text_size(FS_LABEL)
        .w_fill()
        .truncate()
        .text_align(Align::End)
        .text_color(t.chrome_text);
}

impl Form {
    pub fn new(instance: &str) -> Self {
        Self {
            selected: None,
            filter: String::new(),
            cursor: 0,
            service: instance.into(),
            existing: false,
            invite: Zeroizing::default(),
            key: String::new(),
            pending: None,
            confirmation: None,
            error: None,
        }
    }
    fn choose_host(&mut self, ui: &mut Ui<'_>, t: &Tokens, settings: &Settings, palette: &Palette) {
        let choices = settings.disabled.hosts(&palette.hosts);
        if choices.clone().next().is_none() {
            note(
                ui,
                t,
                tr("Save a host in Settings → SSH or ~/.ssh/config first."),
                false,
            );
            return;
        }
        let placeholder = tr("Choose a saved host");
        let trigger = kit::editors(ui, |ui| {
            ui.stack().w_fill().children(|ui| {
                let label = self
                    .selected
                    .as_ref()
                    .map_or(placeholder, |s| s.alias.as_str());
                let hit = ui.button("").ghost().w_fill().aria_label(label).response();
                let border = if hit.focused() {
                    ui.theme().accent
                } else {
                    t.line_strong
                };
                ui.row()
                    .absolute()
                    .inset(0.)
                    .px(10.)
                    .gap(8.)
                    .items_center()
                    .rounded(t.radius_ctrl)
                    .bg(if hit.hovered() {
                        t.chrome_hover
                    } else {
                        t.inset
                    })
                    .border(1., border)
                    .children(|ui| {
                        if let Some(source) = &self.selected {
                            host_line(ui, t, &source.alias, &source.endpoint, source.imported);
                        } else {
                            ui.icon(Icon::Server).size(15.).text_color(t.muted);
                            ui.text(placeholder)
                                .text_size(FS_BODY)
                                .text_color(t.muted)
                                .w_fill();
                        }
                        ui.icon(Icon::ChevronDown).size(13.).text_color(t.muted);
                    });
                hit
            })
        });
        if let Some(source) = &self.selected {
            let file = if source.imported {
                "SSH config"
            } else {
                "ssh.json"
            };
            ui.tooltip(
                &trigger,
                format_args!("{} · {file}\n{}", source.alias, source.endpoint),
            );
        }
        if trigger.clicked() {
            self.filter.clear();
            self.cursor = self
                .selected
                .as_ref()
                .and_then(|s| s.resolve(settings, palette))
                .and_then(|selected| choices.clone().position(|(_, h)| std::ptr::eq(h, selected)))
                .unwrap_or(0);
        }
        let width = trigger.rect().w;
        let mut theme = ui.theme();
        theme.spacing = 4.;
        ui.with_theme(theme, |ui| {
            ui.popover(&trigger).w(width).children(|ui| {
                let keys = ui.input().preedit.is_empty();
                let down = keys && ui.take_key(Key::Down);
                let up = keys && ui.take_key(Key::Up);
                let enter = keys && ui.take_key(Key::Enter);
                let search = kit::editors(ui, |ui| {
                    ui.text_input(&mut self.filter)
                        .w_fill()
                        .autofocus()
                        .placeholder(tr("Search hosts…"))
                        .response()
                });
                if search.changed() {
                    self.cursor = 0;
                }
                let query = self.filter.trim().to_lowercase();
                let filtered = choices.filter(|(_, h)| {
                    query.is_empty()
                        || h.spec.alias.to_lowercase().contains(&query)
                        || h.endpoint.to_lowercase().contains(&query)
                });
                let count = filtered.clone().count();
                if count == 0 {
                    note(ui, t, tr("No matches"), false);
                    return;
                }
                self.cursor = self.cursor.min(count - 1);
                if up {
                    self.cursor = (self.cursor + count - 1) % count;
                }
                if down {
                    self.cursor = (self.cursor + 1) % count;
                }
                let height = ui.theme().row_height + 4.;
                let list_height = (height * count.min(6) as f32).min(ui.window_size().1 * 0.4);
                ui.scroll().w_fill().h(list_height).children(|ui| {
                    for (index, (id, h)) in filtered.enumerate() {
                        let picked = self.cursor == index;
                        let (_, hit) = ui.key(id, |ui| {
                            kit::interactive_keyed(
                                ui,
                                &h.spec.alias,
                                Style::row().w_fill().h(height),
                                |ui, over| {
                                    ui.row()
                                        .fill()
                                        .items_center()
                                        .px(8.)
                                        .gap(8.)
                                        .rounded(t.radius_ctrl)
                                        .bg(if over {
                                            t.hover
                                        } else if picked {
                                            t.selected
                                        } else {
                                            CLEAR
                                        })
                                        .children(|ui| {
                                            host_line(
                                                ui,
                                                t,
                                                &h.spec.alias,
                                                &h.endpoint,
                                                h.imported,
                                            );
                                        });
                                },
                            )
                        });
                        let source = if h.imported { "SSH config" } else { "ssh.json" };
                        ui.tooltip(
                            &hit,
                            format_args!("{} · {source}\n{}", h.spec.alias, h.endpoint),
                        );
                        if picked && (trigger.clicked() || up || down || search.changed()) {
                            ui.scroll_into_view(&hit);
                        }
                        if hit.clicked() || (picked && enter) {
                            self.selected = Some(Source::from_host(h));
                            self.error = None;
                            ui.close_popover();
                            ui.request_repaint();
                        }
                    }
                });
            });
        });
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn submit(
        &mut self,
        ui: &Ui<'_>,
        settings: &Settings,
        palette: &Palette,
        path: &Path,
        hosts: &[Host],
    ) -> io::Result<Option<Vec<Pin>>> {
        let source = self
            .selected
            .clone()
            .ok_or_else(|| io::Error::other(tr("Choose a saved host")))?;
        let value = self.invite.trim();
        let service = if self.existing || remote::pairing_code(value) {
            self.service.trim().to_ascii_lowercase()
        } else {
            remote::pairing_service(value)
                .ok_or_else(|| io::Error::other(tr("Enter a valid pairing key or 8-digit code.")))?
                .to_owned()
        };
        let key = if self.existing {
            PathBuf::from(self.key.trim())
        } else {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos();
            path.with_file_name(format!("device-{stamp:x}.rckey"))
        };
        let pin = Pin {
            source,
            service,
            key,
            session: None,
            manage: (!self.existing).then_some(true),
        };
        let target = pin.target(settings, palette)?;
        if hosts.iter().any(|h| h.pin.matches(&pin)) {
            return Err(io::Error::other(tr(
                "This host and service are already pinned",
            )));
        }
        if self.existing {
            Identity::open(&target.key, &target.service, false).map_err(|_| {
                io::Error::other(tr("Cannot open this device key for this service"))
            })?;
            return save(path, &pin, false).map(Some);
        }
        let device = settings.device_name().to_owned();
        let invite = std::mem::take(&mut self.invite);
        let wake = ui.waker();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("ReConsole pairing".into())
            .spawn(move || {
                let _ = tx.send(remote::pair(&target, &device, &invite));
                wake.wake();
            })?;
        self.pending = Some((pin, rx));
        Ok(None)
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        settings: &Settings,
        palette: &Palette,
        path: &Path,
        hosts: &[Host],
    ) -> Option<Vec<Pin>> {
        let mut saved = None;
        if let Some((pin, rx)) = &mut self.pending {
            let reply = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(io::ErrorKind::BrokenPipe.into()))
                }
            };
            if let Some(result) = reply {
                match result {
                    Ok(fingerprint) => {
                        self.confirmation = Some((fingerprint, pin.key.clone()));
                        match save(path, pin, false) {
                            Ok(pins) => saved = Some(pins),
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
                self.pending = None;
            }
            ui.open_dialog(DIALOG);
        }
        let mut submit = false;
        ui.dialog(DIALOG).title(tr("Add remote host")).children(|ui|{
            if let Some((fingerprint,path))=&self.confirmation{
                kit::group_title(ui, tr("Pending approval"), t.accent);
                ui.text(tr("On the host, open Share this PC. Approve only if the device fingerprints match.")).text_size(FS_LABEL).w_fill().text_color(t.muted);
                ui.row().w_fill().gap(6.).items_center().children(|ui| {
                    ui.text(fingerprint).w_fill().mono().text_size(FS_LABEL).text_color(t.text);
                    if kit::square_button(ui,t,Icon::Copy,24.,tr("Copy fingerprint"),false) {
                        ui.copy_text(fingerprint);
                    }
                });
                ui.text(path.display()).w_fill().mono().text_size(FS_CAPTION).text_color(t.muted);
            }else if self.busy(){note(ui,t,tr("Connecting…"),false);}
            else{
                ui.column().w_fill().gap(10.).children(|ui|{
                    self.choose_host(ui, t, settings, palette);
                    kit::hairline(ui,t);
                    kit::segmented(ui, t, &mut self.existing, tr("Device access"), true, |group| {
                        group.item(false, tr("Pair device"));
                        group.item(true, tr("Existing key"));
                    });
                    if self.existing{
                        field(ui,t,tr("Device key"),|ui|{ui.text_input(&mut self.key).placeholder(r"C:\…\device.rckey").w_fill();});
                    }else{
                        field(ui, t, tr("This device"), |ui| {
                            let name = settings.device_name();
                            let line = ui.text(name).font(CHROME_MONO).text_size(FS_LABEL)
                                .text_color(t.text).w_fill().truncate().response();
                            ui.tooltip(&line, name);
                        });
                        field(ui,t,tr("Pairing"),|ui|{ui.text_input(&mut self.invite).password().revealable().placeholder(tr("Paste a key or enter 8 digits")).w_fill();});
                        ui.text(tr("Generate a pairing key or code in Share this PC on the remote host.")).text_size(FS_LABEL).text_color(t.muted).w_fill();
                    }
                    if self.existing || remote::pairing_code(self.invite.trim()) {
                        field(ui,t,tr("Service name"),|ui|{ui.text_input(&mut self.service).w_fill();});
                    }
                    ui.text(tr("Requires non-interactive OpenSSH and a verified host key.")).text_size(FS_CAPTION).text_color(t.muted).w_fill();
                });
            }
            if let Some(err)=&self.error{note(ui,t,err,true);}
            if !self.busy(){ui.row().w_fill().gap(6.).pt(12.).children(|ui|{
                ui.spacer();
                if self.confirmation.is_some(){
                    if kit::button(ui,t,tr("Done"),ButtonKind::Primary,80.,None,false){ui.close_dialog(DIALOG);}
                }else{
                    if kit::button(ui,t,tr("Cancel"),ButtonKind::Ghost,80.,None,false){ui.close_dialog(DIALOG);}
                    let missing = if self.existing {
                        self.key.trim().is_empty() || self.service.trim().is_empty()
                    } else {
                        self.invite.trim().is_empty() || (remote::pairing_code(self.invite.trim()) && self.service.trim().is_empty())
                    };
                    let disabled = missing || self.selected.as_ref().and_then(|s|s.resolve(settings,palette)).is_none();
                    submit=kit::button(ui,t,if self.existing{tr("Add")}else{tr("Pair device")},ButtonKind::Primary,80.,None,disabled);
                }
            });}
        });
        if submit {
            self.error = None;
            match self.submit(ui, settings, palette, path, hosts) {
                Ok(Some(pins)) => {
                    saved = Some(pins);
                    ui.close_dialog(DIALOG);
                }
                Ok(None) => {}
                Err(e) => self.error = Some(e.to_string()),
            }
            ui.request_repaint();
        }
        saved
    }
}
