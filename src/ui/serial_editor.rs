// SPDX-License-Identifier: GPL-3.0-or-later
//! Serial link and RAW fields shared by saved profiles and live/new connections.
use super::{
    kit,
    theme::{FS_CAPTION, FS_CTRL, Tokens},
};
use crate::{
    i18n::tr,
    serial::{self, Enter, Flow, Input, Newline, Parity},
    settings::Bookmark,
};
use cpui::{Sizing, Ui};

pub(super) struct Editor {
    pub draft: serial::Draft,
    pub live: Option<Bookmark>,
}

impl Editor {
    pub fn ui(&mut self, ui: &mut Ui<'_>, t: &Tokens, catalog: &serial::Catalog, ports: &[String]) {
        let available = ui.window_size().1 - 168.;
        let content = if self.draft.link.mode.vt { 270. } else { 390. };
        if available < content * ui.theme().text_scale.max(1.) {
            ui.scroll().w_fill().h(available).children(|ui| {
                ui.column()
                    .w_fill()
                    .gap(10.)
                    .pr(8.)
                    .children(|ui| self.fields(ui, t, catalog, ports));
            });
        } else {
            self.fields(ui, t, catalog, ports);
        }
    }
    fn fields(&mut self, ui: &mut Ui<'_>, t: &Tokens, catalog: &serial::Catalog, ports: &[String]) {
        let s = &mut self.draft.link;
        field(ui, t, tr("Device"), |ui| {
            if self.live.is_some() {
                ui.text(&s.port).text_color(t.text);
                return;
            }
            kit::editors(ui, |ui| {
                ui.text_input(&mut s.port).w_fill().placeholder("COM1");
            });
            if !ports.is_empty() {
                let options: Vec<_> = ports
                    .iter()
                    .map(|port| (port.as_str(), port.as_str()))
                    .collect();
                let mut selected = s.port.as_str();
                if kit::combobox(ui, &mut selected, &options, tr("Choose a device"), 138.) {
                    s.port = selected.to_owned();
                }
            }
        });
        link_fields(ui, t, s);
        kit::hairline(ui, t);
        let mut kind = if s.mode.vt {
            serial::Kind::Term
        } else {
            serial::Kind::Raw
        };
        field(ui, t, tr("Mode"), |ui| {
            if kit::segmented(ui, t, &mut kind, tr("Mode"), true, |group| {
                group.item(serial::Kind::Term, "Term");
                group.item(serial::Kind::Raw, "RAW");
            }) {
                self.draft.switch(kind);
            }
        });
        if self.draft.link.mode.vt {
            ui.text(serial::description(serial::Mode::TERM))
                .w_fill()
                .text_size(FS_CAPTION)
                .text_color(t.muted);
        } else {
            raw_fields(ui, t, &mut self.draft, catalog);
        }
    }
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, body: impl FnOnce(&mut Ui<'_>)) {
    kit::field(ui, t, label, 120., FS_CTRL, body);
}

pub(super) fn link_fields(ui: &mut Ui<'_>, t: &Tokens, s: &mut serial::Settings) {
    field(ui, t, tr("Baud rate"), |ui| {
        kit::editors(ui, |ui| {
            ui.number_input(&mut s.baud, 1..=u32::MAX).no_steppers();
        });
    });
    field(ui, t, tr("Data / parity / stop"), |ui| {
        kit::select(
            ui,
            &mut s.bits,
            &[(5, "5"), (6, "6"), (7, "7"), (8, "8")],
            73.,
        );
        kit::select(
            ui,
            &mut s.parity,
            &[
                (Parity::None, tr("None")),
                (Parity::Odd, tr("Odd")),
                (Parity::Even, tr("Even")),
            ],
            Sizing::FILL,
        );
        kit::select(ui, &mut s.stops, &[(1, "1"), (2, "2")], 73.);
    });
    field(ui, t, tr("Flow control"), |ui| {
        kit::select(
            ui,
            &mut s.flow,
            &[
                (Flow::None, tr("None")),
                (Flow::Hardware, "RTS / CTS"),
                (Flow::Software, "XON / XOFF"),
            ],
            Sizing::FILL,
        );
    });
}

pub(super) fn raw_fields(
    ui: &mut Ui<'_>,
    t: &Tokens,
    draft: &mut serial::Draft,
    catalog: &serial::Catalog,
) {
    field(ui, t, tr("RAW profile"), |ui| {
        let mut selected = draft.selected(catalog).unwrap_or(usize::MAX);
        if kit::combobox(ui, &mut selected, &catalog.0, tr("Custom"), Sizing::FILL) {
            draft.choose(&catalog.0[selected].1);
        }
    });
    let s = &mut draft.link;
    field(ui, t, tr("Input / Enter"), |ui| {
        kit::select(
            ui,
            &mut s.mode.input,
            &[
                (Input::Direct, tr("Direct")),
                (Input::Echo, tr("Local echo")),
                (Input::Line, tr("Line editing")),
            ],
            Sizing::FILL,
        );
        kit::select(
            ui,
            &mut s.mode.enter,
            &[(Enter::Cr, "CR"), (Enter::Lf, "LF"), (Enter::CrLf, "CRLF")],
            90.,
        );
    });
    field(ui, t, tr("Output newline"), |ui| {
        let options = [
            Newline::Keep,
            Newline::CrInLf,
            Newline::LfInCr,
            Newline::CrLf,
            Newline::Lf,
            Newline::Cr,
            Newline::Strip,
        ]
        .map(|n| (n, serial::newline(n)));
        kit::select(ui, &mut s.mode.newline, &options, Sizing::FILL);
    });
    ui.text(serial::description(s.mode))
        .w_fill()
        .text_size(FS_CAPTION)
        .text_color(t.muted);
}
