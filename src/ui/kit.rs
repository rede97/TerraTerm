// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm kit controls (`src/ui/kit/controls.css`, `src/styles.css`) as CPUI
//! containers. Every metric and color comes from `theme::Tokens`.
use super::theme::{
    BAR_H, COMPACT_W, CTRL_H, FS_BODY, FS_CAPTION, FS_CTRL, FS_LABEL, FS_MICRO, SETTINGS_CONTROL_H,
    SETTINGS_STEP_W, SETTINGS_SWITCH_H, SETTINGS_SWITCH_W, SETTINGS_VALUE_W, Tokens, WEIGHT_TITLE,
};
use cpui::{Color, Direction, IconName as Icon, Response, Sizing, Style, Ui};
use std::panic::Location;

/// Same glyph, baseline and type scale as the Android service line.
pub(super) fn namespace(ui: &mut Ui<'_>, t: &Tokens, service: &str) {
    ui.row().max_w(170.).items_center().gap(6.).children(|ui| {
        ui.icon(Icon::Layers).size(14.).text_color(t.muted);
        let label = ui
            .text(service)
            .font(super::pane::render::CHROME_MONO)
            .font_weight(cpui::FontWeight::NORMAL)
            .text_size(FS_LABEL)
            .line_height(16.)
            .truncate()
            .text_color(t.muted)
            .response();
        ui.tooltip(&label, service);
    });
}

pub fn logo(ui: &mut Ui<'_>, side: f32) {
    static LOGO: std::sync::LazyLock<cpui::Bitmap> = std::sync::LazyLock::new(|| {
        cpui::Bitmap::from_png(include_bytes!(concat!(env!("OUT_DIR"), "/about.png")))
            .expect("embedded TerraTerm icon")
    });
    ui.image(&LOGO).alt("TerraTerm").size(side, side);
}
pub const CLEAR: Color = Color {
    r: 0.,
    g: 0.,
    b: 0.,
    a: 0.,
};

pub const fn white(a: f32) -> Color {
    Color {
        r: 1.,
        g: 1.,
        b: 1.,
        a,
    }
}

/// Label and control share a row; the caller chooses which editors to theme.
#[track_caller]
pub fn field(
    ui: &mut Ui<'_>,
    t: &Tokens,
    label: &str,
    label_width: f32,
    font_size: f32,
    body: impl FnOnce(&mut Ui<'_>),
) {
    ui.row().w_fill().items_center().gap(8.).children(|ui| {
        ui.text(label)
            .w(label_width)
            .text_size(font_size)
            .text_color(t.muted);
        body(ui);
    });
}

pub fn notice(ui: &mut Ui<'_>, text: &str, color: Color) {
    ui.text(text).w_fill().text_size(FS_LABEL).text_color(color);
}

/// CPUI already colors the 1px field border on focus. Skip the additional
/// outer ring on editors, not on buttons that rely on it for keyboard focus.
pub fn editors<R>(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>) -> R) -> R {
    editors_on(ui, ui.theme().surface, body)
}

pub(super) fn editors_on<R>(
    ui: &mut Ui<'_>,
    surface: Color,
    body: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    let mut theme = ui.theme();
    theme.surface = surface;
    // Resolve translucent focus colors once, so a focused select opening
    // on the same edge cannot make it brighter than a text field.
    theme.accent = theme.surface.mix(theme.ring.alpha(1.), theme.ring.a);
    theme.ring = CLEAR;
    ui.with_theme(theme, body)
}

/// Enter advances from the profile name to the command, then submits.
pub(super) fn profile_fields(
    ui: &mut Ui<'_>,
    t: &Tokens,
    name: &mut String,
    command: &mut String,
    placeholder: &str,
    error: &mut String,
) -> bool {
    use crate::i18n::tr;

    editors(ui, |ui| {
        ui.text(tr("Profile name"))
            .text_size(FS_CTRL)
            .text_color(t.text);
        let name = ui.text_input(name).autofocus().w_fill().response();
        ui.text(tr("Command")).text_size(FS_CTRL).text_color(t.text);
        let command = ui
            .text_input(command)
            .mono()
            .placeholder(placeholder)
            .w_fill()
            .response();
        if name.changed() || command.changed() {
            error.clear();
        }
        if name.submitted() {
            ui.focus(&command);
        }
        command.submitted()
    })
}

