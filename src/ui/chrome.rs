// SPDX-License-Identifier: GPL-3.0-or-later
//! Fixed-height caption. The tab strip owns one pointer surface; drawing, hit
//! testing and drag previews use the very same logical-pixel coordinates.
pub(super) mod groups;
pub(crate) mod jump_list;
mod tabstrip;
pub(super) mod taskbar;

use super::{
    SPLIT_PANES, Tab,
    kit::{self, CLEAR, white},
    palette::{Action, Page},
    theme::{
        BAR_H, BAR_MARGIN, COMPACT_W, FS_BODY, FS_CAPTION, FS_MD, Skin, TAB_CHROME, TAB_CLOSE,
        TAB_FADE, TAB_GAP, TAB_H, TAB_W_MAX, TAB_W_MIN, Tokens, WEIGHT_UI, WIN_BTN, WIN_BTN_GAP,
    },
};
use crate::{i18n::tr, keymap::Command, settings::Settings};
use cpui::{Color, CursorIcon, Gradient, IconName as Icon, Place, Rect, Style, Ui};
use groups::{DropTarget, Groups};
use reconsole::{Activity, ActivityKind};
use std::time::Duration;
use tabstrip::Strip;

const OVERFLOW_W: f32 = COMPACT_W + 6.;
const CLOSE_INSET: f32 = 6.;
const CONTROLS_W: f32 = 3. * WIN_BTN + 2. * WIN_BTN_GAP;
// Three button pairs (commands/sessions, new/menu, find/settings), divider and controls.
const FIXED_W: f32 = BAR_MARGIN + 6. * COMPACT_W + 9. + CONTROLS_W;

fn strip_space(width: f32) -> f32 {
    let caption = (width * 0.15).clamp(84., 160.);
    (width - FIXED_W - caption)
        .floor()
        .max(TAB_W_MIN + OVERFLOW_W)
}

#[derive(Default)]
pub(super) struct Chrome {
    strip: Strip,
    close_press: Option<usize>,
    divider: Option<usize>,
    last_frame: Duration,
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Body(usize),
    Close(usize),
}

fn close_rect(left: f32, width: f32) -> Rect {
    Rect::new(
        left + width - TAB_CLOSE - CLOSE_INSET,
        (BAR_H - TAB_CLOSE) / 2.,
        TAB_CLOSE,
        TAB_CLOSE,
    )
}

impl Chrome {
    pub fn reset(&mut self) {
        self.strip.reset();
        self.close_press = None;
        self.divider = None;
    }

    pub fn captured(&self) -> bool {
        self.strip.pressed() || self.close_press.is_some() || self.divider.is_some()
    }

    pub fn cancel(&mut self) {
        self.strip.cancel();
        self.close_press = None;
        self.divider = None;
    }

    fn hit(&self, (x, y): (f32, f32)) -> Option<Hit> {
        if !(0.0..BAR_H).contains(&y) || !(0.0..self.strip.width()).contains(&x) {
            return None;
        }
        let i = self.strip.hit(x)?;
        let (left, width) = self.strip.rect(i);
        Some(if close_rect(left, width).contains(x, y) {
            Hit::Close(i)
        } else {
            Hit::Body(i)
        })
    }

