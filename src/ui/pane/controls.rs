use super::{composition::Composition, find::Find, input, render::Layout};
use crate::{
    i18n::tr,
    keymap::{ClickKey, Command, Keymap, MouseCommand},
    settings::{ImeMode, Settings},
    terminal::Screen,
    text::{self, Point, Span, links},
};
use cpui::{CursorIcon, IconName, Key, Rect, Response, Shortcut, Ui};
use std::time::{Duration, Instant};
use winc_pty::{
    input::{self as vt, Button, Mods, MouseAction},
    protocol::Modes,
};

#[derive(Default)]
pub struct Controls {
    pub selection: Option<Span>,
    pub(super) link: Option<links::Hit>,
    link_cell: Option<(Point, u64)>,
    pub find: Option<Find>,
    pub ime: Composition,
    anchor: Option<(u64, ImeMode, Rect)>,
    epoch: u64,
    wheel: Wheel,
    drag: Option<Drag>,
    middle_drag: bool,
    middle_action: Option<MouseCommand>,
    next_scroll: Option<Instant>,
    last: Option<(u16, u16)>,
}

struct WheelDelta {
    // Positive toward older history. Only whole wheel notches have a known count.
    rows: f64,
    notches: usize,
}

impl WheelDelta {
    fn from_input(ui: &Ui<'_>, layout: Layout, pixels: f32) -> Self {
        let precise = || Self {
            rows: f64::from(pixels) / f64::from(layout.cell_height()),
            notches: 0,
        };
        if !ui.input().scroll_notches {
            return precise();
        }

        // Undo CPUI 0.4.3's text_unit + wheel_step conversion. It adds all
        // notches since the previous redraw and reads this setting on each turn.
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
        };
        let mut lines = 3u32;
        // SAFETY: SPI_GETWHEELSCROLLLINES writes one UINT to the supplied address.
        if unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0) }
            == 0
        {
            lines = 3;
        }
        // With notches disabled, only a simultaneous pixel delta can move.
        if lines == 0 {
            return precise();
        }
        if lines == u32::MAX {
            return Self::discrete(
                pixels,
                ui.window_size().1 * 0.875,
                u32::from(layout.size.rows) - 1,
            );
        }
        let size = ui.theme().font_size;
        let m = ui.font_system().metrics(cpui::Font::ui(size));
        let line = (size * 1.5).max((m.ascent + m.descent).ceil()).round();
        Self::discrete(pixels, line * lines as f32, lines)
    }

    fn discrete(pixels: f32, step: f32, lines: u32) -> Self {
        let turns = (pixels / step).round();
        Self {
            rows: f64::from(turns) * f64::from(lines),
            // Bound queued application input if settings changed mid-batch.
            notches: (turns.abs() as usize).min(32),
        }
    }
}

#[derive(Default)]
struct Wheel {
    partial: f64,
    modes: Modes,
}

impl Wheel {
    fn update(
        &mut self,
        screen: &mut Screen,
        cell: Option<(u16, u16)>,
        mods: Mods,
        delta: Option<WheelDelta>,
        out: &mut Vec<u8>,
    ) {
        let mode = screen.modes;
        let live = cell.filter(|_| screen.offset == 0 && !mods.shift);
        if live.is_none() || self.modes != mode {
            self.partial = 0.;
            self.modes = mode;
        }
        let Some(delta) = delta else { return };
        let mouse = live.filter(|_| vt::wants_mouse(mode));
        let arrows = live.is_some() && mode.has(Modes::ALT_SCREEN | Modes::ALT_SCROLL);
        if mouse.is_none() && !arrows {
            screen.scroll_by(delta.rows);
            #[cfg(terra_perf)]
            crate::perf::wheel(0);
            return;
        }

        let up = delta.rows > 0.;
        let count = if delta.notches != 0 {
            self.partial = 0.;
            delta.notches
        } else {
            // Dampen sub-cell motion like xterm. A pixel batch crossing the
            // threshold is one event, never a burst proportional to its size.
            if self.partial.signum() != delta.rows.signum() {
                self.partial = 0.;
            }
            self.partial += if delta.rows.abs() < 1. {
                delta.rows * 0.3
            } else {
                delta.rows
            };
            if self.partial.abs() < 1. {
                #[cfg(terra_perf)]
                crate::perf::wheel(0);
                return;
            }
            self.partial = self.partial.fract();
            1
        };

        let start = out.len();
        if let Some(cell) = mouse {
            let button = if up {
                Button::WheelUp
            } else {
                Button::WheelDown
            };
            if !vt::mouse(button, MouseAction::Press, cell, mods, mode, out) {
                return;
            }
        } else {
            let key = if up { vt::Key::Up } else { vt::Key::Down };
            vt::encode(key, Mods::default(), mode, screen.keyboard, out);
        }
        let end = out.len();
        for _ in 1..count {
            out.extend_from_within(start..end);
        }
        #[cfg(terra_perf)]
        crate::perf::wheel(if mouse.is_some() { count } else { 0 });
    }
}

