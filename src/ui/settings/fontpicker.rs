// SPDX-License-Identifier: GPL-3.0-or-later
//! The ordered selection is the only preview source. Nothing reaches a live
//! session until Apply, including changes to the primary font's cell width.
use crate::{
    i18n::tr,
    schemes::Colors,
    settings::{Alignment, DEFAULT_FONT, Settings, TerminalLayout},
    terminal::Screen,
    text::{Point, Span},
    ui::{
        kit::{self, ButtonKind, CLEAR},
        pane::{
            controls::Controls,
            render::{self, FONT_LIMIT, Layout},
        },
        theme::{CTRL_H, FS_BODY, FS_CTRL, FS_LABEL, Tokens, WEIGHT_TITLE},
    },
};
use cpui::{Bitmap, Color, Font, IconName as Icon, Rect, Style, TextAntialias, Theme, Ui};
use cpui_render::{FontFamily, Renderer};
use std::sync::mpsc;

const PICKER: &str = "terminal-fonts";
const ITEM_H: f32 = 32.;

// TTerm's preview transcript. Use the actual private-use characters, not UI
// icons: the sample must expose missing glyphs in the chosen fallback chain.
const SAMPLE: &str = concat!(
    "\x1b[32muser@host\x1b[0m:\x1b[34m~/projects\x1b[0m$ ls -la\r\n",
    "total 128\r\n",
    "drwxr-xr-x  12 user  staff   384 May 18 10:30 \x1b[34m.\x1b[0m\r\n",
    "drwxr-xr-x   5 user  staff   160 May 17 09:15 \x1b[34m..\x1b[0m\r\n",
    "-rw-r--r--   1 user  staff  2048 May 16 22:01 \x1b[31mREADME.md\x1b[0m\r\n",
    "drwxr-xr-x   3 user  staff    96 May 15 14:22 \x1b[34msrc\x1b[0m\r\n\r\n",
    "\x1b[33m●\x1b[0m Build \x1b[32mpassed\x1b[0m in 2.4s\r\n",
    "\x1b[31m✗\x1b[0m Test \x1b[31mfailed\x1b[0m: 1/42\r\n\r\n",
    "abcdefghijklmnopqrstuvwxyz 0123456789\r\n",
    "Hello, 世界！你好，世界！\r\n",
    "한국어: 안녕하세요 세계! 日本語: こんにちは世界！\r\n",
    "  \u{e0b0} \u{e0b2} \u{f425} \u{f013} \u{e0a0} ← Nerd Font icons\r\n",
);

#[derive(Clone, Copy, PartialEq)]
struct Preview {
    width: f32,
    size: f32,
    padding: u32,
    scale: f32,
    colors: Colors,
}

impl Preview {
    fn background(&self) -> Color {
        let [r, g, b] = self.colors.background;
        Color::hex(u32::from_be_bytes([0, r, g, b]))
    }

    fn render(
        &self,
        stack: &[String],
        transcript: &str,
        selection: Option<Span>,
    ) -> Result<Bitmap, cpui_render::Error> {
        // Let the terminal wrap long listings. Keep enough rows for the
        // transcript and allow horizontal scrolling at very large sizes.
        let mut renderer = Renderer::offscreen_with(
            self.width.max(self.size * 18. + self.padding as f32 * 2.),
            self.size * (transcript.lines().count() as f32 * 2.5) + self.padding as f32 * 2.,
            self.scale,
            self.background(),
            &render::fonts(stack),
        )?;
        renderer.set_text_antialias(TextAntialias::System);
        let (w, h) = renderer.logical_size();
        let rect = Rect::new(0., 0., w, h);
        let layout = Layout::with_fonts(
            renderer.font_system(),
            self.scale,
            Font::mono(self.size),
            rect,
            // This scrollable bitmap is cropped to whole transcript rows;
            // there is no partial row to align in the offscreen buffer.
            TerminalLayout {
                padding: self.padding,
                alignment: Alignment::Top,
                ..Default::default()
            },
        );
        let screen = Screen::preview(layout.size, self.colors, transcript);
        let mut controls = Controls::default();
        controls.selection = selection;
        renderer.draw(|frame| layout.paint(frame, rect, &screen, true, false, &controls));
        let image = renderer.snapshot().expect("offscreen target");
        let rows_h = (f32::from(screen.cursor.row) + 1.) * layout.cell_height();
        let height =
            (((rows_h + 2. * layout.grid.y) * self.scale).round() as u32).min(image.height);
        let pixels = &image.pixels[..(image.width * height) as usize];
        let rgba: Vec<_> = pixels
            .iter()
            .flat_map(|p| {
                let [_, r, g, b] = p.to_be_bytes();
                [r, g, b, 255]
            })
            .collect();
        Ok(Bitmap::from_rgba(image.width, height, rgba).expect("one RGBA value per pixel"))
    }
}

