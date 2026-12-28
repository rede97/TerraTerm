// SPDX-License-Identifier: GPL-3.0-or-later
//! Fixed-height caption. The tab strip owns one pointer surface; drawing, hit
//! testing and drag previews use the very same logical-pixel coordinates.
pub(super) mod groups;
pub(crate) mod jump_list;
mod tabstrip;
pub(super) mod taskbar;

use super::{
    SPLIT_PANES, Tab,
    action::Action,
    kit::{self, CLEAR, white},
    palette::flyout::Flyout,
    pane::render::TAB_FONT,
    session::Kind,
    theme::{
        BAR_H, COMPACT_W, FS_BODY, FS_CAPTION, FS_MD, Skin, TAB_CHROME, TAB_CLOSE, TAB_FADE,
        TAB_GAP, TAB_H, TAB_W_MAX, TAB_W_MIN, Tokens, WEIGHT_UI, WIN_BTN, WIN_BTN_GAP,
    },
};
use crate::{
    i18n::tr,
    keymap::{ClickKey, Command, Keymap, TabClick},
    settings::Settings,
    workspace::StopTarget,
};
use cpui::{Color, CursorIcon, Gradient, IconName as Icon, Key, Place, Rect, Response, Style, Ui};
use groups::{DropTarget, Groups};
use reconsole::{Activity, ActivityKind};
use std::time::Duration;
use tabstrip::Strip;
pub(super) use tabstrip::handle;
use windows_sys::Win32::Foundation::POINT;

const OVERFLOW_W: f32 = COMPACT_W + 6.;
const CLOSE_INSET: f32 = 6.;
const BADGE_INSET: f32 = 10.;
const CHOICE_GAP: f32 = 4.;
const CONTROLS_W: f32 = 3. * WIN_BTN + 2. * WIN_BTN_GAP;
// Sidebar, new/menu, find/settings, divider and controls.
const FIXED_W: f32 = 5. * COMPACT_W + 9. + CONTROLS_W;

fn strip_space(width: f32) -> f32 {
    let caption = (width * 0.15).clamp(84., 160.);
    (width - FIXED_W - caption)
        .floor()
        .max(TAB_W_MIN + OVERFLOW_W)
}

#[derive(Default)]
pub(super) struct Chrome {
    strip: Strip,
    strip_left: f32,
    departure: Option<(u32, POINT)>,
    button_press: Option<(Hit, Option<TabClick>)>,
    confirming: Option<usize>,
    // Pane identity and opening time. Each invocation gets fresh menu focus.
    menu_target: Option<(u32, Duration)>,
    divider: Option<usize>,
    last_frame: Duration,
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Body(usize),
    Badge(usize),
    Close(usize),
    Choice(usize, TabClick),
}

impl Hit {
    fn index(self) -> usize {
        match self {
            Self::Body(i) | Self::Badge(i) | Self::Close(i) | Self::Choice(i, _) => i,
        }
    }

    // The same binding drives the hover preview and the action latched on press.
    fn choice(self, key: ClickKey, keys: &Keymap, resident: bool) -> Option<TabClick> {
        match self {
            Self::Body(_) | Self::Badge(_) => None,
            Self::Choice(_, TabClick::Detach) => Some(TabClick::Detach),
            Self::Choice(_, TabClick::Abort) if key == ClickKey::UNBOUND => Some(TabClick::Abort),
            Self::Choice(_, TabClick::Abort) => keys.tab_click(key),
            Self::Close(_) => keys.tab_click(key).or(resident.then_some(TabClick::Detach)),
        }
    }
}

struct CloseTip<'a>(&'a Keymap);

impl std::fmt::Display for CloseTip<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(tr("Close tab"))?;
        for action in TabClick::ALL {
            let key = self.0.click_key(action);
            if key != ClickKey::UNBOUND {
                let label = match action {
                    TabClick::Abort => tr("Abort"),
                    TabClick::Detach => tr("Detach"),
                };
                write!(f, " · {}+{}: {label}", key.label(), tr("Click ×"))?;
            }
        }
        Ok(())
    }
}

fn close_rect(left: f32, width: f32) -> Rect {
    Rect::new(
        left + width - TAB_CLOSE - CLOSE_INSET,
        (BAR_H - TAB_CLOSE) / 2.,
        TAB_CLOSE,
        TAB_CLOSE,
    )
}

