// SPDX-License-Identifier: GPL-3.0-or-later
mod enroll;
mod history;
mod install;
mod status;
mod timeline;
use super::*;
use crate::remote::{
    Compression,
    pins::{self, Pin},
};
use crate::ui::{action::HostState, pane::render::CHROME_MONO, theme::FS_MD};
use reconsole_protocol::hello::{self, Negotiated};
use std::{io, path::PathBuf};
pub(super) use timeline::session_time;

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
    Compression(Pin, Compression),
    Install(Box<install::Form>),
    History(Box<history::Form>),
    Status(Box<status::Form>),
    Unpin(Pin),
}

impl Editor {
    fn check(&self, settings: &Settings, catalog: &Catalog, hosts: &[Host]) -> io::Result<()> {
        let (pin, target) = match self {
            Self::Add(_) => return Ok(()),
            Self::Install(form) => (&form.pin, Some(&form.target)),
            Self::History(form) => (&form.pin, Some(&form.target)),
            Self::Status(form) => (&form.pin, Some(&form.target)),
            // Local pin preferences and removal do not require a live login.
            Self::Unpin(pin) | Self::Compression(pin, _) => (pin, None),
        };
        if !hosts.iter().any(|h| h.pin == *pin) {
            return Err(io::Error::other(tr(
                "SSH profile missing, changed or disabled",
            )));
        }
        if let Some(target) = target {
            pin.check_target(settings, &catalog.hosts, target)?;
        }
        Ok(())
    }
}

fn missing_features(
    peer: &Negotiated,
    compression: Compression,
) -> impl Iterator<Item = &'static str> {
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
        (
            compression == Compression::On && !caps.zstd,
            "Transfer compression",
        ),
    ]
    .into_iter()
    .filter_map(|(missing, label)| missing.then_some(label))
}

fn limited(peer: &Negotiated, compression: Compression) -> bool {
    peer.protocol != hello::CURRENT || missing_features(peer, compression).next().is_some()
}

fn service_line(
    ui: &mut Ui<'_>,
    t: &Tokens,
    pin: &Pin,
    connected: bool,
    online: Option<&Negotiated>,
) {
    let (label, ink) = match online {
        None if connected => ("Pending", t.accent),
        None => ("Offline", t.muted),
        Some(peer) if limited(peer, pin.compression) => ("Limit", t.warn),
        Some(_) => ("Online", t.ok),
    };
    // Match Android's ServiceLine: a stable status slot keeps namespaces aligned.
    let width = (4.5 * FS_LABEL * ui.theme().text_scale).ceil();
    ui.row()
        .w_fill()
        .items_center()
        .gap(6.)
        .py(2.)
        .children(|ui| {
            ui.column()
                .size(6., 6.)
                .rounded(3.)
                .bg(ink)
                .children(|_| {});
            ui.text(tr(label))
                .font(CHROME_MONO)
                .font_weight(cpui::FontWeight::NORMAL)
                .text_size(FS_LABEL)
                .line_height(16.)
                .w(width)
                .truncate()
                .text_color(ink);
            ui.column()
                .w_fill()
                .children(|ui| kit::namespace(ui, t, &pin.service));
        });
}

struct HostTip<'a>(&'a Pin, Option<&'a Negotiated>);

impl std::fmt::Display for HostTip<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let source = &self.0.source;
        let file = if source.imported {
            "SSH config"
        } else {
            "ssh.json"
        };
        write!(
            f,
            "{} · {file}\n{} · {}",
            source.alias, source.endpoint, self.0.service
        )?;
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
            for (i, label) in missing_features(peer, self.0.compression).enumerate() {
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
    expanded: bool,
}
impl Watch {
    fn open(target: remote::Target, client: &remote::Client) -> io::Result<Self> {
        let monitor = remote::Monitor::open(target.clone(), client)?;
        Ok(Self {
            target,
            monitor,
            rows: None,
            expanded: true,
        })
    }
    fn update(&mut self) -> io::Result<()> {
        if let Some(update) = self.monitor.drain() {
            self.rows = Some(update?);
        }
        Ok(())
    }
}

fn pin_key(pin: &Pin) -> impl std::hash::Hash + PartialEq + '_ {
    (
        &pin.source.alias,
        &pin.source.endpoint,
        pin.source.imported,
        &pin.service,
    )
}

enum Header {
    Offline,
    Disclosure(bool),
    Palette(bool),
}

