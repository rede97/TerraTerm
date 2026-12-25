// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm font picker (`.font-picker`): search, built-in and system lists, a
//! draggable fallback chain and a live terminal preview.
use crate::i18n::tr;
use crate::ui::{
    kit::{self, ButtonKind, CLEAR},
    pane::render,
    theme::{FS_BODY, FS_CTRL, FS_LABEL, Skin, Tokens, WEIGHT_TITLE},
};
use cpui::{App, Bitmap, Color, Context, IconName as Icon, Offscreen, Response, Style, Theme, Ui};

/// The fonts TTerm ships with (`BUILTIN_FONTS`).
const BUILTIN: &[&str] = &[
    "JetBrains Mono",
    "Fira Mono",
    "Cascadia Mono",
    "Source Code Pro",
    "IBM Plex Mono",
    "Roboto Mono",
    "Ubuntu Mono",
    "Martian Mono Variable",
];

const NERDFONT_URL: &str = "https://www.nerdfonts.com/";

const PICKER: &str = "terminal-fonts";
const ITEM_H: f32 = 32.;

// Keep both scripts near the start, including at the largest terminal size.
type Line = &'static [(&'static str, usize)];
const PREVIEW: &[Line] = &[
    &[("user@host", 2), (":", 7), ("~/src", 12), ("$ ls", 7)],
    &[("Hello, 世界！", 7)],
    &[("终端字体预览  Aa", 7)],
    &[("0O 1Il | {} [] <> != =>", 7)],
    &[("0123456789  .,:;?!", 7)],
    &[("README.md   ", 7), ("src/", 12)],
    &[("✓ ", 2), ("Build passed ", 7), ("2.4s", 3)],
    &[("✗ ", 9), ("Test failed ", 7), ("1/42", 9)],
    &[("日本語  한국어", 7)],
    &[("\u{e0b0} \u{e0b2} \u{f07b}  Nerd Fonts", 6)],
];

#[derive(Clone, Copy, PartialEq)]
struct Preview {
    size: f32,
    scale: f32,
    skin: Skin,
}

impl Preview {
    fn line_height(self) -> f32 {
        (self.size * 1.4).ceil()
    }

    fn dimensions(self) -> (f32, f32) {
        // Size the bitmap to the sample, not the window: resizing the sheet
        // should not re-load a stack of fonts or stretch a cached image.
        (
            self.size * 17. + 24.,
            self.line_height() * PREVIEW.len() as f32 + 20.,
        )
    }

    fn background(self) -> Color {
        let [r, g, b] = self.skin.terminal().bg;
        Color::hex(u32::from_be_bytes([0, r, g, b]))
    }

    fn render(mut self, stack: &[String]) -> Option<Bitmap> {
        let (width, height) = self.dimensions();
        let mut target =
            Offscreen::with_fonts(width, height, self.scale, &render::fonts(stack)).ok()?;
        Context::new(Theme::dark()).frame(&mut target, &mut self);
        let snapshot = target.snapshot();
        let rgba: Vec<u8> = snapshot
            .pixels
            .iter()
            .flat_map(|pixel| {
                let [a, r, g, b] = pixel.to_be_bytes();
                [r, g, b, a]
            })
            .collect();
        Bitmap::from_rgba(snapshot.width, snapshot.height, rgba)
    }
}

impl App for Preview {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let palette = self.skin.terminal().palette;
        ui.column()
            .fill()
            .bg(self.background())
            .px(12.)
            .py(10.)
            .children(|ui| {
                for line in PREVIEW {
                    ui.row()
                        .h(self.line_height())
                        .items_center()
                        .children(|ui| {
                            for &(text, index) in *line {
                                let [r, g, b] = palette[index];
                                ui.text(text)
                                    .mono()
                                    .text_size(self.size)
                                    .text_color(Color::hex(u32::from_be_bytes([0, r, g, b])));
                            }
                        });
                }
            });
    }
}

pub enum Outcome {
    None,
    Cancel,
    Apply(Vec<String>),
}

#[derive(Clone, Copy, Hash)]
enum Row {
    Builtin,
    System,
    Family(usize),
}

pub struct FontPicker {
    query: String,
    selected: Vec<String>,
    families: Vec<String>,
    rows: Vec<Row>,
    /// `None` previews the entire fallback chain.
    preview: Option<usize>,
    rendered: Option<(Preview, Bitmap)>,
}

impl FontPicker {
    pub fn new(ui: &mut Ui<'_>, stack: Vec<String>) -> Self {
        ui.open_dialog(PICKER);
        let mut families = system_fonts();
        families.splice(..0, BUILTIN.iter().map(|name| (*name).to_owned()));
        let mut picker = Self {
            query: String::new(),
            selected: stack,
            families,
            rows: Vec::new(),
            preview: None,
            rendered: None,
        };
        picker.filter();
        picker
    }

