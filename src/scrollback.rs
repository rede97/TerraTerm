//! Viewport anchoring and bounded cache for ReConsole scrollback pages.
use crate::pages::Page;
use reconsole::{Boundary, MAX_HISTORY_BYTES};
use std::collections::BTreeMap;
use std::io;
use std::ops::Range;
use winc_pty::Line;

const LIMIT: usize = 512;
const TEXT_LIMIT: usize = 1 << 20;
const PAGE_ROWS: usize = 128;

fn line_cost(line: &Line) -> usize {
    line.text.capacity() + line.runs.capacity() * size_of::<winc_pty::protocol::Run>()
}

#[derive(Default)]
pub struct Archive {
    pub mark: Boundary,
    rows: BTreeMap<u64, Line>,
    bytes: usize,
    pub pending: Option<(u64, u64, u64)>,
    pub failed: bool,
    pub lost: bool,
    blank: Line,
}

impl Archive {
    pub fn advance(&mut self, mark: Boundary) {
        if self.mark.generation != mark.generation {
            self.rows.clear();
            self.bytes = 0;
            self.failed = false;
        } else if mark.first > self.mark.first {
            self.failed = false;
            while self
                .rows
                .first_key_value()
                .is_some_and(|(&id, _)| id < mark.first)
            {
                self.bytes -= line_cost(&self.rows.pop_first().unwrap().1);
            }
        }
        self.mark = mark;
    }

    pub fn line(&self, id: u64) -> &Line {
        self.rows.get(&id).unwrap_or(&self.blank)
    }

    // Do not join two cached islands across missing rows, even for a soft wrap.
    pub fn loaded(&self, top: u64, live_end: u64) -> Range<u64> {
        let mut first = top;
        while first > self.mark.first && self.rows.contains_key(&(first - 1)) {
            first -= 1;
        }
        let mut end = top;
        while end < self.mark.next && self.rows.contains_key(&end) {
            end += 1;
        }
        first..if end == self.mark.next { live_end } else { end }
    }

    pub fn missing(&self, visible: Range<u64>) -> Option<u64> {
        visible.rev().find(|id| !self.rows.contains_key(id))
    }

    pub fn request(&self, visible: Range<u64>) -> Option<(u64, usize)> {
        if self.pending.is_some() || self.failed {
            return None;
        }
        let visible = visible.start.max(self.mark.first)..visible.end.min(self.mark.next);
        let before = self.missing(visible)? + 1;
        Some((before, PAGE_ROWS.min((before - self.mark.first) as usize)))
    }