// Keep a drag's owner until release, even when Shift changes mid-gesture.
#[derive(Clone, Copy)]
enum Drag {
    Text(Point),
    Link,
    Cancelled,
    Scroll(f32),
    Application,
}

#[derive(Clone, Copy)]
pub struct Bar {
    pub track: Rect,
    pub thumb: Rect,
    history: i32,
}

impl Bar {
    pub fn for_view(layout: Layout, screen: &Screen) -> Option<Self> {
        let range = screen.range();
        let visible = i32::from(layout.size.rows);
        let total = (range.end - range.start) as i32;
        let history = total - visible;
        if history == 0 {
            return None;
        }
        let view = layout.view();
        // Overlay the right edge when the user leaves no scrollbar gutter.
        let track = Rect::new(layout.viewport.w - 8., view.y, 8., view.h);
        let visible = view.h / layout.cell_height();
        let h = (track.h * visible / total as f32).max(20.).min(track.h);
        let y = track.y
            + (track.h - h) * (1. - screen.scroll_position() / screen.scroll_limit()) as f32;
        Some(Self {
            track,
            thumb: Rect::new(track.x + 1., y, 5., h),
            history,
        })
    }

    fn scroll_to(self, screen: &mut Screen, y: f32) {
        let bottom = self.track.y + (self.track.h - self.thumb.h);
        let travel = bottom - self.track.y;
        if travel > 0. && y != self.thumb.y {
            let fraction = (f64::from(bottom - y) / f64::from(travel)).clamp(0., 1.);
            let offset = fraction * screen.scroll_limit();
            screen.scroll_by(offset - screen.scroll_position());
        }
    }
}

#[derive(PartialEq)]
enum Action {
    Copy,
    Paste,
    PasteSelection,
    All,
    Find,
}

impl Action {
    fn mouse(command: MouseCommand, selected: bool) -> Option<Self> {
        match command {
            MouseCommand::CopyOrPaste if selected => Some(Self::Copy),
            MouseCommand::Copy => Some(Self::Copy),
            MouseCommand::CopyOrPaste | MouseCommand::Paste => Some(Self::Paste),
            MouseCommand::PasteSelection => Some(Self::PasteSelection),
            MouseCommand::Menu | MouseCommand::Off => None,
        }
    }
}

fn menu(ui: &mut Ui<'_>, area: &Response, selected: bool, keys: &Keymap) -> Option<Option<Action>> {
    ui.context_menu(area).children(|ui| {
        let mut action = None;
        for (item, label, icon, key) in [
            (
                Action::Copy,
                tr("Copy"),
                Some(IconName::Copy),
                keys.get(Command::Copy),
            ),
            (
                Action::Paste,
                tr("Paste"),
                Some(IconName::Clipboard),
                Some(Shortcut::command('v')),
            ),
            (
                Action::All,
                tr("Select all"),
                None,
                keys.get(Command::SelectAll),
            ),
            (
                Action::Find,
                tr("Find"),
                Some(IconName::Search),
                keys.get(Command::Find),
            ),
        ] {
            if item == Action::All {
                ui.menu_separator();
            }
            let mut row = ui
                .menu_item(label)
                .disabled(item == Action::Copy && !selected);
            if let Some(icon) = icon {
                row = row.icon(icon);
            }
            if let Some(key) = key {
                row = row.shortcut(key);
            }
            if row.clicked() {
                action = Some(item);
            }
        }
        action
    })
}

