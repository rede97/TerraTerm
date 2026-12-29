// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Client, Target, bad_reply, bridge::Bridge, control, live_pid, worker};
use reconsole_protocol::{hello::Negotiated, valid_name, watch};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::{Notify, oneshot};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub pid: u32,
    pub attached: bool,
    pub cols: u16,
    pub rows: u16,
    pub activity: String,
    pub title: String,
    pub profile: String,
    pub named: Option<bool>,
    pub directory: String,
    pub launch_directory: bool,
    pub started_at_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecentKind {
    Shell,
    Serial,
    // Only replay the opaque ID if the directory is not safe to reuse.
    ReplayOnly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub kind: RecentKind,
}

// Metadata RPCs race with exits, restarts and name reuse. A label belongs to
// one observed process, never to whatever happens to have its name later.
#[derive(PartialEq)]
struct Label {
    pid: u32,
    named: Option<bool>,
    profile: String,
    directory: String,
}
type Labels = BTreeMap<String, Label>;

#[derive(Default)]
struct Updates {
    rows: Vec<Row>,
    labels: Labels,
    changed: bool,
    closed: Option<io::Error>,
    recent: Option<io::Result<Vec<Recent>>>,
}

struct Feed {
    client: Client,
    peer: OnceLock<Negotiated>,
    updates: Mutex<Updates>,
    refresh: Notify,
}

pub struct Monitor {
    feed: Arc<Feed>,
    _cancel: oneshot::Sender<()>,
}

impl Monitor {
    pub fn open(mut target: Target, client: &Client) -> io::Result<Self> {
        target.validate()?;
        target.service.make_ascii_lowercase();
        let feed = Arc::new(Feed {
            client: client.clone(),
            peer: OnceLock::new(),
            updates: Mutex::default(),
            refresh: Notify::new(),
        });
        let writer = feed.clone();
        let cancel = worker(async move {
            if let Err(error) = monitor(&target, &writer).await {
                crate::diagnostics::error("remote.watch.failed", error.kind());
                let mut updates = writer.updates.lock().unwrap();
                updates.changed = false;
                updates.closed = Some(error);
                drop(updates);
                writer.client.wake.wake();
            }
        })?;
        Ok(Self {
            feed,
            _cancel: cancel,
        })
    }

    pub fn drain(&mut self) -> Option<io::Result<Vec<Row>>> {
        let mut updates = self.feed.updates.lock().unwrap();
        if let Some(error) = updates.closed.take() {
            return Some(Err(error));
        }
        if !std::mem::take(&mut updates.changed) {
            return None;
        }
        let mut rows = updates.rows.clone();
        for row in &mut rows {
            row.apply_label(updates.labels.get(&row.name));
        }
        drop(updates);
        // The feed stays name-sorted for its membership checks. Sort only a
        // changed UI snapshot, with unknown start times after all known ones.
        rows.sort_unstable_by(|a, b| {
            b.started_at_ms
                .cmp(&a.started_at_ms)
                .then_with(|| a.name.cmp(&b.name))
        });
        Some(Ok(rows))
    }

    pub fn peer(&self) -> Option<&Negotiated> {
        self.feed.peer.get()
    }

    pub fn recent(&mut self) -> Option<io::Result<Vec<Recent>>> {
        self.feed.updates.lock().unwrap().recent.take()
    }

    pub fn refresh(&mut self) {
        self.feed.refresh.notify_one();
    }
}

impl Row {
    fn apply_label(&mut self, label: Option<&Label>) {
        if let Some(label) = label.filter(|m| self.pid == m.pid) {
            self.named = label.named;
            if self.profile.is_empty() {
                self.profile.clone_from(&label.profile);
            }
            if self.directory.is_empty() && !label.directory.is_empty() {
                self.directory.clone_from(&label.directory);
                self.launch_directory = true;
            }
        }
    }
}

