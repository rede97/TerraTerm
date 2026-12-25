// SPDX-License-Identifier: GPL-3.0-or-later
//! Terminal color cards and a private draft for the scheme editor.
use super::fontpicker::color_preview;
use crate::{
    i18n::tr,
    schemes::{BUILTINS, Colors, Scheme},
    settings::Settings,
    ui::{
        kit::{self, ButtonKind},
        theme::{FS_BODY, FS_CTRL, FS_DESC, FS_LABEL, Tokens, WEIGHT_TITLE},
    },
};
use cpui::{Bitmap, Color, Font, IconName as Icon, Rect, Style, Theme, Ui};

const EDITOR: &str = "terminal-colors";
const DELETE: &str = "delete-terminal-colors";
const CARD_H: f32 = 88.;
const GAP: f32 = 10.;

#[derive(Default)]
pub(super) struct Gallery {
    editor: Option<Editor>,
}

struct Editor {
    original: Option<usize>,
    draft: Scheme,
    preview: Option<Preview>,
}

enum Decision {
    Save,
    Delete(usize),
    Cancel,
}

struct Preview {
    width: f32,
    scale: f32,
    image: Result<Bitmap, cpui_render::Error>,
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::hex(u32::from_be_bytes([0, r, g, b]))
}

fn taken(settings: &Settings, name: &str, original: Option<usize>) -> bool {
    BUILTINS.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
        || settings
            .custom_schemes
            .iter()
            .enumerate()
            .any(|(i, s)| Some(i) != original && s.name.eq_ignore_ascii_case(name))
}

fn copy_name(settings: &Settings, source: &str) -> String {
    let base = if source.is_empty() {
        tr("New scheme").to_owned()
    } else {
        format!("{source} {}", tr("copy"))
    };
    if !taken(settings, &base, None) {
        return base;
    }
    let mut number = 2;
    loop {
        let name = format!("{base} {number}");
        if !taken(settings, &name, None) {
            return name;
        }
        number += 1;
    }
}

impl Gallery {
    pub(super) fn open(&self) -> bool {
        self.editor.is_some()
    }

    fn start(&mut self, ui: &mut Ui<'_>, original: Option<usize>, name: String, colors: Colors) {
        self.editor = Some(Editor {
            original,
            draft: Scheme { name, colors },
            preview: None,
        });
        ui.open_dialog(EDITOR);
    }