    fn filter(&mut self) {
        self.rows.clear();
        let query = self.query.trim().to_lowercase();
        let mut section = None;
        for (index, name) in self.families.iter().enumerate() {
            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                continue;
            }
            let builtin = index < BUILTIN.len();
            if section != Some(builtin) {
                self.rows
                    .push(if builtin { Row::Builtin } else { Row::System });
                section = Some(builtin);
            }
            self.rows.push(Row::Family(index));
        }
    }

    fn font_item(
        ui: &mut Ui<'_>,
        t: &Tokens,
        family: &str,
        in_use: bool,
        previewed: bool,
    ) -> (Response, Response) {
        let (add, hit) =
            kit::compound_keyed(ui, family, Style::row().w_fill().h(ITEM_H), |ui, over| {
                ui.row()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .px(9.)
                    .gap(6.)
                    .bg(if previewed {
                        t.selected
                    } else if over {
                        t.hover
                    } else {
                        CLEAR
                    })
                    .children(|ui| {
                        ui.text(family)
                            .text_size(FS_BODY)
                            .w_fill()
                            .truncate()
                            .text_color(t.text);
                        let (_, add) = kit::interactive_keyed(
                            ui,
                            family,
                            Style::row().size(24., 24.),
                            |ui, hot| {
                                ui.row()
                                    .fill()
                                    .items_center()
                                    .justify_center()
                                    .rounded(t.radius_opt)
                                    .bg(if hot { t.hover } else { CLEAR })
                                    .children(|ui| {
                                        ui.icon(if in_use { Icon::Check } else { Icon::Plus })
                                            .size(13.)
                                            .text_color(if in_use {
                                                t.accent
                                            } else if hot || over {
                                                t.text
                                            } else {
                                                t.muted
                                            });
                                    });
                            },
                        );
                        ui.tooltip(
                            &add,
                            if in_use {
                                tr("从字体列表移除")
                            } else {
                                tr("添加到字体列表")
                            },
                        );
                        add
                    })
            });
        ui.tooltip(&hit, family);
        (hit, add)
    }

    fn list(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        if ui
            .text_input(&mut self.query)
            .icon(Icon::Search)
            .placeholder(tr("搜索字体…"))
            .clearable()
            .autofocus()
            .w_fill()
            .changed()
        {
            self.filter();
        }
        ui.column()
            .fill()
            .bg(t.inset)
            .rounded(t.radius_ctrl)
            .border(1., t.line)
            .overflow_hidden()
            .children(|ui| {
                if self.rows.is_empty() {
                    ui.column().p(12.).children(|ui| {
                        ui.text(tr("无结果")).text_size(FS_CTRL).text_color(t.muted);
                    });
                    return;
                }
                ui.list(self.rows.len())
                    .row_height(ITEM_H)
                    .fill()
                    .row_key(|index| self.rows[index])
                    .show(|ui, row| {
                        let Row::Family(index) = self.rows[row] else {
                            ui.row()
                                .w_fill()
                                .h(ITEM_H)
                                .px(9.)
                                .items_center()
                                .children(|ui| {
                                    let builtin = matches!(self.rows[row], Row::Builtin);
                                    let title = if builtin { tr("内置") } else { tr("系统") };
                                    let count = if builtin {
                                        BUILTIN.len()
                                    } else {
                                        self.families.len() - BUILTIN.len()
                                    };
                                    ui.text(format_args!("{title}  ·  {count}"))
                                        .text_size(FS_LABEL)
                                        .font_weight(WEIGHT_TITLE)
                                        .text_color(t.muted);
                                });
                            return;
                        };
                        let name = &self.families[index];
                        let used = self
                            .selected
                            .iter()
                            .position(|s| s.eq_ignore_ascii_case(name));
                        let previewed = self.preview == Some(index);
                        let (hit, add) = Self::font_item(ui, t, name, used.is_some(), previewed);
                        if add.clicked() {
                            if let Some(pos) = used {
                                self.selected.remove(pos);
                            } else {
                                self.selected.push(name.clone());
                            }
                            self.preview = None;
                            self.rendered = None;
                        } else if hit.clicked() {
                            self.preview = (!previewed).then_some(index);
                            self.rendered = None;
                        }
                    });
            });
    }

    fn chain(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        ui.text(tr("字体回退链"))
            .text_size(FS_BODY)
            .font_weight(WEIGHT_TITLE)
            .text_color(t.text);
        ui.scroll()
            .fill()
            .p(4.)
            .bg(t.inset)
            .border(1., t.line)
            .rounded(t.radius_ctrl)
            .children(|ui| {
                if self.selected.is_empty() {
                    ui.column().p(8.).children(|ui| {
                        ui.text(tr("从字体列表添加字体。"))
                            .text_size(FS_CTRL)
                            .text_color(t.muted);
                    });
                    return;
                }
                let mut removed = None;
                // A name's backing string is never edited, only moved between slots.
                let moved = ui
                    .reorderable(&mut self.selected, |family| family.as_ptr())
                    .w_fill()
                    .gap(3.)
                    .show(|ui, family, hit| {
                        ui.row()
                            .w_fill()
                            .h(ITEM_H)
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
                                let (_, remove) = kit::interactive_keyed(
                                    ui,
                                    family,
                                    Style::row().size(24., 24.).items_center().justify_center(),
                                    |ui, over| {
                                        ui.icon(Icon::Close).size(12.).text_color(if over {
                                            t.bad
                                        } else {
                                            t.muted
                                        });
                                    },
                                );
                                ui.tooltip(&remove, tr("从字体列表移除"));
                                if remove.clicked() {
                                    removed = Some(family.clone());
                                }
                            });
                    });
                if moved.is_some() || removed.is_some() {
                    if let Some(name) = removed {
                        self.selected.retain(|family| family != &name);
                    }
                    self.preview = None;
                    self.rendered = None;
                }
            });
    }

    fn preview(&mut self, ui: &mut Ui<'_>, skin: Skin, size: f32) {
        let t = skin.tokens();
        ui.row().w_fill().gap(8.).items_center().children(|ui| {
            ui.text(tr("预览"))
                .text_size(FS_BODY)
                .font_weight(WEIGHT_TITLE)
                .text_color(t.text);
            if let Some(index) = self.preview {
                ui.text(&self.families[index])
                    .w_fill()
                    .truncate()
                    .text_size(FS_CTRL)
                    .text_color(t.muted);
            }
        });
        let spec = Preview {
            size,
            skin,
            scale: ui.scale_factor(),
        };
        if self.rendered.as_ref().is_none_or(|(key, _)| *key != spec) {
            let stack = match self.preview {
                Some(index) => std::slice::from_ref(&self.families[index]),
                None => self.selected.as_slice(),
            };
            self.rendered = spec.render(stack).map(|bitmap| (spec, bitmap));
        }
        ui.scroll()
            .fill()
            .bg(spec.background())
            .border(1., t.line)
            .rounded(t.radius_ctrl)
            .children(|ui| {
                if let Some((_, bitmap)) = &self.rendered {
                    let (width, height) = spec.dimensions();
                    ui.scroll().flex_row().w_fill().h(height).children(|ui| {
                        ui.image(bitmap).size(width, height);
                    });
                }
            });
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>, skin: Skin, size: f32) -> Outcome {
        let t = skin.tokens();
        let width = (ui.window_size().0 - 56.).min(920.);
        let mut outcome = Outcome::None;
        let theme = Theme {
            surface: t.well,
            border: t.line_strong,
            ..ui.theme()
        };
        ui.with_theme(theme, |ui| {
            ui.sheet(PICKER)
                .title(tr("字体设置"))
                .size(width)
                .children(|ui| {
                    ui.row().fill().gap(18.).children(|ui| {
                        ui.column()
                            .w((width * 0.39).round())
                            .h_fill()
                            .gap(10.)
                            .children(|ui| {
                                self.list(ui, &t);
                            });
                        ui.column().fill().gap(8.).children(|ui| {
                            self.chain(ui, &t);
                            self.preview(ui, skin, size);
                        });
                    });
                    ui.row().w_fill().items_center().gap(8.).children(|ui| {
                        let (_, link) = kit::interactive(ui, Style::row(), |ui, over| {
                            ui.text(tr("安装更多 Nerd Fonts →"))
                                .text_size(FS_CTRL)
                                .text_color(if over { t.text } else { t.muted });
                        });
                        if link.clicked() {
                            kit::open_url(ui, NERDFONT_URL);
                        }
                        ui.spacer();
                        if kit::button(ui, &t, tr("取消"), ButtonKind::Ghost, 80., None, false) {
                            outcome = Outcome::Cancel;
                        }
                        if kit::button(
                            ui,
                            &t,
                            tr("应用"),
                            ButtonKind::Primary,
                            88.,
                            None,
                            self.selected.is_empty(),
                        ) {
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

/// The installed families, without the built-ins the picker already lists.
fn system_fonts() -> Vec<String> {
    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::Graphics::Gdi::{EnumFontFamiliesExW, GetDC, LOGFONTW, ReleaseDC};

    unsafe extern "system" fn collect(
        font: *const LOGFONTW,
        _metric: *const windows_sys::Win32::Graphics::Gdi::TEXTMETRICW,
        _kind: u32,
        data: LPARAM,
    ) -> i32 {
        // SAFETY: the callback receives a valid LOGFONTW for the duration of
        // the call, and `data` is the Vec we passed below.
        unsafe {
            let names = &mut *(data as *mut Vec<String>);
            let face = &(*font).lfFaceName;
            let len = face
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(face.len());
            let name = String::from_utf16_lossy(&face[..len]);
            if !name.is_empty() && !name.starts_with('@') {
                names.push(name);
            }
        }
        1
    }

    let mut names: Vec<String> = Vec::new();
    // SAFETY: a screen DC enumerates the installed families; the callback only
    // reads the face name and appends it to the Vec behind `data`.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        if !dc.is_null() {
            let font = LOGFONTW {
                lfCharSet: 1, // DEFAULT_CHARSET
                ..Default::default()
            };
            EnumFontFamiliesExW(
                dc,
                &font,
                Some(collect),
                &mut names as *mut Vec<String> as LPARAM,
                0,
            );
            ReleaseDC(std::ptr::null_mut(), dc);
        }
    }
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names.retain(|name| !BUILTIN.iter().any(|s| s.eq_ignore_ascii_case(name)));
    names
}