fn shortcut(input: &cpui::Input, selected: bool, keys: &Keymap) -> Option<Action> {
    match keys.pressed(input) {
        Some(Command::Find) => Some(Action::Find),
        Some(Command::SelectAll) => Some(Action::All),
        Some(Command::Copy) => Some(Action::Copy),
        // Ctrl+C still interrupts the shell when nothing is selected.
        None if selected
            && input.keys.contains(&Key::Copy)
            && (input.shortcuts.is_empty()
                || input.shortcuts.contains(&Shortcut::command('c'))
                || input.shortcuts.contains(&Shortcut::new(Key::Insert).ctrl())) =>
        {
            Some(Action::Copy)
        }
        _ => None,
    }
}

impl Controls {
    pub fn blur(&mut self) {
        self.ime.clear();
        self.link = None;
        self.link_cell = None;
        self.drag = None;
        self.middle_drag = false;
        self.middle_action = None;
        self.next_scroll = None;
        self.last = None;
        self.wheel = Wheel::default();
        if let Some(find) = &mut self.find {
            find.focus(None);
        }
    }

    pub fn open_find(&mut self, screen: &mut Screen) {
        if let Some(find) = &mut self.find {
            find.focus(None);
            return;
        }
        let mut find = Find::default();
        let seed = self.selection.filter(|_| self.epoch == screen.epoch);
        find.focus(seed.map(|s| text::selected(screen, s)));
        self.select(screen, None);
        self.blur();
        self.find = Some(find);
        screen.invalidate();
    }

    fn select(&mut self, screen: &mut Screen, selection: Option<Span>) {
        let selection = selection.filter(|s| s.start != s.end);
        if selection != self.selection {
            self.selection = selection;
            screen.invalidate();
        }
    }

