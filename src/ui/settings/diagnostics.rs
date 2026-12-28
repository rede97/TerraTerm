// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    ButtonKind, FS_BODY, FS_DESC, Page, SETTINGS_INSET, Tokens, Ui, WEIGHT_TITLE, kit, tr,
};
use crate::{diagnostics, ui::folder};
use std::{
    path::PathBuf,
    sync::mpsc::{self, TryRecvError},
};

const TITLE: &str = "Diagnostics";
const LOGS: &str = "Diagnostic logs";
const DETAIL: &str = "Save a ZIP locally. Nothing is uploaded.";
const EXPORT: &str = "Export ZIP…";
const INCLUDE: &str = "Include the latest crash minidump in this export";
const WARNING: &str = "Minidumps may contain sensitive data. Share with care.";
const PICKER_ERROR: &str = "Could not open the folder picker";
const EXPORT_ERROR: &str = "Export failed. Check folder permissions and free space.";

pub(super) fn matches(query: &str) -> bool {
    query.is_empty()
        || ["General", TITLE, LOGS, DETAIL, EXPORT, INCLUDE, WARNING]
            .into_iter()
            .any(|key| {
                [key, tr(key)].into_iter().any(|text| {
                    text.as_bytes()
                        .windows(query.len())
                        .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
                })
            })
}

enum State {
    Idle,
    Choosing(folder::Selection, bool),
    Writing(mpsc::Receiver<Option<String>>),
    Saved(String),
    Failed(&'static str),
}

pub(super) struct Panel {
    state: State,
    has_dump: bool,
    include_dump: bool,
}

impl Panel {
    pub(super) fn new() -> Self {
        Self {
            state: State::Idle,
            has_dump: diagnostics::has_dump(),
            include_dump: false,
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.state, State::Choosing(..) | State::Writing(_))
    }

    // Poll even when search or navigation has moved the group off screen.
    pub(super) fn poll(&mut self, ui: &Ui<'_>) {
        self.state = match &self.state {
            State::Choosing(selection, include_dump) => match selection.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(Ok(None)) => State::Idle,
                Ok(Ok(Some(dir))) => write_zip(ui, dir, *include_dump),
                _ => State::Failed(PICKER_ERROR),
            },
            State::Writing(result) => match result.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(Some(name)) => State::Saved(name),
                _ => State::Failed(EXPORT_ERROR),
            },
            _ => return,
        };
        if !self.busy() {
            self.include_dump = false;
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        Page::group(ui, t, tr(TITLE), |ui| {
            ui.row()
                .w_fill()
                .items_center()
                .gap(14.)
                .px(SETTINGS_INSET)
                .py(12.)
                .children(|ui| {
                    ui.column().w_fill().gap(3.).children(|ui| {
                        ui.text(tr(LOGS))
                            .text_size(FS_BODY)
                            .font_weight(WEIGHT_TITLE)
                            .text_color(t.text);
                        let (detail, color) = match &self.state {
                            State::Idle => (ui.text(tr(DETAIL)), t.muted),
                            State::Choosing(..) => (ui.text(tr("Choosing a folder…")), t.muted),
                            State::Writing(_) => (ui.text(tr("Exporting diagnostics…")), t.muted),
                            State::Saved(name) => (
                                ui.text(format_args!("{} {name}", tr("Diagnostics saved:"))),
                                t.ok,
                            ),
                            State::Failed(message) => (ui.text(tr(message)), t.bad),
                        };
                        detail
                            .w_fill()
                            .text_size(FS_DESC)
                            .line_height(17.)
                            .text_color(color);
                    });
                    if kit::button(ui, t, tr(EXPORT), ButtonKind::Link, 0., None, self.busy()) {
                        let title = tr("Choose a folder for the diagnostics ZIP");
                        self.state = match folder::select(ui, title, None) {
                            Ok(selection) => State::Choosing(selection, self.include_dump),
                            Err(_) => {
                                self.include_dump = false;
                                State::Failed(PICKER_ERROR)
                            }
                        };
                        ui.request_repaint();
                    }
                });
            if self.has_dump {
                kit::hairline(ui, t);
                ui.row()
                    .w_fill()
                    .items_center()
                    .gap(14.)
                    .px(SETTINGS_INSET)
                    .py(10.)
                    .disabled(self.busy())
                    .children(|ui| {
                        ui.column().w_fill().gap(3.).children(|ui| {
                            ui.text(tr(INCLUDE))
                                .w_fill()
                                .text_size(FS_BODY)
                                .text_color(t.text);
                            ui.text(tr(WARNING))
                                .w_fill()
                                .text_size(FS_DESC)
                                .line_height(17.)
                                .text_color(if self.include_dump { t.bad } else { t.muted });
                        });
                        kit::switch(ui, t, &mut self.include_dump, "include-dump");
                    });
            }
        });
    }
}

fn write_zip(ui: &Ui<'_>, directory: PathBuf, include_dump: bool) -> State {
    let wake = ui.waker();
    let (tx, result) = mpsc::channel();
    let worker = std::thread::Builder::new()
        .name("TerraTerm diagnostics export".into())
        .spawn(move || {
            let name = diagnostics::export(&directory, include_dump)
                .ok()
                .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
            if tx.send(name).is_ok() {
                wake.wake();
            }
        });
    match worker {
        Ok(_) => State::Writing(result),
        Err(_) => State::Failed(EXPORT_ERROR),
    }
}
