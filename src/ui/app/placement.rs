// SPDX-License-Identifier: GPL-3.0-or-later
//! CPUI uses the same logical desktop coordinates for Options and Ui, even
//! when the monitors on either side of the primary have different scales.
use super::{Mode, Ui, Workspace};
use crate::settings::WindowPlacement;
use cpui::Rect;
use std::time::{Duration, Instant};

pub(super) const MIN_WIDTH: f32 = 720.;
pub(super) const MIN_HEIGHT: f32 = 480.;

pub(super) fn default_size(area: Rect) -> (f32, f32) {
    (
        (area.w * 2. / 3.).round().max(MIN_WIDTH),
        (area.h * 2. / 3.).round().max(MIN_HEIGHT),
    )
}

impl WindowPlacement {
    // Do not snap a deliberately straddling window to one screen. Recover
    // only if none of the monitors can still reach its title bar.
    fn reachable(self, area: Rect) -> bool {
        self.y >= area.y
            && self.y + super::BAR_H <= area.bottom()
            && self.x.max(area.x) + 96. <= (self.x + self.width).min(area.right())
    }

    fn recenter(&mut self, area: Rect) {
        self.width = self.width.min(area.w).max(MIN_WIDTH);
        self.height = self.height.min(area.h).max(MIN_HEIGHT);
        self.x = area.x + ((area.w - self.width) / 2.).round().max(0.);
        self.y = area.y + ((area.h - self.height) / 2.).round().max(0.);
    }
}

#[derive(Default)]
pub(super) struct Placement {
    pub normal: Option<WindowPlacement>,
    pub pending: Option<Instant>,
    checked: bool,
}

impl Placement {
    pub(super) fn new(normal: Option<WindowPlacement>) -> Self {
        Self {
            normal,
            ..Self::default()
        }
    }

    fn record(&mut self, x: f32, y: f32, width: f32, height: f32, maximized: bool) -> bool {
        let next = if maximized {
            let Some(normal) = self.normal else {
                return false;
            };
            WindowPlacement {
                maximized,
                ..normal
            }
        } else {
            WindowPlacement {
                x,
                y,
                width,
                height,
                maximized,
            }
        };
        self.normal.replace(next) != Some(next)
    }
}

impl Workspace {
    /// The first frame is still hidden. CPUI applies a resize before showing
    /// the window, so open the terminal only once the grid has its real size.
    pub(super) fn place(&mut self, ui: &mut Ui<'_>) -> bool {
        let Some((x, y)) = ui.window_position() else {
            return true;
        };
        let maximized = ui.window_maximized();
        if self.mode == Mode::Window {
            let (width, height) = ui.window_size();
            if !maximized && !self.placement.checked {
                self.placement.checked = true;
                let monitors = ui.monitors();
                if let Some(main) = monitors.iter().find(|m| m.primary).or(monitors.first()) {
                    let area = main.work_area;
                    if let Some(mut normal) = self.placement.normal {
                        if !monitors.iter().any(|m| normal.reachable(m.work_area)) {
                            normal.recenter(area);
                            ui.set_window_position(normal.x, normal.y);
                            ui.set_window_size(normal.width, normal.height);
                            ui.request_repaint();
                            return false;
                        }
                    } else if self.window == cpui::Window::MAIN {
                        let (w, h) = default_size(area);
                        if (w, h) != (width, height) {
                            ui.set_window_size(w, h);
                            ui.request_repaint();
                            return false;
                        }
                    }
                }
            }
            if self.placement.record(x, y, width, height, maximized) {
                self.placement.pending = Some(Instant::now() + Duration::from_millis(300));
            }
        }
        if let Some(deadline) = self.placement.pending {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.dirty = true;
            } else {
                ui.request_repaint_after(remaining);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximize_preserves_the_last_normal_bounds_through_a_restart() {
        let mut window = Placement::default();
        window.record(-1500., 80., 920., 600., false);
        let normal = window.normal;
        window.record(-1928., -8., 1920., 1040., true);
        let restored = serde_json::from_str::<WindowPlacement>(
            &serde_json::to_string(&window.normal).unwrap(),
        )
        .unwrap();
        assert!(restored.maximized);
        assert_eq!(
            Some(WindowPlacement {
                maximized: false,
                ..restored
            }),
            normal
        );
        assert!(restored.reachable(Rect::new(-1920., 0., 1920., 1040.)));
        let main = Rect::new(0., 0., 1200., 810.);
        assert!(!restored.reachable(main));
        let mut moved = restored;
        moved.recenter(main);
        assert_eq!(
            (moved.x, moved.y, moved.width, moved.height),
            (140., 105., 920., 600.)
        );
    }

    #[test]
    fn default_window_uses_two_thirds_of_the_work_area_subject_to_minimum_size() {
        assert_eq!(
            default_size(Rect::new(-1920., 40., 1920., 1040.)),
            (1280., 693.)
        );
        assert_eq!(default_size(Rect::new(0., 0., 1024., 660.)), (720., 480.));
    }
}