    fn pointer(
        &mut self,
        ui: &mut Ui<'_>,
        area: &Response,
        layout: Layout,
        screen: &mut Screen,
        out: &mut Vec<u8>,
    ) -> Option<links::Target> {
        let i = ui.input();
        let mode = screen.modes;
        let mods = Mods {
            ctrl: i.command,
            shift: i.shift,
            alt: false,
        };
        let rect = layout.viewport;
        let pointer = i.pointer.map(|(x, y)| (x - rect.x, y - rect.y));
        // CPUI input is global. Require both the current pane bounds and the
        // topmost widget hit. A captured drag alone may finish outside them.
        let inside = i.pointer.is_some_and(|(x, y)| rect.contains(x, y))
            && (area.hovered()
                || area.pressed()
                || area.clicked()
                || area.secondary_clicked()
                || area.middle_clicked());
        let grid = layout.view();
        let in_grid = inside && pointer.is_some_and(|(x, y)| grid.contains(x, y));
        // History is selectable but has no application mouse coordinates.
        let pos = pointer
            .filter(|&(x, y)| inside && layout.grid.contains(x, y))
            .map(|(x, y)| layout.hit(x, y));
        let local = !vt::wants_mouse(mode) || i.shift || screen.offset != 0 || pos.is_none();
        let bar = Bar::for_view(layout, screen);
        let over = bar.filter(|b| {
            inside && (local || !in_grid) && pointer.is_some_and(|(x, y)| b.track.contains(x, y))
        });
        let cell = if i.command
            && !i.shift
            && i.preedit.is_empty()
            && in_grid
            && over.is_none()
            && matches!(self.drag, None | Some(Drag::Link))
        {
            pointer.map(|(x, y)| {
                let (col, row) = layout.cell_at(screen, x, y);
                Point {
                    row: screen.first_visible() + u64::from(row),
                    col: usize::from(col) + screen.pan_at(row.into()),
                }
            })
        } else {
            None
        };
        let key = cell.map(|p| (p, screen.content_revision));
        if key != self.link_cell {
            let next = cell.and_then(|p| links::at(screen, p));
            // A drag or a link changing beneath the pointer is not a click.
            if matches!(self.drag, Some(Drag::Link))
                && (self.link_cell.map(|(p, _)| p) != cell || self.link != next)
            {
                self.drag = Some(Drag::Cancelled);
            }
            self.link_cell = key;
            if self.link != next {
                self.link = next;
                screen.invalidate();
            }
        }
        if (in_grid || over.is_some())
            && i.pressed
            && (area.pressed() || area.clicked())
            && let Some((x, y)) = pointer
        {
            self.select(screen, None);
            self.drag = Some(if let Some(bar) = over {
                let offset = if bar.thumb.contains(bar.thumb.x, y) {
                    y - bar.thumb.y
                } else {
                    bar.thumb.h / 2.
                };
                Drag::Scroll(offset)
            } else if self.link.is_some() {
                Drag::Link
            } else if local {
                Drag::Text(layout.point(screen, x, y))
            } else {
                Drag::Application
            });
        }
        let report = match self.drag {
            Some(Drag::Application) => true,
            Some(_) => false,
            None => !local && over.is_none(),
        };
        if i.middle_pressed {
            self.middle_drag = report && in_grid;
        }
        let mut auto_scroll = false;
        if let Some((x, y)) = pointer {
            match self.drag {
                Some(Drag::Scroll(offset)) => {
                    if let Some(bar) = bar {
                        bar.scroll_to(screen, y - offset)
                    }
                }
                Some(Drag::Text(anchor)) => {
                    if i.down && (y < grid.y || y > grid.bottom()) {
                        let now = Instant::now();
                        auto_scroll = true;
                        if self.next_scroll.is_none_or(|at| now >= at) {
                            screen.scroll(if y < grid.y { 1 } else { -1 });
                            self.next_scroll = Some(now + Duration::from_millis(45));
                        }
                    } else {
                        self.next_scroll = None;
                    }
                    let end = layout.point(screen, x, y);
                    self.select(screen, Some(Span::between(anchor, end)));
                }
                _ => {}
            }
            if in_grid && !report && over.is_none() && area.clicks() >= 2 && self.link.is_none() {
                let (c, r) = layout.cell_at(screen, x, y);
                let row = screen.first_visible() + u64::from(r);
                let span = if area.double_clicked() {
                    text::word(
                        screen.line(usize::from(r)),
                        Point {
                            row,
                            col: usize::from(c) + screen.pan_at(r.into()),
                        },
                    )
                } else {
                    Span {
                        start: Point { row, col: 0 },
                        end: Point {
                            row,
                            col: usize::MAX,
                        },
                    }
                };
                self.select(screen, Some(span));
            }
        }
        let left_drag = matches!(self.drag, Some(Drag::Application));
        if screen.offset == 0
            && let Some(cell) = pos.or(self.last)
        {
            let mut send = |button, action| {
                vt::mouse(button, action, cell, mods, mode, out);
            };
            if left_drag && i.pressed {
                send(Button::Left, MouseAction::Press);
            }
            if left_drag && i.released {
                send(Button::Left, MouseAction::Release);
            }
            if self.middle_drag && i.middle_pressed {
                send(Button::Middle, MouseAction::Press);
            }
            if self.middle_drag && i.middle_released {
                send(Button::Middle, MouseAction::Release);
            }
            if report && in_grid && area.secondary_clicked() {
                send(Button::Right, MouseAction::Press);
                send(Button::Right, MouseAction::Release);
            }
            if report
                && in_grid
                && self.last.is_some()
                && pos != self.last
                && !i.pressed
                && !i.released
                && !i.middle_pressed
                && !i.middle_released
                && (!i.down || left_drag)
                && (!i.middle_down || self.middle_drag)
            {
                let button = if left_drag {
                    Button::Left
                } else if self.middle_drag {
                    Button::Middle
                } else {
                    Button::None
                };
                send(button, MouseAction::Motion);
            }
        }
        let follow = matches!(self.drag, Some(Drag::Link)) && area.clicked() && area.clicks() == 1;
        if i.released || !i.down {
            self.drag = None;
            self.next_scroll = None;
        }
        if i.middle_released || !i.middle_down {
            self.middle_drag = false;
        }
        if in_grid || (self.drag.is_none() && !self.middle_drag) {
            self.last = pos;
        }
        // CPUI turns Shift+wheel horizontal. Recover it for the local override.
        let pixels = if i.shift && i.scroll == 0. {
            -i.scroll_x
        } else {
            -i.scroll
        };
        if i.scroll_began {
            self.wheel.partial = 0.;
        }
        if pixels != 0. || self.wheel.partial != 0. {
            let delta = (pixels != 0. && (in_grid || over.is_some()))
                .then(|| WheelDelta::from_input(ui, layout, pixels));
            let cell = pos.filter(|_| {
                over.is_none() && !matches!(self.drag, Some(Drag::Scroll(_) | Drag::Text(_)))
            });
            self.wheel.update(screen, cell, mods, delta, out);
        }
        if auto_scroll {
            ui.request_repaint_after(Duration::from_millis(45));
        }
        if let Some(bar) = over {
            ui.tooltip(
                area,
                format_args!(
                    "{} {} / {} {}",
                    tr("Scrolled back"),
                    screen.offset,
                    bar.history,
                    tr("lines · drag the scrollbar · Shift + ←/→ to scroll sideways")
                ),
            );
        } else if let Some(hit) = &self.link {
            ui.set_cursor(CursorIcon::Pointer);
            ui.tooltip(
                area,
                format_args!("{} · {}", tr("Ctrl+click to open"), hit.target),
            );
        } else if local && inside && area.hovered() {
            ui.set_cursor(CursorIcon::Text);
        }
        if follow {
            self.link_cell = None;
            screen.invalidate();
            return self.link.take().map(|hit| hit.target);
        }
        None
    }