fn choice_button(ui: &mut Ui<'_>, t: &Tokens, choice: TabClick, over: bool, gap: f32) {
    let (icon, fill, ink) = match choice {
        TabClick::Abort => (Icon::Close, t.close_confirm, white(1.)),
        TabClick::Detach => (Icon::Unlink, t.accent_fill, t.accent_text),
    };
    ui.column()
        .size(TAB_CLOSE, TAB_CLOSE)
        .ml(gap)
        .center()
        .rounded(t.radius_opt)
        .bg(if over { fill.mix(ink, 0.16) } else { fill })
        .children(|ui| {
            ui.canvas(11., 11.).pointer_events_none().paint(|p| {
                p.icon(icon, Rect::new(0., 0., 11., 11.), ink);
            });
        });
}

// Keep CPUI's menu items for keyboard navigation, shortcuts and check marks.
// An explicitly anchored overlay supplies its own row highlight.
fn menu_row(ui: &mut Ui<'_>, draw: impl FnOnce(&mut Ui<'_>) -> Response) -> bool {
    let theme = ui.theme();
    let (item, row) = ui
        .stack()
        .w_fill()
        .rounded(theme.radius_sm)
        .hover(|s| s.bg(theme.muted))
        .children_with_response(|ui| {
            let item = draw(ui);
            if item.focused() {
                ui.column()
                    .absolute()
                    .inset(0.)
                    .rounded(theme.radius_sm)
                    .border(1., theme.ring)
                    .children(|_| {});
            }
            item
        });
    item.clicked() || row.clicked()
}

fn menu_command(ui: &mut Ui<'_>, label: &str, icon: Icon) -> bool {
    menu_row(ui, |ui| ui.menu_item(label).icon(icon).response())
}

impl Chrome {
    pub fn reset(&mut self) {
        self.menu_target = None;
        self.strip.reset();
        self.cancel();
    }

    pub fn menu_open(&self) -> bool {
        self.menu_target.is_some()
    }

    pub fn confirming(&self) -> bool {
        self.confirming.is_some()
    }

    pub fn captured(&self) -> bool {
        self.strip.pressed() || self.button_press.is_some() || self.divider.is_some()
    }

    pub fn cancel(&mut self) {
        self.strip.cancel();
        self.departure = None;
        self.button_press = None;
        self.confirming = None;
        self.divider = None;
    }

    fn hit(&self, (x, y): (f32, f32)) -> Option<Hit> {
        if !(0.0..BAR_H).contains(&y) || !(0.0..self.strip.width()).contains(&x) {
            return None;
        }
        let i = self.strip.hit(x)?;
        let (left, width) = self.strip.rect(i);
        let mut button = close_rect(left, width);
        if self.confirming == Some(i) {
            if button.contains(x, y) {
                return Some(Hit::Choice(i, TabClick::Abort));
            }
            button.x -= TAB_CLOSE + CHOICE_GAP;
            if button.contains(x, y) {
                return Some(Hit::Choice(i, TabClick::Detach));
            }
        } else if button.contains(x, y) {
            return Some(Hit::Close(i));
        }
        if self.confirming != Some(i) || width >= 100. {
            let side = kit::tab_badge_size(i + 1);
            if Rect::new(
                left + BADGE_INSET - 3.,
                (BAR_H - side) / 2. - 2.,
                side + 5.,
                side + 4.,
            )
            .contains(x, y)
            {
                return Some(Hit::Badge(i));
            }
        }
        Some(Hit::Body(i))
    }

    fn close_tab(
        &mut self,
        tabs: &[Tab],
        i: usize,
        choice: Option<TabClick>,
        inline: bool,
    ) -> Option<Action> {
        self.confirming = None;
        let mark = &tabs[i].mark;
        if tabs[i].shared() {
            return Some(Action::Detach(mark.name.clone()));
        }
        if tabs[i].embedded() && choice != Some(TabClick::Abort) {
            return Some(Action::CloseTab(mark.name.clone()));
        }
        match choice {
            Some(TabClick::Abort) => Some(Action::Stop(StopTarget::Tab(mark.clone()))),
            Some(TabClick::Detach) => Some(Action::Detach(mark.name.clone())),
            None if inline => {
                self.confirming = Some(i);
                None
            }
            None => Some(Action::CloseTab(mark.name.clone())),
        }
    }

