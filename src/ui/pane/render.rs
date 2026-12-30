// Adapted from Winc v0.1.970 (b16b828), crates/winc-app/src/view/terminal/grid.rs.
// Copyright 2026 Chenyme and DEEIX AI. Apache-2.0, see ../../../NOTICE and ../../../LICENSE-Apache-2.0.
// ConView's CPUI canvas, adapted for TerraTerm's pane layout.
mod shapes;

use super::controls::{Bar, Controls};
use crate::{
    pages::OVERLINE,
    settings::{Alignment, DEFAULT_FONT, ImeMode, Settings, TerminalLayout},
    terminal::{LineLayout, Screen},
    text::{self, Point},
    ui::theme::WEIGHT_UI,
};
use cpui::{
    CellSpan, Color, Font, FontKind, FontSet, FontSpec, FontStack, FontWeight, FontWeights, Frame,
    Rect, Ui,
};
use std::path::Path;
use winc_pty::protocol::{Attrs, Color as Ansi, CursorShape, Modes, Size, Style, Theme, Underline};
use winc_pty::width::cells;

/// TTerm `--tt-mono`: the chrome's monospaced face (tabs, palette rows, the
/// profile flyout). `fonts` adds it as the first custom stack.
pub const CHROME_MONO: FontKind = FontKind::Custom(0);
pub const TAB_FONT: FontKind = FontKind::Custom(1);

const JETBRAINS_MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono.ttf");

// cpui-render 0.4.3 resolves the first 16 entries of each list.
pub const FONT_LIMIT: usize = 16;

pub fn fonts(names: &[String]) -> FontSet {
    let mut set = FontSet::default();
    set.add(FontStack::monospaced(vec![FontSpec::Bytes(JETBRAINS_MONO)]));
    set.ui = vec![
        FontSpec::Name("Inter".into()),
        FontSpec::Generic(cpui::GenericFamily::SystemUi),
    ];
    set.weights = FontWeights::uniform(WEIGHT_UI);
    set.weights.mono = FontWeight::NORMAL;
    set.mono = names
        .iter()
        .take(FONT_LIMIT)
        .map(|name| {
            if name.eq_ignore_ascii_case(DEFAULT_FONT) {
                FontSpec::Bytes(JETBRAINS_MONO)
            } else if Path::new(name).is_absolute() {
                FontSpec::Path(name.into())
            } else {
                FontSpec::Name(name.clone())
            }
        })
        .collect();
    // Keep proportional UI text, then try the terminal fonts for private-use
    // symbols. Do not change the fallback order of unrelated UI controls.
    let title = set
        .ui
        .iter()
        .chain(&set.mono)
        .take(FONT_LIMIT)
        .cloned()
        .collect();
    set.add(FontStack::proportional(title));
    // Leave cjk_language unset: glyph forms follow the user's system language,
    // independently of the language chosen for TerraTerm's menus.
    set
}

/// CPUI windows share a FontSystem. Only Renderer exposes set_fonts in 0.4.3;
/// attach a tiny offscreen renderer to that cache rather than rebuilding windows.
pub fn apply_fonts(system: &cpui::FontSystem, names: &[String]) -> Result<(), cpui_render::Error> {
    let mut renderer = cpui_render::Renderer::offscreen(1., 1., 1., Color::hex(0))?;
    renderer.set_font_system(system.clone());
    renderer.set_fonts(&fonts(names))
}

fn ink([r, g, b]: [u8; 3]) -> Color {
    Color::hex(u32::from_be_bytes([0, r, g, b]))
}
pub(super) fn background(frame: &mut Frame<'_>, rect: Rect, screen: &Screen) {
    let theme = &screen.theme;
    let bg = if screen.modes.has(Modes::REVERSE) {
        theme.fg
    } else {
        theme.bg
    };
    frame.rect(rect, ink(bg));
}

fn resolve(theme: &Theme, value: Ansi, default: Color) -> Color {
    match value {
        Ansi::Default => default,
        Ansi::Indexed(i) => ink(theme.color(i)),
        Ansi::Rgb(r, g, b) => ink([r, g, b]),
    }
}

fn paper_color(theme: &Theme, style: Style, fg: Color, bg: Color) -> Color {
    if style.attrs.has(Attrs::INVERSE) {
        resolve(theme, style.fg, fg)
    } else {
        resolve(theme, style.bg, bg)
    }
}

fn columns(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        cells(text).map(|(_, width)| width).sum()
    }
}

