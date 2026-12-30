// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Dashboard, Tokens};
use crate::i18n::tr;
use cpui::{CursorIcon, Key, Rect, Ui};

const GRIP: f32 = 8.;

pub(super) struct Drag {
    offset: f32,
    initial: u32,
    pub(super) width: u32,
}

// Only constrain the displayed width. A narrow window must not erase a
// preference saved on a wider display; leave a usable terminal on the right.
fn fit(view: f32, scale: f32, preferred: Option<u32>) -> f32 {
    let scale = scale.max(1.);
    let max = (view - 320.).max(view * 0.5).floor();
    let min = (224. * scale).min(276.).min(max);
    preferred
        .map_or_else(|| (276. * scale).min(352.), |w| w as f32)
        .clamp(min, max)
        .round()
}

pub(super) fn width(ui: &Ui<'_>, preferred: Option<u32>) -> f32 {
    fit(ui.window_size().0, ui.theme().text_scale, preferred)
}

impl Dashboard {
    pub(in crate::ui) fn adjust(
        &self,
        ui: &Ui<'_>,
        command: crate::ui::action::Sidebar,
        preferred: &mut Option<u32>,
    ) {
        use crate::ui::action::Sidebar;
        let step = match command {
            Sidebar::Wider => 32.,
            Sidebar::Narrower => -32.,
            Sidebar::Reset => {
                *preferred = None;
                return;
            }
            _ => unreachable!(),
        };
        let current = width(ui, *preferred);
        let next = width(ui, Some((current + step) as u32));
        if next != current {
            *preferred = Some(next as u32);
        }
    }

    pub(in crate::ui) fn resizing(&self) -> bool {
        self.drag.is_some()
    }

    pub(in crate::ui) fn covers(&self, ui: &Ui<'_>, top: f32, visible: f32) -> bool {
        visible > 0.
            && ui
                .pointer()
                .is_some_and(|(x, y)| y >= top && x < visible + GRIP / 2.)
    }

    pub(in crate::ui) fn grip(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        rect: Rect,
        visible: f32,
        enabled: bool,
        preferred: &mut Option<u32>,
    ) {
        if !enabled
            || !self.open
            || visible != self.width
            || ui.input().cancel
            || !ui.window_focused()
            || (self.drag.is_some() && ui.take_key(Key::Escape))
        {
            if self.drag.take().is_some() {
                ui.request_repaint();
            }
            return;
        }
        let hit = ui.key("sidebar-grip", |ui| {
            ui.column()
                .absolute()
                .left(visible - GRIP / 2.)
                .top(rect.y)
                .size(GRIP, rect.h)
                .children(|ui| {
                    ui.canvas(GRIP, rect.h).track_pointer().paint(|p| {
                        if p.response().hovered() || self.drag.is_some() {
                            p.rect(Rect::new(GRIP / 2. - 1., 0., 2., rect.h), t.accent);
                        }
                    })
                })
        });
        if hit.hovered() || self.drag.is_some() {
            ui.set_cursor(CursorIcon::ResizeColumn);
            if self.drag.is_none() {
                ui.tooltip(&hit, tr("Drag to resize · Double-click to reset"));
            }
        }
        if hit.double_clicked() {
            self.drag = None;
            *preferred = None;
            ui.request_repaint();
            return;
        }
        if ui.input().pressed
            && hit.pressed()
            && let Some((x, _)) = ui.pointer()
        {
            self.drag = Some(Drag {
                offset: visible - x,
                initial: visible as u32,
                width: visible as u32,
            });
        }
        let Some(drag) = &mut self.drag else { return };
        if let Some((x, _)) = ui.pointer() {
            let next = width(ui, Some((x + drag.offset).round() as u32)) as u32;
            if next != drag.width {
                drag.width = next;
                ui.request_repaint();
            }
        }
        if !ui.input().down {
            if drag.width != drag.initial {
                *preferred = Some(drag.width);
            }
            self.drag = None;
            ui.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::Skin;
    use cpui::{App, Context, Offscreen};

    #[test]
    fn a_drag_is_previewed_then_saved_or_cancelled_and_double_click_restores_auto_width() {
        struct Window {
            board: Dashboard,
            preferred: Option<u32>,
        }
        impl App for Window {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                self.board.width = width(
                    ui,
                    self.board.drag.as_ref().map(|d| d.width).or(self.preferred),
                );
                let area = self.board.viewport(ui, 32.);
                ui.column().fill().children(|ui| {
                    self.board.grip(
                        ui,
                        &Skin::default().tokens(),
                        area,
                        self.board.width,
                        true,
                        &mut self.preferred,
                    );
                });
            }
        }
        for dock in [0., 1.] {
            let mut w = Window {
                board: Dashboard {
                    open: true,
                    dock,
                    ..Default::default()
                },
                preferred: Some(300),
            };
            let mut c = Context::new(Skin::default().ui());
            let mut canvas = Offscreen::new(980., 600., 1.).unwrap();
            for _ in 0..3 {
                c.frame(&mut canvas, &mut w);
            }
            let mut drag = |c: &mut Context, w: &mut Window, x: f32, to: f32, cancel: bool| {
                c.input.pointer = Some((x, 140.));
                c.input.pressed = true;
                c.input.down = true;
                c.frame(&mut canvas, w);
                c.input.pointer = Some((to, 140.));
                c.frame(&mut canvas, w);
                c.frame(&mut canvas, w);
                assert_eq!(w.board.width, to);
                assert_ne!(w.preferred, Some(to as u32));
                if cancel {
                    c.input.push_key(Key::Escape);
                }
                c.input.down = false;
                c.input.released = true;
                c.frame(&mut canvas, w);
                c.frame(&mut canvas, w);
            };
            drag(&mut c, &mut w, 300., 460., false);
            assert_eq!(w.preferred, Some(460));
            drag(&mut c, &mut w, 460., 350., true);
            assert_eq!(w.board.width, 460.);
            assert_eq!(fit(720., 1., w.preferred), 400.);
            assert_eq!(fit(980., 1., w.preferred), 460.);
            for _ in 0..2 {
                c.input.pointer = Some((460., 260.));
                c.input.pressed = true;
                c.input.released = true;
                c.frame(&mut canvas, &mut w);
            }
            assert_eq!(w.preferred, None);
        }
    }
}