    pub fn accept(&mut self, result: io::Result<Page>, visible: Range<u64>) {
        let Some((generation, before, requested_at)) = self.pending.take() else {
            return;
        };
        if generation != self.mark.generation || before <= self.mark.first || visible.is_empty() {
            return;
        }
        let Ok(page) = result else {
            self.failed = visible.contains(&(before - 1));
            return;
        };
        // The export may have raced a new commit. Only the VT stream may move
        // the seam. Never let a page splice newer output into an older screen.
        if page.boundary.sequence < requested_at
            || page.boundary.generation != generation
            || page.boundary.first >= before
            || page.boundary.next < before
        {
            if visible.contains(&(before - 1)) {
                self.lost = true;
                self.failed = true;
            }
            return;
        }
        if page.lines.is_empty() {
            self.failed = visible.contains(&(before - 1));
            return;
        }
        for (id, line) in page.lines {
            if id < self.mark.first || id >= self.mark.next {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(slot) = self.rows.entry(id) {
                self.bytes += line_cost(&line);
                slot.insert(line);
            }
        }
        // Evict distant pages first. Visible rows may exceed the soft budget
        // (v1 allows one oversized row per reply), never the absolute limits.
        while self.rows.len() > LIMIT || self.bytes > TEXT_LIMIT {
            let low = *self.rows.first_key_value().unwrap().0;
            let high = *self.rows.last_key_value().unwrap().0;
            let left = visible.start.saturating_sub(low);
            let right = (high + 1).saturating_sub(visible.end);
            if left == 0 && right == 0 {
                if self.rows.len() <= LIMIT && self.bytes <= MAX_HISTORY_BYTES {
                    break;
                }
                // Don't keep downloading an oversized viewport in a loop.
                self.failed = true;
            }
            let removed = if left >= right {
                self.rows.pop_first()
            } else {
                self.rows.pop_last()
            };
            self.bytes -= line_cost(&removed.unwrap().1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_and_stale_exports_never_join_or_block_a_different_viewport() {
        let mut archive = Archive::default();
        assert_eq!(archive.request(0..100), None);
        let mark = Boundary {
            sequence: 8,
            generation: 2,
            first: 20,
            next: 50,
        };
        archive.advance(mark);
        assert_eq!(archive.request(0..24), Some((24, 4)));
        assert_eq!(archive.request(48..53), Some((50, 30)));
        archive.pending = Some((2, 50, 8));
        archive.accept(
            Ok(Page {
                boundary: Boundary {
                    generation: 3,
                    first: 50,
                    ..mark
                },
                lines: vec![],
            }),
            22..24,
        );
        assert!(!archive.lost && !archive.failed);
        assert_eq!(archive.request(22..24), Some((24, 4)));
        for id in [23, 25] {
            archive.pending = Some((2, id + 1, 8));
            archive.accept(
                Ok(Page {
                    boundary: mark,
                    lines: vec![(id, Line::default())],
                }),
                22..26,
            );
        }
        assert_eq!(archive.loaded(23, 52), 23..24);
        assert_eq!(archive.loaded(25, 52), 25..26);
        assert_eq!(archive.request(23..26), Some((25, 5)));
    }

    #[test]
    fn paging_through_a_large_history_keeps_visible_ids_and_bounds_storage() {
        let mut archive = Archive::default();
        let mark = Boundary {
            next: 100_000,
            ..Default::default()
        };
        archive.advance(mark);
        let mut before = mark.next;
        while before > 0 {
            let visible = before.saturating_sub(24)..before;
            let (end, rows) = archive.request(visible.clone()).unwrap();
            assert_eq!(end, before);
            let start = end - rows as u64;
            // Long rows exercise the byte limit before the row limit.
            let width = if end > 99_000 { 4096 } else { 8 };
            let lines = (start..end)
                .map(|id| {
                    (
                        id,
                        Line {
                            text: format!("{id:width$}"),
                            ..Default::default()
                        },
                    )
                })
                .collect();
            archive.pending = Some((mark.generation, end, mark.sequence));
            archive.accept(
                Ok(Page {
                    boundary: mark,
                    lines,
                }),
                visible.clone(),
            );
            assert!(archive.rows.len() <= LIMIT && archive.bytes <= TEXT_LIMIT);
            for id in visible {
                assert_eq!(archive.line(id).text.trim(), id.to_string());
            }
            before = start;
        }
        assert!(archive.request(99_976..100_000).is_some());
    }

    #[test]
    fn cache_evicts_distant_pages_and_refuses_a_late_generation() {
        let mut a = Archive::default();
        let mark = Boundary {
            sequence: 45,
            generation: 2,
            first: 0,
            next: 1024,
        };
        a.advance(mark);
        for page in (1..=8).rev() {
            let before = page * 128;
            let lines = (before - 128..before)
                .map(|id| {
                    (
                        id,
                        Line {
                            text: format!("line-{id}"),
                            ..Default::default()
                        },
                    )
                })
                .collect();
            a.pending = Some((2, before, 45));
            a.accept(
                Ok(Page {
                    boundary: mark,
                    lines,
                }),
                before - 12..before,
            );
        }
        assert_eq!(a.line(127).text, "line-127");
        assert_eq!(a.request(1000..1024), Some((1024, 128)));
        assert_eq!(a.loaded(0, 1026), 0..512);
        a.pending = Some((2, 1024, 45));
        a.advance(Boundary {
            sequence: 46,
            generation: 3,
            first: 1024,
            next: 1025,
        });
        a.accept(
            Ok(Page {
                boundary: mark,
                lines: vec![(
                    1023,
                    Line {
                        text: "old".into(),
                        ..Default::default()
                    },
                )],
            }),
            1024..1025,
        );
        assert_eq!(a.line(1023).text, "");
        assert_eq!(a.request(1024..1025), Some((1025, 1)));
    }
}
