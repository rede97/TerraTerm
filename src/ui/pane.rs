// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from ConView, copyright 2026 ConView contributors.

mod composition;
pub(crate) mod controls;
mod find;
pub(crate) mod input;
pub(crate) mod render;
#[cfg(test)]
mod tests;

use super::theme::Skin;
use crate::{
    schemes::Colors,
    settings::Settings,
    terminal::{Screen, Terminal},
};
use controls::Controls;
use cpui::{Frame, Rect, Response, Sizing, Ui};
use reconsole::Activity;
use render::Layout;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use winc_pty::{
    input as vt,
    protocol::{Attrs, Modes, Size},
};

// CPUI tracks damage at element granularity. Give each background row its
// own revision, but keep a single foreground for text, focus, mouse and IME.
// This lets the renderer merge adjacent damage and repair older swap buffers
// without making a second pixel copy of the terminal.
pub(super) const BACKGROUND: u32 = 1;

fn surface(ui: &mut Ui<'_>, id: u32, layout: Layout, screen: &Screen, focused: bool) -> Response {
    ui.stack().fill().children(|ui| {
        ui.column().fill().gap(0.).children(|ui| {
            let rows = &screen.row_revisions;
            for (i, &revision) in rows.iter().enumerate() {
                let height = if i + 1 == rows.len() {
                    Sizing::FILL
                } else {
                    Sizing::Fixed(layout.cell_height() + if i == 0 { layout.grid.y } else { 0. })
                };
                ui.custom_area(id | BACKGROUND, Sizing::FILL, height)
                    .revision(revision)
                    .pointer_events_none()
                    .response();
            }
        });
        let area = ui
            .custom_area(id, Sizing::FILL, Sizing::FILL)
            .revision(screen.surface_revision);
        if !focused {
            return area.pointer_events_none().response();
        }
        let area = area.keys(input::KEYS).ime();
        let track = screen.modes.has(Modes::MOUSE_MOTION)
            || screen.offset != 0
            || screen.top() > screen.range().start;
        if track { area.track_pointer() } else { area }.response()
    })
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
    pub fn new(terminal: Terminal, size: Size) -> Self {
        // The low bit distinguishes the background and foreground paint tags.
        static NEXT_ID: AtomicU32 = AtomicU32::new(2);
        Self {
            id: NEXT_ID.fetch_add(2, Ordering::Relaxed),
            terminal,
            size,
            layout: None,
            focused: false,
            blink_hidden: false,
            controls: Controls::default(),
            input: Vec::new(),
        }
    }

    pub fn shared(&self) -> Option<&crate::shared::Connection> {
        self.terminal.shared()
    }

    pub fn ssh(&self) -> Option<&crate::ssh::Connection> {
        self.terminal.ssh()
    }

    pub fn ssh_mut(&mut self) -> Option<&mut crate::ssh::Connection> {
        self.terminal.ssh_mut()
    }

    // Drive this for every tab, even when no window is painting: a TUI may
    // be waiting on a device response or a synchronized output deadline.
    pub fn update(&mut self) -> io::Result<Option<Duration>> {
        self.terminal.update()
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn set_appearance(&mut self, skin: Skin, colors: Colors) {
        self.terminal.screen.set_appearance(skin, colors);
    }

    pub fn directory(&self) -> Option<&str> {
        self.terminal.directory.as_deref()
    }

    pub fn title(&self) -> Option<&str> {
        crate::terminal::window_title(&self.terminal.title)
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
        self.shared()
            .map(|peer| peer.status())
            .or_else(|| self.terminal.screen.history_status())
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
        screen.invalidate();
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
        layout: Layout,
        settings: &Settings,
        interactive: bool,
        primary_selection: &mut String,
    ) -> io::Result<()> {
        if self.size != layout.size {
            self.terminal.resize(layout.size, self.size)?;
            self.size = layout.size;
        }
        let layout = layout.for_screen(&mut self.terminal.screen);
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            self.terminal.screen.invalidate();
            // History requests run in update(), before this layout pass.
            if self.terminal.screen.leading != 0 {
                ui.request_repaint();
            }
        }
        self.input.clear();
        self.focus(interactive && ui.window_focused() && !self.closed());
        let screen = &mut self.terminal.screen;
        // Do not install an animation timer for inactive or plain-text tabs.
        let blink = self.focused
            && (0..screen.visible_rows()).any(|row| {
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
            screen.invalidate();
        }

        // The tag remains valid if a drop changes the tab order before paint.
        let revision = screen.revision;
        ui.key(("terminal", self.id), |ui| {
            let area = surface(ui, self.id, layout, screen, self.focused);
            if self.focused {
                self.controls.update(
                    ui,
                    &area,
                    layout,
                    screen,
                    settings,
                    &mut self.input,
                    primary_selection,
                );
            }
        });
        if screen.revision != revision {
            ui.request_repaint();
        }
        self.send()
    }

    pub fn paint(&self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        let screen = &self.terminal.screen;
        if tag & BACKGROUND != 0 {
            render::background(frame, rect, screen);
        } else if let Some(layout) = self.layout {
            #[cfg(feature = "perf-counters")]
            let start = std::time::Instant::now();
            let _painted = layout.paint_content(
                frame,
                rect,
                screen,
                self.focused,
                self.blink_hidden,
                &self.controls,
            );
            #[cfg(feature = "perf-counters")]
            crate::perf::paint(_painted, screen.visible_rows(), start.elapsed());
        }
    }
}
