// SPDX-License-Identifier: GPL-3.0-or-later
//! Geometry belongs to the published line, not to a font, theme or swap buffer.
//! Keep one slot per live row. History and previews use transient geometry.
use std::cell::Cell;
use winc_pty::{
    Line,
    protocol::{Attrs, Color, Style},
    width::cells,
};

#[derive(Default)]
pub(crate) struct LineLayout {
    pub columns: usize,
    pub blink: bool,
    pub paper: bool,
    // The last run ends at (columns, text.len()). ASCII needs no table.
    breaks: Vec<(usize, usize, bool)>,
    last_single: bool,
}

pub(crate) struct Span<'a> {
    pub start: usize,
    pub end: usize,
    pub text: &'a str,
    pub style: Style,
    pub single: bool,
}

impl LineLayout {
    pub fn measure(&mut self, line: &Line) {
        self.blink = false;
        self.paper = false;
        for run in &line.runs {
            self.blink |= run.style.attrs.has(Attrs::BLINK);
            self.paper |= run.style.bg != Color::Default || run.style.attrs.has(Attrs::INVERSE);
        }
        self.breaks.clear();
        self.last_single = true;
        if line.text.is_ascii() {
            self.columns = line.text.len();
            return;
        }
        // A zero-width tail stays with its base even at a style boundary.
        let mut iter = cells(&line.text).peekable();
        let (mut col, mut byte) = (0, 0);
        // One scalar per cell, including arrows and box drawing. Leave
        // clusters, blocks, private-use icons and emoji to the full shaper.
        let single = |ch: char, width| {
            width == 1 && (ch < winc_emoji::ZWJ || matches!(ch, '\u{2100}'..='\u{257f}'))
        };
        for run in line.runs.iter().skip(1) {
            let mut simple = true;
            while let Some(&(ch, n)) = iter.peek() {
                if n > 0 && col >= usize::from(run.start) {
                    break;
                }
                simple &= single(ch, n);
                col += n;
                byte += ch.len_utf8();
                iter.next();
            }
            self.breaks.push((col, byte, simple));
        }
        for (ch, n) in iter {
            self.last_single &= single(ch, n);
            col += n;
        }
        self.columns = col;
    }

    pub fn spans<'a>(&'a self, line: &'a Line) -> impl Iterator<Item = Span<'a>> {
        let (mut start, mut from) = (0, 0);
        (0..line.runs.len().max(1)).map(move |i| {
            let (end, to, single) = if let Some(&split) = self.breaks.get(i) {
                split
            } else if let Some(next) = line.runs.get(i + 1) {
                let offset = usize::from(next.start).min(line.text.len());
                (offset, offset, true)
            } else {
                (self.columns, line.text.len(), self.last_single)
            };
            let span = Span {
                start,
                end,
                text: &line.text[from..to],
                style: line.runs.get(i).map_or(Style::default(), |r| r.style),
                single,
            };
            (start, from) = (end, to);
            span
        })
    }
}

#[derive(Default)]
pub(crate) struct Slot {
    pub layout: LineLayout,
    valid: bool,
    // Several commits or layout passes can precede one paint. Their damage
    // must accumulate until the pane actually consumes this row.
    pub right: usize,
    painted: Cell<bool>,
}

impl Slot {
    pub fn painted(&self) -> &LineLayout {
        self.painted.set(true);
        &self.layout
    }

    fn replace(&mut self, old: &Line, new: &Line) {
        if !self.valid {
            return;
        }
        // CPUI includes the previous marker in the repaint. Only carry
        // the old tail forward if a prefix-only edit left it unmarked.
        let unmarked_tail = self.right < self.layout.columns;
        if self.painted.replace(false) {
            self.right = 0;
        }
        // A fixed-width ASCII edit before a stable suffix (e.g. a changing
        // counter) preserves all cell and byte boundaries. Require an ASCII
        // neighbour so an accent or variation selector can't change its width.
        if old.text.len() == new.text.len()
            && old.runs == new.runs
            && let Some(last) = old
                .text
                .bytes()
                .zip(new.text.bytes())
                .rposition(|(a, b)| a != b)
            && old.text.as_bytes()[..=last].is_ascii()
            && new.text.as_bytes()[..=last].is_ascii()
            && new.text.as_bytes().get(last + 1).is_none_or(u8::is_ascii)
        {
            self.right = self.right.max(last + 1);
            return;
        }
        if unmarked_tail {
            self.right = self.layout.columns;
        }
        self.valid = false;
    }
}

#[derive(Default)]
pub(super) struct Rows {
    slots: Vec<Slot>,
    dirty: bool,
}

impl Rows {
    pub fn rotate(&mut self, count: usize, scroll: usize) {
        if self.slots.is_empty() {
            return;
        }
        self.dirty |= self.slots.len() != count;
        self.slots.resize_with(count, Slot::default);
        self.slots.rotate_left(scroll);
    }

    pub fn replace(&mut self, row: usize, old: &Line, new: &Line) {
        if let Some(slot) = self.slots.get_mut(row) {
            slot.replace(old, new);
            self.dirty |= !slot.valid;
        }
    }

    pub fn prepare(&mut self, lines: &[Line]) {
        if !self.dirty && self.slots.len() == lines.len() {
            return;
        }
        self.slots.resize_with(lines.len(), Slot::default);
        for (slot, line) in self.slots.iter_mut().zip(lines) {
            if !slot.valid {
                slot.layout.measure(line);
                slot.right = slot.right.max(slot.layout.columns);
                slot.valid = true;
            }
        }
        self.dirty = false;
    }

    pub fn get(&self, row: usize) -> Option<&Slot> {
        self.slots.get(row).filter(|slot| slot.valid)
    }
}