    pub fn update(
        &mut self,
        ui: &mut Ui<'_>,
        area: &Response,
        layout: Layout,
        screen: &mut Screen,
        settings: &Settings,
        out: &mut Vec<u8>,
        primary_selection: &mut String,
    ) {
        let ime_mode = settings.ime;
        if self.epoch != screen.epoch
            || self.selection.is_some_and(|s| {
                let loaded = screen.loaded();
                !loaded.contains(&s.start.row) || !loaded.contains(&s.end.row)
            })
        {
            self.epoch = screen.epoch;
            self.select(screen, None);
            self.drag = None;
            self.wheel = Wheel::default();
        }
        let mode = screen.modes;
        let rows = layout.size.rows;
        let composing = !ui.input().preedit.is_empty();
        let action = if !composing && (area.focused() || self.find.is_some()) {
            shortcut(ui.input(), self.selection.is_some(), &settings.keybindings)
        } else {
            None
        };
        if let Some(find) = &mut self.find {
            if action == Some(Action::Find) {
                find.focus(None);
            }
            if !find.show(ui, screen, layout, area) {
                self.find = None;
                ui.focus(area);
                screen.invalidate();
            }
            return;
        }
        let input = ui.input();
        let local = !composing && (!vt::wants_mouse(mode) || input.shift || screen.offset != 0);
        let selected = self.selection.is_some();
        let keys = &settings.keybindings;
        // Latch ownership on press, not release. A Shift change during a TUI
        // mouse drag must not turn its release into a local paste.
        if input.middle_pressed {
            self.middle_action = local.then(|| keys.terminal_click(true, ClickKey::current(input)));
        }
        let right = if area.secondary_clicked() && local {
            keys.terminal_click(false, ClickKey::current(input))
        } else {
            MouseCommand::Off
        };
        let mouse = if area.middle_clicked() && !composing && !self.middle_drag {
            self.middle_action
                .and_then(|command| Action::mouse(command, selected))
        } else {
            Action::mouse(right, selected)
        };
        if input.middle_released || !input.middle_down {
            self.middle_action = None;
        }
        let chosen = if !area.secondary_clicked() || right == MouseCommand::Menu {
            menu(ui, area, selected, keys)
        } else {
            None
        };
        if chosen.is_some() {
            self.wheel.partial = 0.;
        }
        if matches!(chosen, Some(None)) {
            return;
        }
        if !area.focused() && !ui.input().pressed {
            ui.focus(area);
        }
        let mut remember = false;
        if chosen.is_none() {
            remember = (ui.input().released && matches!(self.drag, Some(Drag::Text(_))))
                || area.clicks() >= 2;
            if let Some(target) = self.pointer(ui, area, layout, screen, out) {
                match target {
                    links::Target::Web(url) => crate::ui::kit::open_url(ui, &url),
                    links::Target::File(path) => crate::ui::kit::open_file(ui, &path),
                }
                return;
            }
        }
        let before = out.len();
        let action = chosen.flatten().or(mouse).or(action);
        match action {
            Some(Action::Find) => self.open_find(screen),
            Some(Action::All) => {
                remember = true;
                let range = screen.loaded();
                if range.is_empty() {
                    return;
                }
                self.select(
                    screen,
                    Some(Span {
                        start: Point {
                            row: range.start,
                            col: 0,
                        },
                        end: Point {
                            row: range.end - 1,
                            col: usize::MAX,
                        },
                    }),
                );
            }
            Some(Action::Copy) => {
                if let Some(span) = self.selection {
                    let text = text::selected(screen, span);
                    if !text.is_empty() {
                        ui.copy_text(text);
                    }
                    self.select(screen, None);
                }
            }
            Some(Action::Paste) => {
                if let Some(s) = ui.clipboard_text() {
                    input::paste(&s, mode.has(Modes::BRACKETED_PASTE), out);
                }
            }
            Some(Action::PasteSelection) => {
                if !primary_selection.is_empty() {
                    input::paste(primary_selection, mode.has(Modes::BRACKETED_PASTE), out);
                }
            }
            None => {
                if !composing
                    && area.focused()
                    && ui.input().shift
                    && !ui.input().command
                    && !mode.has(Modes::ALT_SCREEN)
                {
                    let page = i32::from(rows) - 1;
                    if screen.offset != 0 {
                        let step = (i32::from(layout.size.cols) / 2).max(1);
                        if ui.take_key(Key::Left) {
                            screen.pan_by(-step);
                        }
                        if ui.take_key(Key::Right) {
                            screen.pan_by(step);
                        }
                    }
                    for (key, delta) in [
                        (Key::PageUp, page),
                        (Key::PageDown, -page),
                        (Key::Home, i32::MAX),
                        (Key::End, i32::MIN),
                    ] {
                        if ui.take_key(key) {
                            screen.scroll(delta);
                        }
                    }
                }
                if !composing
                    && area.focused()
                    && self.selection.is_some()
                    && ui.take_key(Key::Escape)
                {
                    self.select(screen, None);
                }
                let (text, cursor) = ui
                    .ime_on(area)
                    .map_or(("", None), |ime| (ime.preedit(), ime.preedit_cursor()));
                if !text.is_empty() {
                    screen.bottom();
                }
                let anchor = match self.anchor {
                    Some((revision, mode, rect))
                        if revision == screen.revision && mode == ime_mode =>
                    {
                        rect
                    }
                    _ => {
                        let rect = layout.caret(screen, ime_mode);
                        self.anchor = Some((screen.revision, ime_mode, rect));
                        rect
                    }
                };
                if self
                    .ime
                    .update(text, cursor, anchor, layout.grid, layout.cell_width())
                {
                    screen.invalidate();
                }
                ui.set_ime_caret(
                    area,
                    if text.is_empty() {
                        anchor
                    } else {
                        self.ime.caret()
                    },
                );
                input::collect(ui, area, mode, screen.keyboard, out);
            }
        }
        // Snapshot only the completed selection. Scrolling, clearing the
        // highlight or switching tabs must not replace it or the clipboard.
        if remember
            && let Some(span) = self.selection
            && keys.uses_selection()
        {
            *primary_selection = text::selected(screen, span);
        }
        if out.len() > before {
            self.after_input(screen);
        }
    }

