// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use cpui::{Align, Color, Key};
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

fn remote_label<'a>(
    row: &'a remote::Row,
    owner: Option<&'a Tab>,
    tip: &'static str,
) -> SessionLabel<'a> {
    let title = heading(row, owner.and_then(|tab| tab.pane.title()));
    let directory = owner.and_then(|tab| tab.pane.directory());
    SessionLabel {
        title,
        folder: Folder(
            directory.unwrap_or(&row.directory),
            directory.is_none() && row.launch_directory,
        ),
        icon: Icon::Folder,
        tag: Tag {
            name: match row.named {
                Some(true) => &row.name,
                Some(false) => tr("Unnamed"),
                None => "—",
            },
            profile: if row.profile.eq_ignore_ascii_case(title)
                || (row.named != Some(true) && row.profile == row.name)
            {
                ""
            } else {
                &row.profile
            },
            temporary: false,
        },
        open: tip,
    }
}

fn open(
    target: &remote::Target,
    row: &remote::Row,
    title: &str,
    observe: bool,
    shift: bool,
) -> Open {
    Identity::remote(target, &row.name, row.pid).access(title, row.attached, observe, shift)
}

struct State {
    control: Control,
    start: Option<Stamp>,
    first: bool,
    last: bool,
}

fn clock(ui: &mut Ui<'_>, newest: Option<u64>) -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    // The newest session has the finest precision. Schedule one wake-up per list.
    if let Some(start) = newest {
        let period = match now.saturating_sub(start) {
            0..3_600_000 => 1_000,
            3_600_000..86_400_000 => 60_000,
            _ => 3_600_000,
        };
        ui.request_repaint_after(Duration::from_millis(period - now % period));
    }
    now
}

fn stamp(ui: &mut Ui<'_>, now: u64, ms: u64) -> Option<Stamp> {
    let time = ui.local(("session-start", ms), || local_time(ms))?;
    Some(Stamp {
        time,
        seconds: now.saturating_sub(ms) / 1000,
    })
}

pub(in crate::ui::dashboard) fn session_time(
    ui: &mut Ui<'_>,
    t: &Tokens,
    started_at_ms: Option<u64>,
    control: Control,
    first: bool,
    last: bool,
    activity: Option<&serde_json::Value>,
) -> bool {
    let start = started_at_ms.and_then(|ms| {
        let now = clock(ui, first.then_some(ms));
        stamp(ui, now, ms)
    });
    let kind = activity
        .and_then(|a| a.get("kind")?.as_str())
        .filter(|s| s.len() <= 24 && !s.contains(remote::control))
        .unwrap_or_default();
    let percent = activity
        .and_then(|a| a.get("percent")?.as_u64())
        .filter(|n| *n <= 100);
    State {
        control,
        start,
        first,
        last,
    }
    .draw(ui, t, kind, percent)
}

impl Control {
    pub(in crate::ui) fn ink(self, ui: &Ui<'_>, t: &Tokens) -> Color {
        match self {
            Control::Connecting => t.muted,
            Control::Here => teal(ui),
            Control::Elsewhere => t.warn,
            Control::Available => t.ok,
        }
    }
}

impl State {
    fn draw(&self, ui: &mut Ui<'_>, t: &Tokens, activity: &str, percent: Option<u64>) -> bool {
        let scale = ui.theme().text_scale;
        let status = self.control.label();
        let ink = self.control.ink(ui, t);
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
                        ui.text(status)
                            .w_fill()
                            .text_align(Align::End)
                            .truncate()
                            .text_size(FS_CAPTION)
                            .text_color(ink);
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
                            p.rounded(Rect::new(6.5, y - 3.5, 7., 7.), 3.5, ink);
                        });
                });
            });
        if hit.hovered() {
            use fmt::Write as _;
            let mut detail = format!("{} · {}", tr("Session actions"), status);
            if let Some(start) = &self.start {
                let _ = write!(
                    detail,
                    "\n{}: {start:#} · {}: {}",
                    tr("Started"),
                    tr("Uptime"),
                    Age(start.seconds)
                );
            }
            if !activity.is_empty() && activity != "idle" {
                detail.push('\n');
                detail.push_str(activity);
                if let Some(n) = percent {
                    let _ = write!(detail, " {n}%");
                }
            }
            ui.tooltip(&hit, detail);
        }
        hit.clicked() || hit.secondary_clicked()
    }
}