    fn input(
        &mut self,
        ui: &mut Ui<'_>,
        surface: &cpui::Response,
        tabs: &[Tab],
        active: usize,
    ) -> Option<Action> {
        let now = ui.elapsed();
        let dt = now.saturating_sub(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        let Some((x, y)) = ui.pointer() else {
            if !ui.input().down {
                self.cancel();
            }
            return None;
        };
        let point = (x - surface.rect().x, y - surface.rect().y);
        let input = ui.input();
        let over = surface.hovered()
            || surface.clicked()
            || surface.middle_clicked()
            || surface.secondary_clicked();
        if over && !self.captured() {
            let delta = input.scroll_x + input.scroll;
            if delta != 0. {
                self.strip.wheel(delta);
            }
        }
        let hit = self.hit(point).filter(|_| over);
        let mut action = None;
        if let Some(target) = hit {
            let (Hit::Body(i) | Hit::Close(i)) = target;
            let tab = &tabs[i];
            if surface.middle_clicked() {
                return Some(Action::CloseTab(tab.mark.name.clone()));
            }
            if surface.secondary_clicked() {
                return Some(Action::Details(tab.mark.name.clone()));
            }
            if input.pressed && (surface.pressed() || surface.clicked()) {
                match target {
                    Hit::Close(_) => self.close_press = Some(i),
                    Hit::Body(_) => {
                        if let Some(index) = self.strip.press(
                            i,
                            active,
                            point.0,
                            point.1,
                            input.command,
                            input.shift,
                        ) {
                            action = Some(Action::Select(tabs[index].mark.name.clone()));
                        }
                    }
                }
            }
        }
        if self.strip.pressed() {
            self.strip.update(point.0, point.1, dt);
        }
        if input.released
            && let Some(i) = self.close_press.take()
            && hit == Some(Hit::Close(i))
            && surface.clicked()
        {
            action = Some(Action::CloseTab(tabs[i].mark.name.clone()));
        }
        if !self.captured()
            && let Some(target) = hit
        {
            match target {
                Hit::Close(_) => ui.tooltip(surface, tr("Close tab")),
                Hit::Body(i) => {
                    let tab = &tabs[i];
                    let kind = if tab.temporary() {
                        tr("Temporary session")
                    } else {
                        tr("Session")
                    };
                    ui.tooltip(
                        surface,
                        format_args!(
                            "{}{} · {kind}: {}",
                            crate::activity::Label(tab.pane.activity()),
                            tab.mark.label,
                            tab.mark.name
                        ),
                    );
                }
            }
        }
        action
    }

    fn tabs(
        &mut self,
        ui: &mut Ui<'_>,
        tabs: &[Tab],
        groups: &Groups,
        active: usize,
        skin: Skin,
        enabled: bool,
    ) -> Option<Action> {
        let t = skin.tokens();
        let space = strip_space(ui.window_size().0);
        let gap = if skin == Skin::Cursor { TAB_GAP } else { 0. };
        // TTerm uses equal boxes: scale the label budget, never measure individual titles.
        let preferred = TAB_CHROME + (TAB_W_MAX - TAB_CHROME) * ui.theme().text_scale.max(1.);
        let tab_width = (space - OVERFLOW_W - 16.).clamp(TAB_W_MIN, preferred.ceil());
        self.strip.layout(
            std::iter::repeat_n(tab_width, tabs.len()),
            gap,
            space,
            OVERFLOW_W,
            Some(active),
        );
        let width = self.strip.width();
        let mut action = None;
        ui.stack()
            .size(width, BAR_H)
            .overflow_hidden()
            .children(|ui| {
                // No other interactive descendants: icons are painted passively.
                let surface = ui.canvas(width, BAR_H).track_pointer().paint(|_| {});
                ui.grab(&surface);
                if enabled {
                    action = self.input(ui, &surface, tabs, active);
                }
                let moving = self.strip.dragging();
                let hover = ui
                    .pointer()
                    .filter(|_| enabled && surface.hovered() && !moving)
                    .and_then(|(x, y)| self.hit((x - surface.rect().x, y - surface.rect().y)));
                let lifting = moving && !self.strip.outside();
                // Paint the carried block last. Sliding neighbours never displace
                // the row itself, even if there are no remaining neighbours.
                for lifted in [false, true] {
                    if lifted && !lifting {
                        break;
                    }
                    for (i, tab) in tabs.iter().enumerate() {
                        let carried = lifting && self.strip.selection().binary_search(&i).is_ok();
                        if carried != lifted {
                            continue;
                        }
                        let (mut left, w) = self.strip.rect(i);
                        if left + w <= 0. || left >= width {
                            continue;
                        }
                        if !carried {
                            let scroll = self.strip.scroll();
                            let slide = ui.spring(("tab-x", tab.pane.id()), left + scroll) - scroll;
                            if lifting {
                                left = slide;
                            }
                        }
                        let group = groups.group(i);
                        let focused = i == active;
                        let visible = groups.active(group) == i;
                        let marked = self.strip.marked(i);
                        let over_close = hover == Some(Hit::Close(i));
                        let over = over_close || hover == Some(Hit::Body(i));
                        let cursor = skin == Skin::Cursor;
                        let h = if cursor { TAB_H } else { BAR_H };
                        let bg = if carried {
                            t.chrome
                        } else if focused {
                            t.tab_active
                        } else if marked {
                            t.selected
                        } else if over || visible {
                            t.chrome_hover
                        } else {
                            t.tab_idle
                        };
                        ui.row()
                            .absolute()
                            .left(left)
                            .top((BAR_H - h) / 2.)
                            .size(w, h)
                            .items_center()
                            .pl(10.)
                            .pr(CLOSE_INSET)
                            .rounded(if cursor { t.radius_ctrl } else { 0. })
                            .bg(bg)
                            .children(|ui| {
                                kit::tab_badge(ui, &t, i + 1, focused);
                                ui.text(&tab.mark.label)
                                    .text_size(FS_BODY)
                                    .font_weight(WEIGHT_UI)
                                    .text_color(if focused || over || marked {
                                        t.text
                                    } else {
                                        t.chrome_text
                                    })
                                    .w_fill()
                                    .truncate();
                                let boundary =
                                    group + 1 < groups.len() && groups.range(group).end == i + 1;
                                if !cursor || boundary {
                                    ui.column()
                                        .absolute()
                                        .right(0.)
                                        .top(0.)
                                        .bottom(0.)
                                        .w(if boundary { 2. } else { 1. })
                                        .bg(if boundary { t.line_strong } else { t.tab_seam })
                                        .children(|_| {});
                                }
                                if marked || focused && !cursor || visible && groups.len() > 1 {
                                    ui.row()
                                        .absolute()
                                        .left(0.)
                                        .right(0.)
                                        .top(0.)
                                        .h(2.)
                                        .bg(if focused || marked { t.accent } else { t.muted })
                                        .children(|_| {});
                                }
                                progress(ui, &t, tab.pane.activity(), w);
                                ui.column()
                                    .size(TAB_CLOSE, TAB_CLOSE)
                                    .ml(6.)
                                    .center()
                                    .rounded(t.radius_opt)
                                    .bg(if over_close { white(0.14) } else { CLEAR })
                                    .children(|ui| {
                                        if (focused || over) && !moving {
                                            ui.canvas(10., 10.).pointer_events_none().paint(|p| {
                                                p.icon(
                                                    Icon::Close,
                                                    Rect::new(0., 0., 10., 10.),
                                                    if over_close { t.text } else { t.chrome_text },
                                                );
                                            });
                                        } else if tab.unread {
                                            ui.column()
                                                .size(6., 6.)
                                                .rounded(3.)
                                                .bg(t.accent)
                                                .children(|_| {});
                                        }
                                    });
                            });
                    }
                }
                let fade = ((width - tab_width) / 2.).clamp(0., TAB_FADE);
                let offset = self.strip.scroll();
                fades(
                    ui,
                    t.tab_bar,
                    fade,
                    offset,
                    self.strip.extent() - offset - width,
                );
            });
        if self.strip.extent() > width {
            let hidden = self.strip.hidden();
            let (_, hit) =
                kit::interactive(ui, Style::column().size(OVERFLOW_W, BAR_H), |ui, over| {
                    ui.row()
                        .absolute()
                        .inset(0.)
                        .center()
                        .bg(if over { t.chrome_hover } else { CLEAR })
                        .children(|ui| {
                            ui.text(format_args!("+{hidden}"))
                                .text_size(FS_CAPTION)
                                .font_weight(WEIGHT_UI)
                                .text_color(if over { t.text } else { t.chrome_text });
                        });
                });
            ui.tooltip(&hit, tr("Switch tab"));
            if hit.clicked() {
                action = Some(Action::Show(Page::Tabs));
            }
        }
        action
    }

    pub fn bar(
        &mut self,
        ui: &mut Ui<'_>,
        tabs: &[Tab],
        groups: &Groups,
        active: Option<usize>,
        settings: &Settings,
        enabled: bool,
        anchor: &mut Rect,
    ) -> Option<Action> {
        let skin = settings.skin;
        let keys = &settings.keybindings;
        let t = &skin.tokens();
        caption(ui, t, |ui| {
            let mut action = None;
            if kit::chrome_button(
                ui,
                t,
                Icon::Prompt,
                tr("Command palette"),
                keys.label(Command::Palette),
            ) {
                action = Some(Action::Show(Page::Commands));
            }
            if kit::chrome_button(
                ui,
                t,
                Icon::Layers,
                tr("ReConsole sessions"),
                keys.label(Command::Sessions),
            ) {
                action = Some(Action::Show(Page::Sessions));
            }
            if let Some(index) = active {
                let picked = ui.key("tabs", |ui| {
                    self.tabs(ui, tabs, groups, index, skin, enabled)
                });
                action = action.or(picked);
            }
            if kit::chrome_button(
                ui,
                t,
                Icon::Plus,
                tr("New default terminal"),
                keys.label(Command::NewTab),
            ) {
                action = Some(Action::Default);
            }
            let (_, menu) =
                kit::interactive(ui, Style::column().size(COMPACT_W, BAR_H), |ui, over| {
                    ui.row()
                        .absolute()
                        .inset(0.)
                        .center()
                        .bg(if over { t.chrome_hover } else { CLEAR })
                        .children(|ui| {
                            ui.icon(Icon::ChevronDown).size(12.).text_color(if over {
                                t.accent
                            } else {
                                t.chrome_text
                            });
                        });
                });
            kit::shortcut_tip(
                ui,
                &menu,
                tr("Choose a terminal"),
                keys.label(Command::Choose),
            );
            *anchor = menu.rect();
            if menu.clicked() {
                action = Some(Action::Flyout);
            }
            ui.row().w_fill().h(BAR_H).children(|_| {});
            if kit::chrome_button(ui, t, Icon::Search, tr("Find"), keys.label(Command::Find)) {
                action = Some(Action::Find);
            }
            if kit::chrome_button(
                ui,
                t,
                Icon::Settings,
                tr("Settings"),
                keys.label(Command::Settings),
            ) {
                action = Some(Action::Settings);
            }
            kit::divider(ui, t);
            action
        })
    }

    /// Called after the panes: draw the drop preview above them, then apply
    /// the block move once. Escape and focus loss leave order and hosts intact.
    pub fn finish_drag(
        &mut self,
        ui: &mut Ui<'_>,
        tabs: &mut [Tab],
        groups: &mut Groups,
        cards: &[Rect],
        skin: Skin,
    ) -> bool {
        let strip = &mut self.strip;
        let Some(primary) = strip.primary() else {
            return false;
        };
        let selected = strip.selection();
        let target = if !strip.dragging() || (strip.outside() && !SPLIT_PANES) {
            None
        } else if strip.outside() {
            ui.pointer().and_then(|point| {
                let (target, area) = groups.drop_at(cards, selected, point)?;
                let t = skin.tokens();
                // A positioned overlay has a mandatory window inset. The drop
                // target must touch the pane edges without covering the tabs.
                ui.overlay(Place::Fill).children(|ui| {
                    ui.column()
                        .absolute()
                        .left(area.x)
                        .top(area.y)
                        .size(area.w, area.h)
                        .bg(t.accent.alpha(0.12))
                        .border(1., t.accent)
                        .children(|_| {});
                });
                let x = point.0.min((ui.window_size().0 - 190.).max(0.));
                let y = (point.1 + 14.).min(ui.window_size().1 - 36.);
                ui.overlay(Place::At(x, y))
                    .w(184.)
                    .h(30.)
                    .px(10.)
                    .justify_center()
                    .bg(t.chrome)
                    .rounded(t.radius_ctrl)
                    .border(1., t.line_strong)
                    .children(|ui| {
                        let hint = match target {
                            DropTarget::New(_) => tr("Move to a new column"),
                            DropTarget::Into { .. } => tr("Move into this column"),
                        };
                        ui.text(format_args!("{hint} · {}", tabs[primary].mark.label))
                            .w_fill()
                            .truncate()
                            .text_color(t.text)
                            .text_size(FS_BODY);
                    });
                Some(target)
            })
        } else {
            let at = strip.insertion();
            let neighbour = if at > primary { at - 1 } else { at };
            Some(DropTarget::Into {
                group: groups.group(neighbour),
                at,
            })
        };
        if !ui.input().released {
            if strip.dragging() {
                ui.request_repaint_after(Duration::from_millis(16));
            }
            return false;
        }
        let moved = target.and_then(|target| {
            let gap = match target {
                DropTarget::Into { at, .. } => at,
                DropTarget::New(g) if g == groups.len() => tabs.len(),
                DropTarget::New(g) => groups.range(g).start,
            };
            let start = gap - selected.partition_point(|i| *i < gap);
            let focus = start + selected.partition_point(|i| *i < primary);
            groups
                .move_tabs(tabs, selected, primary, target)
                .then_some((start, selected.len(), focus))
        });
        strip.release();
        if let Some((start, count, focus)) = moved {
            strip.moved(start, count, focus);
        }
        ui.request_repaint();
        moved.is_some()
    }

    pub fn divider(
        &mut self,
        ui: &mut Ui<'_>,
        index: usize,
        cards: &[Rect],
        groups: &mut Groups,
        t: &Tokens,
        enabled: bool,
    ) -> bool {
        let width = cards[index + 1].x - cards[index].right();
        let hit = ui.canvas(width, cards[index].h).track_pointer().paint(|p| {
            let over = enabled && (p.response().hovered() || self.divider == Some(index));
            p.rect(Rect::new(0., 0., width, cards[index].h), t.tab_bar);
            p.rect(
                Rect::new((width - 1.) / 2., 0., 1., cards[index].h),
                if over { t.accent } else { t.line_strong },
            );
        });
        if !enabled {
            return false;
        }
        if hit.hovered() || self.divider == Some(index) {
            ui.set_cursor(CursorIcon::ResizeColumn);
        }
        if hit.double_clicked() {
            self.divider = None;
            return groups.equalize(index);
        }
        if hit.pressed() && ui.input().pressed {
            self.divider = Some(index);
        }
        if self.divider != Some(index) {
            return false;
        }
        if !ui.input().down {
            self.divider = None;
        }
        ui.pointer()
            .is_some_and(|(x, _)| groups.resize(cards, index, x - width / 2.))
    }
}

fn progress(ui: &mut Ui<'_>, t: &Tokens, state: Activity, width: f32) {
    use ActivityKind::*;
    let color = match state.kind {
        Idle | Success | Failure | Finished => return,
        Paused => t.warn,
        Error => t.bad,
        Progress | Busy => t.ok,
    };
    let (left, span) = if state.kind == Busy {
        ui.request_repaint_after(Duration::from_millis(50));
        let phase = (ui.elapsed().as_millis() % 1200) as f32 / 1200.;
        let ping = 1. - (2. * phase - 1.).abs();
        (ping * ping * (3. - 2. * ping) * 0.7, 0.3)
    } else {
        (0., f32::from(state.value) / 100.)
    };
    ui.row()
        .absolute()
        .left(left * width)
        .bottom(0.)
        .size(span * width, 2.)
        .bg(color)
        .children(|_| {});
}

fn fades(ui: &mut Ui<'_>, color: Color, fade: f32, left: f32, right: f32) {
    for (amount, angle) in [(left, 90.), (right, 270.)] {
        if amount <= 0. {
            continue;
        }
        let edge = ui
            .column()
            .absolute()
            .top(0.)
            .bottom(0.)
            .w(fade.min(amount));
        let edge = if angle == 90. {
            edge.left(0.)
        } else {
            edge.right(0.)
        };
        edge.bg_gradient(Gradient::linear(angle, color, color.alpha(0.)))
            .children(|_| {});
    }
}

fn caption<R>(ui: &mut Ui<'_>, t: &Tokens, content: impl FnOnce(&mut Ui<'_>) -> R) -> R {
    ui.row()
        .w_fill()
        .h(BAR_H)
        .pl(BAR_MARGIN)
        .bg(t.tab_bar)
        .items_center()
        .drag_window()
        .children(|ui| {
            let result = content(ui);
            if window_controls(ui, t) {
                ui.request_close();
            }
            result
        })
}

