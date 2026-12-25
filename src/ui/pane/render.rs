// Adapted from Winc v0.1.970 (b16b828), crates/winc-app/src/view/terminal/grid.rs.
// Copyright 2026 Chenyme and DEEIX AI. Apache-2.0, see ../../../NOTICE and ../../../LICENSE-Apache-2.0.
// ConView's CPUI canvas, adapted for TerraTerm's pane layout.
mod shapes;

use super::controls::{Bar, Controls};
use crate::{
    pages::OVERLINE,
    settings::ImeMode,
    terminal::Screen,
    text::{self, Point},
    ui::theme::WEIGHT_UI,
};
use cpui::{
    CellSpan, Color, Font, FontKind, FontSet, FontSpec, FontStack, FontWeight, FontWeights, Frame,
    Rect, Ui,
};
use std::path::Path;
use winc_pty::protocol::{
    Attrs, Color as Ansi, CursorShape, Line, Modes, Size, Style, Theme, Underline,
};
use winc_pty::width::cells;

const SIDE: f32 = 10.;

/// TTerm `--tt-mono`: the chrome's monospaced face (tabs, palette rows, the
/// profile flyout). `fonts` adds it as the first custom stack.
pub const CHROME_MONO: FontKind = FontKind::Custom(0);

pub fn fonts(names: &[String]) -> FontSet {
    let mut set = FontSet::default();
    let named = |list: &[&str]| {
        list.iter()
            .map(|name| FontSpec::Name((*name).into()))
            .collect::<Vec<_>>()
    };
    // --tt-mono: JetBrains Mono for Latin, then the CJK fallbacks.
    set.add(FontStack::monospaced(named(&[
        "JetBrains Mono",
        "Consolas",
        "Noto Sans SC",
        "Noto Sans JP",
        "Noto Sans KR",
        "Microsoft YaHei UI",
        "Microsoft YaHei",
    ])));
    // --tt-ui: Inter for Latin, Segoe UI font-links to YaHei for CJK.
    set.ui = named(&["Inter", "Segoe UI", "Microsoft YaHei UI"]);
    let mut weights = FontWeights::uniform(WEIGHT_UI);
    weights.mono = FontWeight::NORMAL;
    set.weights = weights;
    for name in names {
        let name = match name.as_str() {
            "微软雅黑" => "Microsoft YaHei",
            "微软雅黑 UI" => "Microsoft YaHei UI",
            name => name,
        };
        set.mono.push(if Path::new(name).is_absolute() {
            FontSpec::Path(name.into())
        } else {
            FontSpec::Name(name.into())
        });
    }
    set
}

fn ink([r, g, b]: [u8; 3]) -> Color {
    Color::hex(u32::from_be_bytes([0, r, g, b]))
}
fn resolve(theme: &Theme, value: Ansi, default: Color) -> Color {
    match value {
        Ansi::Default => default,
        Ansi::Indexed(i) => ink(theme.color(i)),
        Ansi::Rgb(r, g, b) => ink([r, g, b]),
    }
}

// Runs use column offsets, not character or UTF-8 byte offsets. A combining
// mark at a style boundary stays with the preceding cell.
struct Span<'a> {
    start: usize,
    end: usize,
    text: &'a str,
    style: Style,
}

fn spans(line: &Line) -> impl Iterator<Item = Span<'_>> {
    let mut iter = cells(&line.text).peekable();
    let (mut col, mut byte) = (0, 0);
    (0..line.runs.len().max(1)).map(move |i| {
        let (start, from) = (col, byte);
        let until = line
            .runs
            .get(i + 1)
            .map_or(usize::MAX, |run| run.start as usize);
        while let Some(&(ch, n)) = iter.peek() {
            if n > 0 && col >= until {
                break;
            }
            col += n;
            byte += ch.len_utf8();
            iter.next();
        }
        Span {
            start,
            end: col,
            text: &line.text[from..byte],
            style: line.runs.get(i).map_or(Style::default(), |r| r.style),
        }
    })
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
        let line = screen.line(row);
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
                || cells(&line.text).map(|(_, width)| width).sum::<usize>(),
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
    font: Font,
    width: f32,
    height: f32,
    baseline: f32,
    strike: f32,
}

impl Layout {
    pub fn new(ui: &Ui<'_>, font: Font, viewport: Rect) -> Self {
        let scale = ui.scale_factor();
        let metrics = ui.font_system().metrics(font).on_pixel_grid(scale);
        let width = metrics.cell;
        let content = metrics.ascent + metrics.descent;
        let height = (content.max(font.size * 1.2) * scale).ceil() / scale;
        let baseline = ((metrics.ascent + (height - content) * 0.5) * scale).round() / scale;
        let cols = (((viewport.w - SIDE * 2.) / width) as u16).clamp(2, 500);
        let rows = ((viewport.h / height) as u16).clamp(2, 300);
        let size = Size {
            cols,
            rows,
            width: (width * scale * f32::from(cols)).round() as u16,
            height: (height * scale * f32::from(rows)).round() as u16,
        };
        Self {
            size,
            viewport,
            font,
            width,
            height,
            baseline,
            strike: baseline - metrics.x_height / 2.,
        }
    }