/// Show all sixteen ANSI swatches plus a selection and text under a block cursor.
pub(super) fn color_preview(
    settings: &Settings,
    colors: Colors,
    width: f32,
    scale: f32,
) -> Result<Bitmap, cpui_render::Error> {
    const TRANSCRIPT: &str = concat!(
        "$ ls \x1b[34msrc/\x1b[0m \x1b[32mrun.sh\x1b[0m \x1b[31merr.txt\x1b[0m\r\n",
        "\x1b[40m  \x1b[41m  \x1b[42m  \x1b[43m  \x1b[44m  \x1b[45m  \x1b[46m  \x1b[47m  ",
        "\x1b[100m  \x1b[101m  \x1b[102m  \x1b[103m  \x1b[104m  \x1b[105m  \x1b[106m  \x1b[107m  \x1b[0m\r\n",
        "$ cat README.md\x1b[2 q\x08",
    );
    // Unlike the scrollable font picker, this sample fits the editor width.
    let padding = 8;
    let size = (settings.size as f32).min(((width - 2. * padding as f32) / 21.).max(8.));
    let spec = Preview {
        width,
        size,
        padding,
        scale,
        colors,
    };
    let selected = Span::between(Point { row: 0, col: 2 }, Point { row: 0, col: 4 });
    spec.render(&settings.font_list(), TRANSCRIPT, Some(selected))
}

pub enum Outcome {
    None,
    Cancel,
    Apply(Vec<String>),
}

