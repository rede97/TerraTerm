// SPDX-License-Identifier: GPL-3.0-or-later
//! Native CPUI windows, shared controls and terminal views.
pub(crate) mod app;
pub(crate) mod chrome;
mod kit;
mod palette;
pub(crate) mod pane;
mod settings;
pub(crate) mod theme;

use crate::settings::Bookmark;
use pane::Pane;

// Keep the group model for horizontal tab ordering while split UX is on hold.
const SPLIT_PANES: bool = false;

struct Tab {
    mark: Bookmark,
    pane: Pane,
    unread: bool,
}

impl Tab {
    fn label(&self) -> &str {
        self.pane.title().unwrap_or(&self.mark.label)
    }

    fn temporary(&self) -> bool {
        self.mark.temporary()
    }
}