    fn input(
        &mut self,
        ui: &mut Ui<'_>,
        surface: &cpui::Response,
        tabs: &[Tab],
        active: usize,
        settings: &Settings,
    ) -> Option<Action> {
        let now = ui.elapsed();
        let dt = now.saturating_sub(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        let captured = if self.strip.pressed() {
            let Some(sample) = tabstrip::drag_point(ui) else {
                self.cancel();
                return None;
            };
            Some(sample)
        } else {
            None
        };
        let Some((x, y)) = captured.map(|(p, _)| p).or_else(|| ui.pointer()) else {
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
                self.confirming = None;
                self.strip.wheel(delta);
            }
        }
        let hit = self.hit(point).filter(|_| over);
        if input.secondary
            || input.middle_pressed
            || (input.pressed && !matches!(hit, Some(Hit::Choice(..))))
            || !input.shortcuts.is_empty()
            || !input.text.is_empty()
        {
            self.confirming = None;
        }
        let mut action = None;
        if let Some(target) = hit {
            let i = target.index();
            if surface.middle_clicked() {
                return self.close_tab(
                    tabs,
                    i,
                    tabs[i].resident.then_some(TabClick::Detach),
                    settings.inline_tab_confirm,
                );
            }
            if surface.secondary_clicked() {
                // The strip is one hit surface. Pin to the pane, not to the
                // active tab or the index which may shift while the menu is open.
                self.menu_target = Some((tabs[i].pane.id(), now));
                return None;
            }
            if input.pressed && (surface.pressed() || surface.clicked()) {
                match target {
                    Hit::Badge(_) | Hit::Close(_) | Hit::Choice(..) => {
                        self.button_press = Some((
                            target,
                            target
                                .choice(
                                    ClickKey::current(input),
                                    &settings.keybindings,
                                    tabs[i].resident,
                                )
                                .filter(|c| !tabs[i].embedded() || *c != TabClick::Detach),
                        ));
                    }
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
        if let Some((_, screen)) = captured {
            let (w, h) = ui.window_size();
            let off_window = x < 0. || x >= w || y < 0. || y >= h;
            self.strip.update(point.0, point.1, dt, off_window);
            if self.strip.outside()
                && let Some(i) = self.strip.primary()
            {
                self.departure = Some((tabs[i].pane.id(), screen));
            }
        }
        if input.released
            && let Some((pressed, choice)) = self.button_press.take()
            && hit == Some(pressed)
            && surface.clicked()
        {
            if let Hit::Badge(i) = pressed {
                return Some(tabs[i].badge_action(i));
            }
            return self.close_tab(tabs, pressed.index(), choice, settings.inline_tab_confirm);
        }
        action
    }

    fn preview(
        &self,
        ui: &mut Ui<'_>,
        surface: &cpui::Response,
        tabs: &[Tab],
        keys: &Keymap,
        target: Hit,
    ) -> Option<TabClick> {
        if let Some((pressed, choice)) = self.button_press {
            return if pressed == target { choice } else { None };
        }
        let choice = target.choice(
            ClickKey::current(ui.input()),
            keys,
            tabs[target.index()].resident,
        );
        if let Some(peer) = tabs[target.index()].pane.shared()
            && !self.captured()
        {
            ui.tooltip(
                surface,
                if matches!(target, Hit::Close(_)) {
                    tr("Close connection")
                } else {
                    peer.status()
                },
            );
            return None;
        }
        if tabs[target.index()].embedded() && !self.captured() {
            if matches!(target, Hit::Badge(_) | Hit::Body(_)) {
                ui.tooltip(
                    surface,
                    tr("Temporary russh · click the number for port forwarding"),
                );
                return None;
            }
            if choice != Some(TabClick::Abort) {
                ui.tooltip(surface, tr("Disconnect…"));
                return None;
            }
        }
        if !self.captured() {
            match (target, choice) {
                (_, Some(TabClick::Abort)) => ui.tooltip(surface, tr("Abort · End the process")),
                (_, Some(TabClick::Detach)) => {
                    ui.tooltip(surface, tr("Detach · Keep running in the background"))
                }
                (Hit::Badge(i), _) => {
                    ui.tooltip(
                        surface,
                        if tabs[i].resident {
                            tr("Click to stop keeping this session in the background")
                        } else {
                            tr("Click to keep this session in the background")
                        },
                    );
                }
                (Hit::Body(i), _) => {
                    let tab = &tabs[i];
                    let kind = if tab.resident {
                        tr("Persistent session")
                    } else {
                        tr("Unmarked session")
                    };
                    ui.tooltip(
                        surface,
                        format_args!(
                            "{}{} · {kind}: {}",
                            crate::activity::Label(tab.pane.activity()),
                            tab.label(),
                            tab.mark.name
                        ),
                    );
                }
                _ => ui.tooltip(surface, CloseTip(keys)),
            }
        }
        choice
    }

    fn tab_menu(ui: &mut Ui<'_>, tab: &Tab, index: usize, keys: &Keymap) -> Option<Action> {
        let mut chosen = None;
        let id = tab.pane.id();
        let name = &tab.mark.name;
        if tab.kind().can_duplicate() {
            let label = if tab.serial.is_some() {
                tr("Duplicate to another port…")
            } else {
                tr("Duplicate tab")
            };
            if menu_command(ui, label, Icon::Copy) {
                chosen = Some(Action::Duplicate(id));
            }
        }
        if menu_command(ui, tr("Move to new window"), Icon::FloatingWindow) {
            chosen = Some(Action::MoveToWindow(id));
        }
        ui.menu_separator();
        if menu_command(ui, Command::Details.label(), Icon::Info) {
            chosen = Command::Details.action(Some(tab), &[]);
        }
        if tab.shared() {
            if tab.kind() == Kind::Viewer
                && menu_command(ui, tr("Connect when free"), Icon::Keyboard)
            {
                chosen = Some(Action::Claim(name.clone()));
            }
            if menu_command(ui, tr("Close connection"), Icon::Unlink) {
                chosen = Some(Action::Detach(name.clone()));
            }
            return chosen;
        }
        if tab.hosted() {
            if menu_row(ui, |ui| {
                ui.row().w_fill().pl(8.).gap(0.).children(|ui| {
                    kit::resident_icon(ui);
                    ui.menu_item(tr("Keep in background"))
                        .checked(tab.resident)
                        .response()
                })
            }) {
                chosen = Some(Action::ToggleResident(index));
            }
            if menu_row(ui, |ui| {
                let mut detach = ui.menu_item(tr("Detach")).icon(Icon::Unlink);
                if let Some(key) = keys.get(Command::Detach) {
                    detach = detach.shortcut(key);
                }
                detach.response()
            }) {
                chosen = Some(Action::Detach(name.clone()));
            }
        }
        ui.menu_separator();
        let label = if tab.embedded() {
            tr("Disconnect…")
        } else {
            tr("Abort…")
        };
        if menu_row(ui, |ui| {
            ui.menu_item(label).icon(Icon::Stop).danger().response()
        }) {
            chosen = Command::CloseTab.action(Some(tab), &[]);
        }
        chosen
    }

    fn menu_anchor(&self, strip: Rect, index: usize) -> Option<Rect> {
        let (left, width) = self.strip.rect(index);
        let visible = Rect::new(strip.x + left, strip.y, width, strip.h).intersect(strip);
        (visible.w > 0.).then_some(visible)
    }

    fn show_tab_menu(
        &mut self,
        ui: &mut Ui<'_>,
        strip: Rect,
        tabs: &[Tab],
        keys: &Keymap,
    ) -> Option<Action> {
        let target = self.menu_target.take()?;
        let (index, tab) = tabs
            .iter()
            .enumerate()
            .find(|(_, tab)| tab.pane.id() == target.0)?;
        let anchor = self.menu_anchor(strip, index)?;
        if ui.take_key(Key::Escape) {
            return None;
        }

        let theme = ui.theme();
        let (chosen, panel) = ui
            .overlay(Place::Below(anchor))
            .min_w(192.)
            .p(4.)
            .gap(0.)
            .bg(theme.surface)
            .border(1., theme.border)
            .rounded(theme.radius)
            .shadow(16., 4., theme.shadow)
            .children_with_response(|ui| ui.key(target, |ui| Self::tab_menu(ui, tab, index, keys)));
        let outside = ui.input().pressed
            && ui
                .pointer()
                .is_some_and(|(x, y)| !panel.rect().contains(x, y));
        if chosen.is_none() && !outside {
            self.menu_target = Some(target);
        } else {
            ui.request_repaint();
        }
        chosen
    }

    fn tabs(
        &mut self,
        ui: &mut Ui<'_>,
        tabs: &[Tab],
        groups: &Groups,
        active: usize,
        settings: &Settings,
        enabled: bool,
    ) -> Option<Action> {
        let skin = settings.skin;
        let t = skin.tokens();
        let space = strip_space(
            ui.window_size().0
                - if tabs[active].kind() != Kind::Shell {
                    COMPACT_W
                } else {
                    0.
                },
        );
        let rounded = skin != Skin::VsCode;
        let gap = if rounded { TAB_GAP } else { 0. };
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
                self.strip_left = surface.rect().x;
                if !enabled || ui.input().secondary {
                    self.menu_target = None;
                }
                if enabled {
                    action = self.input(ui, &surface, tabs, active, settings);
                    if let Some(choice) =
                        self.show_tab_menu(ui, surface.rect(), tabs, &settings.keybindings)
                    {
                        action = Some(choice);
                    }
                }
                let moving = self.strip.dragging();
                let hover = ui
                    .pointer()
                    .filter(|_| enabled && surface.hovered() && !moving)
                    .and_then(|(x, y)| self.hit((x - surface.rect().x, y - surface.rect().y)));
                let preview = hover
                    .filter(|_| !self.menu_open())
                    .and_then(|hit| self.preview(ui, &surface, tabs, &settings.keybindings, hit));
                let abort_held = enabled
                    && !self.captured()
                    && settings
                        .keybindings
                        .tab_click(ClickKey::current(ui.input()))
                        == Some(TabClick::Abort);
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
                        let over_close = hover == Some(Hit::Close(i))
                            || hover == Some(Hit::Choice(i, TabClick::Abort));
                        let over = hover.is_some_and(|hit| hit.index() == i);
                        let confirming = self.confirming == Some(i);
                        let h = if rounded { TAB_H } else { BAR_H };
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
                            .pl(BADGE_INSET)
                            .pr(CLOSE_INSET)
                            .rounded(if rounded { t.radius_ctrl } else { 0. })
                            .bg(bg)
                            .children(|ui| {
                                if !confirming || w >= 100. {
                                    kit::tab_badge(
                                        ui,
                                        &t,
                                        i + 1,
                                        tab,
                                        hover == Some(Hit::Badge(i)),
                                    );
                                }
                                ui.text(tab.label())
                                    .font(TAB_FONT)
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
                                if !rounded || boundary {
                                    ui.column()
                                        .absolute()
                                        .right(0.)
                                        .top(0.)
                                        .bottom(0.)
                                        .w(if boundary { 2. } else { 1. })
                                        .bg(if boundary { t.line_strong } else { t.tab_seam })
                                        .children(|_| {});
                                }
                                if marked || focused && !rounded || visible && groups.len() > 1 {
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
                                let right = if over_close {
                                    preview
                                } else {
                                    (confirming || tab.resident && (focused || over) && abort_held)
                                        .then_some(TabClick::Abort)
                                };
                                // A detach shortcut on the red × needs only one unlink icon.
                                let show_left = confirming && right != Some(TabClick::Detach);
                                if show_left {
                                    choice_button(
                                        ui,
                                        &t,
                                        TabClick::Detach,
                                        hover == Some(Hit::Choice(i, TabClick::Detach)),
                                        CHOICE_GAP,
                                    );
                                }
                                if let Some(choice) = right {
                                    let gap = if show_left { CHOICE_GAP } else { 6. };
                                    choice_button(ui, &t, choice, over_close, gap);
                                    return;
                                }
                                ui.column()
                                    .size(TAB_CLOSE, TAB_CLOSE)
                                    .ml(6.)
                                    .center()
                                    .rounded(t.radius_opt)
                                    .bg(if over_close {
                                        t.text.alpha(0.14)
                                    } else {
                                        CLEAR
                                    })
                                    .children(|ui| {
                                        if (focused || over) && !moving {
                                            ui.canvas(10., 10.).pointer_events_none().paint(|p| {
                                                p.icon(
                                                    if tab.resident {
                                                        Icon::Unlink
                                                    } else {
                                                        Icon::Close
                                                    },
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
            ui.tooltip(&hit, Command::Tabs.label());
            if hit.clicked() {
                action = Command::Tabs.action(None, &[]);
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
        flyout: &mut Flyout,
    ) -> Option<Action> {
        let skin = settings.skin;
        let keys = &settings.keybindings;
        let t = &skin.tokens();
        caption(ui, t, |ui| {
            let mut action = None;
            if kit::chrome_button(
                ui,
                t,
                Icon::Sidebar,
                Command::Dashboard.label(),
                keys.label(Command::Dashboard),
            ) {
                action = Command::Dashboard.action(None, &[]);
            }
            if let Some(index) = active {
                let picked = ui.key("tabs", |ui| {
                    self.tabs(ui, tabs, groups, index, settings, enabled)
                });
                action = action.or(picked);
            }
            if kit::chrome_button(
                ui,
                t,
                Icon::Plus,
                Command::NewTab.label(),
                keys.label(Command::NewTab),
            ) {
                action = Command::NewTab.action(None, &[]);
            }
            let tip = Command::Choose.label();
            let (_, hit) = kit::interactive_keyed(
                ui,
                tip,
                Style::column().size(COMPACT_W, BAR_H),
                |ui, over| {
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
                },
            );
            kit::shortcut_tip(ui, &hit, tip, keys.label(Command::Choose));
            flyout.anchor = hit.rect();
            if hit.clicked() {
                action = Some(Action::Flyout);
            }
            let current = active.map(|i| &tabs[i]);
            // Passive text in the existing caption gap: never reserve space
            // from the strip or steal the native drag/double-click target.
            ui.row()
                .w_fill()
                .h(BAR_H)
                .items_center()
                .overflow_hidden()
                .children(|ui| {
                    if settings.show_terminal_source
                        && let Some(tab) = current
                    {
                        ui.text(tab.source_hint())
                            .w_fill()
                            .truncate()
                            .text_align(cpui::Align::Center)
                            .text_size(super::theme::FS_LABEL)
                            .text_color(t.chrome_muted);
                    }
                });
            let tool = match current.map(Tab::kind) {
                Some(Kind::Russh) => Some((Command::Forwards, Icon::ArrowLeftRight)),
                Some(Kind::Serial) => Some((Command::SerialSettings, Icon::Usb)),
                _ => None,
            };
            if let Some((command, icon)) = tool {
                if kit::chrome_button(ui, t, icon, command.label(), keys.label(command)) {
                    action = command.action(current, &[]);
                }
            } else if let Some(peer) = current.and_then(|tab| tab.pane.shared()) {
                let view = peer.read_only();
                if kit::chrome_button(
                    ui,
                    t,
                    if view { Icon::Eye } else { Icon::Server },
                    if view {
                        tr("Read only · connect when free")
                    } else {
                        tr("Remote control")
                    },
                    "",
                ) {
                    action = Some(if view {
                        Action::Claim(String::new())
                    } else {
                        Action::Details(String::new())
                    });
                }
            }
            for (command, icon) in [
                (Command::Find, Icon::Search),
                (Command::Settings, Icon::Settings),
            ] {
                if kit::chrome_button(ui, t, icon, command.label(), keys.label(command)) {
                    action = command.action(current, &[]);
                }
            }
            kit::divider(ui, t);
            action
        })
    }

    pub fn take_departure(&mut self) -> Option<(u32, POINT)> {
        self.departure.take()
    }

    pub fn selection(&self) -> &[usize] {
        self.strip.selection()
    }

    pub fn received(&mut self, at: usize, count: usize, focus: usize) {
        self.reset();
        self.strip.moved(at, count, focus);
    }

    fn incoming_gap(&self, x: f32, empty: bool) -> (usize, f32) {
        if empty {
            return (0, COMPACT_W);
        }
        let (gap, left) = self.strip.gap_at(x - self.strip_left);
        (gap, self.strip_left + left)
    }

    pub fn incoming_index(&self, x: f32, empty: bool) -> usize {
        self.incoming_gap(x, empty).0
    }

    pub fn preview_incoming(
        &mut self,
        ui: &mut Ui<'_>,
        x: f32,
        empty: bool,
        count: usize,
        title: &str,
        skin: Skin,
    ) {
        if !empty {
            let now = ui.elapsed();
            let dt = now.saturating_sub(self.last_frame).as_secs_f32().min(0.05);
            self.last_frame = now;
            self.strip.edge_scroll(x - self.strip_left, dt);
        }
        let (_, left) = self.incoming_gap(x, empty);
        let t = skin.tokens();
        ui.overlay(Place::Fill).children(|ui| {
            ui.column()
                .absolute()
                .top(1.)
                .left(left - 1.5)
                .size(3., BAR_H - 2.)
                .bg(t.accent)
                .children(|_| {});
        });
        Self::drag_label(ui, &t, left, BAR_H + 3., count, title);
        ui.request_repaint_after(Duration::from_millis(16));
    }

    fn drag_label(ui: &mut Ui<'_>, t: &Tokens, x: f32, y: f32, count: usize, title: &str) {
        let (w, h) = ui.window_size();
        let x = x.clamp(0., (w - 202.).max(0.));
        let y = y.clamp(0., (h - 36.).max(0.));
        ui.overlay(Place::At(x, y))
            .w(196.)
            .h(30.)
            .px(10.)
            .justify_center()
            .bg(t.chrome)
            .rounded(t.radius_ctrl)
            .border(1., t.accent)
            .children(|ui| {
                ui.text(format_args!("{count} · {title}"))
                    .font(TAB_FONT)
                    .w_fill()
                    .truncate()
                    .text_color(t.text)
                    .text_size(FS_BODY);
            });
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
                        ui.text(format_args!("{hint} · {}", tabs[primary].label()))
                            .font(TAB_FONT)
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
        if target.is_some() {
            self.departure = None;
        } else if self.departure.is_some()
            && !ui.input().released
            && let Some((x, y)) = ui.pointer()
            && Rect::new(0., 0., ui.window_size().0, ui.window_size().1).contains(x, y)
        {
            Self::drag_label(
                ui,
                &skin.tokens(),
                x,
                y + 14.,
                selected.len(),
                tr("Move to new window"),
            );
        }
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
            .pl(12.)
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
                        let bg = if i == 2 { t.bad } else { t.text.alpha(0.10) };
                        p.rounded(
                            Rect::new(0., (BAR_H - WIN_BTN) / 2., WIN_BTN, WIN_BTN),
                            6.,
                            bg,
                        );
                    }
                    let color = match (over, i) {
                        (true, 2) => white(1.),
                        (true, _) => t.text,
                        _ => t.chrome_text,
                    };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_follows_the_clicked_tab_through_scrolling_and_clipping() {
        let mut chrome = Chrome::default();
        chrome
            .strip
            .layout([180.; 4].into_iter(), 4., 460., 36., Some(0));
        let strip = Rect::new(30., 0., chrome.strip.width(), BAR_H);
        assert_eq!(
            chrome.menu_anchor(strip, 1),
            Some(Rect::new(214., 0., 180., BAR_H))
        );
        chrome.strip.wheel(208.);
        assert_eq!(chrome.menu_anchor(strip, 0), None);
        assert_eq!(
            chrome.menu_anchor(strip, 1),
            Some(Rect::new(30., 0., 156., BAR_H))
        );
        assert_eq!(
            chrome.menu_anchor(strip, 2),
            Some(Rect::new(190., 0., 180., BAR_H))
        );
    }

    #[test]
    fn persistent_close_detaches_unless_abort_is_explicit() {
        let mut keys = Keymap::default();
        let close = Hit::Close(0);
        let alt = ClickKey::new(false, true, false);
        assert_eq!(close.choice(ClickKey::UNBOUND, &keys, false), None);
        assert_eq!(
            close.choice(ClickKey::UNBOUND, &keys, true),
            Some(TabClick::Detach)
        );
        assert_eq!(close.choice(alt, &keys, true), Some(TabClick::Abort));
        assert_eq!(Hit::Badge(0).choice(alt, &keys, true), None);
        keys.set_click(TabClick::Abort, ClickKey::UNBOUND).unwrap();
        assert_eq!(close.choice(alt, &keys, true), Some(TabClick::Detach));
    }
}

pub fn home(ui: &mut Ui<'_>) {
    let ink = ui.theme().foreground;
    ui.column().fill().center().gap(0.).children(|ui| {
        ui.text("TerraTerm")
            .text_size(72.)
            .font_weight(WEIGHT_UI)
            .letter_spacing(4.)
            .text_color(ink.alpha(0.08));
        ui.text(crate::VERSION)
            .text_size(FS_MD)
            .font_weight(WEIGHT_UI)
            .text_color(ink.alpha(0.06));
    });
}