async fn monitor(target: &Target, feed: &Feed) -> io::Result<()> {
    let (mut bridge, peer) = Bridge::stream(&feed.client, target, json!({"op":"watch"})).await?;
    let peer = feed.peer.get_or_init(|| peer);
    let membership = Notify::new();
    // Keep the framed read alive during unrelated catalog requests. Cancelling
    // a partial read on a refresh would lose stream synchronization.
    tokio::select! {
        result = sessions(&mut bridge, feed, &membership) => result,
        result = catalog(target, feed, &membership, peer.capabilities.recent) => result,
    }
}

async fn sessions(bridge: &mut Bridge, feed: &Feed, membership: &Notify) -> io::Result<()> {
    let mut state = watch::State::default();
    let mut initial = true;
    loop {
        let current = state.apply(bridge.event().await?)?;
        let rows = live_rows(current)?;
        let mut updates = feed.updates.lock().unwrap();
        if !initial && rows == updates.rows {
            continue;
        }
        let added = initial
            || rows.iter().any(|row| {
                let old = updates.rows.binary_search_by(|r| r.name.cmp(&row.name));
                !old.is_ok_and(|i| updates.rows[i].pid == row.pid)
            });
        initial = false;
        updates.rows = rows;
        updates.changed = true;
        drop(updates);
        if added {
            membership.notify_one();
        }
        feed.client.wake.wake();
    }
}

async fn catalog(
    target: &Target,
    feed: &Feed,
    membership: &Notify,
    recent_available: bool,
) -> io::Result<()> {
    // Don't race the initial watch baseline or publish a spurious empty list
    // while waiting for it. The first baseline can legitimately have no rows.
    membership.notified().await;
    loop {
        // A slow history query must not delay labels or the watch stream.
        let list = async {
            let missing = {
                let updates = feed.updates.lock().unwrap();
                updates.rows.iter().any(|row| {
                    !updates
                        .labels
                        .get(&row.name)
                        .is_some_and(|label| label.pid == row.pid)
                })
            };
            if !missing {
                return;
            }
            if let Ok(result) = Bridge::call(&feed.client, target, json!({"op":"list"})).await
                && let Ok(labels) = labels(&result)
            {
                let mut updates = feed.updates.lock().unwrap();
                if labels != updates.labels {
                    updates.labels = labels;
                    updates.changed = true;
                    drop(updates);
                    feed.client.wake.wake();
                }
            }
        };
        let history = async {
            if !recent_available {
                return;
            }
            let result = Bridge::call(&feed.client, target, json!({"op":"recent.list"}))
                .await
                .and_then(recent);
            feed.updates.lock().unwrap().recent = Some(result);
            feed.client.wake.wake();
        };
        tokio::join!(list, history);
        tokio::select! {
            _ = feed.refresh.notified() => {},
            _ = membership.notified() => {},
            _ = tokio::time::sleep(Duration::from_secs(60)) => {},
        }
    }
}

fn live_rows(current: &BTreeMap<String, Value>) -> io::Result<Vec<Row>> {
    let mut rows = Vec::new();
    for (name, session) in current {
        let attached = match session["status"].as_str() {
            Some("attached") => true,
            Some("detached") => false,
            Some("exited" | "unavailable") => continue,
            _ => return Err(bad_reply()),
        };
        let host = &session["host"];
        let dimension = |field: &str| {
            host[field]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or_else(bad_reply)
        };
        let hint = &host["telemetry"]["activity"];
        let mut activity = display(&hint["kind"], 24);
        if let Some(percent) = hint["percent"].as_u64().filter(|n| *n <= 100) {
            if !activity.is_empty() {
                activity.push(' ');
            }
            activity.push_str(&percent.to_string());
            activity.push('%');
        }
        rows.push(Row {
            name: name.clone(),
            pid: live_pid(session)?,
            attached,
            cols: dimension("cols")?,
            rows: dimension("rows")?,
            activity,
            title: host["title"]
                .as_str()
                .and_then(crate::terminal::window_title)
                .unwrap_or_default()
                .chars()
                .take(512)
                .collect(),
            profile: profile(host),
            named: None,
            directory: display(&host["cwd"], 32768),
            launch_directory: false,
            started_at_ms: host["started_at_ms"]
                .as_u64()
                .filter(|ms| (1..=253_402_300_799_999).contains(ms)),
        });
    }
    Ok(rows)
}

