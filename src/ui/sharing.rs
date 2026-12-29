// SPDX-License-Identifier: GPL-3.0-or-later
//! Local owner controls for the current namespace, never the selected remote tab.
mod service;

use super::{
    kit::{self, ButtonKind},
    settings::history,
    theme::{FS_BODY, FS_LABEL, Tokens, WEIGHT_TITLE},
};
use crate::{
    i18n::tr,
    service::{Client, Request, Snapshot},
};
use cpui::{IconName as Icon, Ui};
use reconsole::Runtime;
use service::Confirm;

pub(super) struct Panel {
    client: Client,
    runtime: Runtime,
    history: history::Editor<crate::service::Task<u32>>,
    confirm: Option<Confirm>,
}

impl Panel {
    pub(super) fn new(instance: String, runtime: Runtime) -> Self {
        Self {
            client: Client::new(instance),
            runtime,
            history: history::Editor::default(),
            confirm: None,
        }
    }

    fn submit(&mut self, ui: &mut Ui<'_>, request: Request) {
        self.confirm = None;
        self.client.submit(request, ui.waker());
        ui.request_repaint();
    }

    fn refresh_due(&mut self, ui: &mut Ui<'_>) -> Option<Request> {
        if self.confirm.is_some() {
            return None;
        }
        let delay = self.client.poll()?;
        if delay.is_zero() {
            Some(Request::Refresh)
        } else {
            ui.request_repaint_after(delay);
            None
        }
    }

    fn refresh_button(&self, ui: &mut Ui<'_>, t: &Tokens) -> bool {
        kit::square_button(
            ui,
            t,
            Icon::Refresh,
            26.,
            tr("Refresh"),
            self.client.pending(),
        )
    }
}