pub(super) struct Timeline<'a> {
    pub target: &'a remote::Target,
    pub rows: &'a [remote::Row],
    pub tabs: &'a [Tab],
    pub observe: bool,
}

struct Entry<'a> {
    row: &'a remote::Row,
    label: SessionLabel<'a>,
    existing: Option<&'a Tab>,
    control: Control,
}

impl Entry<'_> {
    fn matches(&self, query: &str, search: &mut String) -> bool {
        use fmt::Write as _;
        let row = self.row;
        search.clear();
        for text in [
            self.label.title,
            self.label.folder.0,
            self.label.tag.name,
            &row.profile,
            &row.activity,
            self.control.label(),
        ] {
            search.extend(text.chars().flat_map(char::to_lowercase));
            search.push(' ');
        }
        let _ = write!(search, "{}", row.pid);
        query.split_whitespace().all(|word| search.contains(word))
    }
}

enum Selection<'a> {
    Active(&'a str),
    Palette {
        index: usize,
        scroll: bool,
        pick: Option<Pick>,
    },
}

impl<'a> Timeline<'a> {
    fn entries(&self) -> impl ExactSizeIterator<Item = Entry<'a>> + use<'a> {
        let Self {
            target,
            rows,
            tabs,
            observe,
        } = *self;
        rows.iter().map(move |row| {
            let id = Identity::remote(target, &row.name, row.pid);
            let existing = tabs.iter().find(|tab| id.matches(tab));
            let controller = existing.filter(|tab| id.owns(tab));
            let tip = open_tip(existing.is_some(), row.attached, observe);
            Entry {
                row,
                label: remote_label(row, controller, tip),
                existing,
                control: Control::for_seat(controller, row.attached),
            }
        })
    }

    pub(super) fn draw(&self, ui: &mut Ui<'_>, t: &Tokens, active: &str) -> Option<Action> {
        let entries = self.entries();
        self.render(ui, t, entries, Selection::Active(active))
    }

    pub(super) fn palette(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        query: &str,
        selected: &mut usize,
        scroll: bool,
    ) -> Option<Action> {
        let entries = self.entries();
        if query.is_empty() {
            return self.list(ui, t, entries, selected, scroll);
        }
        // Retain only borrowed presentation data; the watch owns the live rows.
        let mut search = String::new();
        let matches: Vec<_> = entries
            .filter(|entry| entry.matches(query, &mut search))
            .collect();
        self.list(ui, t, matches.into_iter(), selected, scroll)
    }

    fn list(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        entries: impl ExactSizeIterator<Item = Entry<'a>>,
        selected: &mut usize,
        scroll: bool,
    ) -> Option<Action> {
        let count = entries.len();
        let keys = ui.window_focused() && ui.input().preedit.is_empty() && !ui.input().command;
        let up = keys && ui.take_key(Key::Up);
        let down = keys && ui.take_key(Key::Down);
        let previous = *selected;
        choice::advance(selected, count, up, down);
        if count == 0 {
            note(ui, t, tr("No matches"), false);
            return None;
        }
        let pick = if keys && ui.take_key(Key::Enter) {
            Some(Pick::Open)
        } else if keys && ui.take_key(Key::F2) {
            Some(Pick::Info)
        } else if keys && !ui.input().shift && !up && !down && ui.take_key(Key::Delete) {
            Some(Pick::Remove)
        } else {
            None
        };
        let focus = Selection::Palette {
            index: *selected,
            scroll: scroll || up || down || *selected != previous,
            pick,
        };
        let content = timeline_height(ui, count) + 8.;
        let height = (ui.window_size().1 * 0.48).min(385.).min(content);
        ui.scroll()
            .w_fill()
            .h(height)
            .px(8.)
            .py(4.)
            .children(|ui| self.render(ui, t, entries, focus))
    }

