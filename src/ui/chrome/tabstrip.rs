// SPDX-License-Identifier: GPL-3.0-or-later
//! All indices, including the insertion gap, refer to the order before the drop.
use crate::ui::theme::{BAR_H, TAB_FADE};
use cpui::{
    Ui,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
};
use std::num::NonZeroIsize;
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::{Input::KeyboardAndMouse::GetCapture, WindowsAndMessaging::GetCursorPos},
};

const THRESHOLD: f32 = 4.;
const OUTSIDE: f32 = 8.;
const EDGE: f32 = 32.;
const EDGE_SPEED: f32 = 600.;

pub(in crate::ui) fn handle(ui: &Ui<'_>) -> Option<NonZeroIsize> {
    let RawWindowHandle::Win32(window) = ui.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some(window.hwnd)
}

/// Winit captures on button down and releases before delivering button up.
/// CursorLeft may clear CPUI's pointer in between. Never take capture from
/// another window or interpret loss of capture as a successful drop.
pub(super) fn drag_point(ui: &Ui<'_>) -> Option<((f32, f32), POINT)> {
    let hwnd = handle(ui)?.get() as _;
    let input = ui.input();
    if !input.down && !input.released {
        return None;
    }
    let scale = ui.scale_factor();
    // SAFETY: the source is the current live window; both points are local.
    unsafe {
        if input.touch {
            let (x, y) = ui.pointer()?;
            let mut screen = POINT {
                x: (x * scale).round() as i32,
                y: (y * scale).round() as i32,
            };
            return (ClientToScreen(hwnd, &mut screen) != 0).then_some(((x, y), screen));
        }
        if !input.released && GetCapture() != hwnd {
            return None;
        }
        let mut screen = POINT::default();
        if GetCursorPos(&mut screen) == 0 {
            return None;
        }
        let mut client = screen;
        (ScreenToClient(hwnd, &mut client) != 0)
            .then_some(((client.x as f32 / scale, client.y as f32 / scale), screen))
    }
}

struct Slot {
    left: f32,
    width: f32,
    preview: f32,
}

struct Drag {
    primary: usize,
    start: (f32, f32),
    grab: f32,
    x: f32,
    moving: bool,
    collapse_on_click: bool,
    outside: bool,
    at: usize,
}

#[derive(Default)]
pub struct Strip {
    slots: Vec<Slot>,
    gap: f32,
    width: f32,
    extent: f32,
    scroll: f32,
    active: Option<usize>,
    needs_reveal: bool,
    selected: Vec<usize>,
    anchor: Option<usize>,
    drag: Option<Drag>,
}