pub(super) fn settings_bar(ui: &mut Ui<'_>, skin: Skin) {
    let t = skin.tokens();
    caption(ui, &t, |ui| {
        ui.row()
            .w_fill()
            .items_center()
            .pl(6.)
            .gap(8.)
            .children(|ui| {
                ui.canvas(15., 15.).pointer_events_none().paint(|p| {
                    p.icon(Icon::Settings, Rect::new(0., 0., 15., 15.), t.chrome_text);
                });
                ui.text(format_args!("{} — TerraTerm", tr("Settings")))
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_UI)
                    .text_color(t.chrome_text);
            });
    });
}

// WinC's glyph sizes refer to the actual stroke endpoints, not the outer
// viewBox of a padded icon. Keep the hit column live all the way to the top.
fn window_controls(ui: &mut Ui<'_>, t: &Tokens) -> bool {
    let max = ui.window_maximized();
    ui.row()
        .size(CONTROLS_W, BAR_H)
        .gap(WIN_BTN_GAP)
        .children(|ui| {
            let mut close = false;
            for (i, tip) in [
                tr("Minimize"),
                tr("Maximize or restore"),
                tr("Close window"),
            ]
            .into_iter()
            .enumerate()
            {
                let hit = ui.canvas(WIN_BTN, BAR_H).paint(|p| {
                    let over = p.response().hovered();
                    if over {
                        let bg = if i == 2 { t.bad } else { white(0.10) };
                        p.rounded(
                            Rect::new(0., (BAR_H - WIN_BTN) / 2., WIN_BTN, WIN_BTN),
                            6.,
                            bg,
                        );
                    }
                    let color = if over { white(1.) } else { t.chrome_text };
                    let (cx, cy) = (WIN_BTN / 2., BAR_H / 2.);
                    let mut line = |a: f32, b: f32, c: f32, d: f32| {
                        p.line((cx + a, cy + b), (cx + c, cy + d), 1.25, color)
                    };
                    match i {
                        0 => line(-5., 0., 5., 0.),
                        1 => {
                            let d = if max { 2. } else { 0. };
                            line(-5., -5. + d, 5. - d, -5. + d);
                            line(5. - d, -5. + d, 5. - d, 5.);
                            line(5. - d, 5., -5., 5.);
                            line(-5., 5., -5., -5. + d);
                            if max {
                                line(-3., -3., -3., -5.);
                                line(-3., -5., 5., -5.);
                                line(5., -5., 5., 3.);
                                line(5., 3., 3., 3.);
                            }
                        }
                        _ => {
                            line(-4.5, -4.5, 4.5, 4.5);
                            line(-4.5, 4.5, 4.5, -4.5);
                        }
                    }
                });
                ui.tooltip(&hit, tip);
                if hit.clicked() {
                    match i {
                        0 => ui.minimize_window(),
                        1 => ui.set_window_maximized(!max),
                        _ => close = true,
                    }
                }
            }
            close
        })
}

pub fn home(ui: &mut Ui<'_>) {
    ui.column().fill().center().gap(0.).children(|ui| {
        ui.text("TerraTerm")
            .text_size(72.)
            .font_weight(WEIGHT_UI)
            .letter_spacing(4.)
            .text_color(Color::hex(0xd4d4d4).alpha(0.08));
        ui.text(crate::VERSION)
            .text_size(FS_MD)
            .font_weight(WEIGHT_UI)
            .text_color(Color::hex(0xd4d4d4).alpha(0.06));
    });
}