/// A closed select uses only CPUI's outer ring for keyboard focus. Paint
/// that state on the same one-pixel edge used by open and editable fields.
pub fn select<V: PartialEq + Clone>(
    ui: &mut Ui<'_>,
    value: &mut V,
    options: &[(V, &str)],
    width: impl Into<Sizing>,
) -> bool {
    editors(ui, |ui| {
        ui.stack().w(width).children(|ui| {
            let hit = ui.select(value, options).w_fill().response();
            if hit.focused() {
                let theme = ui.theme();
                ui.column()
                    .absolute()
                    .inset(0.)
                    .rounded(theme.radius)
                    .border(1., theme.accent)
                    .children(|_| {});
            }
            hit.changed()
        })
    })
}

pub fn combobox<V: PartialEq + Clone, T: std::fmt::Display>(
    ui: &mut Ui<'_>,
    value: &mut V,
    options: &[(V, T)],
    placeholder: &str,
    width: impl Into<Sizing>,
) -> bool {
    let (changed, hit) = ui.column().w(width).children_with_response(|ui| {
        editors(ui, |ui| {
            ui.combobox(value, options)
                .placeholder(placeholder)
                .w_fill()
                .changed()
        })
    });
    // CPUI draws the indicator before it handles the option under the pointer.
    // Settle a moved highlight once, without waiting for the caret to blink.
    if hit.hovered()
        && let Some((x, y)) = ui.pointer()
        && !hit.rect().contains(x, y)
        && ui.local_mut(hit.id(), || None, |last| last.replace(y) != Some(y))
    {
        ui.request_repaint();
    }
    changed
}

// One NUL-terminated destination, never a command line or a list of arguments.
fn shell_open(wide: &[u16]) -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    // SAFETY: both callers supply a terminated string that outlives the call.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            windows_sys::w!("open"),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

/// Built-in links and validated HTTP(S) destinations only.
pub fn open_url(ui: &mut Ui<'_>, url: &str) {
    let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
    if !shell_open(&wide) {
        ui.toast(format_args!(
            "{}: {url}",
            crate::i18n::tr("Could not open link")
        ))
        .danger();
    }
}

// Do not run programs, installers, scripts or shortcuts printed in a terminal.
// For unfamiliar associations, show the file in Explorer instead.
fn open_document(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "log"
            | "csv"
            | "json"
            | "jsonl"
            | "yml"
            | "yaml"
            | "toml"
            | "ini"
            | "conf"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "rs"
            | "go"
            | "kt"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cs"
            | "ts"
            | "tsx"
            | "jsx"
            | "diff"
            | "patch"
            | "pdf"
            | "docx"
            | "xlsx"
            | "pptx"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "bmp"
            | "svg"
    )
}

pub(super) fn open_file(ui: &mut Ui<'_>, path: &std::path::Path) {
    use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
    use windows_sys::Win32::{
        Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
        UI::Shell::{ILCreateFromPathW, ILFree, PathIsNetworkPathW, SHOpenFolderAndSelectItems},
    };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: wide is terminated and the PIDL is freed exactly once after use.
    let ok = unsafe {
        if PathIsNetworkPathW(wide.as_ptr()) != 0 {
            false
        } else if let Ok(meta) = path.symlink_metadata() {
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && (meta.is_dir() || meta.is_file() && open_document(path))
            {
                shell_open(&wide)
            } else {
                let item = ILCreateFromPathW(wide.as_ptr());
                if item.is_null() {
                    false
                } else {
                    let result = SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
                    ILFree(item);
                    result >= 0
                }
            }
        } else {
            false
        }
    };
    if !ok {
        ui.toast(format_args!(
            "{}: {}",
            crate::i18n::tr("Could not open file or folder"),
            path.display()
        ))
        .danger();
    }
}

#[test]
fn terminal_paths_never_auto_execute_disguised_programs_or_shortcuts() {
    use std::path::Path;
    assert!(open_document(Path::new(r"C:\Work\README.MD")));
    for name in [
        "readme.txt.EXE",
        "run.cmd",
        "report.pdf.lnk",
        "review.url",
        "setup.msi",
        "file.ps1",
        "run.js",
    ] {
        assert!(!open_document(Path::new(name)), "{name}");
    }
}