impl Strip {
    pub fn layout(
        &mut self,
        widths: impl Iterator<Item = f32>,
        gap: f32,
        space: f32,
        overflow_width: f32,
        reveal: Option<usize>,
    ) {
        let old = (self.width, self.extent, self.slots.len());
        self.gap = gap;
        self.slots.clear();
        let mut left = 0.;
        self.slots.extend(widths.map(|width| {
            let slot = Slot {
                left,
                width,
                preview: left,
            };
            left += width + gap;
            slot
        }));
        if let [only] = self.slots.as_mut_slice() {
            only.width = only.width.min(space.max(0.));
        }
        self.extent = self.slots.last().map_or(0., |s| s.left + s.width);
        self.width = if self.extent > space {
            (space - overflow_width).max(0.)
        } else {
            self.extent
        };

        // A wheel scroll must survive subsequent frames with the same active tab.
        let active = reveal.or(self.active);
        self.needs_reveal |=
            old != (self.width, self.extent, self.slots.len()) || active != self.active;
        self.active = active;
        if self.needs_reveal && !self.dragging() {
            if let Some(slot) = active.and_then(|i| self.slots.get(i)) {
                let margin = ((self.width - slot.width) / 2.).clamp(0., TAB_FADE);
                self.scroll = self
                    .scroll
                    .max(slot.left + slot.width + margin - self.width)
                    .min(slot.left - margin);
            }
            self.needs_reveal = false;
        }
        self.wheel(0.);
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn extent(&self) -> f32 {
        self.extent
    }

    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    pub fn hidden(&self) -> usize {
        // Losing just the outer padding does not hide a tab. In particular,
        // three readable tabs plus one off-screen should say +1, not +2.
        const PADDING: f32 = 6.;
        let first = self
            .slots
            .partition_point(|s| s.left + PADDING < self.scroll);
        let end = self.scroll + self.width + PADDING;
        let visible = self.slots[first..].partition_point(|s| s.left + s.width <= end);
        self.slots.len() - visible
    }

    pub fn wheel(&mut self, delta: f32) {
        self.scroll = (self.scroll + delta).clamp(0., self.extent - self.width);
        if let Some(drag) = &self.drag
            && drag.moving
            && !drag.outside
        {
            self.project();
        }
    }

    pub fn hit(&self, x: f32) -> Option<usize> {
        if x < 0. || x >= self.width {
            return None;
        }
        let x = x + self.scroll;
        if self.dragging() && !self.outside() {
            let covers = |i: &usize| {
                let s = &self.slots[*i];
                x >= s.preview && x < s.preview + s.width
            };
            // The gathered tabs are painted on top of their displaced neighbors.
            return self
                .selected
                .iter()
                .copied()
                .find(covers)
                .or_else(|| (0..self.slots.len()).find(covers));
        }
        let i = self.slots.partition_point(|s| s.left + s.width <= x);
        self.slots.get(i).filter(|s| s.left <= x).map(|_| i)
    }

    pub fn rect(&self, index: usize) -> (f32, f32) {
        let slot = &self.slots[index];
        let left = if self.dragging() && !self.outside() {
            slot.preview
        } else {
            slot.left
        };
        (left - self.scroll, slot.width)
    }

    pub fn marked(&self, index: usize) -> bool {
        self.selected.len() > 1 && self.selected.binary_search(&index).is_ok()
    }

    fn single(&mut self, index: usize) {
        self.anchor = Some(index);
        self.selected.clear();
        self.selected.push(index);
    }

    pub fn press(
        &mut self,
        index: usize,
        active: usize,
        x: f32,
        y: f32,
        ctrl: bool,
        shift: bool,
    ) -> Option<usize> {
        let left = self.slots.get(index)?.left - self.scroll;
        self.cancel();
        if shift {
            let from = *self.anchor.get_or_insert(active);
            if !ctrl {
                self.selected.clear();
            }
            let range = from.min(index)..=from.max(index);
            let start = self.selected.partition_point(|i| i < range.start());
            let end = self.selected.partition_point(|i| i <= range.end());
            self.selected.splice(start..end, range);
        } else if ctrl {
            if !self.marked(active) {
                self.single(active);
            }
            self.anchor = Some(index);
            match self.selected.binary_search(&index) {
                Ok(_) if self.selected.len() == 1 => {}
                Ok(pos) => {
                    self.selected.remove(pos);
                    return if index == active {
                        self.selected.last().copied()
                    } else {
                        None
                    };
                }
                Err(pos) => self.selected.insert(pos, index),
            }
        } else if !self.marked(index) || !self.marked(active) {
            self.single(index);
        }
        self.drag = Some(Drag {
            primary: index,
            start: (x, y),
            grab: x - left,
            x,
            moving: false,
            collapse_on_click: !ctrl && !shift,
            outside: false,
            at: index,
        });
        Some(index)
    }

    pub fn update(&mut self, x: f32, y: f32, dt: f32, off_window: bool) {
        let Some(drag) = &mut self.drag else { return };
        if !drag.moving {
            if (x - drag.start.0).abs().max((y - drag.start.1).abs()) < THRESHOLD {
                return;
            }
            drag.moving = true;
        }
        drag.x = x;
        drag.outside = off_window || y < -OUTSIDE || y > BAR_H + OUTSIDE;
        if !drag.outside {
            self.edge_scroll(x, dt);
        }
    }

    /// Insertion gap and indicator in viewport coordinates. The same centers
    /// are used for the hover preview and the final cross-window drop.
    pub fn gap_at(&self, x: f32) -> (usize, f32) {
        let cursor = x.clamp(0., self.width) + self.scroll;
        let at = self
            .slots
            .partition_point(|s| s.left + s.width / 2. <= cursor);
        let left = self.slots.get(at).map_or(self.extent, |s| s.left);
        (at, (left - self.scroll).clamp(0., self.width))
    }

    pub fn edge_scroll(&mut self, x: f32, dt: f32) {
        let edge = EDGE.min(self.width / 2.);
        let push = x - x.clamp(edge, self.width - edge);
        self.wheel(push.clamp(-EDGE, EDGE) / EDGE * EDGE_SPEED * dt);
    }

    fn project(&mut self) {
        let drag = self.drag.as_mut().unwrap();
        let mut span = 0.;
        let mut before = 0.;
        for &i in &self.selected {
            if i == drag.primary {
                before = span;
            }
            span += self.slots[i].width + self.gap;
        }
        // Keep the grabbed tab in view and the whole block within the content.
        let room = (self.width - self.slots[drag.primary].width).max(0.);
        let primary = (drag.x - drag.grab).clamp(0., room) + self.scroll;
        let left = (primary - before).clamp(0., (self.extent + self.gap - span).max(0.));
        let mut lifted = left;
        let mut rest = 0.;
        let mut selected = self.selected.iter().copied().peekable();
        let mut at = drag.at;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if selected.next_if_eq(&i).is_some() {
                slot.preview = lifted;
                lifted += slot.width + self.gap;
                continue;
            }
            // In coordinates with the block removed, crossing a right neighbor's
            // center takes one extra gap. Keep its previous side in between.
            let center = rest + slot.width / 2.;
            if left < center {
                at = at.min(i);
            } else if left > center + self.gap {
                at = at.max(i + 1);
            }
            slot.preview = if i < at { rest } else { rest + span };
            rest += slot.width + self.gap;
        }
        drag.at = at;
    }