    // Grid, selection, scrollbar and IME geometry are local to the custom
    // area. Only input pointers and the Find overlay use window coordinates.
    pub fn grid(&self) -> Rect {
        Rect::new(
            SIDE,
            0.,
            self.width * f32::from(self.size.cols),
            self.height * f32::from(self.size.rows),
        )
    }

    pub fn cell_width(&self) -> f32 {
        self.width
    }

    pub fn point(&self, screen: &Screen, x: f32, y: f32) -> Point {
        let (col, row) = self.hit(x, y);
        let right = x >= SIDE + (f32::from(col) + 0.5) * self.width;
        Point {
            row: screen.top() + u64::from(row),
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
            (((x - SIDE) / self.width) as u16).min(self.size.cols - 1),
            ((y / self.height) as u16).min(self.size.rows - 1),
        )
    }

    pub fn caret(&self, screen: &Screen, mode: ImeMode) -> Rect {
        let last = usize::from(self.size.rows) - 1;
        if mode == ImeMode::Pinned {
            return Rect::new(SIDE, last as f32 * self.height, self.width, self.height);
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
        let (col, width) = cells(&screen.line(row).text)
            .find_map(|(_, n)| {
                let start = at;
                at += n;
                (at > col).then_some((start, n))
            })
            .unwrap_or((col, 1));
        let x = (col as f32).min(f32::from(self.size.cols) - width as f32);
        Rect::new(
            SIDE + x * self.width,
            row as f32 * self.height,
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
        let theme = screen.skin.terminal();
        let (mut fg, mut bg) = (ink(theme.fg), ink(theme.bg));
        let reverse = screen.modes.has(Modes::REVERSE);
        if reverse {
            std::mem::swap(&mut fg, &mut bg);
        }
        let caret = if reverse { fg } else { ink(theme.cursor) };
        frame.rect(rect, bg);
        let mut grid = self.grid();
        grid.x += rect.x;
        grid.y += rect.y;
        let clip = rect.intersect(grid);
        let cursor = screen.cursor;
        let ime = &controls.ime;
        let visible =
            cursor.visible && screen.offset == 0 && ime.text.is_empty() && controls.find.is_none();
        let mut at = if visible {
            self.caret(screen, ImeMode::Native)
        } else {
            ime.bounds()
        };
        let selection = screen.skin.terminal_selection();
        at.x += rect.x;
        at.y += rect.y;
        let mut runs = Vec::new();
        for row in 0..usize::from(self.size.rows) {
            let y = grid.y + row as f32 * self.height;
            if !frame.damaged(Rect::new(grid.x, y, grid.w, self.height)) {
                continue;
            }
            let line = screen.line(row);
            let pan = screen.pan_at(row);
            let origin = grid.x - pan as f32 * self.width;
            // Paint backgrounds first: a later fill must never erase a glyph overhang.
            runs.clear();
            if !line.text.is_empty() {
                for part in spans(line) {
                    let attrs = part.style.attrs;
                    let mut text = resolve(theme, part.style.fg, fg);
                    let mut paper = resolve(theme, part.style.bg, bg);
                    if attrs.has(Attrs::INVERSE) {
                        std::mem::swap(&mut text, &mut paper);
                    }
                    if attrs.has(Attrs::DIM) {
                        text = text.mix(paper, 0.5);
                    }
                    let span = Rect::new(
                        origin + part.start as f32 * self.width,
                        y,
                        (part.end - part.start) as f32 * self.width,
                        self.height,
                    );
                    if paper != bg {
                        frame.rect_clipped(span, 0., paper, clip);
                    }
                    if !attrs.has(Attrs::HIDDEN) && !(blink_hidden && attrs.has(Attrs::BLINK)) {
                        runs.push((part, span, text));
                    }
                }
            }
            let absolute = screen.top() + row as u64;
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
                    let fill = if current {
                        Color::hex(0x9e541c)
                    } else {
                        Color::hex(0x624f21)
                    };
                    mark(span, fill.alpha(0.92));
                }
            }
            if let Some(span) = controls.selection {
                mark(span, selection.alpha(0.94));
            }
            let block = visible
                && row == usize::from(cursor.row)
                && focused
                && cursor.shape == CursorShape::Block;
            if block {
                frame.rect_clipped(at, 0., caret, clip);
            }
            for (part, span, text) in &runs {
                let attrs = part.style.attrs;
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
                self.draw_text(
                    frame,
                    font,
                    *span,
                    part.text,
                    *text,
                    clip,
                    invert.map(|r| (r.x, bg)),
                );
                if attrs.underline() != Underline::None {
                    let underline = resolve(theme, part.style.underline_color, *text);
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
                    frame.rect_clipped(Rect::new(span.x, y, span.w, 1.), 0., *text, clip);
                }
                if attrs.has(Attrs::STRIKE) {
                    frame.rect_clipped(
                        Rect::new(span.x, y + self.strike, span.w, 1.),
                        0.,
                        *text,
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
                screen.skin.highlight(),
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
            col += width;
            let color = invert
                .filter(|(cx, _)| (x - cx).abs() < 0.1)
                .map_or(ink, |(_, bg)| bg);
            let unit = &text[start..pos];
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn style_changes_follow_cells_not_bytes() {
        let mut vt = winc_pty::Terminal::new(40, 2, 0);
        vt.feed("中e\u{301}\x1b[31mX\x1b[0m尾".as_bytes());
        let row = vt.line(0);
        let spans: Vec<_> = spans(&row)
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