/// Leaf controls have a single pointer target, declared last so glyphs, text
/// and canvases (including an absolutely positioned icon) cannot take a hit.
#[track_caller]
pub fn interactive<R>(
    ui: &mut Ui<'_>,
    style: Style,
    draw: impl FnOnce(&mut Ui<'_>, bool) -> R,
) -> (R, Response) {
    interactive_keyed(ui, "", style, draw)
}

#[track_caller]
pub fn interactive_keyed<R>(
    ui: &mut Ui<'_>,
    key: &str,
    mut style: Style,
    draw: impl FnOnce(&mut Ui<'_>, bool) -> R,
) -> (R, Response) {
    style.direction = Direction::Stack;
    ui.key((Location::caller(), key), |ui| {
        ui.stack().style(style).children(|ui| {
            let over = ui.local("hover", || false);
            let drawn = draw(ui, over);
            let (_, hit) = ui.key("hit", |ui| {
                let pressed = ui.theme().foreground.alpha(0.08);
                ui.column()
                    .absolute()
                    .inset(0.)
                    .active(|s| s.bg(pressed))
                    .children_with_response(|_| {})
            });
            hover(ui, over, &hit);
            (drawn, hit)
        })
    })
}

fn hover(ui: &mut Ui<'_>, over: bool, hit: &Response) {
    if over != hit.hovered() {
        ui.local_mut("hover", || false, |value| *value = hit.hovered());
        ui.request_repaint();
    }
}

pub fn shortcut_tip(ui: &mut Ui<'_>, hit: &Response, label: &str, shortcut: &str) {
    if shortcut.is_empty() {
        ui.tooltip(hit, label);
    } else {
        ui.tooltip(hit, format_args!("{label}  {shortcut}"));
    }
}

#[derive(Clone, Copy)]
pub enum IconButton {
    Chrome,
    Square(f32),
    Tool(bool),
    Remove,
    Search,
    Reset(f32),
}

#[track_caller]
fn icon_hit(
    ui: &mut Ui<'_>,
    t: &Tokens,
    icon: Icon,
    kind: IconButton,
    tip: &str,
    disabled: bool,
) -> Response {
    use IconButton::*;
    let (key, slot) = match kind {
        Chrome => (tip, Style::column().size(COMPACT_W, BAR_H)),
        Square(side) => (tip, Style::column().size(side, side)),
        Tool(_) => (tip, Style::column().size(26., 26.)),
        Remove => ("remove", Style::row().size(24., 26.)),
        Search => (tip, Style::row()),
        Reset(side) => ("", Style::row().size(side, side).center()),
    };
    let (_, hit) = interactive_keyed(ui, key, slot, |ui, over| {
        let over = over && !disabled;
        let (size, ink, fill) = match kind {
            Chrome => (
                15.,
                if over { t.accent } else { t.chrome_text },
                if over { t.chrome_hover } else { CLEAR },
            ),
            Square(_) => (
                12.,
                if over { t.text } else { t.muted },
                if over { t.hover } else { t.inset },
            ),
            Tool(true) => (15., t.accent, t.selected),
            Tool(false) if over => (15., t.text, t.chrome_hover),
            Tool(false) => (15., t.chrome_text, CLEAR),
            Remove => (
                13.,
                if over { t.bad } else { t.muted },
                if over { t.bad.alpha(0.14) } else { CLEAR },
            ),
            Search => (14., t.text, if over { t.selected } else { CLEAR }),
            Reset(_) => {
                ui.icon(icon)
                    .size(14.)
                    .text_color(if over { t.accent } else { t.muted });
                return;
            }
        };
        let face = ui.row().bg(fill);
        let face = match kind {
            Chrome => face.absolute().inset(0.).center(),
            Square(_) => {
                let face = face.absolute().inset(0.).center().rounded(t.radius_ctrl);
                if disabled {
                    face.opacity(0.45)
                } else {
                    face.border(1., if over { t.muted } else { t.line_strong })
                }
            }
            // The search hit area follows the padded glyph, not a fixed slot.
            Search => face.px(6.).py(2.).rounded(t.radius_ctrl),
            _ => face.fill().center().rounded(t.radius_ctrl),
        };
        face.children(|ui| {
            ui.icon(icon).size(size).text_color(ink);
        });
    });
    hit
}

/// Disabled controls retain their hit area and tooltip. Gate clicks at the caller.
#[track_caller]
pub fn icon_button(
    ui: &mut Ui<'_>,
    t: &Tokens,
    icon: Icon,
    kind: IconButton,
    tip: &str,
    disabled: bool,
) -> Response {
    let hit = icon_hit(ui, t, icon, kind, tip, disabled);
    if !tip.is_empty() {
        ui.tooltip(&hit, tip);
    }
    hit
}

/// `.chrome-icon-btn`: 30px, chrome text, chrome hover, accent while hovered.
#[track_caller]
pub fn chrome_button(ui: &mut Ui<'_>, t: &Tokens, icon: Icon, tip: &str, shortcut: &str) -> bool {
    let hit = icon_hit(ui, t, icon, IconButton::Chrome, tip, false);
    shortcut_tip(ui, &hit, tip, shortcut);
    hit.clicked()
}

/// `.stepper-btn` / `.fp-font-add`: a square icon button on an inset well.
#[track_caller]
pub fn square_button(
    ui: &mut Ui<'_>,
    t: &Tokens,
    icon: Icon,
    size: f32,
    tip: &str,
    disabled: bool,
) -> bool {
    let hit = icon_button(ui, t, icon, IconButton::Square(size), tip, disabled);
    !disabled && hit.clicked()
}

/// `.win-divider`: 1px × 14px hairline between the two chrome clusters.
pub fn divider(ui: &mut Ui<'_>, t: &Tokens) {
    ui.column().w(1.).h(14.).mx(4.).bg(t.line).children(|_| {});
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    /// `.tt-btn-primary`: accent fill, accent text.
    Primary,
    /// `.tt-btn-ghost`: muted text, hover fill.
    Ghost,
    /// `.tt-btn-danger`: red outline.
    Danger,
    /// `.tt-btn-danger-fill`: the tab-close red.
    DangerFill,
    /// `.tt-btn-link`: plain text, hover fill.
    Link,
}

impl ButtonKind {
    fn colors(self, t: &Tokens, over: bool) -> (Color, Option<Color>, Color) {
        match self {
            Self::Primary => {
                let fill = if over { t.accent } else { t.accent_fill };
                (fill, Some(fill), t.accent_text)
            }
            Self::Ghost => (
                if over { t.hover } else { CLEAR },
                None,
                if over { t.text } else { t.muted },
            ),
            Self::Danger => (
                if over { t.bad.alpha(0.14) } else { CLEAR },
                Some(t.bad.alpha(0.45)),
                t.bad,
            ),
            Self::DangerFill => {
                let fill = if over {
                    t.close_confirm.mix(white(1.), 0.08)
                } else {
                    t.close_confirm
                };
                (fill, None, white(1.))
            }
            Self::Link => (if over { t.hover } else { CLEAR }, None, t.text),
        }
    }
}

/// `.tt-btn` and its variants. `min_width` is the control column width
/// (148px in Settings, 88px in dialog footers); 0 fits the label.
pub fn button(
    ui: &mut Ui<'_>,
    t: &Tokens,
    label: &str,
    kind: ButtonKind,
    min_width: f32,
    icon: Option<Icon>,
    disabled: bool,
) -> bool {
    let width = if min_width > 0. {
        Style::column().min_w(min_width)
    } else {
        Style::column()
    };
    let (_, hit) = interactive_keyed(ui, label, width.h(CTRL_H), |ui, over| {
        let over = over && !disabled;
        let (background, border, foreground) = kind.colors(t, over);
        // The surface sits behind the content, which stays in flow so a
        // button without a fixed width is as wide as its label.
        let mut surface = ui
            .column()
            .absolute()
            .inset(0.)
            .rounded(t.radius_ctrl)
            .bg(background);
        if let Some(border) = border {
            surface = surface.border(1., border);
        }
        if disabled {
            surface = surface.opacity(0.45);
        }
        surface.children(|_| {});
        ui.row()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .gap(6.)
            .px(14.)
            .children(|ui| {
                if let Some(icon) = icon {
                    ui.icon(icon).size(14.).text_color(foreground);
                }
                if !label.is_empty() {
                    ui.text(label)
                        .text_size(FS_CTRL)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(foreground);
                }
            });
    });
    hit.clicked() && !disabled
}

/// Draw both actions without imposing a footer, focus policy or key bindings.
pub fn confirm_actions(
    ui: &mut Ui<'_>,
    t: &Tokens,
    cancel: &str,
    accept: &str,
    kind: ButtonKind,
    width: f32,
    disabled: bool,
) -> (bool, bool) {
    let cancel = button(ui, t, cancel, ButtonKind::Ghost, width, None, false);
    let accept = button(ui, t, accept, kind, width, None, disabled);
    (cancel, accept)
}

/// `.pal-kbd`: a key chip; `lit` is the selected-row variant.
pub fn kbd(ui: &mut Ui<'_>, t: &Tokens, text: &str, icon: Option<Icon>, lit: bool) {
    let (color, border, background) = if lit {
        (t.text.alpha(0.78), t.text.alpha(0.20), t.text.alpha(0.08))
    } else {
        (t.faint, t.text.alpha(0.14), t.text.alpha(0.06))
    };
    ui.row()
        .items_center()
        .gap(4.)
        .px(5.)
        .py(1.)
        .rounded(4.)
        .border(1., border)
        .bg(background)
        .children(|ui| {
            if !text.is_empty() {
                ui.text(text)
                    .mono()
                    .text_size(FS_CAPTION)
                    .letter_spacing(0.02)
                    .text_color(color);
            }
            if let Some(icon) = icon {
                ui.icon(icon).size(13.).text_color(color);
            }
        });
}

/// `.pal-badge` / `.tab-badge`: the index chip.
pub fn badge(ui: &mut Ui<'_>, t: &Tokens, text: &str, lit: bool) {
    ui.row()
        .min_w(20.)
        .h(18.)
        .px(5.)
        .items_center()
        .justify_center()
        .rounded(t.radius_ctrl)
        .bg(if lit {
            t.text.alpha(0.12)
        } else {
            t.switch_off
        })
        .children(|ui| {
            ui.text(text)
                .mono()
                .text_size(FS_CAPTION)
                .text_color(if lit { t.text } else { t.muted });
        });
}

/// `.pal-group` / `.section-title` / `.profile-section-title`: the uppercase
/// caption that heads a group.
pub fn group_title(ui: &mut Ui<'_>, text: &str, color: Color) {
    ui.text(text.to_uppercase())
        .text_size(FS_CAPTION)
        .font_weight(WEIGHT_TITLE)
        .letter_spacing(0.5)
        .text_color(color);
}

/// Opt into selection motion without turning on menu or editor feedback.
pub fn segmented<V: PartialEq>(
    ui: &mut Ui<'_>,
    t: &Tokens,
    value: &mut V,
    label: &str,
    fill: bool,
    items: impl FnOnce(&mut cpui::SegmentedUi<'_, '_, '_, V>),
) -> bool {
    let theme = cpui::Theme {
        muted: t.inset,
        surface: t.btn_solid,
        ..ui.theme()
            .with_motion_effect(cpui::MotionEffect::Feedback, true)
    };
    ui.with_theme(theme, |ui| {
        let segments = ui.segmented(value).aria_label(label);
        let segments = if fill { segments.w_fill() } else { segments };
        segments.children(items)
    })
}

pub fn transition(ui: &mut Ui<'_>, key: &str, on: bool) -> f32 {
    ui.animate_with(key, f32::from(on), cpui::Motion::new(ui.theme().motion))
}

/// A switch, 32×18 as winc draws it.
pub fn switch(ui: &mut Ui<'_>, t: &Tokens, on: &mut bool, key: &str) -> bool {
    let (w, h) = (SETTINGS_SWITCH_W, SETTINGS_SWITCH_H);
    let knob = h - 4.;
    let (_, hit) = interactive_keyed(ui, key, Style::column().size(w, h), |ui, _| {
        let progress = transition(ui, "switch", *on);
        let inset = (h - knob) / 2.;
        let left = inset + (w - h) * progress;
        let track = t.switch_off.mix(t.switch_on, progress);
        let border = t.switch_off_border.mix(t.switch_on_border, progress);
        let thumb = t.knob_off.mix(t.knob_on, progress);
        ui.column()
            .absolute()
            .inset(0.)
            .rounded(h)
            .bg(track)
            .border(1., border)
            .children(|ui| {
                ui.column()
                    .absolute()
                    .top(inset)
                    .left(left)
                    .size(knob, knob)
                    .rounded(knob)
                    .bg(thumb)
                    .children(|_| {});
            });
    });
    if hit.clicked() {
        *on = !*on;
        ui.request_repaint();
    }
    hit.clicked()
}

/// A numeric stepper, as winc draws it: two 28px buttons around a 36px
/// value, the buttons filling only while hovered and dimming at a limit.
pub fn stepper(
    ui: &mut Ui<'_>,
    t: &Tokens,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    key: &str,
) -> bool {
    let (min, max) = (*range.start(), *range.end());
    let mut changed = false;
    ui.row().items_center().children(|ui| {
        let (_, minus) = interactive_keyed(
            ui,
            key,
            Style::column().size(SETTINGS_STEP_W, SETTINGS_CONTROL_H),
            |ui, over| {
                let live = *value > min;
                ui.column()
                    .absolute()
                    .inset(0.)
                    .items_center()
                    .justify_center()
                    .rounded(t.radius_ctrl)
                    .bg(if over && live { t.hover } else { CLEAR })
                    .children(|ui| {
                        ui.icon(Icon::Minus).size(12.).text_color(if live {
                            t.muted
                        } else {
                            t.faint
                        });
                    });
            },
        );
        if minus.clicked() && *value > min {
            *value -= 1;
            changed = true;
        }
        ui.row()
            .w(SETTINGS_VALUE_W)
            .h(SETTINGS_CONTROL_H)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.text(value.to_string())
                    .text_size(FS_BODY)
                    .text_color(t.text);
            });
        let (_, plus) = interactive_keyed(
            ui,
            key,
            Style::column().size(SETTINGS_STEP_W, SETTINGS_CONTROL_H),
            |ui, over| {
                let live = *value < max;
                ui.column()
                    .absolute()
                    .inset(0.)
                    .items_center()
                    .justify_center()
                    .rounded(t.radius_ctrl)
                    .bg(if over && live { t.hover } else { CLEAR })
                    .children(|ui| {
                        ui.icon(Icon::Plus).size(12.).text_color(if live {
                            t.muted
                        } else {
                            t.faint
                        });
                    });
            },
        );
        if plus.clicked() && *value < max {
            *value += 1;
            changed = true;
        }
    });
    changed
}

/// A 1px `--tt-line` rule; CPUI borders are all-sided, so hairlines are drawn.
pub fn hairline(ui: &mut Ui<'_>, t: &Tokens) {
    ui.column().w_fill().h(1.).bg(t.line).children(|_| {});
}

/// `.settings-header` / `.cf-header`: a title row closed by a hairline.
pub fn dialog_header(ui: &mut Ui<'_>, t: &Tokens, title: &str, meta: Option<&str>) {
    ui.column().w_fill().children(|ui| {
        ui.row()
            .w_fill()
            .items_baseline()
            .justify_between()
            .gap(12.)
            .px(20.)
            .py(14.)
            .children(|ui| {
                ui.text(title)
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.text);
                if let Some(meta) = meta {
                    ui.text(meta).text_size(12.).text_color(t.muted);
                }
            });
        hairline(ui, t);
    });
}

