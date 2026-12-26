// SPDX-License-Identifier: GPL-3.0-or-later
//! Pins refer to saved SSH entries. A missing or retargeted alias must never
//! turn into a direct network destination, even if its name resembles one.
mod enroll;
use super::*;
use crate::{profiles::SshHost, settings};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    alias: String,
    imported: bool,
    endpoint: String,
}
impl Source {
    fn from_host(h: &SshHost) -> Self {
        Self {
            alias: h.spec.alias.clone(),
            imported: h.imported,
            endpoint: h.endpoint.clone(),
        }
    }
    fn resolve<'a>(&self, settings: &'a Settings, palette: &'a Palette) -> Option<&'a SshHost> {
        let mut found = None;
        for (_, h) in settings.disabled.hosts(&palette.hosts) {
            if self.imported == h.imported
                && self.alias == h.spec.alias
                && self.endpoint == h.endpoint
            {
                if found.is_some() {
                    return None;
                }
                found = Some(h);
            }
        }
        found
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    source: Source,
    service: String,
    key: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    // A non-authoritative UI hint. ReConsole authorizes every operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manage: Option<bool>,
}
impl Pin {
    fn target(&self, settings: &Settings, palette: &Palette) -> io::Result<remote::Target> {
        let h = self
            .source
            .resolve(settings, palette)
            .ok_or_else(|| io::Error::other(tr("SSH profile missing, changed or disabled")))?;
        let target = remote::Target {
            host: h.spec.clone(),
            imported: h.imported,
            service: self.service.clone(),
            key: self.key.clone(),
        };
        target.validate()?;
        Ok(target)
    }
    fn matches(&self, other: &Self) -> bool {
        self.source == other.source && self.service.eq_ignore_ascii_case(&other.service)
    }
}

fn save(path: &Path, pin: &Pin, remove: bool) -> io::Result<Vec<Pin>> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("json.lock"))?;
    lock.lock()?;
    let mut pins: Vec<Pin> = settings::load(path)?;
    if remove {
        pins.retain(|p| p != pin);
    } else if pins.iter().any(|p| p.matches(pin)) {
        return Err(io::Error::other(tr(
            "This host and service are already pinned",
        )));
    } else {
        pins.push(pin.clone());
    }
    settings::save(path, &pins)?;
    Ok(pins)
}