// Some TUIs hide the hardware cursor and draw an inverse-video cell instead.
// Merge adjacent inverse runs across style changes. Prefer a unique short
// run (including a CJK caret); otherwise choose the nearest inverse cell in
// reading order. Winc's run offsets are columns, not UTF-8 byte offsets.
fn inverse_caret(screen: &Screen, rows: u16) -> Option<(usize, usize)> {
    let hardware = usize::from(screen.cursor.row) * 10_000 + usize::from(screen.cursor.col);
    let mut nearest = None;
    let mut distance = usize::MAX;
    let mut short = None;
    let mut unique = true;
    for row in 0..usize::from(rows) {
        let line = screen.line(row + screen.leading);
        let mut runs = line.runs.iter().peekable();
        while let Some(run) = runs.next() {
            if !run.style.attrs.has(Attrs::INVERSE) {
                continue;
            }
            let start = usize::from(run.start);
            while runs
                .next_if(|r| r.style.attrs.has(Attrs::INVERSE))
                .is_some()
            {}
            let end = runs.peek().map_or_else(
                || {
                    screen
                        .prepared(row + screen.leading)
                        .map_or_else(|| columns(&line.text), |slot| slot.layout.columns)
                },
                |next| usize::from(next.start),
            );
            if end <= start {
                continue;
            }
            if end - start <= 2 {
                unique &= short.replace((start, row)).is_none();
            }
            let base = row * 10_000;
            let col = hardware.saturating_sub(base).clamp(start, end - 1);
            let d = (base + col).abs_diff(hardware);
            if d < distance {
                distance = d;
                nearest = Some((col, row));
            }
        }
    }
    if unique { short.or(nearest) } else { nearest }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Layout {
    pub size: Size,
    pub viewport: Rect,
    // Local to the pane. Rendering, hit testing and IME share this origin.
    pub grid: Rect,
    extra: f32,
    font: Font,
    // Equal metrics do not imply equal glyphs, especially for fallback changes.
    font_revision: u64,
    scale: f32,
    width: f32,
    height: f32,
    baseline: f32,
    strike: f32,
}

// CPUI calls paint once per rectangular damage region. Its bounds aren't
// exposed, but intersections with successive grid bands are contiguous.
// Probe halves rather than walking all rows for each small repair. Probe
// the actual edge bands too: CPUI rounds fractional edges out to pixels.
fn damaged_bands(
    frame: &Frame<'_>,
    clip: Rect,
    count: usize,
    band: impl Fn(usize, usize) -> Rect,
) -> std::ops::Range<usize> {
    if count == 0 || !frame.damaged(clip) {
        return 0..0;
    }
    let hits = |i| frame.damaged(band(i, 1).intersect(clip));
    let mut first = 0;
    let mut end = count;
    if !hits(0) {
        let mut hi = count;
        while first < hi {
            let mid = (first + hi) / 2;
            if frame.damaged(band(0, mid + 1).intersect(clip)) {
                hi = mid;
            } else {
                first = mid + 1;
            }
        }
        if first > 0 && hits(first - 1) {
            first -= 1;
        }
        if first < count && !hits(first) {
            first += 1;
        }
    }
    if !hits(count - 1) {
        let mut lo = first;
        while lo < end {
            let mid = (lo + end) / 2;
            if frame.damaged(band(mid, count - mid).intersect(clip)) {
                lo = mid + 1;
            } else {
                end = mid;
            }
        }
    }
    first..end
}

// Both edges have already been padded. Borrow at most 10% of a row from
// the unanchored edge, in whole device pixels, without clipping any cells.
fn fit_rows(inner_h: f32, cell_h: f32, pad: f32) -> u16 {
    let flex = pad.min((cell_h / 10.).floor());
    (((inner_h + flex) / cell_h) as u16).clamp(2, 300)
}

impl Layout {
    pub fn new(ui: &Ui<'_>, viewport: Rect, settings: &Settings) -> Self {
        Self::with_fonts(
            ui.font_system(),
            ui.scale_factor(),
            Font::mono(settings.size as f32),
            viewport,
            settings.terminal_layout,
        )
    }

    pub fn with_fonts(
        system: &cpui::FontSystem,
        scale: f32,
        font: Font,
        viewport: Rect,
        options: TerminalLayout,
    ) -> Self {
        let metrics = system.metrics(font).on_pixel_grid(scale);
        let width = metrics.cell;
        let content = metrics.ascent + metrics.descent;
        let cell_w = (width * scale).round();
        let cell_h = (content.max(font.size * 1.2) * scale).ceil();
        let height = cell_h / scale;
        let baseline = ((metrics.ascent + (height - content) * 0.5) * scale).round() / scale;

        // Fit whole cells in device pixels. Only the origin changes when the
        // spare space moves to the other edge; the PTY must not be resized.
        let pad = (options.padding as f32 * scale).round();
        let inner_w = (viewport.w * scale).round() - pad * 2.;
        let inner_h = (viewport.h * scale).round() - pad * 2.;
        let cols = ((inner_w / cell_w) as u16).clamp(2, 500);
        let rows = fit_rows(inner_h, cell_h, pad);
        let w = cell_w * f32::from(cols);
        let h = cell_h * f32::from(rows);
        let y = match options.alignment {
            Alignment::Top => pad,
            Alignment::Bottom => (pad + inner_h - h).max(0.),
        };
        Self {
            size: Size {
                cols,
                rows,
                width: w as u16,
                height: h as u16,
            },
            viewport,
            grid: Rect::new(pad / scale, y / scale, w / scale, h / scale),
            extra: if options.partial_history && y > pad && y - pad < cell_h {
                (y - pad) / scale
            } else {
                0.
            },
            font,
            font_revision: system.revision(),
            scale,
            width,
            height,
            baseline,
            strike: baseline - metrics.x_height / 2.,
        }
    }

    // History can extend the view above the grid, never move the grid itself.
    pub(super) fn for_screen(mut self, screen: &mut Screen) -> Self {
        if self.extra > 0. && screen.offset == 0 && screen.top() == screen.range().start {
            self.extra = 0.;
        }
        screen.set_slack(f64::from(self.extra) / f64::from(self.height));
        self
    }

    pub(super) fn view(&self) -> Rect {
        let mut view = self.grid;
        view.y -= self.extra;
        view.h += self.extra;
        view
    }

    pub fn cell_width(&self) -> f32 {
        self.width
    }

    /// The row includes styled blanks but not trailing default spaces.
    /// A hardware cursor can sit beyond the text. Allow one extra cell for
    /// glyph overhang; the pane clips both the painting and the damage.
    pub(super) fn row_extent(&self, screen: &Screen, row: usize) -> f32 {
        let index = row + screen.leading;
        let cursor = screen.cursor.visible && row == usize::from(screen.cursor.row);
        let mut end = match screen.prepared(index) {
            Some(slot) if cursor => slot.right.max(slot.layout.columns),
            Some(slot) => slot.right,
            None => columns(&screen.line(index).text),
        };
        if cursor {
            end = end.max(usize::from(screen.cursor.col) + 1);
        }
        (self.grid.x + (end + 1) as f32 * self.width).min(self.viewport.w)
    }

    fn row_origin(&self, screen: &Screen) -> f32 {
        let cut = (screen.clipped as f32 * self.height * self.scale).round() / self.scale;
        self.grid.y - cut - screen.leading as f32 * self.height
    }

    pub fn cell_at(&self, screen: &Screen, x: f32, y: f32) -> (u16, u16) {
        let (col, _) = self.hit(x, y);
        let row = ((y - self.row_origin(screen)) / self.height) as u16;
        (col, row.min(screen.visible_rows() as u16 - 1))
    }

    pub fn point(&self, screen: &Screen, x: f32, y: f32) -> Point {
        let (col, row) = self.cell_at(screen, x, y);
        let right = x >= self.grid.x + (f32::from(col) + 0.5) * self.width;
        Point {
            row: screen.first_visible() + u64::from(row),
            col: text::boundary(
                screen.line(row.into()),
                usize::from(col) + screen.pan_at(row.into()),
                right,
            ),
        }
    }

    pub fn cell_height(&self) -> f32 {
        self.height
    }

    pub fn hit(&self, x: f32, y: f32) -> (u16, u16) {
        (
            (((x - self.grid.x) / self.width) as u16).min(self.size.cols - 1),
            (((y - self.grid.y) / self.height) as u16).min(self.size.rows - 1),
        )
    }

    pub fn caret(&self, screen: &Screen, mode: ImeMode) -> Rect {
        let last = usize::from(self.size.rows) - 1;
        if mode == ImeMode::Pinned {
            return Rect::new(
                self.grid.x,
                self.grid.bottom() - self.height,
                self.width,
                self.height,
            );
        }
        let cursor = screen.cursor;
        let fake = if mode == ImeMode::Auto && !cursor.visible && screen.offset == 0 {
            inverse_caret(screen, self.size.rows)
        } else {
            None
        };
        let (col, row) = fake.unwrap_or((
            usize::from(cursor.col),
            (usize::from(cursor.row) + screen.offset).min(last),
        ));
        let mut at = 0;
        let (col, width) = cells(&screen.line(row + screen.leading).text)
            .find_map(|(_, n)| {
                let start = at;
                at += n;
                (at > col).then_some((start, n))
            })
            .unwrap_or((col, 1));
        let x = (col as f32).min(f32::from(self.size.cols) - width as f32);
        Rect::new(
            self.grid.x + x * self.width,
            self.grid.y + row as f32 * self.height,
            width as f32 * self.width,
            self.height,
        )
    }

    pub fn paint(
        &self,
        frame: &mut Frame<'_>,
        rect: Rect,
        screen: &Screen,
        focused: bool,
        blink_hidden: bool,
        controls: &Controls,
    ) {
        background(frame, rect, screen);
        self.paint_content(frame, rect, screen, focused, blink_hidden, controls);
    }

    pub(super) fn paint_content(
        &self,
        frame: &mut Frame<'_>,
        rect: Rect,
        screen: &Screen,
        focused: bool,
        blink_hidden: bool,
        controls: &Controls,
    ) -> usize {
        let theme = &screen.theme;
        let (mut fg, mut bg) = (ink(theme.fg), ink(theme.bg));
        let reverse = screen.modes.has(Modes::REVERSE);
        if reverse {
            std::mem::swap(&mut fg, &mut bg);
        }
        let dark_background = theme.is_dark() != reverse;
        let (caret, cursor_text) = if reverse {
            (fg, bg)
        } else {
            (ink(theme.cursor), ink(screen.cursor_text))
        };
        let mut grid = self.grid;
        grid.x += rect.x;
        grid.y += rect.y;
        let mut view = self.view();
        view.x += rect.x;
        view.y += rect.y;
        let clip = rect.intersect(view);
        let cursor = screen.cursor;
        let ime = &controls.ime;
        let visible =
            cursor.visible && screen.offset == 0 && ime.text.is_empty() && controls.find.is_none();
        let mut at = if visible {
            self.caret(screen, ImeMode::Native)
        } else {
            ime.bounds()
        };
        let selection = ink(screen.selection);
        at.x += rect.x;
        at.y += rect.y;
        let top = rect.y + self.row_origin(screen);
        let rows = damaged_bands(frame, clip, screen.visible_rows(), |row, count| {
            Rect::new(
                grid.x,
                top + row as f32 * self.height,
                grid.w,
                count as f32 * self.height,
            )
        });
        let columns = damaged_bands(frame, clip, usize::from(self.size.cols), |col, count| {
            Rect::new(
                grid.x + col as f32 * self.width,
                clip.y,
                count as f32 * self.width,
                clip.h,
            )
        });
        // Include neighbours for italic overhangs and spare cells used by
        // private-use symbols. Never cut a shaped cluster at a damage edge.
        let columns = columns.start.saturating_sub(2)..columns.end + 2;
        let painted = rows.len();
        let mut scratch = LineLayout::default();
        for row in rows {
            let y = top + row as f32 * self.height;
            let line = screen.line(row);
            let measured = match screen.prepared(row) {
                Some(slot) => slot.painted(),
                None => {
                    scratch.measure(line);
                    &scratch
                }
            };
            let pan = screen.pan_at(row);
            let origin = grid.x - pan as f32 * self.width;
            // Paint paper before glyph overhangs. Run starts are already in
            // cells; a foreground-only change need not split a background.
            let mut paper = bg;
            let mut start = 0;
            let mut fill = |from: usize, to: usize, color| {
                let x = origin + from as f32 * self.width;
                let width = (to - from) as f32 * self.width;
                frame.rect_clipped(Rect::new(x, y, width, self.height), 0., color, clip);
            };
            if measured.paper {
                for run in &line.runs {
                    let next = paper_color(theme, run.style, fg, bg);
                    if paper != next {
                        let end = usize::from(run.start).min(measured.columns);
                        if paper != bg {
                            fill(start, end, paper);
                        }
                        paper = next;
                        start = end;
                    }
                }
                if paper != bg {
                    fill(start, measured.columns, paper);
                }
            }
            let absolute = screen.first_visible() + row as u64;
            let mut mark = |span: text::Span, color: Color| {
                let range = span.columns(absolute, usize::from(self.size.cols) + pan);
                if !range.is_empty() {
                    let r = Rect::new(
                        origin + range.start as f32 * self.width,
                        y,
                        range.len() as f32 * self.width,
                        self.height,
                    );
                    frame.rect_clipped(r, 0., color, clip);
                }
            };
            if let Some(find) = &controls.find {
                for (span, current) in find.highlights(absolute) {
                    let fill = match (dark_background, current) {
                        (true, true) => Color::hex(0x9e541c),
                        (true, false) => Color::hex(0x624f21),
                        (false, true) => Color::hex(0xffb966),
                        (false, false) => Color::hex(0xffedaa),
                    };
                    mark(span, fill.alpha(0.92));
                }
            }
            if let Some(span) = controls.selection {
                mark(span, selection);
            }
            let block = visible
                && row == usize::from(cursor.row) + screen.leading
                && focused
                && cursor.shape == CursorShape::Block;
            if block {
                frame.rect_clipped(at, 0., caret, clip);
            }
            let left = pan + columns.start;
            let right = pan + columns.end;
            for part in measured.spans(line) {
                if part.start >= right {
                    break;
                }
                if part.end <= left {
                    continue;
                }
                let attrs = part.style.attrs;
                if part.text.is_empty()
                    || attrs.has(Attrs::HIDDEN)
                    || (blink_hidden && attrs.has(Attrs::BLINK))
                {
                    continue;
                }
                let span = Rect::new(
                    origin + part.start as f32 * self.width,
                    y,
                    (part.end - part.start) as f32 * self.width,
                    self.height,
                );
                let inverse = attrs.has(Attrs::INVERSE);
                let mut text = if inverse {
                    resolve(theme, part.style.bg, bg)
                } else {
                    resolve(theme, part.style.fg, fg)
                };
                if attrs.has(Attrs::DIM) {
                    text = text.mix(paper_color(theme, part.style, fg, bg), 0.5);
                }
                let mut font = self.font;
                if attrs.has(Attrs::BOLD) {
                    font = font.bold();
                }
                if attrs.has(Attrs::ITALIC) {
                    font = font.italic();
                }
                let invert = block
                    .then_some(at)
                    .filter(|r| r.x >= span.x && r.x < span.right());
                if part.single && invert.is_none() {
                    // cell_ascii_run also dispatches non-ASCII scalars to
                    // cell_char. Only ASCII permits slicing at byte offsets.
                    let (skip, run) = if part.text.len() == part.end - part.start {
                        let skip = left.saturating_sub(part.start);
                        (skip, &part.text[skip..part.end.min(right) - part.start])
                    } else {
                        (0, part.text)
                    };
                    frame.cell_ascii_run(
                        font,
                        (span.x + skip as f32 * self.width, span.y + self.baseline),
                        self.width,
                        run,
                        text,
                        clip,
                    );
                } else {
                    self.draw_text(
                        frame,
                        font,
                        span,
                        part.text,
                        text,
                        clip,
                        invert.map(|r| (r.x, cursor_text)),
                    );
                }
                if attrs.underline() != Underline::None {
                    let underline = resolve(theme, part.style.underline_color, text);
                    shapes::draw_underline(
                        frame,
                        attrs.underline(),
                        (span.x, span.right()),
                        y + (self.baseline + 2.).min(self.height - 3.),
                        underline,
                        clip,
                    );
                }
                if attrs.has(OVERLINE) {
                    frame.rect_clipped(Rect::new(span.x, y, span.w, 1.), 0., text, clip);
                }
                if attrs.has(Attrs::STRIKE) {
                    frame.rect_clipped(
                        Rect::new(span.x, y + self.strike, span.w, 1.),
                        0.,
                        text,
                        clip,
                    );
                }
            }
            if let Some(hit) = &controls.link {
                let cols = hit
                    .span
                    .columns(absolute, usize::from(self.size.cols) + pan);
                if !cols.is_empty() {
                    let x = origin + cols.start as f32 * self.width;
                    let y = y + (self.baseline + 2.).min(self.height - 2.);
                    frame.rect_clipped(
                        Rect::new(x, y, cols.len() as f32 * self.width, 1.5),
                        0.,
                        screen.skin.highlight(),
                        clip,
                    );
                }
            }
        }
        if let Some(bar) = Bar::for_view(*self, screen) {
            let mut thumb = bar.thumb;
            thumb.x += rect.x;
            thumb.y += rect.y;
            frame.rect_clipped(
                thumb,
                2.5,
                ink(theme.fg).alpha(if screen.offset == 0 { 0.3 } else { 0.7 }),
                rect,
            );
        }
        if !ime.text.is_empty() {
            frame.rect_clipped(at, 0., bg, clip);
            if !ime.selected.is_empty() {
                let selected = Rect::new(
                    at.x + self.width * ime.selected.start as f32,
                    at.y,
                    self.width * ime.selected.len() as f32,
                    at.h,
                );
                frame.rect_clipped(selected, 0., selection, clip);
            }
            self.draw_text(frame, self.font, at, &ime.text, fg, clip, None);
            if ime.selected.is_empty() {
                let mut cursor = ime.caret();
                cursor.x += rect.x;
                cursor.y += rect.y;
                frame.rect_clipped(cursor, 0., fg, clip);
            }
            frame.rect_clipped(
                Rect::new(at.x, at.bottom() - 1., at.w, 1.),
                0.,
                if dark_background && screen.skin != crate::ui::theme::Skin::Light {
                    screen.skin.highlight()
                } else {
                    fg
                },
                clip,
            );
        } else if visible {
            let mut edge = |r| frame.rect_clipped(r, 0., caret, clip);
            if !focused {
                edge(Rect::new(at.x, at.y, at.w, 1.));
                edge(Rect::new(at.x, at.bottom() - 1., at.w, 1.));
                edge(Rect::new(at.x, at.y, 1., at.h));
                edge(Rect::new(at.right() - 1., at.y, 1., at.h));
            } else {
                match cursor.shape {
                    CursorShape::Bar => edge(Rect::new(at.x, at.y, 2., at.h)),
                    CursorShape::Underline => edge(Rect::new(at.x, at.bottom() - 2., at.w, 2.)),
                    CursorShape::Block => {}
                }
            }
        }
        painted
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &self,
        frame: &mut Frame<'_>,
        font: Font,
        span: Rect,
        text: &str,
        ink: Color,
        clip: Rect,
        invert: Option<(f32, Color)>,
    ) {
        let baseline = span.y + self.baseline;
        if invert.is_none() && text.is_ascii() {
            frame.cell_ascii_run(font, (span.x, baseline), self.width, text, ink, clip);
            return;
        }
        let mut chars = cells(text).peekable();
        let mut pos = 0;
        let mut col = 0;
        let mut ascii = None;
        let flush = |frame: &mut Frame<'_>, (from, column): (usize, usize), end| {
            let x = span.x + column as f32 * self.width;
            frame.cell_ascii_run(font, (x, baseline), self.width, &text[from..end], ink, clip);
        };
        while let Some((c, mut width)) = chars.next() {
            let start = pos;
            pos += c.len_utf8();
            if width == 0 {
                continue;
            }
            // Join emoji (including regional pairs) and keep accent marks on the base cell.
            let joined = if chars
                .peek()
                .is_some_and(|&(next, _)| winc_emoji::may_join(c, next))
            {
                winc_emoji::sequence_len(text[start..].chars())
            } else {
                1
            };
            for (tail, w) in chars.by_ref().take(joined - 1) {
                width += w;
                pos += tail.len_utf8();
            }
            while let Some((mark, _)) = chars.next_if(|&(_, n)| n == 0) {
                pos += mark.len_utf8();
            }
            let x = span.x + col as f32 * self.width;
            let unit = &text[start..pos];
            let inverted = invert.filter(|(cx, _)| (x - cx).abs() < 0.1);
            // Batch only complete single-byte cells. An ASCII base followed
            // by an accent or keycap still belongs to the shaped cluster.
            if unit.len() == 1 && inverted.is_none() {
                ascii.get_or_insert((start, col));
                col += width;
                continue;
            }
            if let Some(run) = ascii.take() {
                flush(frame, run, start);
            }
            col += width;
            let color = inverted.map_or(ink, |(_, bg)| bg);
            let at = Rect::new(x, span.y, width as f32 * self.width, span.h);
            if joined > 1
                && frame.cell_sequence(
                    font.size,
                    (x, baseline),
                    self.width,
                    width,
                    unit,
                    color,
                    clip,
                )
            {
                continue;
            }
            if unit.len() > c.len_utf8() {
                frame.cell_text(font, (x, baseline), self.width, width, unit, color, clip);
            } else if c != ' '
                && !shapes::draw_block_element(frame, c, at, color, clip)
                && !shapes::draw_powerline(frame, c, at, color, clip)
            {
                // A wide private-use glyph may borrow one blank in the same style run.
                let spare = width == 1
                    && matches!(c,'\u{e000}'..='\u{f8ff}'|'\u{f0000}'..='\u{ffffd}'|'\u{100000}'..='\u{10fffd}')
                    && text[pos..].starts_with(' ')
                    && invert.is_none();
                frame.cell_char_in(
                    font,
                    (x, baseline),
                    self.width,
                    CellSpan::new(width).with_spare(spare as usize),
                    c,
                    color,
                    clip,
                );
            }
        }
        if let Some(run) = ascii {
            flush(frame, run, text.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_damage_includes_every_touched_band() {
        let bounds = Rect::new(0., 0., 400., 720.);
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let mut renderer =
                cpui_render::Renderer::offscreen(bounds.w, bounds.h, scale, Color::hex(0)).unwrap();
            renderer.draw(|frame| {
                let step = (18.0_f32 * scale).round() / scale;
                let top = 8. / scale - 0.65 * step;
                let count = 38;
                let band = |i: usize, n: usize| {
                    Rect::new(0., top + i as f32 * step, bounds.w, n as f32 * step)
                };
                let clip = Rect::new(0., 8. / scale, bounds.w, 37. * step);
                for i in 0..=count {
                    for fraction in [-0.1, 0., 0.8, 9.] {
                        let y = top + i as f32 * step + fraction / scale;
                        for h in [1. / scale, step, 7. * step] {
                            frame.within(Rect::new(0., y, bounds.w, h), |part| {
                                let expected = (0..count)
                                    .filter(|&row| part.damaged(band(row, 1).intersect(clip)));
                                let range = damaged_bands(part, clip, count, band);
                                assert!(range.eq(expected), "scale={scale} y={y} h={h}");
                            });
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn missing_primary_falls_back_to_embedded_mono_and_invalidates_same_size_panes() {
        let stack = [
            String::from("missing://not-a-font"),
            DEFAULT_FONT.to_owned(),
        ];
        let fonts = fonts(&stack);
        let system = cpui::FontSystem::new(&fonts).unwrap();
        let rect = Rect::new(0., 0., 500., 320.);
        let grid = || {
            Layout::with_fonts(
                &system,
                1.,
                Font::mono(20.),
                rect,
                TerminalLayout::default(),
            )
        };
        let before = grid();
        // JetBrains Mono's '0' is 600 units per em. A switch of fallback
        // fonts can leave this width intact while changing other glyphs.
        assert_eq!(before.cell_width(), 12.);
        apply_fonts(&system, &stack[1..]).unwrap();
        let after = grid();
        assert_eq!(before.size, after.size);
        assert!(before != after);
    }

    #[test]
    fn rounding_up_requires_both_ninety_percent_of_a_row_and_enough_padding() {
        // A 20 px cell makes the 20.9-row boundary exact.
        assert_eq!(fit_rows(418., 20., 2.), 21);
        assert_eq!(fit_rows(419., 20., 1.), 21);
        assert_eq!(fit_rows(417., 20., 10.), 20);
        assert_eq!(fit_rows(418., 20., 1.), 20);
        assert_eq!(fit_rows(419., 20., 0.), 20);
        assert_eq!(fit_rows(420., 20., 0.), 21);
    }

    #[test]
    fn alignment_moves_spare_pixels_without_changing_the_pty_or_last_cell() {
        let system = cpui::FontSystem::new(&fonts(&[DEFAULT_FONT.into()])).unwrap();
        for scale in [1., 1.25, 1.5] {
            for padding in 0..=crate::settings::MAX_PADDING {
                let fit = |alignment, h| {
                    Layout::with_fonts(
                        &system,
                        scale,
                        Font::mono(16.),
                        Rect::new(0., 32., 560., h),
                        TerminalLayout {
                            padding,
                            alignment,
                            partial_history: true,
                        },
                    )
                };
                let pad = (padding as f32 * scale).round();
                let cell = (fit(Alignment::Top, 400.).cell_height() * scale).round();
                let exact = 2. * pad + cell * 21.;
                for missing in 0..=cell as u32 {
                    let gap = missing as f32;
                    let h = (exact - gap) / scale;
                    let top = fit(Alignment::Top, h);
                    let bottom = fit(Alignment::Bottom, h);
                    let fits = gap <= pad && gap * 10. <= cell;
                    let rows = if fits { 21 } else { 20 };
                    let far_pad = pad - gap + if fits { 0. } else { cell };
                    assert_eq!(top.size, bottom.size);
                    assert_eq!(bottom.size.rows, rows);
                    assert_eq!(bottom.size.height, (cell * f32::from(rows)) as u16);
                    assert_eq!((top.grid.y * scale).round(), pad);
                    assert_eq!((top.grid.bottom() * scale).round(), exact - gap - far_pad);
                    assert_eq!((bottom.grid.y * scale).round(), far_pad);
                    assert_eq!((bottom.grid.bottom() * scale).round(), exact - gap - pad);
                    if fits {
                        assert_eq!(bottom.view(), bottom.grid);
                    }
                    for layout in [top, bottom] {
                        let grid = layout.grid;
                        assert_eq!((grid.x * scale).round(), pad);
                        assert_eq!(layout.hit(grid.x + 1., grid.y + 1.), (0, 0));
                        assert_eq!(
                            layout.hit(grid.right() - 1., grid.bottom() - 1.),
                            (layout.size.cols - 1, rows - 1)
                        );
                        assert_eq!(
                            layout.hit(grid.x + 1., grid.bottom() - layout.cell_height() - 1.),
                            (0, rows - 2)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rendered_grid_distinguishes_selection_cursor_and_bright_ansi() {
        let rect = Rect::new(0., 0., 120., 64.);
        let mut renderer = cpui_render::Renderer::offscreen_with(
            rect.w,
            rect.h,
            1.,
            Color::hex(0),
            &fonts(&[DEFAULT_FONT.into()]),
        )
        .unwrap();
        let layout = Layout::with_fonts(
            renderer.font_system(),
            1.,
            Font::mono(16.),
            rect,
            TerminalLayout {
                padding: 0,
                alignment: Alignment::Top,
                ..Default::default()
            },
        );
        let mut colors = crate::schemes::Colors {
            selection: [0x11, 0x22, 0x33],
            cursor: [0x44, 0x55, 0x66],
            cursor_text: [0x77, 0x88, 0x99],
            ..Default::default()
        };
        colors.ansi[9] = [0xaa, 0xbb, 0xcc];
        // A half block lets us sample both inks without relying on font rasterization.
        let screen = Screen::preview(layout.size, colors, " \x1b[101m \x1b[0m\x1b[2 q▀\x08");
        let mut controls = Controls::default();
        controls.selection = Some(text::Span::between(
            Point { row: 0, col: 0 },
            Point { row: 0, col: 1 },
        ));
        renderer.draw(|frame| layout.paint(frame, rect, &screen, true, false, &controls));
        let image = renderer.snapshot().unwrap();
        let sample = |col: f32, row: f32| {
            let x = ((col + 0.5) * layout.cell_width()) as usize;
            let y = (row * layout.cell_height()) as usize;
            image.pixels[y * image.width as usize + x] & 0xffffff
        };
        assert_eq!(sample(0., 0.5), 0x112233);
        assert_eq!(sample(1., 0.5), 0xaabbcc);
        assert_eq!(sample(2., 0.25), 0x778899);
        assert_eq!(sample(2., 0.75), 0x445566);
    }

    #[test]
    fn mixed_runs_match_individual_cells_and_shaped_clusters() {
        let fonts = fonts(&[DEFAULT_FONT.into()]);
        let bounds = Rect::new(0., 0., 480., 52.);
        for scale in [1., 1.25, 1.5] {
            let mut renderer = cpui_render::Renderer::offscreen_with(
                bounds.w,
                bounds.h,
                scale,
                Color::hex(0x181818),
                &fonts,
            )
            .unwrap();
            let font = Font::mono(16.).bold().italic();
            let layout = Layout::with_fonts(
                renderer.font_system(),
                scale,
                font,
                bounds,
                TerminalLayout::default(),
            );
            let units = [
                "A",
                "B",
                "C",
                "中",
                "x",
                "e\u{301}",
                "1\u{fe0f}\u{20e3}",
                "D",
                "E",
                "\u{1f469}\u{200d}\u{1f4bb}",
                "尾",
                "y",
                "z",
            ];
            let text = units.concat();
            let ink = Color::hex(0xdedede);
            let inverse = Color::hex(0x25a7db);
            let grid = layout.grid;
            let cell = layout.cell_width();
            for cursor in [None, Some(1), Some(5), Some(6)] {
                renderer.draw(|frame| {
                    let mut col = 0;
                    for unit in units {
                        let ch = unit.chars().next().unwrap();
                        let width = cells(unit).map(|(_, n)| n).sum();
                        let at = (grid.x + col as f32 * cell, grid.y + layout.baseline);
                        let color = if cursor == Some(col) { inverse } else { ink };
                        if unit.len() == ch.len_utf8() {
                            frame.cell_char(font, at, cell, width, ch, color, bounds);
                        } else if winc_emoji::sequence_len(unit.chars()) == 1
                            || !frame.cell_sequence(font.size, at, cell, width, unit, color, bounds)
                        {
                            frame.cell_text(font, at, cell, width, unit, color, bounds);
                        }
                        col += width;
                    }
                });
                let reference = renderer.snapshot().unwrap().pixels.clone();
                renderer.draw(|frame| {
                    layout.draw_text(
                        frame,
                        font,
                        grid,
                        &text,
                        ink,
                        bounds,
                        cursor.map(|col| (grid.x + col as f32 * cell, inverse)),
                    )
                });
                let actual = renderer.snapshot().unwrap();
                let diff = actual
                    .pixels
                    .iter()
                    .zip(&reference)
                    .position(|(a, b)| a != b);
                assert_eq!(diff, None, "scale={scale}, cursor={cursor:?}");
            }
        }
    }

    #[test]
    fn batched_box_and_latin_runs_match_the_cluster_path() {
        let fonts = fonts(&[DEFAULT_FONT.into()]);
        let bounds = Rect::new(0., 0., 560., 60.);
        let mut renderer =
            cpui_render::Renderer::offscreen_with(bounds.w, bounds.h, 1.5, Color::hex(0), &fonts)
                .unwrap();
        let layout = Layout::with_fonts(
            renderer.font_system(),
            1.5,
            Font::mono(14.),
            bounds,
            TerminalLayout::default(),
        );
        let text = "╭── Térra ──┬─│";
        let screen = Screen::preview(
            layout.size,
            Default::default(),
            &format!("\x1b[?25l\x1b[1;3m{text}\x1b[m中e\u{301}█"),
        );
        renderer
            .draw(|frame| layout.paint(frame, bounds, &screen, true, false, &Controls::default()));
        let actual = renderer.snapshot().unwrap().pixels.clone();
        renderer.draw(|frame| {
            background(frame, bounds, &screen);
            let fg = ink(screen.theme.fg);
            let mut span = layout.grid;
            let clip = layout.view().intersect(bounds);
            layout.draw_text(
                frame,
                layout.font.bold().italic(),
                span,
                text,
                fg,
                clip,
                None,
            );
            span.x += columns(text) as f32 * layout.width;
            layout.draw_text(frame, layout.font, span, "中e\u{301}█", fg, clip, None);
        });
        let expected = renderer.snapshot().unwrap();
        let diff = actual
            .iter()
            .zip(&expected.pixels)
            .position(|(a, b)| a != b);
        assert_eq!(diff, None);
    }

    #[test]
    fn colored_blanks_and_inverse_video_keep_their_column_boundaries() {
        let fonts = fonts(&[DEFAULT_FONT.into()]);
        let bounds = Rect::new(0., 0., 300., 60.);
        let mut renderer =
            cpui_render::Renderer::offscreen_with(bounds.w, bounds.h, 1., Color::hex(0), &fonts)
                .unwrap();
        let layout = Layout::with_fonts(
            renderer.font_system(),
            1.,
            Font::mono(16.),
            bounds,
            TerminalLayout {
                alignment: Alignment::Top,
                padding: 0,
                ..Default::default()
            },
        );
        let screen = Screen::preview(
            layout.size,
            Default::default(),
            "\x1b[?25l\x1b[48;2;17;34;51m中 \x1b[38;2;68;85;102me\u{301} \x1b[7m   \x1b[27;8mxyz\x1b[0m",
        );
        renderer
            .draw(|frame| layout.paint(frame, bounds, &screen, true, false, &Controls::default()));
        let image = renderer.snapshot().unwrap();
        let pixel = |col: f32| {
            let x = ((col + 0.5) * layout.cell_width()) as usize;
            let y = (0.5 * layout.cell_height()) as usize;
            image.pixels[y * image.width as usize + x] & 0xffffff
        };
        assert_eq!(pixel(2.), 0x112233);
        assert_eq!(pixel(4.), 0x112233);
        assert_eq!(pixel(5.), 0x445566);
        assert_eq!(pixel(7.), 0x445566);
        assert_eq!(pixel(8.), 0x112233);
        assert_eq!(pixel(10.), 0x112233);
        assert_ne!(pixel(11.), 0x112233);
    }

    #[test]
    fn style_changes_follow_cells_not_bytes() {
        let mut vt = winc_pty::Terminal::new(40, 2, 0);
        vt.feed("中e\u{301}\x1b[31mX\x1b[0m尾".as_bytes());
        let row = vt.line(0);
        let mut measured = LineLayout::default();
        measured.measure(&row);
        let spans: Vec<_> = measured
            .spans(&row)
            .map(|s| (s.start, s.end, s.text, s.style.fg))
            .collect();
        assert_eq!(
            spans,
            [
                (0, 3, "中e\u{301}", Ansi::Default),
                (3, 4, "X", Ansi::Indexed(1)),
                (4, 6, "尾", Ansi::Default)
            ]
        );
    }
}
