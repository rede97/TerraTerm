// SPDX-License-Identifier: GPL-3.0-or-later
//! Native CPUI windows, shared controls and terminal views.
pub(crate) mod app;
pub(crate) mod chrome;
mod dashboard;
mod folder;
mod kit;
mod palette;
pub(crate) mod pane;
mod settings;
mod sharing;
mod ssh;
pub(crate) mod theme;

use crate::settings::Bookmark;
use pane::Pane;

// Keep the group model for horizontal tab ordering while split UX is on hold.
const SPLIT_PANES: bool = false;

struct Tab {
    mark: Bookmark,
    pane: Pane,
    resident: bool,
    serial: Option<crate::serial::Draft>,
    unread: bool,
}

impl Tab {
    fn embedded(&self) -> bool {
        self.pane.ssh().is_some()
    }

    fn shared(&self) -> bool {
        self.pane.shared().is_some()
    }

    fn hosted(&self) -> bool {
        !self.embedded() && !self.shared()
    }

    fn label(&self) -> &str {
        if self.shared() {
            &self.mark.label
        } else {
            self.pane.title().unwrap_or(&self.mark.label)
        }
    }
}