struct Watch {
    target: remote::Target,
    monitor: remote::Monitor,
    rows: Option<Vec<remote::Row>>,
    recent: Option<io::Result<Vec<remote::Recent>>>,
    sessions_closed: bool,
    history_closed: bool,
}
impl Watch {
    fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        tabs: &[Tab],
        active: &str,
        pin: &Pin,
    ) -> io::Result<Option<Action>> {
        if let Some(update) = self.monitor.drain() {
            self.rows = Some(update?);
        }
        if let Some(result) = self.monitor.recent() {
            self.recent = Some(result);
        }
        let mut action = None;
        let Some(rows) = &self.rows else {
            note(ui, t, tr("Connecting…"), false);
            return Ok(None);
        };
        let manage = pin.manage.unwrap_or_else(|| {
            pin.session.is_some()
                || !matches!(&self.recent,Some(Err(e)) if e.kind()==io::ErrorKind::PermissionDenied)
        });
        if section(
            ui,
            t,
            Section::Session {
                create: manage && pin.session.is_none(),
            },
            rows.len(),
            &mut self.sessions_closed,
        ) {
            return Ok(Some(Action::NewRemote(Box::new(self.target.clone()))));
        }
        if !self.sessions_closed {
            if rows.is_empty() {
                note(ui, t, tr("No running sessions"), false);
            }
            for r in rows {
                ui.key((&r.name, r.pid), |ui| {
                    let existing = tabs.iter().find(|tab| {
                        tab.pane.shared().and_then(|c| c.session())
                            == Some((Some(&self.target), r.name.as_str(), r.pid))
                    });
                    let controller =
                        existing.filter(|tab| tab.pane.shared().is_some_and(|p| !p.read_only()));
                    let title = controller
                        .and_then(|tab| tab.pane.title())
                        .unwrap_or(&r.title);
                    let badge = Badge::host(controller.is_some(), r.attached, &r.activity);
                    let directory = controller
                        .and_then(|tab| tab.pane.directory())
                        .unwrap_or(&r.directory);
                    let Some(pick) = session_row(
                        ui,
                        t,
                        title,
                        directory,
                        Icon::Folder,
                        badge,
                        existing.is_some_and(|t| t.mark.name == active),
                        manage,
                    ) else {
                        return;
                    };
                    if pick == Pick::Open {
                        let name = r.name.clone();
                        let pid = r.pid;
                        action = Some(
                            Open {
                                target: Some(self.target.clone()),
                                launch: if r.attached || ui.input().shift {
                                    remote::Launch::Observe { name, pid }
                                } else {
                                    remote::Launch::Attach { name, pid }
                                },
                                label: format!("{} · {}", self.target.host.alias, title),
                            }
                            .action(),
                        );
                    } else {
                        let session = Session::remote(
                            &self.target,
                            r,
                            title,
                            directory,
                            badge.status(),
                            manage,
                        );
                        action = Some(Action::Inspect(Box::new(session), pick == Pick::Remove));
                    }
                });
            }
        }
        let count = self
            .recent
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map_or(0, Vec::len);
        if section(ui, t, Section::History, count, &mut self.history_closed) {
            return Ok(Some(Action::ConfirmClear(Some(Box::new(
                self.target.clone(),
            )))));
        }
        if !self.history_closed {
            match &self.recent {
                None => note(ui, t, tr("Loading…"), false),
                Some(Err(e)) if e.kind() == io::ErrorKind::PermissionDenied => note(
                    ui,
                    t,
                    tr("History requires unrestricted management access"),
                    false,
                ),
                Some(Err(e)) => note(ui, t, &e.to_string(), true),
                Some(Ok(history)) => {
                    if history.is_empty() {
                        note(ui, t, tr("No recent launches"), false);
                    }
                    for entry in history {
                        ui.key(&entry.id, |ui| {
                            let Some(remove) =
                                history_row(ui, t, Icon::History, &entry.label, &entry.detail)
                            else {
                                return;
                            };
                            if remove {
                                action = Some(Action::EditRemote(
                                    Box::new(self.target.clone()),
                                    remote::catalog::Edit::Remove(entry.id.clone()),
                                ));
                            } else {
                                action = Some(
                                    Open {
                                        target: Some(self.target.clone()),
                                        launch: remote::Launch::Replay(entry.id.clone()),
                                        label: format!(
                                            "{} · {}",
                                            self.target.host.alias, entry.label
                                        ),
                                    }
                                    .action(),
                                );
                            }
                        });
                    }
                }
            }
        }
        Ok(action)
    }
}