#[derive(Clone, Copy, Hash)]
enum Row {
    Heading(&'static str),
    Family(&'static str),
}

pub struct FontPicker {
    query: String,
    selected: Vec<String>,
    installed: &'static [FontFamily],
    loading: Option<mpsc::Receiver<&'static [FontFamily]>>,
    rows: Vec<Row>,
    rendered: Option<(Preview, Result<Bitmap, cpui_render::Error>)>,
}

impl FontPicker {
    pub fn new(ui: &mut Ui<'_>, stack: Vec<String>) -> Self {
        ui.open_dialog(PICKER);
        let (tx, rx) = mpsc::channel();
        let wake = ui.waker();
        // CPUI caches the list, but its first scan can read many font files.
        std::thread::spawn(move || {
            if tx.send(cpui_render::installed_fonts()).is_ok() {
                wake.wake();
            }
        });
        let mut picker = Self {
            query: String::new(),
            selected: stack,
            installed: &[],
            loading: Some(rx),
            rows: Vec::new(),
            rendered: None,
        };
        picker.filter();
        picker
    }

    fn filter(&mut self) {
        self.rows.clear();
        let query = self.query.trim().to_lowercase();
        let matches = |name: &str| {
            if query.is_empty() {
                return true;
            }
            let name = name.to_lowercase();
            name.contains(&query)
                || matches!(query.as_str(), "nerd" | "nerd font" | "nerd fonts")
                    && name
                        .split_whitespace()
                        .any(|s| matches!(s, "nf" | "nfm" | "nfp"))
        };
        if matches(DEFAULT_FONT) {
            self.rows.push(Row::Heading("Built-in"));
            self.rows.push(Row::Family(DEFAULT_FONT));
        }
        // Show coding fonts first, but keep proportional faces for local scripts.
        for (mono, heading) in [(true, "Monospaced"), (false, "System")] {
            let mut first = true;
            for font in self.installed {
                if font.monospaced != mono
                    || font.name.eq_ignore_ascii_case(DEFAULT_FONT)
                    || !(matches(&font.name) || font.aliases.iter().any(|a| matches(a)))
                {
                    continue;
                }
                if first {
                    self.rows.push(Row::Heading(heading));
                    first = false;
                }
                self.rows.push(Row::Family(&font.name));
            }
        }
    }

    fn list(&mut self, ui: &mut Ui<'_>, t: &Tokens, item_h: f32) {
        if let Some(fonts) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.installed = fonts;
            self.loading = None;
            self.filter();
        }
        if kit::editors(ui, |ui| {
            ui.text_input(&mut self.query)
                .icon(Icon::Search)
                .placeholder(tr("Search fonts…"))
                .clearable()
                .autofocus()
                .w_fill()
                .changed()
        }) {
            self.filter();
        }
        ui.column()
            .fill()
            .bg(t.inset)
            .rounded(t.radius_ctrl)
            .border(1., t.line)
            .overflow_hidden()
            .children(|ui| {
                if self.loading.is_some() || self.rows.is_empty() {
                    let label = if self.loading.is_some() {
                        tr("Loading installed fonts…")
                    } else {
                        tr("No results")
                    };
                    ui.column().p(12.).children(|ui| {
                        ui.text(label).text_size(FS_CTRL).text_color(t.muted);
                    });
                    if self.rows.is_empty() {
                        return;
                    }
                }
                ui.list(self.rows.len())
                    .row_height(ITEM_H)
                    .fill()
                    .row_key(|i| self.rows[i])
                    .show(|ui, i| match self.rows[i] {
                        Row::Heading(label) => {
                            ui.row()
                                .w_fill()
                                .h(item_h)
                                .px(10.)
                                .items_center()
                                .children(|ui| {
                                    kit::group_title(ui, tr(label), t.muted);
                                });
                        }
                        Row::Family(name) => {
                            let used = self
                                .selected
                                .iter()
                                .position(|s| s.eq_ignore_ascii_case(name));
                            let (_, hit) =
                                kit::interactive_keyed(
                                    ui,
                                    name,
                                    Style::row().w_fill().h(item_h),
                                    |ui, over| {
                                        ui.row()
                                            .fill()
                                            .items_center()
                                            .px(10.)
                                            .gap(6.)
                                            .bg(if used.is_some() {
                                                t.selected
                                            } else if over {
                                                t.hover
                                            } else {
                                                CLEAR
                                            })
                                            .children(|ui| {
                                                ui.text(name)
                                                    .text_size(FS_BODY)
                                                    .w_fill()
                                                    .truncate()
                                                    .text_color(t.text);
                                                let icon = if used.is_some() {
                                                    Icon::Check
                                                } else {
                                                    Icon::Plus
                                                };
                                                ui.icon(icon).size(13.).text_color(
                                                    if used.is_some() { t.accent } else { t.muted },
                                                );
                                            });
                                    },
                                );
                            let tip = if used.is_some() {
                                tr("Remove from the font list")
                            } else {
                                tr("Add to the font list")
                            };
                            ui.tooltip(&hit, format_args!("{tip} · {name}"));
                            if hit.clicked() {
                                if let Some(index) = used {
                                    self.selected.remove(index);
                                } else if self.selected.len() < FONT_LIMIT {
                                    self.selected.push(name.to_owned());
                                } else {
                                    ui.toast(tr("Choose up to 16 fonts"));
                                    return;
                                }
                                self.rendered = None;
                                ui.request_repaint();
                            }
                        }
                    });
            });
    }

    fn chain(&mut self, ui: &mut Ui<'_>, t: &Tokens, item_h: f32) {
        let header_h = ui.theme().control_height;
        ui.row()
            .w_fill()
            .h(header_h)
            .items_center()
            .gap(10.)
            .children(|ui| {
                ui.text(tr("Font priority"))
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.text);
                ui.text(tr("Drag to set fallback order."))
                    .text_size(FS_LABEL)
                    .w_fill()
                    .text_color(t.muted);
            });
        ui.scroll()
            .fill()
            .p(4.)
            .bg(t.inset)
            .border(1., t.line)
            .rounded(t.radius_ctrl)
            .children(|ui| {
                if self.selected.is_empty() {
                    ui.column().p(8.).children(|ui| {
                        ui.text(tr("Select a font on the left"))
                            .text_size(FS_CTRL)
                            .text_color(t.muted);
                    });
                    return;
                }
                let primary = self.selected[0].as_ptr();
                let mut removed = None;
                let moved =
                    ui.reorderable(&mut self.selected, |family| family.as_ptr())
                        .w_fill()
                        .gap(3.)
                        .show(|ui, family, hit| {
                            ui.row()
                                .w_fill()
                                .h(item_h)
                                .items_center()
                                .gap(8.)
                                .px(8.)
                                .rounded(t.radius_opt)
                                .bg(if hit.hovered() { t.selected } else { t.well })
                                .children(|ui| {
                                    ui.icon(Icon::GripVertical).size(14.).text_color(t.muted);
                                    ui.text(family.as_str())
                                        .text_size(FS_BODY)
                                        .w_fill()
                                        .truncate()
                                        .text_color(t.text);
                                    if family.as_ptr() == primary {
                                        ui.text(tr("Primary"))
                                            .text_size(FS_LABEL)
                                            .text_color(t.muted);
                                    }
                                    let (_, remove) =
                                        kit::interactive_keyed(
                                            ui,
                                            family,
                                            Style::row().size(24., 24.).center(),
                                            |ui, over| {
                                                ui.icon(Icon::Close)
                                                    .size(12.)
                                                    .text_color(if over { t.bad } else { t.muted });
                                            },
                                        );
                                    ui.tooltip(&remove, tr("Remove from the font list"));
                                    if remove.clicked() {
                                        removed = Some(family.as_ptr());
                                    }
                                });
                        });
                if moved.is_some() || removed.is_some() {
                    if let Some(ptr) = removed {
                        self.selected.retain(|family| family.as_ptr() != ptr);
                    }
                    self.rendered = None;
                    ui.request_repaint();
                }
            });
    }