    pub(super) fn section(&mut self, ui: &mut Ui<'_>, t: &Tokens, settings: &mut Settings) -> bool {
        let mut changed = false;
        ui.column().w_fill().gap(GAP).children(|ui| {
            ui.row().w_fill().items_center().gap(6.).children(|ui| {
                ui.column().w_fill().gap(2.).children(|ui| {
                    ui.text(tr("Color scheme"))
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text);
                    ui.text(tr("Changes terminal colors only."))
                        .w_fill()
                        .text_size(FS_DESC)
                        .text_color(t.muted);
                });
                let following = settings.color_scheme.is_empty();
                let icon = if following {
                    Icon::Check
                } else {
                    Icon::RotateCcw
                };
                if kit::button(
                    ui,
                    t,
                    tr("Follow skin"),
                    ButtonKind::Link,
                    0.,
                    Some(icon),
                    false,
                ) && !following
                {
                    settings.color_scheme.clear();
                    changed = true;
                }
                if kit::button(
                    ui,
                    t,
                    tr("New scheme"),
                    ButtonKind::Primary,
                    0.,
                    Some(Icon::Plus),
                    false,
                ) {
                    self.start(
                        ui,
                        None,
                        copy_name(settings, &settings.color_scheme),
                        settings.colors(),
                    );
                }
            });

            // Keep custom cards close to the editor entry point even with a large catalog.
            let available = ui.available_width();
            let minimum = 176. * ui.theme().text_scale.max(1.);
            let columns = ((available + GAP) / (minimum + GAP)).floor().max(1.);
            let width = ((available + GAP) / columns - GAP).floor();
            for custom in [true, false] {
                let count = if custom {
                    settings.custom_schemes.len()
                } else {
                    BUILTINS.len()
                };
                if count == 0 {
                    continue;
                }
                kit::group_title(
                    ui,
                    if custom { tr("Custom") } else { tr("Built-in") },
                    t.muted,
                );
                ui.flow().w_fill().gap(GAP).children(|ui| {
                    for index in 0..count {
                        let (name, colors) = if custom {
                            let s = &settings.custom_schemes[index];
                            (s.name.as_str(), &s.colors)
                        } else {
                            let (name, colors) = &BUILTINS[index];
                            (*name, colors)
                        };
                        let active = settings.color_scheme == name;
                        let action =
                            ui.key(name, |ui| card(ui, t, width, name, colors, active, custom));
                        match action {
                            CardAction::Select if !active => {
                                name.clone_into(&mut settings.color_scheme);
                                changed = true;
                            }
                            CardAction::Copy => {
                                self.start(ui, None, copy_name(settings, name), *colors)
                            }
                            CardAction::Edit => {
                                self.start(ui, Some(index), name.to_owned(), *colors)
                            }
                            _ => {}
                        }
                    }
                });
            }
        });
        changed
    }

    pub(super) fn dialog(&mut self, ui: &mut Ui<'_>, settings: &mut Settings) -> bool {
        let Some(editor) = &mut self.editor else {
            return false;
        };
        let t = settings.skin.tokens();
        let theme = Theme {
            surface: t.well,
            border: t.line_strong,
            ..ui.theme()
        };
        let width = (ui.window_size().0 - 56.).min(880.);
        let mut decision = None;
        ui.with_theme(theme, |ui| {
            let title = if editor.original.is_some() {
                tr("Edit color scheme")
            } else {
                tr("New color scheme")
            };
            ui.sheet(EDITOR).title(title).size(width).children(|ui| {
                kit::editors(ui, |ui| {
                    ui.row().w_fill().items_center().gap(12.).children(|ui| {
                        ui.text(tr("Name")).text_size(FS_BODY).text_color(t.text);
                        ui.text_input(&mut editor.draft.name).autofocus().w_fill();
                    });
                    editor.preview(ui, &t, settings);
                    editor.fields(ui, &t);
                });
                let name = editor.draft.name.trim();
                let error = if name.is_empty() {
                    Some(tr("Enter a scheme name."))
                } else if taken(settings, name, editor.original) {
                    Some(tr("This scheme name is already in use."))
                } else {
                    None
                };
                ui.row().w_fill().items_center().gap(8.).children(|ui| {
                    if editor.original.is_some()
                        && kit::button(ui, &t, tr("Delete"), ButtonKind::Danger, 88., None, false)
                    {
                        ui.open_dialog(DELETE);
                    }
                    if let Some(error) = error {
                        ui.text(error).w_fill().text_size(FS_CTRL).text_color(t.bad);
                    } else {
                        ui.spacer();
                    }
                    if kit::button(ui, &t, tr("Cancel"), ButtonKind::Ghost, 80., None, false) {
                        decision = Some(Decision::Cancel);
                    }
                    if kit::button(
                        ui,
                        &t,
                        tr("Save"),
                        ButtonKind::Primary,
                        88.,
                        None,
                        error.is_some(),
                    ) {
                        decision = Some(Decision::Save);
                    }
                });
            });
            if let Some(index) = editor.original {
                let name = &settings.custom_schemes[index].name;
                if ui
                    .alert_dialog(DELETE, tr("Delete color scheme?"))
                    .description(format_args!("{name}\n{}", tr("This cannot be undone.")))
                    .cancel(tr("Cancel"))
                    .confirm(tr("Delete"))
                    .danger()
                    .confirmed()
                {
                    decision = Some(Decision::Delete(index));
                }
            }
        });
        if ui.dialog_dismissed(EDITOR) {
            decision = Some(Decision::Cancel);
        }
        let changed = match decision {
            None => return false,
            Some(Decision::Cancel) => false,
            Some(Decision::Delete(index)) => {
                let removed = settings.custom_schemes.remove(index);
                if settings.color_scheme == removed.name {
                    settings.color_scheme.clear();
                }
                true
            }
            Some(Decision::Save) => editor.save(settings),
        };
        ui.close_dialog(EDITOR);
        self.editor = None;
        changed
    }
}

enum CardAction {
    None,
    Select,
    Copy,
    Edit,
}

fn card(
    ui: &mut Ui<'_>,
    t: &Tokens,
    width: f32,
    name: &str,
    colors: &Colors,
    active: bool,
    custom: bool,
) -> CardAction {
    let mut action = CardAction::None;
    ui.stack().size(width, CARD_H).children(|ui| {
        let (_, hit) = kit::interactive(ui, Style::column().fill(), |ui, over| {
            let (border, fill) = if active {
                (t.accent, t.selected)
            } else if over {
                (t.muted, t.hover)
            } else {
                (t.line_strong, t.well)
            };
            ui.column()
                .fill()
                .rounded(t.radius_ctrl)
                .border(1., border)
                .bg(fill)
                .overflow_hidden()
                .children(|ui| {
                    // The gallery only needs a small sample. Reserve the actual terminal
                    // renderer and its font stack for the one editor preview.
                    let w = width - 2.;
                    ui.canvas(w, 52.).pointer_events_none().paint(|p| {
                        p.rect(Rect::new(0., 0., w, 52.), rgb(colors.background));
                        let font = Font::mono(FS_LABEL);
                        for (x, text, color) in [
                            (10., "$ ls", colors.foreground),
                            (46., "src/", colors.ansi[4]),
                            (82., "run.sh", colors.ansi[2]),
                            (133., "err", colors.ansi[1]),
                        ] {
                            p.text(font, (x, 8.), text, rgb(color));
                        }
                        let step = (w - 18.) / 16.;
                        for (i, &color) in colors.ansi.iter().enumerate() {
                            let x = 10. + step * i as f32;
                            p.rounded(Rect::new(x, 32., step - 2., 10.), 1.5, rgb(color));
                        }
                    });
                    ui.row()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .pl(9.)
                        .pr(if custom { 60. } else { 34. })
                        .gap(5.)
                        .children(|ui| {
                            if active {
                                ui.icon(Icon::Check).size(13.).text_color(t.accent);
                            }
                            ui.text(name)
                                .text_size(FS_CTRL)
                                .text_color(t.text)
                                .w_fill()
                                .truncate();
                        });
                });
        });
        ui.tooltip(&hit, name);
        if hit.clicked() {
            action = CardAction::Select;
        }
        // Declare the independent actions after the card's full-size hit target.
        ui.row()
            .absolute()
            .right(6.)
            .bottom(6.)
            .gap(3.)
            .children(|ui| {
                if kit::square_button(ui, t, Icon::Copy, 24., tr("Duplicate"), false) {
                    action = CardAction::Copy;
                }
                if custom && kit::square_button(ui, t, Icon::Edit, 24., tr("Edit"), false) {
                    action = CardAction::Edit;
                }
            });
    });
    action
}

