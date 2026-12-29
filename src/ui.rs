// SPDX-License-Identifier: GPL-3.0-or-later
//! Native CPUI windows, shared controls and terminal views.
mod action;
pub(crate) mod app;
mod choice;
pub(crate) mod chrome;
mod dashboard;
mod folder;
mod kit;
mod palette;
pub(crate) mod pane;
mod serial_editor;
mod session;
mod settings;
mod sharing;
mod ssh;
pub(crate) mod theme;

use crate::{
    profiles::{Profile, SshHost},
    recent::Entry,
    settings::Bookmark,
};
use pane::Pane;
use reconsole::SessionInfo;
use std::sync::Arc;

/// The latest discovery results for one workspace, independent of any open picker.
#[derive(Default)]
struct Catalog {
    local: Arc<[Profile]>,
    entries: Arc<[Entry]>,
    hosts: Vec<SshHost>,
    ssh_error: Option<String>,
    ports: Vec<String>,
    sessions: Vec<SessionInfo>,
}

// Keep the group model for horizontal tab ordering while split UX is on hold.
const SPLIT_PANES: bool = false;

struct Tab {
    mark: Bookmark,
    pane: Pane,
    resident: bool,
    serial: Option<crate::serial::Draft>,
    openssh: Option<String>,
    unread: bool,
}

impl Tab {
    fn label(&self) -> &str {
        // An interactive remote pane receives real VT titles, including the
        // host's restored title. Read-only snapshots keep their viewer label.
        if self.pane.shared().is_some_and(|peer| peer.read_only()) {
            &self.mark.label
        } else {
            self.pane.title().unwrap_or(&self.mark.label)
        }
    }
}
