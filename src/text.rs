pub(crate) mod links;

use crate::terminal::Screen;
use std::collections::VecDeque;
use std::ops::Range;
use winc_pty::Line;
use winc_pty::protocol::Attrs;
use winc_pty::width::cells;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub row: u64,
    pub col: usize,
}

/// Absolute rows and cell boundaries, with an exclusive end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: Point,
    pub end: Point,
}

impl Span {
    pub fn between(a: Point, b: Point) -> Self {
        Self {
            start: a.min(b),
            end: a.max(b),
        }
    }

    pub fn columns(self, row: u64, cols: usize) -> Range<usize> {
        if row < self.start.row || row > self.end.row {
            return 0..0;
        }
        let start = if row == self.start.row {
            self.start.col.min(cols)
        } else {
            0
        };
        let end = if row == self.end.row {
            self.end.col.min(cols)
        } else {
            cols
        };
        start..end
    }
}

struct Glyph<'a> {
    start: usize,
    end: usize,
    text: Option<&'a str>, // None for concealed cells, including their combining marks.
    link: u16,
}

fn glyphs(line: &Line) -> impl Iterator<Item = Glyph<'_>> {
    let mut chars = cells(&line.text).peekable();
    let mut runs = line.runs.iter().peekable();
    let mut attrs = Attrs::default();
    let mut link = 0;
    let (mut col, mut byte) = (0, 0);
    std::iter::from_fn(move || {
        loop {
            let (ch, width) = chars.next()?;
            let from = byte;
            byte += ch.len_utf8();
            if width == 0 {
                continue;
            }
            while let Some((tail, _)) = chars.next_if(|&(_, n)| n == 0) {
                byte += tail.len_utf8();
            }
            let start = col;
            col += width;
            while let Some(run) = runs.next_if(|run| usize::from(run.start) <= start) {
                attrs = run.style.attrs;
                link = run.style.link;
            }
            // A wide glyph that didn't fit leaves a filler cell, not a literal space.
            if attrs.has(Attrs::FILLER) {
                continue;
            }
            return Some(Glyph {
                start,
                end: col,
                text: (!attrs.has(Attrs::HIDDEN)).then_some(&line.text[from..byte]),
                link,
            });
        }
    })
}

pub fn boundary(line: &Line, col: usize, right_half: bool) -> usize {
    let mut start = 0;
    for (_, width) in cells(&line.text) {
        if start + width > col {
            if width == 2 {
                return if col == start { start } else { start + width };
            }
            break;
        }
        start += width;
    }
    col + usize::from(right_half)
}

#[derive(PartialEq, Eq)]
enum Kind {
    Word,
    Space,
    Symbol(char),
}

pub fn word(line: &Line, point: Point) -> Span {
    let mut previous = None;
    let mut start = point.col;
    let mut end = point.col;
    for glyph in glyphs(line) {
        let ch = glyph.text.and_then(|s| s.chars().next()).unwrap_or(' ');
        let kind = if ch.is_alphanumeric() || ch == '_' {
            Kind::Word
        } else if ch.is_whitespace() {
            Kind::Space
        } else {
            Kind::Symbol(ch)
        };
        if previous.as_ref() != Some(&kind) {
            if end > point.col {
                break;
            }
            start = glyph.start;
            previous = Some(kind);
        }
        end = glyph.end;
    }
    if end <= point.col {
        start = point.col;
        end = start + 1;
    }
    Span {
        start: Point {
            col: start,
            ..point
        },
        end: Point { col: end, ..point },
    }
}

fn copy_row(out: &mut String, span: Span, row: u64, line: &Line) {
    let cols = span.columns(row, usize::MAX);
    for glyph in glyphs(line) {
        if glyph.start >= cols.end {
            break;
        }
        if glyph.end <= cols.start {
            continue;
        }
        match glyph.text {
            Some(text) => out.push_str(text),
            None => out.extend(std::iter::repeat_n(' ', glyph.end - glyph.start)),
        }
    }
    if row < span.end.row && !line.wrapped {
        out.truncate(out.trim_end_matches(' ').len());
        out.push_str("\r\n");
    }
}

