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
    i18n::tr,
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

// These passive areas only declare damage. CPUI unions their old and new
// bounds, including on older swap buffers. One opaque pane paints the result.
pub(super) const ROW_DAMAGE: u32 = 0;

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
                let width = if screen.offset == 0 {
                    Sizing::Fixed(layout.row_extent(screen, i))
                } else {
                    // Fractional scrolling can put two different rows in a band.
                    Sizing::FILL
                };
                ui.custom_area(ROW_DAMAGE, width, height)
                    .revision(revision)
                    .pointer_events_none()
                    .response();
            }
        });
        let follow_links = ui.input().command;
        let area = ui
            .custom_area(id, Sizing::FILL, Sizing::FILL)
            .opaque()
            .revision(screen.surface_revision);
        if !focused {
            return area.pointer_events_none().response();
        }
        let area = area.keys(input::KEYS).ime();
        let track = follow_links
            || screen.modes.has(Modes::MOUSE_MOTION)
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
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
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
            let result = self.terminal.input(&mut self.input);
            if self.input.capacity() > 65536 {
                self.input = Vec::new();
            }
            return result;
        }
        Ok(())
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        layout: Layout,
        settings: &Settings,
        active: bool,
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
        self.focus(active && interactive && ui.window_focused() && !self.closed());
        // Explorer can own keyboard focus through the entire drag. The drop
        // point selects the terminal, not whichever widget last had the IME.
        let accept_files = interactive
            && (ui.files_hovering() || !ui.dropped_files().is_empty())
            && !self.closed()
            && self.controls.find.is_none()
            && ui.input().preedit.is_empty()
            && self.ssh().is_none_or(|client| client.ready)
            && self.shared().is_none_or(|peer| {
                matches!(peer, crate::shared::Connection::Remote(c) if c.ready && !c.read_only)
            });
        let screen = &mut self.terminal.screen;
        screen.prepare_rows();
        // Do not install an animation timer for inactive or plain-text tabs.
        let blink = self.focused
            && (0..screen.visible_rows()).any(|row| {
                screen.prepared(row).map_or_else(
                    || {
                        screen
                            .line(row)
                            .runs
                            .iter()
                            .any(|run| run.style.attrs.has(Attrs::BLINK))
                    },
                    |slot| slot.layout.blink,
                )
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

        // CPUI 0.4.3 presents the whole Windows buffer on a native key
        // redraw with no damage. Repaint the input row while awaiting echo,
        // even for a TUI with a hidden cursor. Never echo locally.
        if self.focused && self.controls.find.is_none() && input::has_keyboard_input(ui.input()) {
            screen.invalidate_input_row();
        }
        // The tag remains valid if a drop changes the tab order before paint.
        let revision = screen.revision;
        let mut dropped = false;
        ui.key(("terminal", self.id), |ui| {
            let area = surface(ui, self.id, layout, screen, self.focused);
            if accept_files && ui.pointer().is_some_and(|(x,y)| area.rect().contains(x,y)) {
                if !ui.dropped_files().is_empty() {
                    dropped = input::paste_files(
                        ui.dropped_files(), screen.modes.has(Modes::BRACKETED_PASTE), &mut self.input,
                    );
                    if dropped {
                        self.controls.after_input(screen);
                    } else {
                        ui.toast(tr("Cannot insert these paths. Drop valid files or folders without control characters.")).danger();
                    }
                    return;
                }
                let t = settings.skin.tokens();
                ui.column().absolute().inset(2.).border(2.,t.accent).center().children(|ui| {
                    ui.row().rounded(t.radius_ctrl).px(14.).py(9.).bg(t.well).children(|ui| {
                        ui.text(tr("Drop to insert paths")).text_color(t.text);
                    });
                });
            }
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
        match self.send() {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                // Rejected user input must not replay later in another prompt.
                ui.toast(if dropped {
                    tr("The input queue is full. No paths were inserted.")
                } else {
                    tr("Input not sent. Wait for the queue to clear or paste less text.")
                })
                .danger();
                Ok(())
            }
            result => result,
        }
    }

    pub fn paint(&self, frame: &mut Frame<'_>, rect: Rect) {
        let screen = &self.terminal.screen;
        #[cfg(terra_perf)]
        let start = std::time::Instant::now();
        render::background(frame, rect, screen);
        if let Some(layout) = self.layout {
            #[cfg(terra_perf)]
            let content = std::time::Instant::now();
            let _painted = layout.paint_content(
                frame,
                rect,
                screen,
                self.focused,
                self.blink_hidden,
                &self.controls,
            );
            #[cfg(terra_perf)]
            crate::perf::paint(
                _painted,
                screen.visible_rows(),
                content.duration_since(start),
                content.elapsed(),
            );
        }
    }
}