fn profile(host: &Value) -> String {
    host["profile"]
        .as_str()
        .and_then(crate::terminal::window_title)
        .unwrap_or_default()
        .chars()
        .take(128)
        .collect()
}

fn display(value: &Value, limit: usize) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(limit)
        .map(|c| if control(c) { ' ' } else { c })
        .collect()
}

// A Linux path may reach us over Windows SSH, or vice versa. Display only
// the executable and directory, never arguments (which can include secrets).
fn program(executable: &str) -> String {
    executable
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .take(128)
        .filter(|c| !control(*c))
        .collect()
}

fn labels(value: &Value) -> io::Result<Labels> {
    let mut labels = Labels::new();
    for session in value.as_array().ok_or_else(bad_reply)? {
        let Some(name) = session["name"].as_str().filter(|s| valid_name(s)) else {
            continue;
        };
        let Ok(pid) = live_pid(session) else { continue };
        // Neither an absent flag nor the spelling of a name proves it is user-chosen.
        let named = session["auto_remove"].as_bool().map(|auto| !auto);
        let mut profile = profile(&session["host"]);
        if profile.is_empty() {
            profile = program(session["command"][0].as_str().unwrap_or_default());
        }
        let directory = display(&session["cwd"], 32768);
        if labels
            .insert(
                name.to_owned(),
                Label {
                    pid,
                    named,
                    profile,
                    directory,
                },
            )
            .is_some()
        {
            return Err(bad_reply());
        }
    }
    Ok(labels)
}

