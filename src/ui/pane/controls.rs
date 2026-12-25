use super::{composition::Composition, find::Find, input, render::Layout};
use crate::{
    i18n::tr,
    settings::ImeMode,
    terminal::Screen,
    text::{self, Point, Span},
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
    pub find: Option<Find>,
    pub ime: Composition,
    anchor: Option<(u64, ImeMode, Rect)>,
    epoch: u64,
    wheel: f32,
    drag: Option<Drag>,
    middle_drag: bool,
    next_scroll: Option<Instant>,
    last: Option<(u16, u16)>,
}

// Keep a drag's owner until release, even when Shift changes mid-gesture.
#[derive(Clone, Copy)]
enum Drag {
    Text(Point),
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
        let grid = layout.grid();
        let track = Rect::new(grid.right() + 2., grid.y, 8., grid.h);
        let h = (track.h * visible as f32 / total as f32)
            .max(20.)
            .min(track.h);
        let y = track.y + (track.h - h) * (1. - screen.offset as f32 / history as f32);
        Some(Self {
            track,
            thumb: Rect::new(track.x + 1., y, 5., h),
            history,
        })
    }

    fn scroll_to(self, screen: &mut Screen, y: f32) {
        let fraction = ((y - self.track.y) / (self.track.h - self.thumb.h).max(1.)).clamp(0., 1.);
        let offset = ((1. - fraction) * self.history as f32).round() as i32;
        screen.scroll(offset - screen.offset as i32);
    }
}

#[derive(PartialEq)]
enum Action {
    Copy,
    Paste,
    All,
    Find,
}

fn menu(ui: &mut Ui<'_>, area: &Response, selected: bool) -> Option<Option<Action>> {
    ui.context_menu(area).children(|ui| {
        let mut action = None;
        if ui
            .menu_item(tr("复制"))
            .icon(IconName::Copy)
            .shortcut(Shortcut::command('c').shift())
            .disabled(!selected)
            .clicked()
        {
            action = Some(Action::Copy);
        }
        if ui
            .menu_item(tr("粘贴"))
            .icon(IconName::Clipboard)
            .shortcut(Shortcut::command('v'))
            .clicked()
        {
            action = Some(Action::Paste);
        }
        ui.menu_separator();
        if ui
            .menu_item(tr("全选"))
            .shortcut(Shortcut::command('a').shift())
            .clicked()
        {
            action = Some(Action::All);
        }
        if ui
            .menu_item(tr("查找"))
            .icon(IconName::Search)
            .shortcut(Shortcut::command('f').shift())
            .clicked()
        {
            action = Some(Action::Find);
        }
        action
    })
}

fn shortcut(input: &cpui::Input, selected: bool) -> Option<Action> {
    let has = |s| input.shortcuts.contains(&s);
    if has(Shortcut::command('f').shift()) {
        Some(Action::Find)
    } else if has(Shortcut::command('a').shift()) {
        Some(Action::All)
    } else if has(Shortcut::command('c').shift()) || (selected && input.keys.contains(&Key::Copy)) {
        Some(Action::Copy)
    } else {
        None
    }
}

impl Controls {
    pub fn blur(&mut self) {
        self.ime.clear();
        self.drag = None;
        self.middle_drag = false;
        self.next_scroll = None;
        self.last = None;
        self.wheel = 0.;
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
        screen.revision += 1;
    }

    fn select(&mut self, screen: &mut Screen, selection: Option<Span>) {
        let selection = selection.filter(|s| s.start != s.end);
        if selection != self.selection {
            self.selection = selection;
            screen.revision += 1;
        }
    }

