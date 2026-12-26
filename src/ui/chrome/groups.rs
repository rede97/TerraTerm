// SPDX-License-Identifier: GPL-3.0-or-later
//! Contiguous columns in the flat session strip. All tab indices are global.
use crate::settings::SavedGroup;
use cpui::Rect;
use std::{collections::HashSet, ops::Range};

const DIVIDER: f32 = 5.;
const MIN_WIDTH: f32 = 160.;

struct Group {
    end: usize,
    active: usize,
    share: f32,
}

#[derive(Default)]
pub struct Groups(Vec<Group>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropTarget {
    /// A gap in the strip, before removing the dragged tabs.
    Into { group: usize, at: usize },
    /// A gap between columns, also before removal.
    New(usize),
}

impl Groups {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    fn boundary(&self, gap: usize) -> usize {
        if gap == 0 { 0 } else { self.0[gap - 1].end }
    }

    pub fn range(&self, g: usize) -> Range<usize> {
        self.boundary(g)..self.0[g].end
    }

    pub fn group(&self, index: usize) -> usize {
        self.0.partition_point(|g| g.end <= index)
    }

    pub fn active(&self, g: usize) -> usize {
        self.0[g].active
    }

    pub fn merge(&mut self, active: usize) {
        let end = self.0.last().unwrap().end;
        self.0.truncate(1);
        self.0[0] = Group {
            end,
            active,
            share: 1.,
        };
    }

    pub fn can_split(&self, width: f32) -> bool {
        fits(width, self.len() + 1)
    }

    pub fn select(&mut self, index: usize) {
        let g = self.group(index);
        self.0[g].active = index;
    }

    pub fn insert(&mut self, focus: Option<usize>) -> usize {
        let g = focus.map_or(0, |index| self.group(index));
        let index = self.0.get(g).map_or(0, |group| group.end);
        self.extend_group(g, 1, index);
        index
    }

    /// A cross-window drop at a seam belongs to the column on the right,
    /// except at the end of the strip. No other column changes its view.
    pub fn insert_block(&mut self, at: usize, count: usize, focus: usize) {
        let g = self.group(at).min(self.len().saturating_sub(1));
        self.extend_group(g, count, focus);
    }

    fn extend_group(&mut self, g: usize, count: usize, focus: usize) {
        if self.0.is_empty() {
            self.0.push(Group {
                end: count,
                active: focus,
                share: 1.,
            });
            return;
        }
        self.0[g].active = focus;
        self.0[g].end += count;
        for later in &mut self.0[g + 1..] {
            later.end += count;
            later.active += count;
        }
    }

    pub fn remove(&mut self, index: usize) {
        let g = self.group(index);
        for later in &mut self.0[g + 1..] {
            later.end -= 1;
            later.active -= 1;
        }
        if self.range(g).len() == 1 {
            self.0.remove(g);
        } else {
            let group = &mut self.0[g];
            group.end -= 1;
            if group.active > index || group.active == group.end {
                group.active -= 1;
            }
        }
    }

    // A whole column dropped immediately before or after itself stays put.
    fn same_column(&self, selected: &[usize], gap: usize) -> bool {
        let g = self.group(selected[0]);
        (gap == g || gap == g + 1) && self.range(g).eq(selected.iter().copied())
    }

    /// Commit a sorted selection in strip order, preserving the other columns' views.
    pub fn move_tabs<T>(
        &mut self,
        tabs: &mut [T],
        selected: &[usize],
        primary: usize,
        target: DropTarget,
    ) -> bool {
        let Ok(rank) = selected.binary_search(&primary) else {
            return false;
        };
        let (dest, at) = match target {
            DropTarget::Into { group, at } => {
                if group >= self.len() || !(self.boundary(group)..=self.0[group].end).contains(&at)
                {
                    return false;
                }
                (group, at)
            }
            DropTarget::New(gap) => {
                if gap > self.len() || self.same_column(selected, gap) {
                    return false;
                }
                let at = self.boundary(gap);
                self.0.insert(
                    gap,
                    Group {
                        end: at,
                        active: at,
                        share: 1.,
                    },
                );
                for group in &mut self.0 {
                    group.share = 1.;
                }
                (gap, at)
            }
        };
        let before = |gap| selected.partition_point(|&i| i < gap);
        let start = at - before(at);
        let count = selected.len();
        if start == selected[0]
            && selected[count - 1] == start + count - 1
            && self.boundary(dest) <= start
            && start + count <= self.0[dest].end
        {
            let changed = self.active(dest) != primary;
            self.select(primary);
            return changed;
        }
        gather(tabs, selected, start);

        // Map old boundaries and views through the same removal and insertion.
        // If the visible tab left, prefer its next neighbour, then the previous one.
        let mut previous = 0;
        let mut index = 0;
        self.0.retain_mut(|group| {
            let shift = if index >= dest { count } else { 0 };
            group.end = group.end - before(group.end) + shift;
            let keep = group.end != previous;
            if keep {
                group.active = if index == dest {
                    start + rank
                } else {
                    (group.active - before(group.active) + shift).min(group.end - 1)
                };
            }
            previous = group.end;
            index += 1;
            keep
        });
        true
    }

    pub fn drop_at(
        &self,
        cards: &[Rect],
        selected: &[usize],
        (x, y): (f32, f32),
    ) -> Option<(DropTarget, Rect)> {
        let first = *selected.first()?;
        let last = *selected.last()?;
        if cards.len() != self.len() {
            return None;
        }
        let group = cards.iter().position(|card| card.contains(x, y))?;
        let card = cards[group];
        let offset = (x - card.x) / card.w;
        if (1. / 3. ..=2. / 3.).contains(&offset) {
            let range = self.range(group);
            return (!(range.contains(&first) && range.contains(&last))).then_some((
                DropTarget::Into {
                    group,
                    at: range.end,
                },
                card,
            ));
        }
        let right = offset > 0.5;
        let gap = group + usize::from(right);
        if self.same_column(selected, gap) {
            return None;
        }

        // Moving an entire column can free room for the new one.
        let mut columns = self.len() + 1;
        let mut remaining = selected;
        for g in self.group(first)..=self.group(last) {
            let range = self.range(g);
            let count = remaining.partition_point(|&i| i < range.end);
            if count == range.len() {
                columns -= 1;
            }
            remaining = &remaining[count..];
        }
        let width = cards.last()?.right() - cards[0].x;
        if !fits(width, columns) {
            return None;
        }
        let w = (card.w / 2.).round();
        let x = if right { card.right() - w } else { card.x };
        Some((DropTarget::New(gap), Rect::new(x, card.y, w, card.h)))
    }

    pub fn cards(&self, body: Rect, out: &mut Vec<Rect>) {
        out.clear();
        let n = self.len();
        if n == 0 {
            return;
        }
        let room = (body.w - DIVIDER * (n - 1) as f32).max(0.);
        let total: f32 = self.0.iter().map(|g| g.share).sum();
        let mut share = 0.;
        let mut x = body.x;
        for (i, g) in self.0.iter().enumerate() {
            share += g.share;
            let right = if i + 1 == n {
                body.right()
            } else {
                (body.x + (room * (share / total)).round() + i as f32 * DIVIDER).min(body.right())
            };
            out.push(Rect::new(x, body.y, (right - x).max(0.), body.h));
            x = (right + DIVIDER).min(body.right());
        }
    }

    /// `x` is the left edge of the divider, in the cards' coordinate system.
    pub fn resize(&mut self, cards: &[Rect], divider: usize, x: f32) -> bool {
        if cards.len() != self.len() || divider >= self.len().saturating_sub(1) {
            return false;
        }
        let left = cards[divider];
        let width = left.w + cards[divider + 1].w;
        if width < 2. * MIN_WIDTH {
            return false;
        }
        let wanted = (x - left.x).clamp(MIN_WIDTH, width - MIN_WIDTH);
        if wanted == left.w {
            return false;
        }
        self.set_pair(divider, wanted / width)
    }

    pub fn equalize(&mut self, divider: usize) -> bool {
        if divider >= self.len().saturating_sub(1) {
            return false;
        }
        self.set_pair(divider, 0.5)
    }

    fn set_pair(&mut self, divider: usize, ratio: f32) -> bool {
        let total = self.0[divider].share + self.0[divider + 1].share;
        let first = total * ratio;
        if self.0[divider].share == first {
            return false;
        }
        self.0[divider].share = first;
        self.0[divider + 1].share = total - first;
        true
    }

    pub fn save(&self, names: &[&str], keep: impl Fn(usize) -> bool) -> Vec<SavedGroup> {
        self.0
            .iter()
            .enumerate()
            .filter_map(|(i, g)| {
                let mut tabs = Vec::new();
                let mut active = 0;
                for index in self.range(i).filter(|&index| keep(index)) {
                    if g.active == index {
                        active = tabs.len();
                    }
                    tabs.push(names[index].to_owned());
                }
                Some(SavedGroup {
                    active: tabs.get(active)?.clone(),
                    tabs,
                    share: g.share,
                })
            })
            .collect()
    }

    pub fn restore(&mut self, names: &[&str], saved: &[SavedGroup]) {
        self.0.clear();
        if names.is_empty() {
            return;
        }
        if !self.restore_columns(names, saved) {
            self.0.clear();
            self.0.push(Group {
                end: names.len(),
                active: 0,
                share: 1.,
            });
        }
    }

    // Successful reattachments must be a subsequence of the saved strip.
    fn restore_columns(&mut self, names: &[&str], saved: &[SavedGroup]) -> bool {
        let mut seen = HashSet::new();
        let mut end = 0;
        let mut total: f32 = 0.;
        for group in saved {
            total += group.share;
            if !(group.share > 0. && total.is_finite()) || !group.tabs.contains(&group.active) {
                return false;
            }
            let start = end;
            let mut active = start;
            for name in &group.tabs {
                if !seen.insert(name.as_str()) {
                    return false;
                }
                if names.get(end) == Some(&name.as_str()) {
                    if name == &group.active {
                        active = end;
                    }
                    end += 1;
                }
            }
            if end > start {
                self.0.push(Group {
                    end,
                    active,
                    share: group.share,
                });
            }
        }
        end == names.len()
    }
}

fn fits(width: f32, columns: usize) -> bool {
    width >= MIN_WIDTH * columns as f32 + DIVIDER * (columns - 1) as f32
}

/// Gather in place without cloning sessions. Contiguous blocks take one rotation;
/// for scattered selections, gather the two halves against their shared boundary.
fn gather<T>(tabs: &mut [T], selected: &[usize], to: usize) {
    let count = selected.len();
    let mut from = selected[0];
    if selected[count - 1] != from + count - 1 {
        let (left, right) = selected.split_at(count / 2);
        from = right[0] - left.len();
        gather(tabs, left, from);
        gather(tabs, right, right[0]);
    }
    if from < to {
        tabs[from..to + count].rotate_left(count);
    } else if to < from {
        tabs[to..from + count].rotate_right(count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(n: usize) -> Groups {
        let mut groups = Groups::default();
        for _ in 0..n {
            groups.insert(None);
        }
        groups
    }

    #[test]
    fn foreign_block_focus_survives_empty_strip_and_column_boundaries() {
        let mut groups = Groups::default();
        groups.insert_block(0, 4, 1);
        let mut tabs = [0, 1, 2, 3];
        groups.move_tabs(&mut tabs, &[2, 3], 3, DropTarget::New(1));
        groups.insert_block(0, 2, 1);
        assert_eq!((groups.range(0), groups.active(0)), (0..4, 1));
        assert_eq!((groups.range(1), groups.active(1)), (4..6, 5));
        groups.insert_block(4, 3, 6);
        assert_eq!((groups.range(1), groups.active(1)), (4..9, 6));
        groups.insert_block(9, 1, 9);
        assert_eq!((groups.range(1), groups.active(1)), (4..10, 9));
    }

    #[test]
    fn scattered_tabs_keep_order_across_a_pre_removal_gap() {
        let mut tabs = [0, 1, 2, 3, 4, 5, 6, 7, 8];
        let mut groups = single(tabs.len());
        assert!(groups.move_tabs(
            &mut tabs,
            &[0, 3, 5, 8],
            5,
            DropTarget::Into { group: 0, at: 4 }
        ));
        assert_eq!(tabs, [1, 2, 0, 3, 5, 8, 4, 6, 7]);
        assert_eq!(tabs[groups.active(0)], 5);
        assert!(groups.move_tabs(&mut tabs, &[0, 1], 0, DropTarget::Into { group: 0, at: 9 }));
        assert_eq!(tabs, [0, 3, 5, 8, 4, 6, 7, 1, 2]);
    }

    #[test]
    fn split_join_and_close_preserve_other_visible_sessions() {
        let mut tabs = vec![0, 1, 2, 3, 4, 5];
        let mut groups = single(tabs.len());
        groups.select(2);
        groups.move_tabs(&mut tabs, &[1, 3], 3, DropTarget::New(1));
        assert_eq!(tabs, [0, 2, 4, 5, 1, 3]);
        assert_eq!(tabs[groups.active(0)], 2);
        assert_eq!(tabs[groups.active(1)], 3);
        tabs.insert(groups.insert(Some(0)), 6);
        assert_eq!(tabs, [0, 2, 4, 5, 6, 1, 3]);
        assert_eq!(tabs[groups.active(1)], 3);
        groups.move_tabs(
            &mut tabs,
            &[0, 5, 6],
            5,
            DropTarget::Into { group: 0, at: 2 },
        );
        assert_eq!(tabs, [2, 0, 1, 3, 4, 5, 6]);
        assert_eq!(groups.len(), 1);
        assert_eq!(tabs[groups.active(0)], 1);
        groups.move_tabs(&mut tabs, &[0], 0, DropTarget::New(0));
        assert_eq!(groups.range(0), 0..1);
        groups.remove(0);
        tabs.remove(0);
        assert_eq!(groups.len(), 1);
        assert_eq!(tabs[groups.active(0)], 1);
    }

    #[test]
    fn drop_preview_rejects_narrow_splits_and_adjacent_column_noops() {
        let mut tabs = ['a', 'b', 'c'];
        let mut groups = single(tabs.len());
        let mut cards = Vec::new();
        groups.cards(Rect::new(20., 10., 324., 200.), &mut cards);
        assert_eq!(groups.drop_at(&cards, &[2], (330., 50.)), None);
        groups.cards(Rect::new(20., 10., 325., 200.), &mut cards);
        let (target, _) = groups.drop_at(&cards, &[2], (330., 50.)).unwrap();
        assert_eq!(target, DropTarget::New(1));
        groups.move_tabs(&mut tabs, &[2], 2, target);
        groups.cards(Rect::new(20., 10., 325., 200.), &mut cards);
        assert_eq!(groups.drop_at(&cards, &[2], (175., 50.)), None);
        assert_eq!(groups.drop_at(&cards, &[2], (182., 50.)), None);
        assert_eq!(
            groups.drop_at(&cards, &[2], (25., 50.)).unwrap().0,
            DropTarget::New(0)
        );
        assert_eq!(
            groups.drop_at(&cards, &[2], (100., 50.)),
            Some((DropTarget::Into { group: 0, at: 2 }, cards[0]))
        );
    }

    #[test]
    fn widths_and_visible_sessions_survive_filtered_restore() {
        let mut names = ["a", "b", "tmp", "gone", "c", "d"];
        let mut groups = single(names.len());
        groups.move_tabs(&mut names, &[4, 5], 5, DropTarget::New(1));
        groups.move_tabs(&mut names, &[2], 2, DropTarget::New(1));
        groups.select(1);
        let body = Rect::new(10., 0., 910., 200.);
        let mut cards = Vec::new();
        groups.cards(body, &mut cards);
        assert!(groups.resize(&cards, 0, 0.));
        groups.cards(body, &mut cards);
        assert_eq!(cards[0].w, 160.);
        assert_eq!(cards[1].x, 175.);
        assert_eq!(cards[2].right(), body.right());
        let saved = groups.save(&names, |i| names[i] != "tmp");
        let mut restored = Groups::default();
        restored.restore(&["a", "b", "c"], &saved);
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.active(0), 1);
        assert_eq!(restored.active(1), 2);
        restored.cards(body, &mut cards);
        assert!(cards[0].w < cards[1].w);
        assert!(restored.equalize(0));
        restored.cards(body, &mut cards);
        assert!((cards[1].w - cards[0].w).abs() <= 1.);
        restored.restore(&["c", "a"], &saved);
        assert_eq!(restored.len(), 1);
        assert_eq!(restored.range(0), 0..2);
        restored.restore(&[], &saved);
        assert_eq!(restored.len(), 0);
    }
}
