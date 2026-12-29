// SPDX-License-Identifier: GPL-3.0-or-later
mod enroll;
mod history;
mod install;
mod status;
mod timeline;
use super::*;
use crate::remote::pins::{self, Pin};
use reconsole_protocol::hello::{self, Negotiated};
use std::{io, path::PathBuf};

const DIALOG: &str = "remote-enrollment";

fn teal(ui: &Ui<'_>) -> cpui::Color {
    if ui.theme().is_dark() {
        cpui::Color::hex(0x79c4ca)
    } else {
        cpui::Color::hex(0x246970)
    }
}

struct Age(u64);

impl std::fmt::Display for Age {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.0;
        if n >= 86_400 {
            write!(f, "{}{} {}{}", n / 86_400, tr("d"), n / 3600 % 24, tr("h"))
        } else if n >= 3600 {
            write!(f, "{}{} {}{}", n / 3600, tr("h"), n / 60 % 60, tr("m"))
        } else if n >= 60 {
            write!(f, "{}{} {}{}", n / 60, tr("m"), n % 60, tr("s"))
        } else {
            write!(f, "{n}{}", tr("s"))
        }
    }
}

enum Editor {
    Add(enroll::Form),
    Install(Box<install::Form>),
    History(Box<history::Form>),
    Status(Box<status::Form>),
}

impl Editor {
    fn check(&self, settings: &Settings, catalog: &Catalog, hosts: &[Host]) -> io::Result<()> {
        let (pin, target) = match self {
            Self::Add(_) => return Ok(()),
            Self::Install(form) => (&form.pin, &form.target),
            Self::History(form) => (&form.pin, &form.target),
            Self::Status(form) => (&form.pin, &form.target),
        };
        if !hosts.iter().any(|h| h.pin == *pin) {
            return Err(io::Error::other(tr(
                "SSH profile missing, changed or disabled",
            )));
        }
        pin.check_target(settings, &catalog.hosts, target)
    }
}

enum HostCommand {
    Unpin,
    Install,
    History,
    Status,
}

fn missing_features(peer: &Negotiated) -> impl Iterator<Item = &'static str> {
    let caps = peer.capabilities;
    [
        (!caps.scrollback, "Scrollback history"),
        (
            peer.platform == "windows" && !caps.observe,
            "Read-only viewing",
        ),
        (!caps.recent, "Launch history"),
        (!caps.install_key, "Install SSH public key"),
        (!caps.status, "Host status"),
    ]
    .into_iter()
    .filter_map(|(missing, label)| missing.then_some(label))
}

fn limited(peer: &Negotiated) -> bool {
    peer.protocol != hello::CURRENT || missing_features(peer).next().is_some()
}

fn service_line(ui: &mut Ui<'_>, t: &Tokens, service: &str, peer: Option<&Negotiated>) {
    let (label, ink) = match peer {
        None => ("Offline", t.bad),
        Some(peer) if limited(peer) => ("Limit", t.warn),
        Some(_) => ("Online", t.ok),
    };
    let width = (4.5 * FS_CAPTION * ui.theme().text_scale).ceil();
    ui.row().w_fill().items_center().gap(6.).children(|ui| {
        ui.column()
            .size(6., 6.)
            .rounded(3.)
            .bg(ink)
            .children(|_| {});
        ui.text(tr(label))
            .mono()
            .w(width)
            .truncate()
            .text_size(FS_CAPTION)
            .text_color(ink);
        ui.text(service)
            .w_fill()
            .truncate()
            .text_size(FS_CAPTION)
            .text_color(t.muted);
    });
}

struct HostTip<'a>(&'a Pin, Option<&'a Negotiated>);