    fn pointer(
        &mut self,
        ui: &mut Ui<'_>,
        area: &Response,
        layout: Layout,
        screen: &mut Screen,
        out: &mut Vec<u8>,
    ) {
        let i = ui.input();
        let mode = screen.modes;
        let mods = Mods {
            ctrl: i.command,
            shift: i.shift,
            alt: false,
        };
        let local = !vt::wants_mouse(mode) || i.shift || screen.offset != 0;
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
        let pos = pointer.filter(|_| inside).map(|(x, y)| layout.hit(x, y));
        let bar = Bar::for_view(layout, screen);
        let over = bar.filter(|b| inside && pointer.is_some_and(|(x, y)| b.track.contains(x, y)));
        if inside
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
            self.middle_drag = report && inside;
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
                    let grid = layout.grid();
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
            if inside && !report && over.is_none() && area.clicks() >= 2 {
                let (c, r) = layout.hit(x, y);
                let row = screen.top() + u64::from(r);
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
        if let Some(cell) = pos.or(self.last) {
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
            if report && inside && area.secondary_clicked() {
                send(Button::Right, MouseAction::Press);
                send(Button::Right, MouseAction::Release);
            }
            if report
                && inside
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
        if i.released || !i.down {
            self.drag = None;
            self.next_scroll = None;
        }
        if i.middle_released || !i.middle_down {
            self.middle_drag = false;
        }
        if inside || (self.drag.is_none() && !self.middle_drag) {
            self.last = pos;
        }
        if inside {
            self.wheel -= i.scroll / layout.cell_height();
        }
        let lines = self.wheel.trunc() as i32;
        self.wheel -= lines as f32;
        if lines != 0 {
            if report && let Some(cell) = pos {
                let button = if lines > 0 {
                    Button::WheelUp
                } else {
                    Button::WheelDown
                };
                for _ in 0..lines.unsigned_abs().min(32) {
                    vt::mouse(button, MouseAction::Press, cell, mods, mode, out);
                }
            } else if mode.has(Modes::ALT_SCREEN) && mode.has(Modes::ALT_SCROLL) && !i.shift {
                let key = if lines > 0 {
                    vt::Key::Up
                } else {
                    vt::Key::Down
                };
                for _ in 0..lines.unsigned_abs().min(32) {
                    vt::encode(key, Mods::default(), mode, screen.keyboard, out);
                }
            } else {
                screen.scroll(lines);
            }
        }
        if auto_scroll {
            ui.request_repaint_after(Duration::from_millis(45));
        }
        if let Some(bar) = over {
            ui.tooltip(
                area,
                format_args!(
                    "{} {} / {} {}",
                    tr("向上回溯"),
                    screen.offset,
                    bar.history,
                    tr("行 · 拖动滚动条 · Shift + ←/→ 横向查看")
                ),
            );
        } else if local && inside && area.hovered() {
            ui.set_cursor(CursorIcon::Text);
        }
    }

    pub fn update(
        &mut self,
        ui: &mut Ui<'_>,
        area: &Response,
        layout: Layout,
        screen: &mut Screen,
        ime_mode: ImeMode,
        out: &mut Vec<u8>,
    ) -> bool {
        if self.epoch != screen.epoch
            || self.selection.is_some_and(|s| {
                let loaded = screen.loaded();
                !loaded.contains(&s.start.row) || !loaded.contains(&s.end.row)
            })
        {
            self.epoch = screen.epoch;
            self.select(screen, None);
            self.drag = None;
        }
        let mode = screen.modes;
        let rows = layout.size.rows;
        let composing = !ui.input().preedit.is_empty();
        let action = if !composing && (area.focused() || self.find.is_some()) {
            shortcut(ui.input(), self.selection.is_some())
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
                screen.revision += 1;
            }
            return false;
        }
        let local = !vt::wants_mouse(mode) || ui.input().shift || screen.offset != 0;
        let chosen = if local || !ui.input().secondary {
            menu(ui, area, self.selection.is_some())
        } else {
            None
        };
        if matches!(chosen, Some(None)) {
            return false;
        }
        if !area.focused() && !ui.input().pressed {
            ui.focus(area);
        }
        if chosen.is_none() {
            self.pointer(ui, area, layout, screen, out);
        }
        let before = out.len();
        let action = chosen.flatten().or(action);
        match action {
            Some(Action::Find) => self.open_find(screen),
            Some(Action::All) => {
                let range = screen.loaded();
                if range.is_empty() {
                    return false;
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
                    .update(text, cursor, anchor, layout.grid(), layout.cell_width())
                {
                    screen.revision += 1;
                }
                ui.set_ime_caret(
                    area,
                    if text.is_empty() {
                        anchor
                    } else {
                        self.ime.caret()
                    },
                );
                if input::collect(ui, area, mode, screen.keyboard, out) {
                    return true;
                }
            }
        }
        if out.len() > before {
            self.select(screen, None);
            if screen.offset != 0 {
                screen.bottom();
            }
        }
        false
    }
}
