// SPDX-License-Identifier: GPL-3.0-or-later
//! Native CPUI windows, shared controls and terminal views.
pub(crate) mod app;
mod chrome;
mod kit;
mod palette;
pub(crate) mod pane;
mod settings;
pub(crate) mod theme;

use crate::settings::Bookmark;
use pane::Pane;

struct Tab {
    mark: Bookmark,
    pane: Pane,
    unread: bool,
}

impl Tab {
    fn temporary(&self) -> bool {
        self.mark.temporary()
    }
}
