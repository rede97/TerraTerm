// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use cpui::{Align, Color};
use std::{
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx},
};

/// Relative to the host's reported creation time, never the SSH connection time.
/// The sign-in computer's time zone (including historical DST) is used for display.
fn local_time(ms: u64) -> Option<SYSTEMTIME> {
    let ticks = ms.checked_add(11_644_473_600_000)?.checked_mul(10_000)?;
    let stamp = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: both output structures are live and disjoint. Null selects the local zone.
    unsafe {
        if FileTimeToSystemTime(&stamp, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
    }
    Some(local)
}

struct Stamp {
    time: SYSTEMTIME,
    seconds: u64,
}

impl fmt::Display for Stamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = &self.time;
        if f.alternate() {
            write!(f, "{:04}-{:02}-{:02} ", t.wYear, t.wMonth, t.wDay)?;
        } else if self.seconds >= 86_400 {
            return write!(
                f,
                "{:02}/{:02} {:02}:{:02}",
                t.wMonth, t.wDay, t.wHour, t.wMinute
            );
        }
        write!(f, "{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
    }
}

fn time_cell(ui: &mut Ui<'_>, label: impl fmt::Display, ink: Color) {
    ui.text(label)
        .w_fill()
        .mono()
        .text_align(Align::End)
        .truncate()
        .text_size(FS_CAPTION)
        .text_color(ink);
}

fn heading<'a>(row: &'a remote::Row, tab_title: Option<&'a str>) -> &'a str {
    [
        tab_title,
        Some(row.title.as_str()),
        Some(row.profile.as_str()),
    ]
    .into_iter()
    .flatten()
    .find(|v| !v.is_empty() && (*v != row.name || row.named == Some(true)))
    .unwrap_or_else(|| {
        if row.named == Some(true) {
            &row.name
        } else {
            tr("Terminal")
        }
    })
}

struct Label<'a> {
    row: &'a remote::Row,
    title: &'a str,
    directory: &'a str,
    launch: bool,
}

impl Label<'_> {
    fn directory(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.directory.is_empty() {
            return f.write_str(tr("Not reported"));
        }
        if self.launch {
            write!(f, "{} ", tr("Started in"))?;
        }
        f.write_str(self.directory)
    }

    fn meta(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.row.named {
            Some(true) => self.row.name.as_str(),
            Some(false) => tr("Unnamed"),
            None => "—",
        };
        f.write_str(name)?;
        let profile = &self.row.profile;
        if !profile.is_empty()
            && !profile.eq_ignore_ascii_case(self.title)
            && profile != name
            && (self.row.named == Some(true) || profile != &self.row.name)
        {
            write!(f, " · {profile}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Label<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            self.meta(f)
        } else {
            self.directory(f)
        }
    }
}

fn open(
    target: &remote::Target,
    row: &remote::Row,
    title: &str,
    observe: bool,
    shift: bool,
) -> Open {
    let label = format!("{} · {title}", target.host.alias);
    let view = row.attached || shift;
    let mut open = Identity::remote(target, &row.name, row.pid).open(&label, view);
    // An explicit read-only request must never acquire input as a fallback.
    open.focus_only = view && !observe;
    open
}

struct State {
    status: &'static str,
    ink: Color,
    start: Option<Stamp>,
    first: bool,
    last: bool,
}

