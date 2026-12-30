// SPDX-License-Identifier: GPL-3.0-or-later
//! One draft per service. Neither the remote nor the local limits are GUI preferences.
use super::{ButtonKind, FS_BODY, Icon, Tokens, Ui, kit, tr};
use reconsole::MAX_HISTORY_ROWS;

pub const TITLE: &str = "Scrollback history";
pub const ROWS: &str = "Scrollback rows";
pub const HELP: &str = "New sessions keep rows that scroll off the main screen, even while disconnected. Set to 0 to turn off history on this service.";

pub(super) fn rows(ui: &mut Ui<'_>, value: &mut u32) -> bool {
    kit::editors(ui, |ui| {
        ui.number_input(value, 0..=MAX_HISTORY_ROWS)
            .step(1_000)
            .w(cpui::Sizing::Fit)
            .changed()
    })
}

pub struct Editor<T> {
    dialog: Option<&'static str>,
    pending: Option<T>,
    loaded: Option<u32>,
    draft: u32,
    saved: bool,
    error: Option<String>,
}

impl<T> Default for Editor<T> {
    fn default() -> Self {
        Self {
            dialog: None,
            pending: None,
            loaded: None,
            draft: 0,
            saved: false,
            error: None,
        }
    }
}

impl<T> Editor<T> {
    pub fn dialog(id: &'static str) -> Self {
        Self {
            dialog: Some(id),
            ..Self::default()
        }
    }

    pub fn hide(&mut self) {
        // A save already dispatched to the service must finish before a new read.
        if self.pending.is_none() {
            self.loaded = None;
            self.error = None;
            self.saved = false;
        }
    }

    fn finish(&mut self, reply: Result<u32, impl ToString>) {
        self.pending = None;
        match reply {
            Err(error) => self.error = Some(error.to_string()),
            Ok(limits) if self.loaded.is_some() && limits != self.draft => {
                self.error = Some(
                    tr("The service or its settings changed. Refresh and review it again.").into(),
                );
            }
            Ok(limits) => {
                self.saved = self.loaded.is_some();
                self.loaded = Some(limits);
                self.draft = limits;
            }
        }
    }

    /// The transport receives None for a read and (displayed, requested) for a save.
    pub fn draw<E: ToString>(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        poll: impl FnOnce(&mut T) -> Option<Result<u32, E>>,
        start: impl FnOnce(&mut Ui<'_>, Option<(u32, u32)>) -> Result<T, E>,
    ) {
        if let Some(reply) = self.pending.as_mut().and_then(poll) {
            self.finish(reply);
        }
        let busy = self.pending.is_some();
        let mut read = self.loaded.is_none() && self.error.is_none() && !busy;
        if self.loaded.is_some() {
            ui.row()
                .w_fill()
                .items_center()
                .gap(8.)
                .disabled(busy)
                .children(|ui| {
                    ui.text(tr(ROWS))
                        .w_fill()
                        .text_size(FS_BODY)
                        .text_color(t.text);
                    if rows(ui, &mut self.draft) {
                        self.saved = false;
                    }
                });
            kit::notice(ui, tr(HELP), t.muted);
        }
        if let Some(error) = &self.error {
            kit::notice(ui, error, t.bad);
        } else if busy || read {
            let label = if self.loaded.is_some() {
                tr("Saving…")
            } else {
                tr("Loading…")
            };
            kit::notice(ui, label, t.muted);
        } else if self.saved {
            kit::notice(ui, tr("Scrollback settings saved."), t.ok);
        }
        let mut save = false;
        ui.row().w_fill().items_center().gap(8.).children(|ui| {
            if let Some(dialog) = self.dialog {
                // The remote modal needs tab stops for every action.
                read |= ui
                    .button(tr("Refresh"))
                    .icon(Icon::Refresh)
                    .icon_only()
                    .small()
                    .tooltip(tr("Refresh"))
                    .disabled(busy || read)
                    .clicked();
                ui.spacer();
                let label = if self.saved { tr("Done") } else { tr("Cancel") };
                let saving = busy && self.loaded.is_some();
                if ui.button(label).ghost().disabled(saving).clicked() {
                    ui.close_dialog(dialog);
                }
                if let Some(original) = self.loaded {
                    save = ui
                        .button(tr("Save"))
                        .primary()
                        .disabled(busy || original == self.draft)
                        .clicked();
                }
            } else {
                read |= kit::square_button(ui, t, Icon::Refresh, 26., tr("Refresh"), busy || read);
                ui.spacer();
                if let Some(original) = self.loaded {
                    save = kit::button(
                        ui,
                        t,
                        tr("Save"),
                        ButtonKind::Primary,
                        80.,
                        None,
                        busy || original == self.draft,
                    );
                }
            }
        });
        if read || save {
            if read {
                self.loaded = None;
            }
            self.error = None;
            self.saved = false;
            match start(ui, self.loaded.map(|original| (original, self.draft))) {
                Ok(task) => self.pending = Some(task),
                Err(error) => self.error = Some(error.to_string()),
            }
            ui.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollback_save_does_not_discard_edits_on_conflict() {
        let mut editor = Editor::<()>::default();
        editor.finish(Ok::<_, &str>(7_500));
        editor.draft = 0;
        editor.finish(Ok::<_, &str>(8_000));
        assert!(!editor.saved);
        assert!(editor.error.is_some());
        assert_eq!(editor.loaded, Some(7_500));
        assert_eq!(editor.draft, 0);
    }
}