    pub(super) fn after_input(&mut self, screen: &mut Screen) {
        self.select(screen, None);
        if screen.offset != 0 {
            screen.bottom();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_pty::protocol::Size;

    fn screen() -> Screen {
        Screen::preview(
            Size {
                cols: 8,
                rows: 3,
                width: 80,
                height: 60,
            },
            Default::default(),
            "1\r\n2\r\n3\r\n4\r\n5\r\n6",
        )
    }

    fn precise(rows: f64) -> Option<WheelDelta> {
        Some(WheelDelta { rows, notches: 0 })
    }

    #[test]
    fn ctrl_click_follows_only_a_stable_link_without_reporting_a_mouse_press() {
        use cpui::{App, Context, Offscreen};
        struct Client {
            screen: Screen,
            controls: Controls,
            layout: Layout,
            opened: Option<links::Target>,
            sent: Vec<u8>,
        }
        impl App for Client {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let area = super::super::surface(ui, 2, self.layout, &self.screen, true);
                // CPUI may perform multiple layout passes for a single click.
                if let Some(dest) =
                    self.controls
                        .pointer(ui, &area, self.layout, &mut self.screen, &mut self.sent)
                {
                    assert!(self.opened.replace(dest).is_none(), "opened twice");
                }
            }
        }
        let settings = Settings::default();
        let fonts = super::super::render::fonts(&settings.font_list());
        let layout = Layout::with_fonts(
            &cpui::FontSystem::new(&fonts).unwrap(),
            1.,
            cpui::Font::mono(16.),
            Rect::new(0., 0., 640., 300.),
            settings.terminal_layout,
        );
        for case in [
            "click",
            "drag",
            "changed",
            "release-ctrl",
            "plain",
            "file",
            "folder-changed",
        ] {
            let mut window = Client {
                screen: Screen::preview(
                    layout.size,
                    settings.colors(),
                    "\x1b[?1000h\x1b[?1006hhttps://example.org/one",
                ),
                controls: Default::default(),
                layout,
                opened: None,
                sent: Vec::new(),
            };
            if matches!(case, "file" | "folder-changed") {
                window.screen.file_root = Some(links::Folder::new(r"D:\old".into()));
                window
                    .screen
                    .feed_frame(b"\x1b]9;9;D:\\project\x07\r\x1b[2K.\\src\\main.rs:8:2");
            }
            let mut ctx = Context::new(settings.skin.ui());
            let mut surface = Offscreen::with_fonts(640., 300., 1., &fonts).unwrap();
            for _ in 0..3 {
                ctx.frame(&mut surface, &mut window);
            }
            ctx.input.command = case != "plain";
            ctx.input.pointer = Some((layout.grid.x + 2., layout.grid.y + 3.));
            ctx.input.pressed = true;
            ctx.input.down = true;
            ctx.frame(&mut surface, &mut window);
            assert!(window.opened.is_none());
            assert_eq!(window.controls.link.is_some(), case != "plain");
            match case {
                "drag" => ctx.input.pointer = Some((layout.grid.x + 40., layout.grid.y + 3.)),
                "changed" => window.screen.feed_frame(b"\rhttps://example.org/two"),
                "folder-changed" => window.screen.feed_frame(b"\x1b]9;9;D:\\other\x07"),
                "release-ctrl" => ctx.input.command = false,
                _ => {}
            }
            ctx.input.released = true;
            ctx.input.down = false;
            ctx.frame(&mut surface, &mut window);
            if case == "click" {
                assert_eq!(
                    window.opened,
                    Some(links::Target::Web("https://example.org/one".into()))
                );
            } else if case == "file" {
                assert_eq!(
                    window.opened,
                    Some(links::Target::File(r"D:\project\src\main.rs".into()))
                );
            } else {
                assert!(window.opened.is_none(), "{case}");
            }
            if case == "plain" {
                assert_eq!(window.sent, b"\x1b[<0;1;1M\x1b[<0;1;1m");
            } else {
                assert!(window.sent.is_empty(), "{case}");
            }
        }
    }

    #[test]
    fn application_wheel_counts_notches_not_lines_or_pixels() {
        let mut screen = screen();
        screen.modes = Modes(Modes::MOUSE_PRESS | Modes::MOUSE_SGR);
        let mut wheel = Wheel::default();
        let mut out = Vec::new();
        for (step, lines) in [(14., 1), (60., 3), (240., 10), (700., 2)] {
            let delta = WheelDelta::discrete(step, step, lines);
            wheel.update(
                &mut screen,
                Some((2, 1)),
                Mods::default(),
                Some(delta),
                &mut out,
            );
            assert_eq!(out, b"\x1b[<64;3;2M");
            out.clear();
        }
        let batch = WheelDelta::discrete(-180., 60., 3);
        wheel.update(
            &mut screen,
            Some((2, 1)),
            Mods::default(),
            Some(batch),
            &mut out,
        );
        assert_eq!(out, b"\x1b[<65;3;2M".repeat(3));
        out.clear();
        wheel.update(
            &mut screen,
            Some((2, 1)),
            Mods::default(),
            precise(8.),
            &mut out,
        );
        assert_eq!(out, b"\x1b[<64;3;2M");
    }

    #[test]
    fn precision_wheel_reverses_without_debt_and_resets_between_protocols() {
        let mut screen = screen();
        screen.modes = Modes(Modes::ALT_SCREEN | Modes::ALT_SCROLL | Modes::APP_CURSOR);
        let mut wheel = Wheel::default();
        let mut out = Vec::new();
        let cell = Some((0, 0));
        for rows in [0.5; 6].into_iter().chain([-0.5; 7]) {
            wheel.update(&mut screen, cell, Mods::default(), precise(rows), &mut out);
        }
        assert_eq!(out, b"\x1bOB");
        out.clear();
        for _ in 0..6 {
            wheel.update(&mut screen, cell, Mods::default(), precise(0.5), &mut out);
        }
        screen.modes =
            Modes(Modes::MOUSE_PRESS | Modes::MOUSE_SGR | Modes::ALT_SCREEN | Modes::ALT_SCROLL);
        wheel.update(&mut screen, cell, Mods::default(), precise(0.5), &mut out);
        assert!(out.is_empty());
        wheel.update(&mut screen, cell, Mods::default(), precise(1.), &mut out);
        assert_eq!(out, b"\x1b[<64;1;1M");
    }

    #[test]
    fn history_is_fractional_and_only_the_live_grid_reports() {
        let mut screen = screen();
        let mut wheel = Wheel::default();
        let mut out = Vec::new();
        let cell = Some((1, 1));
        wheel.update(&mut screen, cell, Mods::default(), precise(0.25), &mut out);
        assert_eq!(screen.scroll_position(), 0.25);
        screen.modes = Modes(Modes::MOUSE_PRESS | Modes::MOUSE_SGR);
        wheel.update(&mut screen, cell, Mods::default(), precise(-1.), &mut out);
        assert_eq!(screen.scroll_position(), 0.);
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        wheel.update(
            &mut screen,
            cell,
            shift,
            Some(WheelDelta::discrete(40., 40., 2)),
            &mut out,
        );
        assert_eq!(screen.scroll_position(), 2.);
        assert!(out.is_empty());

        let bar = Bar {
            track: Rect::new(0., 10., 8., 60.),
            thumb: Rect::new(1., 20., 5., 30.),
            history: 3,
        };
        bar.scroll_to(&mut screen, 25.);
        assert_eq!(screen.scroll_position(), 1.5);
        bar.scroll_to(&mut screen, 40.);
        assert_eq!(screen.scroll_position(), 0.);
    }
}