impl Editor {
    fn save(&mut self, settings: &mut Settings) -> bool {
        let name = self.draft.name.trim();
        let colors = self.draft.colors;
        if let Some(i) = self.original {
            let old = &settings.custom_schemes[i];
            if old.name == name && old.colors == colors && settings.color_scheme == name {
                return false;
            }
        }
        name.clone_into(&mut settings.color_scheme);
        let name = if self.draft.name == name {
            std::mem::take(&mut self.draft.name)
        } else {
            name.to_owned()
        };
        let scheme = Scheme { name, colors };
        if let Some(i) = self.original {
            settings.custom_schemes[i] = scheme;
        } else {
            settings.custom_schemes.push(scheme);
        }
        true
    }

    fn preview(&mut self, ui: &mut Ui<'_>, t: &Tokens, settings: &Settings) {
        let width = (ui.available_width() - 2.).floor();
        let height = (ui.window_size().1 * 0.19).clamp(88., 150.);
        let scale = ui.scale_factor();
        // Font settings cannot change behind this sheet. Color edits invalidate
        // the bitmap; scrolling, typing a name and hovering controls reuse it.
        if self
            .preview
            .as_ref()
            .is_some_and(|p| p.width != width || p.scale != scale)
        {
            self.preview = None;
        }
        let preview = self.preview.get_or_insert_with(|| Preview {
            width,
            scale,
            image: color_preview(settings, self.draft.colors, width, scale),
        });
        ui.scroll()
            .both_axes()
            .w_fill()
            .h(height)
            .rounded(t.radius_ctrl)
            .border(1., t.line_strong)
            .bg(rgb(self.draft.colors.background))
            .children(|ui| match &preview.image {
                Ok(bitmap) => {
                    let (w, h) = bitmap.size();
                    ui.image(bitmap).size(w as f32 / scale, h as f32 / scale);
                }
                Err(_) => {
                    ui.text(tr("Cannot preview the selected fonts"))
                        .text_color(t.bad);
                }
            });
    }

    fn fields(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        const ANSI: [&str; 8] = [
            "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White",
        ];
        let colors = &mut self.draft.colors;
        let mut changed = false;
        let wide = ui.available_width() >= 600. * ui.theme().text_scale.max(1.);
        ui.scroll().fill().pr(8.).children(|ui| {
            let groups = if wide {
                ui.row().items_start()
            } else {
                ui.column()
            };
            groups.w_fill().gap(18.).children(|ui| {
                ui.column().w_fill().gap(6.).children(|ui| {
                    kit::group_title(ui, tr("Core"), t.muted);
                    for (label, value) in [
                        (tr("Background"), &mut colors.background),
                        (tr("Foreground"), &mut colors.foreground),
                        (tr("Cursor"), &mut colors.cursor),
                        (tr("Cursor text"), &mut colors.cursor_text),
                        (tr("Selection"), &mut colors.selection),
                    ] {
                        changed |= field(ui, t, label, value);
                    }
                });
                for (heading, palette) in [tr("Normal"), tr("Bright")]
                    .into_iter()
                    .zip(colors.ansi.chunks_exact_mut(8))
                {
                    ui.column().w_fill().gap(6.).children(|ui| {
                        kit::group_title(ui, heading, t.muted);
                        for (label, value) in ANSI.into_iter().zip(palette) {
                            changed |= field(ui, t, tr(label), value);
                        }
                    });
                }
            });
        });
        if changed {
            self.preview = None;
            ui.request_repaint();
        }
    }
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, value: &mut [u8; 3]) -> bool {
    ui.row().w_fill().items_center().gap(6.).children(|ui| {
        ui.text(label)
            .text_size(FS_LABEL)
            .text_color(t.text)
            .w_fill();
        // CPUI's opaque picker includes an editable hex field and tracks the
        // chosen hue even when saturation reaches zero.
        let mut color = rgb(*value);
        if !ui.color_picker(&mut color).changed() {
            return false;
        }
        let next = [color.r, color.g, color.b].map(|c| (c * 255.).round() as u8);
        let changed = *value != next;
        *value = next;
        changed
    })
}