struct Host {
    pin: Pin,
    watch: Option<io::Result<Watch>>,
    confirm_remove: bool,
}
impl Host {
    fn connect(&self, ui: &Ui<'_>, settings: &Settings, palette: &Palette) -> io::Result<Watch> {
        let target = self.pin.target(settings, palette)?;
        let monitor = remote::Monitor::open(target.clone(), self.pin.session.clone(), ui.waker())?;
        Ok(Watch {
            target,
            monitor,
            rows: None,
            recent: None,
            sessions_closed: false,
            history_closed: false,
        })
    }
    fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        settings: &Settings,
        tabs: &[Tab],
        active: &str,
        palette: &Palette,
        remove: &mut Option<Pin>,
    ) -> Option<Action> {
        let mut action = None;
        let pin = &self.pin;
        let open = self.watch.is_some();
        let (_, hit) = kit::interactive_keyed(ui, "host", Style::row().w_fill(), |ui, over| {
            ui.row()
                .w_fill()
                .items_center()
                .px(7.)
                .py(8.)
                .gap(8.)
                .rounded(t.radius_ctrl)
                .bg(if over {
                    t.hover
                } else if open {
                    t.well
                } else {
                    CLEAR
                })
                .children(|ui| {
                    ui.icon(if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    })
                    .size(13.)
                    .text_color(t.muted);
                    ui.icon(Icon::Server).size(16.).text_color(t.chrome_text);
                    ui.column().w_fill().gap(2.).children(|ui| {
                        ui.text(&pin.source.alias)
                            .text_color(t.text)
                            .font_weight(WEIGHT_TITLE)
                            .text_size(FS_BODY)
                            .w_fill()
                            .truncate();
                        ui.text(format_args!("{} · {}", pin.source.endpoint, pin.service))
                            .text_color(t.muted)
                            .text_size(FS_CAPTION)
                            .w_fill()
                            .truncate();
                    });
                    if let Some(state) = &self.watch {
                        let ink = match state {
                            Err(_) => t.bad,
                            Ok(w) if w.rows.is_none() => t.warn,
                            Ok(_) => t.ok,
                        };
                        ui.column()
                            .size(7., 7.)
                            .rounded(4.)
                            .bg(ink)
                            .children(|_| {});
                    }
                });
        });
        if hit.clicked() {
            self.confirm_remove = false;
            self.watch = if open {
                None
            } else {
                Some(self.connect(ui, settings, palette))
            };
            ui.request_repaint();
        }
        let watched = self.watch.as_mut()?;
        if let Ok(w) = watched {
            if !pin
                .source
                .resolve(settings, palette)
                .is_some_and(|h| h.spec == w.target.host)
            {
                *watched = Err(io::Error::other(tr(
                    "SSH profile missing, changed or disabled",
                )));
            } else {
                match w.draw(ui, t, tabs, active, pin) {
                    Ok(pick) => action = pick,
                    Err(e) => *watched = Err(e),
                }
            }
        }
        if let Err(e) = watched {
            note(ui, t, &e.to_string(), true);
        }
        ui.row()
            .w_fill()
            .items_center()
            .gap(4.)
            .px(4.)
            .pb(4.)
            .children(|ui| {
                if self.confirm_remove {
                    if kit::button(ui, t, tr("Cancel"), kit::ButtonKind::Ghost, 0., None, false) {
                        self.confirm_remove = false;
                    }
                    ui.spacer();
                    if kit::button(
                        ui,
                        t,
                        tr("Unpin host"),
                        kit::ButtonKind::DangerFill,
                        0.,
                        None,
                        false,
                    ) {
                        *remove = Some(self.pin.clone());
                    }
                } else {
                    let label = if self.pin.source.imported {
                        "SSH config"
                    } else {
                        "ssh.json"
                    };
                    let source = ui
                        .text(label)
                        .w_fill()
                        .truncate()
                        .text_size(FS_CAPTION)
                        .text_color(t.muted)
                        .response();
                    ui.tooltip(
                        &source,
                        format_args!("{}\n{}", self.pin.source.endpoint, self.pin.key.display()),
                    );
                    if tool(ui, t, Icon::Refresh, tr("Refresh"), false) {
                        if let Some(Ok(w)) = &mut self.watch {
                            w.monitor.refresh();
                        } else {
                            self.watch = Some(self.connect(ui, settings, palette));
                        }
                        ui.request_repaint();
                    }
                    if tool(ui, t, Icon::Trash, tr("Unpin host"), false) {
                        self.confirm_remove = true;
                    }
                }
            });
        kit::hairline(ui, t);
        action
    }
}

struct Pending {
    target: Box<remote::Target>,
    edit: remote::catalog::Edit,
    request: remote::catalog::Request<()>,
}

