// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::ui::kit::ButtonKind;
use cpui::Sizing;
use reconsole_platform_windows::device::Identity;
use std::{
    sync::mpsc::{self, Receiver},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

pub(super) const DIALOG: &str = "remote-enrollment";

pub(super) struct Form {
    selected: Option<Source>,
    service: String,
    existing: bool,
    device: String,
    invite: Zeroizing<String>,
    key: String,
    pending: Option<(Pin, Receiver<io::Result<String>>)>,
    confirmation: Option<String>,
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

impl Form {
    pub fn new(instance: &str) -> Self {
        Self {
            selected: None,
            service: instance.into(),
            existing: false,
            device: "terraterm".into(),
            invite: Zeroizing::default(),
            key: String::new(),
            pending: None,
            confirmation: None,
            error: None,
        }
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
        let service = self.service.trim().to_ascii_lowercase();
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
        let device = self.device.trim().to_owned();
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
        if let Some((pin, rx)) = &self.pending {
            let reply = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(io::ErrorKind::BrokenPipe.into()))
                }
            };
            if let Some(result) = reply {
                match result {
                    Ok(message) => {
                        self.confirmation = Some(format!("{message}\n\n{}", pin.key.display()));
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
            if let Some(confirmation)=&self.confirmation{
                ui.text(confirmation).w_fill().mono().text_size(FS_LABEL).text_color(t.text);
            }else if self.busy(){note(ui,t,tr("Connecting…"),false);}
            else{
                let choices:Vec<_>=settings.disabled.hosts(&palette.hosts).map(|(_,h)|{
                    let src=if h.imported{"SSH config"}else{"ssh.json"};
                    (Some(Source::from_host(h)),format!("{} · {src}",h.spec.alias))
                }).collect();
                ui.column().w_fill().gap(10.).children(|ui|{
                    if choices.is_empty(){note(ui,t,tr("Save a host in Settings → SSH or ~/.ssh/config first."),false);}
                    kit::combobox(ui,&mut self.selected,&choices,tr("Choose a saved host"),Sizing::FILL);
                    if let Some(source)=&self.selected{ui.text(&source.endpoint).mono().w_fill().truncate().text_size(FS_LABEL).text_color(t.muted);}
                    field(ui,t,tr("Service name"),|ui|{ui.text_input(&mut self.service).w_fill();});
                    kit::hairline(ui,t);
                    ui.with_theme(Theme{surface:t.btn_solid,muted:t.inset,..ui.theme()},|ui|{
                        ui.segmented(&mut self.existing).aria_label(tr("Device access")).w_fill().children(|group|{
                            group.item(false,tr("Pair device"));
                            group.item(true,tr("Existing key"));
                        });
                    });
                    if self.existing{
                        field(ui,t,tr("Device key"),|ui|{ui.text_input(&mut self.key).placeholder(r"C:\…\device.rckey").w_fill();});
                    }else{
                        field(ui,t,tr("Device name"),|ui|{ui.text_input(&mut self.device).w_fill();});
                        field(ui,t,tr("Pairing code"),|ui|{ui.text_input(&mut self.invite).password().placeholder(tr("8 digits")).w_fill();});
                        ui.text(tr("On the remote host, enable SSH access and run reconsole pair. Add --control for input or --manage for history.")).text_size(FS_LABEL).text_color(t.muted).w_fill();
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
                    let disabled=self.selected.is_none()||self.service.trim().is_empty()||if self.existing{self.key.trim().is_empty()}else{self.device.trim().is_empty()||self.invite.trim().is_empty()};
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