    pub fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.moving)
    }

    pub fn outside(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.outside)
    }

    pub fn pressed(&self) -> bool {
        self.drag.is_some()
    }

    pub fn primary(&self) -> Option<usize> {
        self.drag.as_ref().map(|d| d.primary)
    }

    pub fn selection(&self) -> &[usize] {
        &self.selected
    }

    pub fn insertion(&self) -> usize {
        self.drag.as_ref().map_or(0, |d| d.at)
    }

    pub fn release(&mut self) {
        if let Some(drag) = self.drag.take()
            && !drag.moving
            && drag.collapse_on_click
        {
            self.single(drag.primary);
        }
    }

    pub fn cancel(&mut self) {
        self.drag = None;
    }

    pub fn reset(&mut self) {
        self.cancel();
        self.selected.clear();
        self.anchor = None;
        self.active = None;
        self.needs_reveal = false;
    }

    pub fn moved(&mut self, start: usize, count: usize, primary: usize) {
        self.reset();
        self.selected.extend(start..start + count);
        self.anchor = Some(primary);
        self.active = Some(primary);
        self.needs_reveal = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_and_resize_leave_the_wheel_in_control_between_changes() {
        let mut s = Strip::default();
        let layout =
            |s: &mut Strip, space| s.layout([80., 140., 100.].into_iter(), 4., space, 20., Some(2));
        layout(&mut s, 220.);
        assert_eq!((s.width(), s.extent(), s.scroll()), (200., 328., 128.));
        assert_eq!(s.hidden(), 2);
        assert_eq!(s.hit(-1.), None);
        assert_eq!(s.hit(95.), Some(1));
        assert_eq!(s.hit(96.), None);
        assert_eq!(s.hit(100.), Some(2));
        assert_eq!(s.hit(200.), None);
        s.wheel(-96.);
        layout(&mut s, 220.);
        assert_eq!(s.scroll(), 32.);
        assert_eq!(s.hidden(), 2);
        layout(&mut s, 200.);
        assert_eq!(s.scroll(), 148.);
        layout(&mut s, 350.);
        assert_eq!((s.width(), s.scroll(), s.hidden()), (328., 0., 0));
    }

    #[test]
    fn overflow_count_ignores_clipped_outer_padding() {
        let mut s = Strip::default();
        s.layout([169.; 4].into_iter(), 4., 550., 36., Some(3));
        assert_eq!(s.hidden(), 1);
        s.wheel(-60.);
        assert_eq!(s.hidden(), 2);
    }

    #[test]
    fn lone_tab_can_leave_without_sliding_out_of_place() {
        let mut s = Strip::default();
        s.layout([112.].into_iter(), 4., 300., 30., Some(0));
        s.press(0, 0, 12., 8., false, false);
        s.update(200., 8., 1., false);
        assert_eq!(s.rect(0), (0., 112.));
        s.update(200., BAR_H + 50., 1., false);
        assert!(s.dragging() && s.outside());
        assert_eq!(s.rect(0), (0., 112.));
        s.release();
        s.layout([112.].into_iter(), 4., 70., 30., Some(0));
        s.wheel(100.);
        assert_eq!(s.rect(0), (0., 70.));
        assert_eq!(s.hidden(), 0);
    }

    #[test]
    fn unequal_neighbors_cross_at_their_centers_in_both_directions() {
        let mut s = Strip::default();
        s.layout([80., 160., 100.].into_iter(), 4., 400., 30., Some(0));
        s.press(0, 0, 20., 12., false, false);
        s.update(23., 15., 0., false);
        assert!(s.pressed() && !s.dragging());
        s.update(104., 12., 0., false);
        assert_eq!(s.rect(1).0, 84.);
        assert_eq!(s.hit(120.), Some(0));
        s.update(105., 12., 0., false);
        assert_eq!((s.insertion(), s.rect(1).0), (2, 0.));
        s.update(101., 12., 0., false);
        assert_eq!(s.insertion(), 2);
        s.update(99., 12., 0., false);
        assert_eq!((s.insertion(), s.rect(1).0), (1, 84.));
    }

    #[test]
    fn edge_scroll_reprojects_the_drag_and_stops_outside() {
        let mut s = Strip::default();
        s.layout([100.; 5].into_iter(), 0., 230., 30., Some(0));
        s.press(0, 0, 10., 10., false, false);
        s.update(184., 10., 0.1, false);
        assert_eq!(s.scroll(), 30.);
        s.update(220., 10., 0.1, false);
        assert_eq!((s.scroll(), s.insertion()), (90., 3));
        s.update(220., BAR_H + 9., 1., false);
        assert!(s.outside());
        assert_eq!((s.scroll(), s.rect(0).0), (90., -90.));
        s.update(-50., 10., 1., false);
        assert!(!s.outside());
        assert_eq!((s.scroll(), s.rect(0).0), (0., 0.));
    }

    #[test]
    fn gather_cancel_and_commit_a_disjoint_selection() {
        let mut s = Strip::default();
        s.layout([80., 120., 100., 90.].into_iter(), 4., 500., 30., Some(0));
        assert_eq!(s.press(2, 0, 220., 10., true, false), Some(2));
        s.release();
        assert_eq!(s.selection(), &[0, 2]);
        s.press(2, 2, 220., 10., false, false);
        s.update(226., 10., 0., false);
        assert_eq!(s.primary(), Some(2));
        assert_eq!((s.rect(1).0, s.rect(0).0, s.rect(2).0), (0., 130., 214.));
        s.cancel();
        assert_eq!((s.rect(0).0, s.rect(1).0, s.rect(2).0), (0., 84., 208.));
        assert!(s.marked(0) && s.marked(2));
        s.press(2, 2, 220., 10., false, false);
        s.update(700., 10., 0., false);
        assert_eq!((s.insertion(), s.rect(3).0), (4, 124.));
        s.release();
        s.moved(2, 2, 3);
        assert_eq!(s.selection(), &[2, 3]);
        s.press(2, 3, 220., 10., false, false);
        s.release();
        assert_eq!(s.selection(), &[2]);
        assert!(!s.marked(2));
    }

    #[test]
    fn toggling_active_keeps_a_selection_and_sets_the_shift_anchor() {
        let mut s = Strip::default();
        s.layout([90.; 5].into_iter(), 0., 500., 30., Some(3));
        assert_eq!(s.press(1, 3, 100., 10., true, false), Some(1));
        assert_eq!(s.press(1, 1, 100., 10., true, false), Some(3));
        assert_eq!(s.press(4, 3, 370., 10., false, true), Some(4));
        assert_eq!(s.selection(), &[1, 2, 3, 4]);
        s.press(2, 4, 190., 10., false, true);
        assert_eq!(s.selection(), &[1, 2]);
        s.release();
        assert_eq!(s.selection(), &[1, 2]);
    }

    #[test]
    fn modifier_press_can_drag_immediately_and_leave_horizontally() {
        let mut s = Strip::default();
        s.layout([90.; 5].into_iter(), 0., 500., 30., Some(0));
        s.press(2, 0, 200., 10., true, false);
        s.update(210., 10., 0., false);
        assert!(s.dragging());
        assert_eq!(s.selection(), &[0, 2]);
        s.cancel();
        s.press(4, 2, 390., 10., true, true);
        s.update(590., 10., 0., true);
        assert!(s.outside());
        assert_eq!(s.selection(), &[0, 2, 3, 4]);
    }

    #[test]
    fn incoming_gap_tracks_scrolled_centers_and_clips_the_marker() {
        let mut s = Strip::default();
        assert_eq!(s.gap_at(90.), (0, 0.));
        s.layout([100., 140., 100.].into_iter(), 0., 220., 20., Some(0));
        assert_eq!(s.gap_at(49.), (0, 0.));
        assert_eq!(s.gap_at(50.), (1, 100.));
        assert_eq!(s.gap_at(200.), (2, 200.));
        s.edge_scroll(210., 1.);
        assert_eq!(s.gap_at(0.), (1, 0.));
        assert_eq!(s.gap_at(30.), (2, 100.));
        assert_eq!(s.gap_at(220.), (3, 200.));
    }
}