pub fn selected(screen: &Screen, span: Span) -> String {
    let mut out = String::new();
    let loaded = screen.loaded();
    if span.start == span.end
        || !loaded.contains(&span.start.row)
        || !loaded.contains(&span.end.row)
    {
        return out;
    }
    screen.visit(span.start.row..span.end.row + 1, |row, line| {
        copy_row(&mut out, span, row, line);
    });
    out
}

#[derive(Default)]
struct History {
    generation: u64,
    first: u64,
    // KMP state after each history row, and the coordinates of the partial
    // match at the history/grid seam. No copies of the terminal text.
    matched: VecDeque<usize>,
    starts: VecDeque<Point>,
}

// Stream a literal KMP search across wrapped rows. Only the matching prefix
// needs a map back to terminal coordinates, even for very long logical lines.
#[derive(Default)]
pub(crate) struct Search {
    needle: Vec<char>,
    prefix: Vec<usize>,
    starts: VecDeque<Point>,
    pub(crate) hits: VecDeque<Span>,
    history: History,
    #[cfg(test)]
    visited: usize,
}

impl Search {
    pub(crate) fn new(needle: &str) -> Self {
        let needle: Vec<_> = needle.chars().flat_map(char::to_uppercase).collect();
        let mut search = Self {
            prefix: vec![0; needle.len()],
            needle,
            ..Self::default()
        };
        for i in 1..search.needle.len() {
            search.prefix[i] = search.advance(search.prefix[i - 1], search.needle[i]);
        }
        search
    }

    fn advance(&self, mut matched: usize, ch: char) -> usize {
        while matched > 0 && self.needle[matched] != ch {
            matched = self.prefix[matched - 1];
        }
        matched + usize::from(self.needle[matched] == ch)
    }

    fn row(&mut self, row: u64, line: &Line) {
        #[cfg(test)]
        {
            self.visited += 1;
        }
        let before = self.hits.len();
        for glyph in glyphs(line) {
            let Some(text) = glyph.text else {
                self.starts.clear();
                continue;
            };
            for ch in text.chars().flat_map(char::to_uppercase) {
                let matched = self.advance(self.starts.len(), ch);
                if matched == 0 {
                    self.starts.clear();
                    continue;
                }
                while self.starts.len() >= matched {
                    self.starts.pop_front();
                }
                self.starts.push_back(Point {
                    row,
                    col: glyph.start,
                });
                if matched == self.needle.len() {
                    let span = Span {
                        start: self.starts[0],
                        end: Point {
                            row,
                            col: glyph.end,
                        },
                    };
                    // Only deduplicate case expansions (ß → SS) in this pass;
                    // eviction can replay a row before its old hits are removed.
                    if self.hits.len() == before || self.hits.back() != Some(&span) {
                        self.hits.push_back(span);
                    }
                    self.starts.clear();
                }
            }
        }
        if !line.wrapped {
            self.starts.clear();
        }
    }

    // Evicting part of a wrapped line can shift every non-overlapping match
    // in it. Replay from an empty prefix until the old and new states agree.
    // Equal lengths also imply equal coordinates: both prefixes are suffixes
    // of the same retained characters. A hard break always converges.
    fn evict(&mut self, screen: &Screen, first: u64) {
        let dropped = (first - self.history.first) as usize;
        let partial = self.history.matched[dropped - 1] != 0;
        self.history.matched.drain(..dropped);
        let mut retained = self.hits.len();
        let mut row = first;
        if partial {
            for i in 0..self.history.matched.len() {
                screen.visit(row..row + 1, |id, line| self.row(id, line));
                row += 1;
                if self.history.matched[i] == self.starts.len() {
                    break;
                }
                self.history.matched[i] = self.starts.len();
                if i + 1 == self.history.matched.len() {
                    self.history.starts.clone_from(&self.starts);
                }
            }
        }
        // Replacement hits were appended after the old ones. Rotate just the
        // repaired prefix into place, not the untouched history in between.
        while retained != 0 && self.hits[0].end.row < row {
            self.hits.pop_front();
            retained -= 1;
        }
        self.hits.rotate_left(retained);
    }