/// `.cf-footer` / `.editor-footer`: right-aligned actions under a hairline.
pub fn dialog_footer(ui: &mut Ui<'_>, t: &Tokens, actions: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().children(|ui| {
        hairline(ui, t);
        ui.row()
            .w_fill()
            .items_center()
            .justify_end()
            .gap(8.)
            .px(20.)
            .py(12.)
            .children(actions);
    });
}

const BADGE_SIZES: [f32; 3] = [16., 18., 22.];
const RESIDENT_BLUE: Color = Color::hex(0x536d86);

// The earth passes in front of the sun, as in the app icon.
fn resident_sun(ui: &mut Ui<'_>, border: Color) {
    ui.column()
        .absolute()
        .left(-3.)
        .top(-2.)
        .size(7., 7.)
        .rounded(3.5)
        .bg(white(1.))
        .border(1., border)
        .children(|_| {});
}

fn badge_index(number: usize) -> usize {
    match number {
        0..=9 => 0,
        10..=99 => 1,
        _ => 2,
    }
}

pub fn tab_badge_size(number: usize) -> f32 {
    BADGE_SIZES[badge_index(number)]
}

fn ssh_badge(ui: &mut Ui<'_>, number: usize, fill: Color) {
    static HEX: std::sync::LazyLock<[cpui::Path; 3]> = std::sync::LazyLock::new(|| {
        BADGE_SIZES.map(|s| {
            let radius = s * 0.5;
            let half_height = s * 0.25 * 3_f32.sqrt();
            let top = radius - half_height;
            let bottom = radius + half_height;
            let mut path = cpui::Path::new();
            path.move_to(0., radius)
                .line_to(s * 0.25, top)
                .line_to(s * 0.75, top)
                .line_to(s, radius)
                .line_to(s * 0.75, bottom)
                .line_to(s * 0.25, bottom)
                .close();
            path
        })
    });
    let index = badge_index(number);
    let side = BADGE_SIZES[index];
    ui.canvas(side, side)
        .pointer_events_none()
        .paint(|p| p.fill_path(&HEX[index], cpui::FillRule::NonZero, fill));
}