impl std::fmt::Display for HostTip<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} · {}", self.0.source.endpoint, self.0.service)?;
        if let Some(peer) = self.1 {
            write!(
                f,
                "\nReConsole {} · {} {}\n{} {} · {} {}",
                peer.version,
                tr("Protocol"),
                peer.protocol,
                tr("Client"),
                hello::CURRENT,
                tr("Service"),
                peer.remote
            )?;
            for (i, label) in missing_features(peer).enumerate() {
                if i == 0 {
                    write!(f, "\n{}:", tr("Unavailable on this service"))?;
                }
                write!(f, "\n{}", tr(label))?;
            }
        }
        Ok(())
    }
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
    fn open(target: remote::Target, client: &remote::Client) -> io::Result<Self> {
        let monitor = remote::Monitor::open(target.clone(), client)?;
        Ok(Self {
            target,
            monitor,
            rows: None,
            recent: None,
            sessions_closed: false,
            history_closed: false,
        })
    }
    fn update(&mut self) -> io::Result<()> {
        if let Some(update) = self.monitor.drain() {
            self.rows = Some(update?);
        }
        if let Some(result) = self.monitor.recent() {
            self.recent = Some(result);
        }
        Ok(())
    }

    fn draw(&mut self, ui: &mut Ui<'_>, t: &Tokens, tabs: &[Tab], active: &str) -> Option<Action> {
        let mut action = None;
        let (Some(rows), Some(peer)) = (&self.rows, self.monitor.peer()) else {
            note(ui, t, tr("Connecting…"), false);
            return None;
        };
        if section(
            ui,
            t,
            Section::Session,
            rows.len(),
            &mut self.sessions_closed,
        ) {
            return Some(Action::NewRemote(Box::new(self.target.clone()), None));
        }
        if !self.sessions_closed {
            if rows.is_empty() {
                note(ui, t, tr("No running sessions"), false);
            } else {
                action = timeline::draw(
                    ui,
                    t,
                    &self.target,
                    rows,
                    tabs,
                    active,
                    peer.capabilities.observe,
                );
            }
        }
        if !peer.capabilities.recent {
            return action;
        }
        let count = self
            .recent
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map_or(0, Vec::len);
        if section(ui, t, Section::History, count, &mut self.history_closed) {
            return Some(Action::ConfirmClear(Some(Box::new(self.target.clone()))));
        }
        if !self.history_closed {
            match &self.recent {
                None => note(ui, t, tr("Loading…"), false),
                Some(Err(e)) => note(ui, t, &e.to_string(), true),
                Some(Ok(history)) => {
                    if history.is_empty() {
                        note(ui, t, tr("No recent launches"), false);
                    }
                    for entry in history {
                        let serial = entry.kind == remote::RecentKind::Serial;
                        let location = if serial { &entry.label } else { &entry.detail };
                        let pick = ui.key(&entry.id, |ui| {
                            history_row(
                                ui,
                                t,
                                if serial { Icon::Usb } else { Icon::History },
                                &entry.label,
                                &entry.detail,
                                location,
                                (entry.kind != remote::RecentKind::ReplayOnly)
                                    .then(|| tr("Open with profile…")),
                            )
                        });
                        if let Some(pick) = pick {
                            action = Some(match pick {
                                HistoryPick::Remove => Action::EditRemote(
                                    Box::new(self.target.clone()),
                                    remote::catalog::Edit::Remove(entry.id.clone()),
                                ),
                                HistoryPick::Choose => Action::NewRemote(
                                    Box::new(self.target.clone()),
                                    Some(if serial {
                                        remote::Location::Serial(location.clone())
                                    } else {
                                        remote::Location::Shell(location.clone())
                                    }),
                                ),
                                HistoryPick::Replay => Open {
                                    target: Some(self.target.clone()),
                                    launch: remote::Launch::Replay(entry.id.clone()),
                                    focus_only: false,
                                    label: format!("{} · {}", self.target.host.alias, entry.label),
                                }
                                .action(),
                            });
                        }
                    }
                }
            }
        }
        action
    }
}