#[derive(Default)]
pub(in crate::ui) struct Board {
    path: PathBuf,
    hosts: Vec<Host>,
    editor: Option<enroll::Form>,
    pending: Vec<Pending>,
    error: Option<String>,
}
impl Board {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }
    pub fn modal(&self) -> bool {
        self.editor.is_some()
    }
    pub fn edit(
        &mut self,
        target: Box<remote::Target>,
        edit: remote::catalog::Edit,
        ui: &Ui<'_>,
    ) -> io::Result<()> {
        if self
            .pending
            .iter()
            .any(|p| p.target == target && p.edit == edit)
        {
            return Ok(());
        }
        let request = edit.send(&target, ui.waker())?;
        self.pending.push(Pending {
            target,
            edit,
            request,
        });
        Ok(())
    }
    pub fn finish_edits(&mut self, ui: &mut Ui<'_>) {
        use remote::catalog::Edit;
        self.pending.retain_mut(|pending| {
            let Some(result) = pending.request.poll() else {
                return true;
            };
            if let Err(error) = result {
                ui.toast(format!("{} · {error}", pending.target.host.alias))
                    .danger();
                return false;
            }
            for host in &mut self.hosts {
                if let Some(Ok(w)) = &mut host.watch
                    && &w.target == pending.target.as_ref()
                {
                    match &pending.edit {
                        Edit::Clear => w.recent = Some(Ok(Vec::new())),
                        Edit::Remove(id) => {
                            if let Some(Ok(history)) = &mut w.recent {
                                history.retain(|item| item.id != *id);
                            }
                        }
                        Edit::Abort { name, pid, .. } => {
                            if let Some(rows) = &mut w.rows {
                                rows.retain(|r| r.name != *name || r.pid != *pid);
                            }
                        }
                    }
                    w.monitor.refresh();
                }
            }
            false
        });
    }
    pub fn pause(&mut self) {
        for host in &mut self.hosts {
            host.watch = None;
            host.confirm_remove = false;
        }
    }
    fn update(&mut self, pins: Vec<Pin>) {
        self.error = None;
        self.hosts = pins
            .into_iter()
            .map(|pin| {
                if let Some(i) = self.hosts.iter().position(|h| h.pin == pin) {
                    self.hosts.swap_remove(i)
                } else {
                    Host {
                        pin,
                        watch: None,
                        confirm_remove: false,
                    }
                }
            })
            .collect();
    }
    pub fn reload(&mut self) {
        match settings::load(&self.path) {
            Ok(pins) => self.update(pins),
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        settings: &Settings,
        instance: &str,
        tabs: &[Tab],
        active: &str,
        palette: &Palette,
    ) -> Option<Action> {
        let mut action = None;
        let mut remove = None;
        ui.row()
            .w_fill()
            .px(9.)
            .py(7.)
            .items_center()
            .gap(4.)
            .children(|ui| {
                let (_, hit) =
                    kit::interactive_keyed(ui, "add", Style::row().w_fill(), |ui, over| {
                        ui.row()
                            .w_fill()
                            .gap(8.)
                            .px(8.)
                            .py(8.)
                            .rounded(t.radius_ctrl)
                            .items_center()
                            .bg(if over { t.hover } else { CLEAR })
                            .children(|ui| {
                                ui.icon(Icon::Plus).size(16.).text_color(t.accent);
                                ui.text(tr("Add remote host"))
                                    .font_weight(WEIGHT_UI)
                                    .text_color(t.accent)
                                    .text_size(FS_BODY)
                                    .w_fill()
                                    .truncate();
                            });
                    });
                if hit.clicked() {
                    self.editor = Some(enroll::Form::new(instance));
                    ui.open_dialog(enroll::DIALOG);
                    action = Some(Action::LoadHosts);
                }
                if tool(ui, t, Icon::Refresh, tr("Reload SSH profiles"), false) {
                    action = Some(Action::LoadHosts);
                }
            });
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().px(8.).gap(4.).pb(12.).children(|ui| {
                if let Some(err) = &self.error {
                    note(ui, t, err, true);
                }
                if let Some(err) = &palette.ssh_error {
                    note(ui, t, err, true);
                }
                if self.hosts.is_empty() {
                    note(
                        ui,
                        t,
                        tr("Choose a saved SSH host to view its ReConsole sessions and history."),
                        false,
                    );
                }
                for (i, host) in self.hosts.iter_mut().enumerate() {
                    let pick = ui.key(i, |ui| {
                        host.draw(ui, t, settings, tabs, active, palette, &mut remove)
                    });
                    action = action.take().or(pick);
                }
            });
        });
        if let Some(pin) = remove {
            match save(&self.path, &pin, true) {
                Ok(pins) => self.update(pins),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if let Some(mut form) = self.editor.take() {
            if let Some(pins) = form.draw(ui, t, settings, palette, &self.path, &self.hosts) {
                self.update(pins);
            }
            if ui.is_dialog_open(enroll::DIALOG) || form.busy() {
                self.editor = Some(form);
            }
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_requires_same_saved_profile_source_and_destination() {
        let mut palette = Palette::default();
        let mut settings = Settings::default();
        let host = SshHost::new(
            crate::ssh::Host {
                alias: "lab".into(),
                hostname: "workbox".into(),
                ..Default::default()
            },
            false,
        );
        let pin = Source::from_host(&host);
        assert!(pin.resolve(&settings, &palette).is_none());
        palette.hosts.push(host);
        assert!(pin.resolve(&settings, &palette).is_some());
        palette.hosts[0].imported = true;
        assert!(pin.resolve(&settings, &palette).is_none());
        palette.hosts[0].imported = false;
        settings.disabled.ssh.insert("lab".into());
        assert!(pin.resolve(&settings, &palette).is_none());
        settings.disabled.ssh.clear();
        palette.hosts[0].endpoint = "other:22".into();
        assert!(pin.resolve(&settings, &palette).is_none());
    }
}