struct Host {
    pin: Pin,
    watch: Option<io::Result<Watch>>,
}

impl Host {
    fn live(&self) -> Option<&Watch> {
        self.watch.as_ref()?.as_ref().ok()
    }

    fn state(&self) -> HostState {
        let watch = self.live();
        let peer = watch.and_then(|w| w.monitor.peer());
        // A hello can rule out history before a watch baseline arrives, but
        // only the baseline makes session controls available.
        let online = peer.is_some() && watch.is_some_and(|w| w.rows.is_some());
        HostState {
            connected: watch.is_some(),
            online,
            recent: peer.is_none_or(|p| p.capabilities.recent),
            scrollback: online && peer.is_some_and(|p| p.capabilities.scrollback),
            install: online && peer.is_some_and(|p| p.capabilities.install_key),
        }
    }

    fn header(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        mode: Header,
    ) -> (cpui::Response, Option<Action>) {
        let pin = &self.pin;
        let state = self.state();
        let peer = self
            .live()
            .filter(|_| state.online)
            .and_then(|w| w.monitor.peer());
        let icon = match mode {
            Header::Disclosure(true) => Icon::ChevronDown,
            Header::Disclosure(false) => Icon::ChevronRight,
            Header::Offline | Header::Palette(_) => Icon::Server,
        };
        let mut command = None;
        let hit = ui.stack().w_fill().children(|ui| {
            let (_, hit) = kit::interactive_keyed(ui, "host", Style::row().w_fill(), |ui, over| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .px(6.)
                    .py(4.)
                    .gap(6.)
                    .rounded(t.radius_ctrl)
                    .bg(match mode {
                        Header::Palette(selected) => choice::background(t, false, selected, over),
                        Header::Disclosure(_) if over => t.hover,
                        Header::Disclosure(true) => t.well,
                        Header::Offline | Header::Disclosure(false) => CLEAR,
                    })
                    .children(|ui| {
                        ui.icon(icon).size(13.).text_color(t.muted);
                        ui.column().w_fill().gap(0.).children(|ui| {
                            // Reserve the two 26px tools on the title line only.
                            ui.row()
                                .w_fill()
                                .min_h(26.)
                                .pr(56.)
                                .items_center()
                                .children(|ui| {
                                    ui.text(&pin.source.alias)
                                        .text_color(t.text)
                                        .font_weight(WEIGHT_UI)
                                        .text_size(FS_MD)
                                        .w_fill()
                                        .truncate();
                                });
                            ui.text(&pin.source.endpoint)
                                .font(CHROME_MONO)
                                .font_weight(cpui::FontWeight::NORMAL)
                                .text_size(FS_LABEL)
                                .line_height(16.)
                                .text_color(t.muted)
                                .w_fill()
                                .truncate();
                            service_line(ui, t, pin, state.connected, peer);
                        });
                    });
            });
            if hit.hovered() {
                ui.tooltip(&hit, HostTip(pin, peer));
            }
            // Siblings, declared after the disclosure hit area so the controls
            // can never toggle the session list.
            ui.row()
                .absolute()
                .top(4.)
                .right(4.)
                .gap(2.)
                .children(|ui| {
                    if kit::icon_button(
                        ui,
                        t,
                        Icon::Settings,
                        IconButton::Tool(false),
                        tr("Configure host"),
                        false,
                    )
                    .clicked()
                    {
                        command = Some(HostCommand::Configure);
                    }
                    let (icon, tip, toggle) = if state.connected {
                        (Icon::Unlink, tr("Disconnect"), HostCommand::Disconnect)
                    } else {
                        (Icon::Link, tr("Connect"), HostCommand::Connect)
                    };
                    if kit::icon_button(ui, t, icon, IconButton::Tool(state.connected), tip, false)
                        .clicked()
                    {
                        command = Some(toggle);
                    }
                });
            hit
        });
        if matches!(mode, Header::Palette(_)) && hit.clicked() && command.is_none() {
            command = Some(if state.online {
                HostCommand::Sessions
            } else {
                HostCommand::Configure
            });
        }
        let action = command.map(|command| Action::Host(Box::new(pin.clone()), command));
        (hit, action)
    }

    fn sessions<'a>(
        &'a self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        tabs: &'a [Tab],
    ) -> Option<timeline::Timeline<'a>> {
        let watch = match &self.watch {
            Some(Ok(watch)) => watch,
            Some(Err(error)) => {
                note(ui, t, &error.to_string(), true);
                return None;
            }
            None => {
                note(ui, t, tr("Connect to view running sessions."), false);
                return None;
            }
        };
        let (Some(rows), Some(peer)) = (&watch.rows, watch.monitor.peer()) else {
            note(ui, t, tr("Connecting…"), false);
            return None;
        };
        if rows.is_empty() {
            note(ui, t, tr("No running sessions"), false);
            return None;
        }
        Some(timeline::Timeline {
            target: &watch.target,
            rows,
            tabs,
            observe: peer.capabilities.observe,
        })
    }

    fn session_header(&self, ui: &mut Ui<'_>, t: &Tokens) -> Option<Action> {
        let watch = self.live()?;
        let count = watch.rows.as_ref()?.len();
        let recent = watch.monitor.peer()?.capabilities.recent;
        session_header(ui, t, count, Some((&self.pin, recent)))
    }

    fn draw(&mut self, ui: &mut Ui<'_>, t: &Tokens, tabs: &[Tab], active: &str) -> Option<Action> {
        let key = pin_key(&self.pin);
        let mode = self
            .live()
            .map_or(Header::Offline, |w| Header::Disclosure(w.expanded));
        let (hit, mut action) = ui.key(&key, |ui| self.header(ui, t, mode));
        let Some(watch) = &mut self.watch else {
            return action;
        };
        // Only a subscription owns a disclosure. A failed watch still shows
        // its error, but clicking the host can neither expand nor reconnect it.
        if let Ok(w) = watch {
            if hit.clicked() && action.is_none() {
                w.expanded = !w.expanded;
                ui.request_repaint();
            }
            if !w.expanded {
                return action;
            }
        }
        action = action.or(ui.key((&key, "section"), |ui| self.session_header(ui, t)));
        if let Some(timeline) = self.sessions(ui, t, tabs) {
            action = action.or(ui.key((&key, "sessions"), |ui| timeline.draw(ui, t, active)));
        }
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
    pub(in crate::ui) fn poll(&mut self, ui: &mut Ui<'_>, settings: &Settings, catalog: &Catalog) {
        use remote::catalog::Edit;
        // Watches belong to this window, not to the current sidebar page.
        for host in &mut self.hosts {
            if let Some(Ok(w)) = &mut host.watch
                && let Err(error) = host
                    .pin
                    .check_target(settings, &catalog.hosts, &w.target)
                    .and_then(|()| w.update())
            {
                host.watch = Some(Err(error));
            }
        }
        self.pending.retain_mut(|pending| {
            let Some(result) = pending.request.poll() else {
                return true;
            };
            if let Err(error) = result {
                ui.toast(format!("{} · {error}", pending.target.host.alias))
                    .danger();
                return false;
            }
            if let Edit::Abort { name, pid, .. } = &pending.edit {
                for host in &mut self.hosts {
                    if let Some(Ok(w)) = &mut host.watch
                        && &w.target == pending.target.as_ref()
                        && let Some(rows) = &mut w.rows
                    {
                        rows.retain(|r| r.name != *name || r.pid != *pid);
                    }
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
    pub(in crate::ui) fn pins(&self) -> impl Iterator<Item = &Pin> {
        self.hosts.iter().map(|h| &h.pin)
    }
    fn host(&self, pin: &Pin) -> Option<&Host> {
        self.hosts.iter().find(|h| h.pin == *pin)
    }
    pub(in crate::ui) fn state(&self, pin: &Pin) -> Option<HostState> {
        self.host(pin).map(Host::state)
    }
    pub(in crate::ui) fn palette_host(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        pin: &Pin,
        selected: bool,
    ) -> (cpui::Response, Option<Action>) {
        ui.key(pin_key(pin), |ui| {
            if let Some(host) = self.host(pin) {
                host.header(ui, t, Header::Palette(selected))
            } else {
                let (_, hit) = ui.column().w_fill().children_with_response(|ui| {
                    note(ui, t, tr("SSH profile missing, changed or disabled"), true);
                });
                (hit, None)
            }
        })
    }
    pub(in crate::ui) fn palette_sessions(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        pin: &Pin,
        tabs: &[Tab],
        query: &str,
        selected: &mut usize,
        scroll: bool,
    ) -> Option<Action> {
        let Some(host) = self.host(pin) else {
            note(ui, t, tr("SSH profile missing, changed or disabled"), true);
            return None;
        };
        ui.key(pin_key(pin), |ui| {
            let header = ui
                .column()
                .w_fill()
                .px(8.)
                .children(|ui| host.session_header(ui, t));
            let pick = host
                .sessions(ui, t, tabs)
                .and_then(|timeline| timeline.palette(ui, t, query, selected, scroll));
            header.or(pick)
        })
    }
    pub(in crate::ui) fn add(&mut self, ui: &mut Ui<'_>, instance: &str) {
        self.editor = Some(Editor::Add(enroll::Form::new(instance)));
        ui.open_dialog(DIALOG);
    }
    pub(in crate::ui) fn apply(
        &mut self,
        ui: &mut Ui<'_>,
        pin: &Pin,
        command: HostCommand,
        settings: &Settings,
        catalog: &Catalog,
        client: &remote::Client,
    ) -> io::Result<()> {
        let host = self
            .hosts
            .iter_mut()
            .find(|h| h.pin == *pin)
            .ok_or_else(|| io::Error::other(tr("SSH profile missing, changed or disabled")))?;
        match command {
            HostCommand::Connect | HostCommand::Refresh => {
                if let Some(Ok(w)) = &mut host.watch {
                    pin.check_target(settings, &catalog.hosts, &w.target)?;
                    if command == HostCommand::Refresh {
                        w.monitor.refresh();
                    } else {
                        w.expanded = true;
                    }
                } else {
                    let target = pin.target(settings, &catalog.hosts)?;
                    host.watch = Some(Ok(Watch::open(target, client)?));
                }
            }
            HostCommand::Disconnect => {
                host.watch = None;
            }
            HostCommand::Compression => {
                self.editor = Some(Editor::Compression(pin.clone(), pin.compression));
                ui.open_dialog(DIALOG);
            }
            HostCommand::Unpin => {
                self.editor = Some(Editor::Unpin(pin.clone()));
                ui.open_dialog(DIALOG);
            }
            HostCommand::Status | HostCommand::Scrollback | HostCommand::Install => {
                let state = host.state();
                let unavailable = || io::Error::other(tr("Unavailable on this service"));
                let w = host
                    .live()
                    .filter(|_| state.online)
                    .ok_or_else(unavailable)?;
                pin.check_target(settings, &catalog.hosts, &w.target)?;
                self.editor = Some(match command {
                    HostCommand::Status => {
                        Editor::Status(Box::new(status::Form::new(pin.clone(), w.target.clone())))
                    }
                    HostCommand::Scrollback if state.scrollback => {
                        Editor::History(Box::new(history::Form::new(pin.clone(), w.target.clone())))
                    }
                    HostCommand::Install if state.install => {
                        Editor::Install(Box::new(install::Form::new(pin.clone(), w.target.clone())))
                    }
                    _ => return Err(unavailable()),
                });
                ui.open_dialog(DIALOG);
            }
            HostCommand::Configure
            | HostCommand::History
            | HostCommand::Sessions
            | HostCommand::NewSession => unreachable!(),
        }
        ui.request_repaint();
        Ok(())
    }
    fn update(&mut self, pins: Vec<Pin>) {
        self.error = None;
        self.hosts = pins
            .into_iter()
            .map(|pin| {
                // A policy edit must not tear down the session list or SSH login.
                let mut watch = self
                    .hosts
                    .iter()
                    .position(|h| pin_key(&h.pin) == pin_key(&pin))
                    .and_then(|i| self.hosts.swap_remove(i).watch);
                if let Some(Ok(w)) = &mut watch {
                    w.target.compression = pin.compression;
                }
                Host { pin, watch }
            })
            .collect();
    }
    pub fn reload(&mut self) {
        match pins::load(&self.path) {
            Ok(pins) => self.update(pins),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(in crate::ui) fn refresh_connected(&self) {
        // Membership is streamed. Refresh metadata without reopening a watch
        // or changing which hosts are expanded.
        for watch in self.hosts.iter().filter_map(Host::live) {
            if watch.rows.is_some() {
                watch.monitor.refresh();
            }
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
        ui.column().w_fill().px(9.).py(7.).children(|ui| {
            let (_, hit) = kit::interactive_keyed(ui, "add", Style::row().w_fill(), |ui, over| {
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
                self.add(ui, instance);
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
                for host in &mut self.hosts {
                    let pick = host.draw(ui, t, tabs, active);
                    action = action.take().or(pick);
                }
            });
        });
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
                Some(Editor::Compression(pin, mode)) => {
                    let save = ui
                        .dialog(DIALOG)
                        .title(tr("Transfer compression"))
                        .children(|ui| {
                            ui.column().w_fill().gap(10.).children(|ui| {
                                ui.text(format_args!("{} · {}", pin.source.alias, pin.service))
                                    .w_fill()
                                    .truncate()
                                    .text_color(t.text);
                                enroll::compression(ui, t, mode);
                            });
                            ui.row().w_fill().gap(6.).pt(12.).children(|ui| {
                                ui.spacer();
                                if ui.button(tr("Cancel")).ghost().clicked() {
                                    ui.close_dialog(DIALOG);
                                }
                                ui.button(tr("Save"))
                                    .primary()
                                    .disabled(*mode == pin.compression)
                                    .clicked()
                            })
                        });
                    if save == Some(true) {
                        match pin.set_compression(&self.path, *mode) {
                            Ok(pins) => self.update(pins),
                            Err(e) => self.error = Some(e.to_string()),
                        }
                        ui.close_dialog(DIALOG);
                        ui.request_repaint();
                    }
                }
                Some(Editor::Unpin(pin)) => {
                    if ui
                        .alert_dialog(DIALOG, tr("Unpin host"))
                        .description(format_args!(
                            "{} · {}\n{}\n{}",
                            pin.source.alias,
                            pin.service,
                            pin.source.endpoint,
                            tr("Unpinning does not stop remote sessions.")
                        ))
                        .cancel(tr("Cancel"))
                        .confirm(tr("Unpin host"))
                        .danger()
                        .confirmed()
                    {
                        match pin.remove(&self.path) {
                            Ok(pins) => self.update(pins),
                            Err(e) => self.error = Some(e.to_string()),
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
                        .and_then(Host::live)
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
    fn unpin_confirmation_survives_a_missing_profile_but_not_a_replaced_pin() {
        let pin = Pin {
            source: pins::Source {
                alias: "build".into(),
                endpoint: "dev@build:22".into(),
                imported: true,
            },
            service: "lab".into(),
            compression: Compression::Auto,
        };
        let mut other = pin.clone();
        other.service = "default".into();
        let mut board = Board::default();
        board.update(vec![pin.clone(), other.clone()]);
        let editor = Editor::Unpin(pin.clone());
        let settings = Settings::default();
        let catalog = Catalog::default();
        editor.check(&settings, &catalog, &board.hosts).unwrap();

        // A reload while the confirmation is open must not select another
        // service of the same host, or the same alias in a different source.
        let mut replacement = pin.clone();
        replacement.source.imported = false;
        board.update(vec![other, replacement]);
        assert!(board.state(&pin).is_none());
        assert!(editor.check(&settings, &catalog, &board.hosts).is_err());
    }

    #[test]
    fn host_limitations_follow_the_negotiated_platform_not_the_release() {
        let mut reply = json!({"ok":{
            "platform":"linux","version":"4.8.2","protocol":{"major":2,"minor":7},
            "capabilities":["scrollback","recent","install_key","status"]
        }});
        let linux = hello::negotiate(&reply).unwrap();
        assert!(!limited(&linux, Compression::Auto));
        assert!(!limited(&linux, Compression::Off));
        assert!(limited(&linux, Compression::On));
        assert!(missing_features(&linux, Compression::On).eq(["Transfer compression"]));
        reply["ok"]["platform"] = "windows".into();
        let windows = hello::negotiate(&reply).unwrap();
        assert!(limited(&windows, Compression::Auto));
        assert!(missing_features(&windows, Compression::Auto).eq(["Read-only viewing"]));
        reply["ok"]["capabilities"] =
            json!(["observe", "scrollback", "recent", "install_key", "status"]);
        assert!(!limited(
            &hello::negotiate(&reply).unwrap(),
            Compression::Auto
        ));
        reply["ok"]["capabilities"] = json!(["observe", "recent"]);
        let partial = hello::negotiate(&reply).unwrap();
        assert!(limited(&partial, Compression::Auto));
        assert!(missing_features(&partial, Compression::Auto).eq([
            "Scrollback history",
            "Install SSH public key",
            "Host status"
        ]));
    }
}