    fn render(
        &self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        entries: impl ExactSizeIterator<Item = Entry<'a>>,
        focus: Selection<'_>,
    ) -> Option<Action> {
        let count = entries.len();
        let now = clock(ui, self.rows.first().and_then(|row| row.started_at_ms));
        let mut action = None;
        ui.column().w_fill().gap(0.).children(|ui| {
            for (index, entry) in entries.enumerate() {
                let Entry {
                    row,
                    label,
                    existing,
                    control,
                } = entry;
                let (selected, scroll, mut pick) = match focus {
                    Selection::Active(name) => (
                        existing.is_some_and(|tab| tab.mark.name == name),
                        false,
                        None,
                    ),
                    Selection::Palette {
                        index: current,
                        scroll,
                        pick,
                    } if current == index => (true, scroll, pick),
                    Selection::Palette { .. } => (false, false, None),
                };
                ui.key((&row.name, row.pid), |ui| {
                    let state = State {
                        control,
                        start: row.started_at_ms.and_then(|ms| stamp(ui, now, ms)),
                        first: index == 0,
                        last: index + 1 == count,
                    };
                    let (hit, click) =
                        label.draw(ui, t, selected, |ui| state.draw(ui, t, &row.activity, None));
                    pick = pick.or(click);
                    if scroll {
                        ui.scroll_into_view(&hit);
                    }
                });
                if let Some(pick) = pick {
                    action = Some(match pick {
                        Pick::Open => open(
                            self.target,
                            row,
                            label.title,
                            self.observe,
                            ui.input().shift,
                        )
                        .action(),
                        _ => pick.on(existing.map(Session::tab).unwrap_or_else(|| {
                            Session::remote(
                                self.target,
                                row,
                                label.title,
                                label.folder.0,
                                control,
                                self.observe,
                            )
                        })),
                    });
                }
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_information_cannot_authorize_ending_a_replacement() {
        use crate::remote::catalog::Inspection;
        let target = remote::Target {
            host: crate::ssh::Host {
                alias: "build".into(),
                ..Default::default()
            },
            jumps: Default::default(),
            service: "qa".into(),
            compression: Default::default(),
        };
        let row = remote::Row {
            name: "build".into(),
            pid: 42,
            attached: false,
            cols: 90,
            rows: 24,
            activity: String::new(),
            title: "Shell".into(),
            profile: String::new(),
            named: None,
            directory: String::new(),
            launch_directory: false,
            started_at_ms: None,
        };
        let mut selected = Session::remote(&target, &row, "Shell", "", Control::Available, true);
        let reply = |pid, attached| {
            serde_json::from_value::<Inspection>(serde_json::json!({
                "name":"build","auto_remove":true,"command":["/bin/sh","private argument"],
                "host":{"pid":pid,"attached":attached,"cols":100,"rows":28,"cwd":"/src",
                    "history":{"stored_rows":120,"budget_rows":1000}},
                "observers":2
            }))
            .unwrap()
        };
        assert!(selected.update(reply(99, false)).is_err());
        assert!(selected.update(reply(42, true)).is_err());
        assert!(selected.command.is_empty());
        selected.update(reply(42, false)).unwrap();
        assert_eq!(selected.display_name(), tr("Unnamed"));
        assert_eq!(selected.command, "/bin/sh");
        assert_eq!(selected.directory, "/src");
        assert_eq!(selected.grid, Some((100, 28)));
        assert_eq!(selected.observers, Some(2));
        assert!(
            matches!(selected.abort(),Action::EditRemote(actual,remote::catalog::Edit::Abort{
            name,pid:42,attached:false
        }) if *actual==target && name=="build")
        );
    }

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
            compression: Default::default(),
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
        row.title = "Build".into();
        let label = remote_label(&row, None, tr("Open"));
        assert_eq!(label.tag.to_string(), format!("{} · sh", tr("Unnamed")));
        assert_eq!(
            label.folder.to_string(),
            format!("{} /start", tr("Started in"))
        );
        row.title.clone_from(&row.name);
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