fn recent(value: Value) -> io::Result<Vec<Recent>> {
    #[derive(serde::Deserialize)]
    struct Launch {
        id: String,
        command: Vec<String>,
        #[serde(default)]
        cwd: String,
    }
    let launches: Vec<Launch> = serde_json::from_value(value).map_err(|_| bad_reply())?;
    launches
        .into_iter()
        .map(|Launch { id, command, cwd }| {
            if !valid_name(&id) {
                return Err(bad_reply());
            }
            if let Some(link) = crate::serial::from_command(&command) {
                return Ok(Recent {
                    id,
                    detail: crate::serial::profile(&link),
                    label: link.port,
                    kind: RecentKind::Serial,
                });
            }
            let label = program(command.first().ok_or_else(bad_reply)?);
            if label.is_empty() {
                return Err(bad_reply());
            }
            // Never submit a truncated or sanitized display string as a directory.
            let (detail, kind) = if super::catalog::absolute(&cwd) {
                (cwd, RecentKind::Shell)
            } else {
                (cwd.replace(control, " "), RecentKind::ReplayOnly)
            };
            Ok(Recent {
                id,
                label,
                detail,
                kind,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_updates_replace_old_pid_and_optional_activity() {
        let mut state = watch::State::default();
        let initial = json!({"event":"initial","removed":[],"sessions":[
            {"name":"job","status":"attached","host":{"pid":11,"cols":96,"rows":24,
                "telemetry":{"activity":{"kind":"progress","percent":45}}}},
            {"name":"old","status":"exited"}
        ]});
        let rows = live_rows(state.apply(initial).unwrap()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].activity, "progress 45%");
        let change = json!({"event":"change","removed":["old"],"sessions":[
            {"name":"job","status":"detached","host":{"pid":12,"cols":80,"rows":25}}
        ]});
        let rows = live_rows(state.apply(change).unwrap()).unwrap();
        assert_eq!(rows[0].pid, 12);
        assert!(!rows[0].attached);
        assert!(rows[0].activity.is_empty());
    }

    #[test]
    fn remote_metadata_does_not_disclose_arguments_or_display_controls() {
        let data = json!([{"name":"job","host":{"pid":1},"id":"opaque",
            "command":[r"C:\tools\editor.exe", "token=private"],"cwd":"/tmp/\u{1b}project"}]);
        let history = recent(data.clone()).unwrap();
        assert_eq!(history[0].label, "editor.exe");
        assert_eq!(history[0].detail, "/tmp/ project");
        assert_eq!(history[0].kind, RecentKind::ReplayOnly);
        let label = labels(&data).unwrap().remove("job").unwrap();
        assert_eq!(label.profile, "editor.exe");
        assert_eq!(label.named, None);
        assert_eq!(label.directory, "/tmp/ project");
        let mut named = data.clone();
        named[0]["auto_remove"] = json!(false);
        assert_eq!(labels(&named).unwrap()["job"].named, Some(true));
        named[0]["host"]["title"] = json!("work\u{1b}bench");
        assert_eq!(labels(&named).unwrap()["job"].profile, "editor.exe");
        assert!(recent(json!([{"id":"../job", "command":["bad"]}])).is_err());
    }

    #[test]
    fn timeline_keeps_live_fields_and_never_reuses_launch_data_for_a_new_pid() {
        let mut sessions = BTreeMap::from([(
            "run-123".into(),
            json!({
                "status":"attached", "host":{"pid":7,"cols":80,"rows":24,"started_at_ms":1700000000123u64,
                    "cwd":"/now","profile":"Build","title":"Live"}
            }),
        )]);
        let list = labels(&json!([{"name":"run-123","auto_remove":true,"cwd":"/start",
            "command":["/bin/sh","private"],"host":{"pid":7,"title":"stale"}}]))
        .unwrap();
        let current = |sessions: &BTreeMap<String, Value>| {
            let mut row = live_rows(sessions).unwrap().pop().unwrap();
            row.apply_label(list.get(&row.name));
            row
        };
        let live = current(&sessions);
        assert_eq!(live.title, "Live");
        assert_eq!(live.profile, "Build");
        assert_eq!(live.directory, "/now");
        assert!(!live.launch_directory);
        assert_eq!(live.started_at_ms, Some(1700000000123));
        assert_eq!(live.named, Some(false));
        sessions.get_mut("run-123").unwrap()["host"] = json!({"pid":7,"cols":80,"rows":24});
        let cleared = current(&sessions);
        assert!(cleared.title.is_empty());
        assert_eq!(cleared.profile, "sh");
        assert_eq!(cleared.directory, "/start");
        assert!(cleared.launch_directory);
        assert_eq!(cleared.started_at_ms, None);
        sessions.get_mut("run-123").unwrap()["host"]["pid"] = 8.into();
        let replaced = current(&sessions);
        assert!(replaced.directory.is_empty() && replaced.profile.is_empty());
        assert_eq!(replaced.named, None);
    }

    #[test]
    fn history_preserves_full_remote_directories_and_serial_devices() {
        let path = format!("/srv/{}/项目 A\\B", "long/".repeat(120));
        let link = crate::serial::Settings {
            port: "COM42".into(),
            ..Default::default()
        };
        let entries = recent(json!([
            {"id":"shell","command":["/bin/bash","--noprofile"],"cwd":path},
            {"id":"port","command":["terraterm-serial.exe",serde_json::to_string(&link).unwrap()],"cwd":"C:\\unused"}
        ])).unwrap();
        assert_eq!(entries[0].detail, path);
        assert_eq!(entries[0].kind, RecentKind::Shell);
        assert_eq!(entries[1].kind, RecentKind::Serial);
        assert_eq!(entries[1].label, "COM42");
        assert_eq!(entries[1].detail, crate::serial::profile(&link));
    }
}
