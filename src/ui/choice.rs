// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared selection behavior and compact rows for the various launchers.
use super::{
    kit,
    pane::render::CHROME_MONO,
    theme::{FS_BODY, FS_CAPTION, FS_LABEL, Tokens, WEIGHT_UI},
};
use cpui::{Align, Color, IconName as Icon, Sizing, Ui};

/// Clamp first: filtering or an asynchronous refresh can shorten the list.
pub(super) fn advance(index: &mut usize, count: usize, up: bool, down: bool) {
    *index = (*index).min(count.saturating_sub(1));
    if count == 0 {
        return;
    }
    if up {
        *index = (*index + count - 1) % count;
    } else if down {
        *index = (*index + 1) % count;
    }
}

pub(super) fn background(t: &Tokens, armed: bool, selected: bool, over: bool) -> Color {
    if armed {
        t.close_confirm
    } else if selected {
        t.selected
    } else if over {
        t.hover
    } else {
        kit::CLEAR
    }
}

pub(super) fn hint(ui: &mut Ui<'_>, t: &Tokens, key: &str, icon: Option<Icon>, label: &str) {
    kit::kbd(ui, t, key, icon, true);
    ui.text(label).text_size(FS_LABEL).text_color(t.muted);
}

fn endpoint(ui: &mut Ui<'_>, text: &str, size: f32, color: Color) {
    ui.text(text)
        .font(CHROME_MONO)
        .text_size(size)
        .w_fill()
        .truncate()
        .text_align(Align::End)
        .text_color(color);
}

pub(super) enum RowStyle {
    Flyout(bool),
    Palette(bool),
}

// Give the name priority over the trailing endpoint when the row narrows.
pub(super) fn launch_text(ui: &mut Ui<'_>, t: &Tokens, name: &str, detail: &str, style: RowStyle) {
    let name = ui
        .text(name)
        .text_size(FS_BODY)
        .w(if detail.is_empty() {
            Sizing::FILL
        } else {
            Sizing::Fit
        })
        .truncate();
    let muted = match style {
        RowStyle::Flyout(over) => {
            name.font(CHROME_MONO)
                .text_color(if over { t.text } else { t.chrome_text });
            if over { t.chrome_text } else { t.chrome_muted }
        }
        RowStyle::Palette(selected) => {
            name.font_weight(WEIGHT_UI).text_color(t.text);
            if selected {
                t.text.alpha(0.75)
            } else {
                t.muted
            }
        }
    };
    if !detail.is_empty() {
        endpoint(ui, detail, FS_CAPTION, muted);
    }
}

pub(super) fn host_line(ui: &mut Ui<'_>, t: &Tokens, alias: &str, address: &str, imported: bool) {
    ui.icon(if imported {
        Icon::FileShell
    } else {
        Icon::Globe
    })
    .size(15.)
    .text_color(t.muted);
    // Leave unused name space to the endpoint, including its port.
    ui.column().max_w(208.).children(|ui| {
        ui.text(alias)
            .font(CHROME_MONO)
            .text_size(FS_BODY)
            .truncate()
            .text_color(t.text);
    });
    endpoint(ui, address, FS_LABEL, t.chrome_text);
}