impl State {
    fn draw(&self, ui: &mut Ui<'_>, t: &Tokens, activity: &str) -> bool {
        let scale = ui.theme().text_scale;
        let (_, hit) =
            kit::interactive_keyed(ui, "status", Style::row().w(76. * scale + 20.), |ui, _| {
                ui.row().w_fill().gap(0.).children(|ui| {
                    ui.column().w_fill().py(7.).gap(3.).children(|ui| {
                        if let Some(start) = &self.start {
                            time_cell(ui, start, t.chrome_text);
                            time_cell(ui, Age(start.seconds), t.muted);
                        } else {
                            time_cell(ui, "—", t.muted);
                            time_cell(ui, "—", t.muted);
                        }
                        ui.text(self.status)
                            .w_fill()
                            .text_align(Align::End)
                            .truncate()
                            .text_size(FS_CAPTION)
                            .text_color(self.ink);
                    });
                    ui.canvas(20., cpui::Sizing::FILL)
                        .pointer_events_none()
                        .paint(|p| {
                            let y = 7. + 7. * scale;
                            let h = p.response().rect().h;
                            if !self.first {
                                p.line((10., 0.), (10., y - 6.), 1., t.line_strong);
                            }
                            if !self.last {
                                p.line((10., y + 6.), (10., h), 1., t.line_strong);
                            }
                            p.rounded(Rect::new(6.5, y - 3.5, 7., 7.), 3.5, self.ink);
                        });
                });
            });
        if hit.hovered() {
            let mut detail = format!("{} · {}", tr("Session details"), self.status);
            if let Some(start) = &self.start {
                use fmt::Write as _;
                let _ = write!(
                    detail,
                    "\n{}: {start:#} · {}: {}",
                    tr("Started"),
                    tr("Uptime"),
                    Age(start.seconds)
                );
            }
            if !activity.is_empty() {
                detail.push('\n');
                detail.push_str(activity);
            }
            ui.tooltip(&hit, detail);
        }
        hit.clicked()
    }
}

impl Label<'_> {
    fn draw(&self, ui: &mut Ui<'_>, t: &Tokens, tip: &'static str) -> bool {
        let (_, body) = kit::interactive_keyed(ui, "open", Style::column().w_fill(), |ui, _| {
            ui.column().w_fill().gap(3.).py(7.).children(|ui| {
                ui.text(self.title)
                    .w_fill()
                    .truncate()
                    .font_weight(WEIGHT_TITLE)
                    .text_size(FS_BODY)
                    .text_color(t.text);
                ui.row().w_fill().gap(4.).items_center().children(|ui| {
                    ui.icon(Icon::Folder).size(12.).text_color(t.muted);
                    ui.text(self)
                        .w_fill()
                        .truncate()
                        .text_size(FS_CAPTION)
                        .text_color(t.muted);
                });
                ui.row().w_fill().gap(4.).items_center().children(|ui| {
                    ui.icon(Icon::Tag).size(12.).text_color(t.muted);
                    ui.text(format_args!("{self:#}"))
                        .w_fill()
                        .truncate()
                        .text_size(FS_CAPTION)
                        .text_color(t.muted);
                });
            });
        });
        if body.hovered() {
            ui.tooltip(
                &body,
                format_args!("{}\n{self}\n{self:#}\n{tip}", self.title),
            );
        }
        body.clicked()
    }
}