    fn preview(&mut self, ui: &mut Ui<'_>, settings: &Settings) {
        let skin = settings.skin;
        let size = settings.size as f32;
        let t = skin.tokens();
        ui.row()
            .w_fill()
            .pt(4.)
            .items_center()
            .gap(8.)
            .children(|ui| {
                ui.text(tr("Terminal preview"))
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.text);
                ui.text(format_args!("{size} px"))
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
            });
        let spec = Preview {
            width: (ui.available_width() - 2.).floor(),
            size,
            padding: settings.terminal_layout.padding,
            colors: settings.colors(),
            scale: ui.scale_factor(),
        };
        let refreshed =
            !self.selected.is_empty() && self.rendered.as_ref().is_none_or(|(key, _)| *key != spec);
        if refreshed {
            self.rendered = Some((spec, spec.render(&self.selected, SAMPLE, None)));
        }
        let (_, area) = ui
            .scroll()
            .both_axes()
            .fill()
            .bg(spec.background())
            .border(1., t.line)
            .rounded(t.radius_ctrl)
            .children_with_response(|ui| {
                if let Some((_, result)) = &self.rendered {
                    match result {
                        Ok(bitmap) => {
                            let (w, h) = bitmap.size();
                            ui.image(bitmap)
                                .size(w as f32 / spec.scale, h as f32 / spec.scale);
                        }
                        Err(_) => {
                            ui.text(tr("Cannot preview the selected fonts"))
                                .text_color(t.bad);
                        }
                    }
                }
            });
        if refreshed {
            // Match TTerm's scrollToBottom after each font selection or reorder.
            ui.scroll_to_end(&area);
            ui.set_scroll_offset_x(&area, 0.);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>, settings: &Settings) -> Outcome {
        let t = settings.skin.tokens();
        let width = (ui.window_size().0 - 56.).min(920.);
        let mut outcome = Outcome::None;
        let theme = Theme {
            surface: t.well,
            border: t.line_strong,
            ..ui.theme()
        };
        ui.with_theme(theme, |ui| {
            ui.sheet(PICKER)
                .title(tr("Font settings"))
                .size(width)
                .children(|ui| {
                    // CPUI grows list rows by the same amount as text inputs.
                    let header_h = ui.theme().control_height;
                    let item_h = ITEM_H + header_h - CTRL_H;
                    let rows = (ui.window_size().1 * 0.25 / item_h).floor().clamp(4., 7.);
                    let lists_h = header_h + 8. + item_h * rows + 2.;
                    ui.row().w_fill().h(lists_h).gap(16.).children(|ui| {
                        ui.column()
                            .fill()
                            .gap(8.)
                            .children(|ui| self.list(ui, &t, item_h));
                        ui.column()
                            .fill()
                            .gap(8.)
                            .children(|ui| self.chain(ui, &t, item_h));
                    });
                    ui.column()
                        .fill()
                        .gap(8.)
                        .children(|ui| self.preview(ui, settings));
                    ui.row().w_fill().items_center().gap(8.).children(|ui| {
                        let (_, link) =
                            kit::interactive(ui, Style::row().h(28.).items_center(), |ui, over| {
                                ui.text(tr("Get Nerd Fonts ↗"))
                                    .text_size(FS_CTRL)
                                    .text_color(if over { t.text } else { t.muted });
                            });
                        if link.clicked() {
                            kit::open_url(ui, "https://www.nerdfonts.com/font-downloads");
                        }
                        ui.spacer();
                        if kit::button(ui, &t, tr("Cancel"), ButtonKind::Ghost, 80., None, false) {
                            outcome = Outcome::Cancel;
                        }
                        let ready = !self.selected.is_empty()
                            && self.selected.len() <= FONT_LIMIT
                            && matches!(self.rendered, Some((_, Ok(_))));
                        if kit::button(ui, &t, tr("Apply"), ButtonKind::Primary, 88., None, !ready)
                        {
                            outcome = Outcome::Apply(std::mem::take(&mut self.selected));
                        }
                    });
                });
        });
        if ui.dialog_dismissed(PICKER) {
            return Outcome::Cancel;
        }
        if !matches!(outcome, Outcome::None) {
            ui.close_dialog(PICKER);
        }
        outcome
    }
}
