// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from ConView, copyright 2026 ConView contributors.

mod composition;
pub(crate) mod controls;
mod find;
pub(crate) mod input;
pub(crate) mod render;

use super::theme::Skin;
use crate::{settings::ImeMode, terminal::Terminal};
use controls::Controls;
use cpui::{Font, Frame, Rect, Sizing, Ui, Waker};
use reconsole::{Activity, View};
use render::Layout;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use winc_pty::{
    input as vt,
    protocol::{Attrs, Modes, Size},
};

pub fn grid(ui: &Ui<'_>, font: Font, rect: Rect) -> Size {
    Layout::new(ui, font, rect).size
}

pub struct Pane {
    id: u32,
    terminal: Terminal,
    size: Size,
    layout: Option<Layout>,
    focused: bool,
    blink_hidden: bool,
    controls: Controls,
    input: Vec<u8>,
}

impl Pane {
    pub fn new(view: View, size: Size, waker: Waker) -> io::Result<Self> {
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        Ok(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            terminal: Terminal::open(view, size, waker)?,
            size,
            layout: None,
            focused: false,
            blink_hidden: false,
            controls: Controls::default(),
            input: Vec::new(),
        })
    }

    // Drive this for every tab, even when no window is painting: a TUI may
    // be waiting on a device response or a synchronized output deadline.
    pub fn update(&mut self) -> io::Result<Option<Duration>> {
        self.terminal.update()
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn set_skin(&mut self, skin: Skin) {
        self.terminal.screen.set_skin(skin);
    }

    pub fn activity(&self) -> Activity {
        self.terminal.activity
    }

    pub fn take_notify(&mut self) -> bool {
        std::mem::take(&mut self.terminal.notify)
    }

    pub fn closed(&self) -> bool {
        self.terminal.screen.closed
    }

    pub fn status(&self) -> Option<&'static str> {
        self.terminal.screen.history_status()
    }

    pub fn find(&mut self) {
        self.controls.open_find(&mut self.terminal.screen);
    }

    fn focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        let screen = &mut self.terminal.screen;
        if !focused {
            self.controls.blur();
        }
        vt::focus(focused, screen.modes, &mut self.input);
        screen.revision += 1;
    }

    pub fn blur(&mut self) -> io::Result<()> {
        self.input.clear();
        self.focus(false);
        self.send()
    }

    fn send(&mut self) -> io::Result<()> {
        if !self.input.is_empty() && !self.closed() {
            self.terminal.input(&self.input)?;
            if self.input.capacity() > 65536 {
                self.input = Vec::new();
            }
        }
        Ok(())
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        rect: Rect,
        font: Font,
        ime: ImeMode,
        interactive: bool,
    ) -> io::Result<bool> {
        let layout = Layout::new(ui, font, rect);
        if self.size != layout.size {
            self.terminal.resize(layout.size, self.size)?;
            self.size = layout.size;
        }
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            self.terminal.screen.revision += 1;
        }
        self.input.clear();
        self.focus(interactive && ui.window_focused() && !self.closed());
        let screen = &mut self.terminal.screen;
        // Do not install an animation timer for inactive or plain-text tabs.
        let blink = self.focused
            && (0..usize::from(self.size.rows)).any(|row| {
                screen
                    .line(row)
                    .runs
                    .iter()
                    .any(|run| run.style.attrs.has(Attrs::BLINK))
            });
        let hidden = if blink {
            let ms = ui.elapsed().as_millis() as u64;
            ui.request_repaint_after(Duration::from_millis(500 - ms % 500));
            ms % 1000 >= 500
        } else {
            false
        };
        if self.blink_hidden != hidden {
            self.blink_hidden = hidden;
            screen.revision += 1;
        }

        // The tag remains valid if a drop changes the tab order before paint.
        let revision = screen.revision;
        let stamp = (u64::from(self.id) << 32) | u64::from(revision as u32);
        let detach = ui.key(("terminal", self.id), |ui| {
            let area = ui
                .custom_area(self.id, Sizing::FILL, Sizing::FILL)
                .opaque()
                .revision(stamp);
            if !self.focused {
                area.pointer_events_none().response();
                return false;
            }
            let area = area.keys(input::KEYS).ime();
            let track = screen.modes.has(Modes::MOUSE_MOTION)
                || screen.offset != 0
                || screen.top() > screen.range().start;
            let area = if track { area.track_pointer() } else { area }.response();
            self.controls
                .update(ui, &area, layout, screen, ime, &mut self.input)
        });
        if screen.revision != revision {
            ui.request_repaint();
        }
        if !detach {
            self.send()?;
        }
        Ok(detach)
    }

    pub fn paint(&self, frame: &mut Frame<'_>, rect: Rect) {
        if let Some(layout) = self.layout {
            layout.paint(
                frame,
                rect,
                &self.terminal.screen,
                self.focused,
                self.blink_hidden,
                &self.controls,
            );
        }
    }
}