    pub(crate) fn update(&mut self, screen: &Screen) {
        if self.needle.is_empty() {
            return;
        }
        self.starts.clear();
        let range = screen.range();
        let (generation, history) = screen
            .search_history()
            .unwrap_or((0, range.start..range.start));
        let saved = self.history.first + self.history.matched.len() as u64;
        let resume = if self.history.generation == generation
            && self.history.first <= history.start
            && history.start < saved
            && saved <= history.end
        {
            // Even a hit starting in history is mutable if it ends in the grid.
            self.hits
                .truncate(self.hits.partition_point(|hit| hit.end.row < saved));
            if history.start > self.history.first {
                self.evict(screen, history.start);
            }
            self.starts.clone_from(&self.history.starts);
            saved
        } else {
            self.hits.clear();
            self.history.matched.clear();
            self.history.starts.clear();
            history.start
        };
        self.history.first = history.start;
        self.history.generation = generation;
        if resume < history.end {
            screen.visit(resume..history.end, |row, line| {
                self.row(row, line);
                self.history.matched.push_back(self.starts.len());
            });
            self.history.starts.clone_from(&self.starts);
        }
        screen.visit(history.end..range.end, |row, line| self.row(row, line));
    }
}

#[cfg(test)]
pub fn find(screen: &Screen, needle: &str) -> VecDeque<Span> {
    let mut search = Search::new(needle);
    search.update(screen);
    search.hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_pty::protocol::Size;

    fn point(row: u64, col: usize) -> Point {
        Point { row, col }
    }

    fn size(cols: u16, rows: u16) -> Size {
        Size {
            cols,
            rows,
            ..Size::default()
        }
    }

    fn compare(screen: &Screen, search: &mut Search, needle: &str) {
        let mut full = Search::new(needle);
        screen.visit(screen.range(), |row, line| full.row(row, line));
        search.update(screen);
        assert_eq!(search.hits, full.hits);
    }

    #[test]
    fn incremental_search_skips_stable_rows_even_at_capacity() {
        let mut screen = Screen::with_history(size(16, 3), false, 256);
        screen.feed_frame("log hit\r\n".repeat(258).as_bytes());
        let mut search = Search::new("hit");
        compare(&screen, &mut search, "hit");
        assert_eq!(search.hits.len(), 258);
        let before = search.visited;
        for _ in 0..16 {
            screen.feed_frame(b"log hit\r\n");
            compare(&screen, &mut search, "hit");
        }
        // One newly archived row and the three editable rows per frame,
        // instead of searching all 259 rows on every append.
        assert_eq!(search.visited - before, 16 * 4);
    }

    #[test]
    fn incremental_search_repairs_a_truncated_non_overlapping_prefix() {
        let mut screen = Screen::with_history(size(3, 2), false, 5);
        let mut search = Search::new("aa");
        screen.feed_frame(b"aaaaaaaaa\r\naa\r\naa\r\naa\r\naa");
        compare(&screen, &mut search, "aa");
        screen.feed_frame(b"\r\naa");
        compare(&screen, &mut search, "aa");
        assert_eq!(search.hits[0].start, point(1, 0));
        for _ in 0..8 {
            screen.feed_frame(b"aaa");
            compare(&screen, &mut search, "aa");
        }
    }

    #[test]
    fn incremental_search_keeps_the_last_hit_when_prefix_replay_converges() {
        let mut screen = Screen::with_history(size(3, 2), false, 2);
        let mut search = Search::new("aa");
        screen.feed_frame(b"xxabaa\r\nx\r\ny");
        compare(&screen, &mut search, "aa");
        screen.feed_frame(b"\r\nz");
        compare(&screen, &mut search, "aa");
        assert_eq!(search.hits, [Span::between(point(1, 1), point(1, 3))]);
    }

    #[test]
    fn incremental_search_replays_wrapped_unicode_across_the_live_seam() {
        let mut screen = Screen::with_history(size(4, 2), false, 8);
        let needle = "ss界e\u{301}";
        let mut search = Search::new(needle);
        screen.feed_frame("abß界e\u{301}\r\n".as_bytes());
        compare(&screen, &mut search, needle);
        assert_eq!(search.hits, [Span::between(point(0, 2), point(1, 3))]);
        for frame in [
            "\x1b[H\x1b[8m界\x1b[28m",
            "\x1b[H界",
            "\x1b[H\x1b[2K",
            "界e\u{301}",
            "\x1b[2;1H\r\n",
            "\x1b[?1049h\x1b[Halt",
            "\x1b[?1049l",
            "\x1b[3J",
        ] {
            screen.feed_frame(frame.as_bytes());
            compare(&screen, &mut search, needle);
        }
    }

    #[test]
    fn incremental_search_invalidates_rows_pulled_back_and_edited_between_refreshes() {
        let mut screen = Screen::with_history(size(8, 2), false, 10);
        let mut search = Search::new("hit");
        screen.feed_frame(b"hit12345\r\nhit\r\nend\r\nlast");
        compare(&screen, &mut search, "hit");
        screen.resize(size(8, 3));
        screen.feed_frame(b"\x1b[Hnew\x1b[3;1H");
        screen.resize(size(8, 2));
        compare(&screen, &mut search, "hit");
        assert_eq!(search.hits.len(), 1);
        screen.resize(size(4, 2));
        compare(&screen, &mut search, "hit");
        screen.resize(size(12, 2));
        compare(&screen, &mut search, "hit");
    }

    #[test]
    fn wide_and_combining_cells_stay_whole() {
        let line = Line {
            text: "界e\u{301}_1.👩‍💻".into(),
            ..Line::default()
        };
        assert_eq!(boundary(&line, 0, true), 0);
        assert_eq!(boundary(&line, 1, false), 2);
        assert_eq!(boundary(&line, 2, true), 3);
        assert_eq!(boundary(&line, 7, false), 8);
        assert_eq!(boundary(&line, 10, true), 11);
        let token = word(&line, point(25, 1));
        assert_eq!(token.columns(25, 12), 0..5);
        let mut text = String::new();
        copy_row(&mut text, token, 25, &line);
        assert_eq!(text, "界e\u{301}_1");
        let mut search = Search::new("\u{301}_1.👩");
        search.row(25, &line);
        assert_eq!(search.hits, [Span::between(point(25, 2), point(25, 8))]);
    }

    #[test]
    fn wrap_filler_disappears_but_hard_breaks_remain() {
        let mut vt = winc_pty::Terminal::new(4, 3, 0);
        vt.feed("abc界X\r\nY".as_bytes());
        let span = Span::between(point(12, 1), point(10, 2));
        let mut text = String::new();
        let mut wrapped = Search::new("C界x");
        let mut hard = Search::new("xy");
        for i in 0..3 {
            let line = vt.line(i);
            let row = 10 + i as u64;
            copy_row(&mut text, span, row, &line);
            wrapped.row(row, &line);
            hard.row(row, &line);
        }
        assert_eq!(text, "c界X\r\nY");
        assert_eq!(wrapped.hits, [Span::between(point(10, 2), point(11, 3))]);
        assert!(hard.hits.is_empty());
        assert_eq!(span.columns(10, 4), 2..4);
        assert_eq!(span.columns(11, 4), 0..4);
        assert_eq!(span.columns(12, 4), 0..1);
        assert!(span.columns(13, 4).is_empty());
    }

    #[test]
    fn concealed_runs_are_blank_and_break_search() {
        let mut vt = winc_pty::Terminal::new(32, 2, 0);
        vt.feed("界a\x1b[8m密e\u{301}\x1b[28mb".as_bytes());
        let line = vt.line(0);
        let mut text = String::new();
        copy_row(&mut text, Span::between(point(0, 0), point(0, 7)), 0, &line);
        assert_eq!(text, "界a   b");
        for needle in ["密", "\u{301}", "ab"] {
            let mut search = Search::new(needle);
            search.row(0, &line);
            assert!(search.hits.is_empty());
        }
    }

    #[test]
    fn repeated_prefix_tracks_the_surviving_start_after_case_expansion() {
        let mut search = Search::new("ssx");
        search.row(
            7,
            &Line {
                text: "界sßX".into(),
                ..Line::default()
            },
        );
        assert_eq!(search.hits, [Span::between(point(7, 3), point(7, 5))]);
    }
}