pub(super) fn draw(
    ui: &mut Ui<'_>,
    t: &Tokens,
    target: &remote::Target,
    rows: &[remote::Row],
    tabs: &[Tab],
    active: &str,
    observe: bool,
) -> Option<Action> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    // The list is sorted newest first, so the first row has the finest precision.
    // Use one clock per visible timeline rather than one wake-up per session.
    if let Some(start) = rows.first().and_then(|row| row.started_at_ms) {
        let period = match now.saturating_sub(start) {
            0..3_600_000 => 1_000,
            3_600_000..86_400_000 => 60_000,
            _ => 3_600_000,
        };
        ui.request_repaint_after(Duration::from_millis(period - now % period));
    }
    let mut action = None;
    ui.column().w_fill().gap(0.).children(|ui| {
        for (index, row) in rows.iter().enumerate() {
            let id = Identity::remote(target, &row.name, row.pid);
            let existing = tabs.iter().find(|tab| id.matches(tab));
            let controller = existing.filter(|tab| id.owns(tab));
            let (status, ink) = match controller {
                Some(tab) if matches!(tab.pane.shared(), Some(crate::shared::Connection::Remote(c)) if !c.ready) => (tr("Connecting…"), t.muted),
                Some(_) => (tr("In control"), teal(ui)),
                None if row.attached => (tr("In use"),t.warn),
                None => (tr("Available"),t.ok),
            };
            let live_dir = controller.and_then(|tab| tab.pane.directory());
            let label = Label {
                row,
                title: heading(row, controller.and_then(|tab| tab.pane.title())),
                directory: live_dir.unwrap_or(&row.directory),
                launch: live_dir.is_none() && row.launch_directory,
            };
            let selected = existing.is_some_and(|tab| tab.mark.name == active);
            let tip = match (existing.is_some(), row.attached, observe) {
                (true, _, _) => tr("Open"),
                (_, true, true) => tr("In use · switch window or view only"),
                (_, true, false) => tr("In use · read-only viewing unavailable"),
                (_, false, true) => tr("Connect · Shift+click to view only"),
                _ => tr("Connect"),
            };
            let mut pick = None;
            ui.key((&row.name, row.pid), |ui| {
                let start = row.started_at_ms.and_then(|ms| {
                    let time = ui.local(("session-start",ms), || local_time(ms))?;
                    Some(Stamp { time, seconds: now.saturating_sub(ms) / 1000 })
                });
                let state = State { status, ink, start, first: index == 0, last: index + 1 == rows.len() };
                ui.row().w_fill().items_center().gap(0.).rounded(t.radius_ctrl)
                    .bg(if selected { t.selected } else { CLEAR })
                    .hover(|s| s.bg(if selected { t.selected } else { t.hover }))
                    .children(|ui| {
                        if state.draw(ui,t,&row.activity) { pick = Some(Pick::Info); }
                        if label.draw(ui,t,tip) { pick = Some(Pick::Open); }
                        if kit::icon_button(ui,t,Icon::Close,IconButton::Remove,tr("Abort…"),false).clicked() {
                            pick = Some(Pick::Remove);
                        }
                    });
            });
            if let Some(pick) = pick {
                action = Some(match pick {
                    Pick::Open => open(target,row,label.title,observe,ui.input().shift).action(),
                    Pick::Info|Pick::Remove => Action::Inspect(Box::new(Session::remote(target,row,label.title,label.directory,status)),pick==Pick::Remove),
                });
            }
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_session_keys_never_become_labels_or_unprotected_attaches() {
        let target = remote::Target {
            host: crate::ssh::Host {
                alias: "lab".into(),
                user: "qa".into(),
                port: 22,
                hostname: "localhost".into(),
                identity_file: String::new(),
                forwards: vec![],
            },
            jumps: Default::default(),
            service: "default".into(),
        };
        let mut row = remote::Row {
            name: "run-123".into(),
            pid: 42,
            attached: true,
            cols: 80,
            rows: 24,
            activity: "progress 50%".into(),
            title: "run-123".into(),
            profile: "sh".into(),
            named: None,
            directory: "/start".into(),
            launch_directory: true,
            started_at_ms: None,
        };
        assert_eq!(heading(&row, None), "sh");
        assert_eq!(heading(&row, Some("Build")), "Build");
        let pick = open(&target, &row, "sh", false, false);
        assert!(pick.focus_only);
        assert!(matches!(
            pick.launch,
            remote::Launch::Observe { pid: 42, .. }
        ));
        let pick = open(&target, &row, "sh", true, false);
        assert!(!pick.focus_only);
        assert!(matches!(
            pick.launch,
            remote::Launch::Observe { pid: 42, .. }
        ));
        row.attached = false;
        let pick = open(&target, &row, "sh", false, true);
        assert!(pick.focus_only && matches!(pick.launch, remote::Launch::Observe { pid: 42, .. }));
        row.named = Some(false);
        let label = Label {
            row: &row,
            title: "Build",
            directory: &row.directory,
            launch: true,
        };
        assert_eq!(format!("{label:#}"), format!("{} · sh", tr("Unnamed")));
        assert_eq!(format!("{label}"), format!("{} /start", tr("Started in")));
        assert!(matches!(
            open(&target, &row, "Build", true, true).launch,
            remote::Launch::Observe { pid: 42, .. }
        ));
        assert!(matches!(
            open(&target, &row, "Build", true, false).launch,
            remote::Launch::Attach { pid: 42, .. }
        ));
        row.named = Some(true);
        assert_eq!(heading(&row, None), "run-123");
    }
}