/// Use the same live title and badge as the strip. Never inspect a host on hover.
pub(super) fn tab_summary(
    ui: &mut Ui<'_>,
    t: &Tokens,
    number: usize,
    tab: &super::Tab,
    closing: bool,
) {
    use super::pane::render::{CHROME_MONO, TAB_FONT};
    use crate::i18n::tr;

    ui.row().w_fill().gap(4.).items_start().children(|ui| {
        tab_badge(ui, t, number, tab, false);
        let title = ui
            .text(format_args!(
                "{}{}",
                crate::activity::Label(tab.pane.activity()),
                tab.label()
            ))
            .w_fill()
            .font(TAB_FONT)
            .text_size(FS_BODY)
            .font_weight(WEIGHT_TITLE)
            .text_color(t.text);
        if closing {
            // Keep the confirmation buttons reachable even for a very long OSC title.
            title.line_clamp(4).tooltip(tab.label());
        }
    });
    if let Some(peer) = tab.pane.shared() {
        if tab.remote_target().is_some() {
            ui.text(format_args!("{} · {}", tab.source_hint(), peer.status()))
                .w_fill()
                .text_size(FS_LABEL)
                .text_color(t.muted);
        } else {
            ui.text(tab.source_hint())
                .w_fill()
                .text_size(FS_LABEL)
                .text_color(t.muted);
        }
        if let Some((target, name, pid)) = peer.session() {
            if let Some(target) = target {
                ui.text(format_args!(
                    "{} · {}",
                    target.host.endpoint(),
                    target.service
                ))
                .w_fill()
                .font(CHROME_MONO)
                .text_size(FS_CAPTION)
                .text_color(t.muted);
            }
            ui.text(format_args!("{name} · PID\u{a0}{pid}"))
                .w_fill()
                .font(CHROME_MONO)
                .text_size(FS_CAPTION)
                .text_color(t.muted);
        }
    } else if let Some(client) = tab.pane.ssh() {
        ui.text(format_args!(
            "{} · {}",
            tr("Temporary · russh"),
            client.endpoint
        ))
        .w_fill()
        .text_size(FS_LABEL)
        .text_color(t.muted);
    } else {
        let kind = if tab.resident {
            tr("Persistent session")
        } else {
            tr("Unmarked session")
        };
        ui.text(format_args!("{} · {kind}", tab.source_hint()))
            .w_fill()
            .text_size(FS_LABEL)
            .text_color(t.muted);
        ui.text(format_args!(
            "{} · PID\u{a0}{}",
            tab.mark.name, tab.mark.pid
        ))
        .w_fill()
        .font(CHROME_MONO)
        .text_size(FS_CAPTION)
        .text_color(t.muted);
    }
}

pub(super) fn tab_badge(ui: &mut Ui<'_>, t: &Tokens, number: usize, tab: &super::Tab, over: bool) {
    let side = tab_badge_size(number);
    let resident = tab.resident;
    let embedded = tab.embedded();
    let remote = tab.remote_target().is_some();
    let colored = embedded || remote || resident;
    ui.stack().size(side, side).mr(4.).children(|ui| {
        if resident {
            resident_sun(ui, t.line_strong);
        }
        let mut bg = if embedded || remote {
            Color::hex(0x326b72)
        } else if resident {
            RESIDENT_BLUE
        } else {
            t.text.alpha(0.08)
        };
        if over {
            bg = bg.mix(if colored { white(1.) } else { t.text }, 0.18);
        }
        if embedded {
            ssh_badge(ui, number, bg);
        }
        ui.row()
            .size(side, side)
            .center()
            .rounded(if resident || remote { side / 2. } else { 3. })
            .bg(if embedded { CLEAR } else { bg })
            .children(|ui| {
                ui.text(number)
                    .text_size(FS_MICRO)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(if colored {
                        white(1.)
                    } else if over {
                        t.text
                    } else {
                        t.chrome_muted
                    });
            });
    });
}