struct Host {
    pin: Pin,
    watch: Option<io::Result<Watch>>,
    confirm_remove: bool,
}
impl Host {
    fn connect(
        &self,
        client: &remote::Client,
        settings: &Settings,
        catalog: &Catalog,
    ) -> io::Result<Watch> {
        let target = self.pin.target(settings, &catalog.hosts)?;
        Watch::open(target, client)
    }
    fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        settings: &Settings,
        tabs: &[Tab],
        active: &str,
        catalog: &Catalog,
        client: &remote::Client,
        command: &mut Option<HostCommand>,
    ) -> Option<Action> {
        let pin = &self.pin;
        if let Some(Ok(w)) = &mut self.watch
            && let Err(error) = pin
                .check_target(settings, &catalog.hosts, &w.target)
                .and_then(|()| w.update())
        {
            self.watch = Some(Err(error));
        }
        let open = self.watch.is_some();
        // A successful hello alone is not a live subscription.
        let peer = match &self.watch {
            Some(Ok(w)) if w.rows.is_some() => w.monitor.peer(),
            _ => None,
        };
        let online = peer.is_some();
        let caps = peer.map(|p| p.capabilities).unwrap_or_default();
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
                    ui.icon(Icon::Server).size(16.).text_color(t.chrome_text);
                    ui.column().w_fill().gap(2.).children(|ui| {
                        ui.text(&pin.source.alias)
                            .text_color(t.text)
                            .font_weight(WEIGHT_TITLE)
                            .text_size(FS_BODY)
                            .w_fill()
                            .truncate();
                        ui.text(&pin.source.endpoint)
                            .text_color(t.muted)
                            .text_size(FS_CAPTION)
                            .w_fill()
                            .truncate();
                        service_line(ui, t, &pin.service, peer);
                    });
                    ui.icon(if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    })
                    .size(13.)
                    .text_color(t.muted);
                });
        });
        if hit.hovered() {
            ui.tooltip(&hit, HostTip(pin, peer));
        }
        if hit.clicked() {
            self.confirm_remove = false;
            self.watch = if open {
                None
            } else {
                Some(self.connect(client, settings, catalog))
            };
            ui.request_repaint();
        }
        let action = match self.watch.as_mut()? {
            Ok(w) => w.draw(ui, t, tabs, active),
            Err(e) => {
                note(ui, t, &e.to_string(), true);
                None
            }
        };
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
                        *command = Some(HostCommand::Unpin);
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
                    ui.tooltip(&source, &self.pin.source.endpoint);
                    if online
                        && kit::icon_button(
                            ui,
                            t,
                            Icon::Cpu,
                            IconButton::Tool(false),
                            tr("Host status"),
                            false,
                        )
                        .clicked()
                    {
                        *command = Some(HostCommand::Status);
                    }
                    if caps.scrollback
                        && kit::icon_button(
                            ui,
                            t,
                            Icon::Settings,
                            IconButton::Tool(false),
                            tr(crate::ui::settings::history::TITLE),
                            false,
                        )
                        .clicked()
                    {
                        *command = Some(HostCommand::History);
                    }
                    if caps.install_key
                        && kit::icon_button(
                            ui,
                            t,
                            Icon::Key,
                            IconButton::Tool(false),
                            tr("Install SSH public key"),
                            false,
                        )
                        .clicked()
                    {
                        *command = Some(HostCommand::Install);
                    }
                    if kit::icon_button(
                        ui,
                        t,
                        Icon::Refresh,
                        IconButton::Tool(false),
                        tr("Refresh"),
                        false,
                    )
                    .clicked()
                    {
                        if let Some(Ok(w)) = &mut self.watch {
                            w.monitor.refresh();
                        } else {
                            self.watch = Some(self.connect(client, settings, catalog));
                        }
                        ui.request_repaint();
                    }
                    if kit::icon_button(
                        ui,
                        t,
                        Icon::Trash,
                        IconButton::Tool(false),
                        tr("Unpin host"),
                        false,
                    )
                    .clicked()
                    {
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
    editor: Option<Editor>,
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
        client: &remote::Client,
    ) -> io::Result<()> {
        if self
            .pending
            .iter()
            .any(|p| p.target == target && p.edit == edit)
        {
            return Ok(());
        }
        let request = edit.send(&target, client)?;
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
    pub(in crate::ui) fn suspend_status(&mut self) {
        if let Some(Editor::Status(form)) = &mut self.editor {
            form.suspend();
        }
    }
    pub fn pause(&mut self) {
        self.editor = None;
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
        match pins::load(&self.path) {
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
        catalog: &Catalog,
        login: &mut crate::ui::ssh::Remote,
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
                    self.editor = Some(Editor::Add(enroll::Form::new(instance)));
                    ui.open_dialog(DIALOG);
                    action = Some(Action::LoadHosts);
                }
                if kit::icon_button(
                    ui,
                    t,
                    Icon::Refresh,
                    IconButton::Tool(false),
                    tr("Reload SSH profiles"),
                    false,
                )
                .clicked()
                {
                    action = Some(Action::LoadHosts);
                }
            });
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().px(8.).gap(4.).pb(12.).children(|ui| {
                if let Some(err) = &self.error {
                    note(ui, t, err, true);
                }
                if let Some(err) = &catalog.ssh_error {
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
                    let mut command = None;
                    let pick = ui.key(i, |ui| {
                        host.draw(
                            ui,
                            t,
                            settings,
                            tabs,
                            active,
                            catalog,
                            login.client(ui),
                            &mut command,
                        )
                    });
                    match command {
                        Some(HostCommand::Unpin) => remove = Some(i),
                        Some(HostCommand::Status) => {
                            if let Some(Ok(w)) = &host.watch {
                                self.editor = Some(Editor::Status(Box::new(status::Form::new(
                                    host.pin.clone(),
                                    w.target.clone(),
                                ))));
                                ui.open_dialog(DIALOG);
                            }
                        }
                        Some(command @ (HostCommand::Install | HostCommand::History)) => match host
                            .pin
                            .target(settings, &catalog.hosts)
                        {
                            Ok(target) => {
                                let pin = host.pin.clone();
                                self.editor = Some(if matches!(command, HostCommand::History) {
                                    Editor::History(Box::new(history::Form::new(pin, target)))
                                } else {
                                    Editor::Install(Box::new(install::Form::new(pin, target)))
                                });
                                ui.open_dialog(DIALOG);
                            }
                            Err(e) => host.watch = Some(Err(e)),
                        },
                        None => {}
                    }
                    action = action.take().or(pick);
                }
            });
        });
        if let Some(index) = remove {
            match self.hosts[index].pin.remove(&self.path) {
                Ok(pins) => self.update(pins),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if let Some(editor) = &self.editor
            && let Err(e) = editor.check(settings, catalog, &self.hosts)
        {
            self.error = Some(e.to_string());
            self.editor = None;
            ui.close_dialog(DIALOG);
        }
        if self.editor.is_some() && login.asking() {
            login.prompt(ui, t, Some(DIALOG));
        } else {
            match &mut self.editor {
                Some(Editor::Add(form)) => {
                    if let Some((pins, target)) = form.draw(ui, t, settings, catalog, &self.path) {
                        self.update(pins);
                        // Pin::save appends to the locked, freshly loaded list.
                        if let Some(host) = self.hosts.last_mut() {
                            host.watch = Some(Watch::open(target, login.client(ui)));
                        }
                    }
                }
                Some(Editor::Install(form)) => form.draw(ui, t, login.client(ui)),
                Some(Editor::History(form)) => form.draw(ui, t, login.client(ui)),
                Some(Editor::Status(form)) => {
                    let peer = self
                        .hosts
                        .iter()
                        .find(|h| h.pin == form.pin)
                        .and_then(|h| h.watch.as_ref()?.as_ref().ok())
                        .filter(|w| w.target == form.target && w.rows.is_some())
                        .and_then(|w| w.monitor.peer());
                    if let Some(peer) = peer {
                        form.draw(ui, t, login.client(ui), peer);
                    } else {
                        ui.close_dialog(DIALOG);
                    }
                }
                None => {}
            }
        }
        if !ui.is_dialog_open(DIALOG) {
            self.editor = None;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn host_limitations_follow_the_negotiated_platform_not_the_release() {
        let mut reply = json!({"ok":{
            "platform":"linux","version":"4.8.2","protocol":{"major":2,"minor":7},
            "capabilities":["scrollback","recent","install_key","status"]
        }});
        let linux = hello::negotiate(&reply).unwrap();
        assert!(!limited(&linux));
        reply["ok"]["platform"] = "windows".into();
        let windows = hello::negotiate(&reply).unwrap();
        assert!(limited(&windows));
        assert!(missing_features(&windows).eq(["Read-only viewing"]));
        reply["ok"]["capabilities"] =
            json!(["observe", "scrollback", "recent", "install_key", "status"]);
        assert!(!limited(&hello::negotiate(&reply).unwrap()));
        reply["ok"]["capabilities"] = json!(["observe", "recent"]);
        let partial = hello::negotiate(&reply).unwrap();
        assert!(limited(&partial));
        assert!(missing_features(&partial).eq([
            "Scrollback history",
            "Install SSH public key",
            "Host status"
        ]));
    }
}
