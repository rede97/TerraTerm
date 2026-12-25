// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm design tokens (`src/ui/tokens.css`) as CPUI theme plus paint tokens.
//! No frosted glass: every floating surface is opaque, as in TTerm's default.
use cpui::{Color, FontWeight, Theme};
use serde::{Deserialize, Serialize};
use winc_pty::protocol::Theme as TerminalTheme;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Skin {
    #[default]
    Cursor,
    VsCode,
}

// ---- Type scale: the only UI font sizes (tokens.css --tt-fs-*). ----
pub const FS_MICRO: f32 = 10.;
pub const FS_CAPTION: f32 = 11.;
pub const FS_DESC: f32 = 11.5;
pub const FS_LABEL: f32 = 12.;
pub const FS_CTRL: f32 = 12.5;
pub const FS_BODY: f32 = 13.;
pub const FS_MD: f32 = 14.;
pub const FS_LG: f32 = 15.;
pub const FS_XL: f32 = 16.;
pub const WEIGHT_TITLE: FontWeight = FontWeight(550);
pub const WEIGHT_UI: FontWeight = FontWeight(500);

// ---- Chrome metrics. ----
pub const BAR_H: f32 = 32.;
pub const COMPACT_W: f32 = 30.;
pub const CTRL_H: f32 = 28.;
// WinC button and tab metrics. The last hit column ends at the window edge.
pub const WIN_BTN: f32 = 28.;
pub const WIN_BTN_GAP: f32 = 2.;
pub const BAR_MARGIN: f32 = 6.;
pub const TAB_H: f32 = 26.;
pub const TAB_GAP: f32 = 4.;
pub const TAB_W_MIN: f32 = 80.;
pub const TAB_W_MAX: f32 = 180.;
pub const TAB_CLOSE: f32 = 16.;
pub const TAB_FADE: f32 = 24.;
/// What a tab holds besides its label: 10px of left padding, the 16px index
/// badge, 6px before the label, 6px after it, the 16px close button and 6px
/// of right padding.
pub const TAB_CHROME: f32 = 60.;

// ---- Settings page, laid out as winc lays it out (`theme.rs` there). ----
pub const SETTINGS_NAV_W: f32 = 240.;
pub const SETTINGS_NAV_ROW: f32 = 32.;
pub const SETTINGS_NAV_GAP: f32 = 4.;
pub const SETTINGS_HEADER: f32 = 52.;
pub const SETTINGS_PAD: f32 = 20.;
pub const SETTINGS_INSET: f32 = 14.;
pub const SETTINGS_GROUP_GAP: f32 = 16.;
pub const SETTINGS_BOTTOM: f32 = 24.;
pub const SETTINGS_ROW: f32 = 40.;
pub const SETTINGS_ROW_TALL: f32 = 54.;
pub const SETTINGS_CONTROL_H: f32 = 28.;
pub const SETTINGS_CHOICE_W: f32 = 150.;
pub const SETTINGS_BUTTON_W: f32 = 96.;
pub const SETTINGS_STEP_W: f32 = 28.;
pub const SETTINGS_VALUE_W: f32 = 36.;
pub const SETTINGS_SWITCH_W: f32 = 32.;
pub const SETTINGS_SWITCH_H: f32 = 18.;

const fn rgb(hex: u32) -> [u8; 3] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

const fn white(a: f32) -> Color {
    Color {
        r: 1.,
        g: 1.,
        b: 1.,
        a,
    }
}

const fn black(a: f32) -> Color {
    Color {
        r: 0.,
        g: 0.,
        b: 0.,
        a,
    }
}

/// Every `--tt-*` color and radius the chrome, overlays and settings paint with.
#[derive(Clone, Copy)]
pub struct Tokens {
    pub page: Color,
    pub sidebar: Color,
    pub well: Color,
    pub inset: Color,
    pub hover: Color,
    pub line: Color,
    pub line_strong: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_fill: Color,
    pub accent_text: Color,
    pub focus: Color,
    pub selected: Color,
    pub ok: Color,
    pub bad: Color,
    pub close_confirm: Color,
    pub warn: Color,
    pub switch_off: Color,
    pub switch_off_border: Color,
    pub switch_on: Color,
    pub switch_on_border: Color,
    pub knob_off: Color,
    pub knob_on: Color,
    pub btn_solid: Color,
    pub shadow: Color,
    pub scrim: Color,
    pub chrome: Color,
    pub chrome_hover: Color,
    pub chrome_text: Color,
    pub chrome_muted: Color,
    pub tab_bar: Color,
    pub tab_idle: Color,
    pub tab_active: Color,
    pub tab_seam: Color,
    pub radius: f32,
    pub radius_sm: f32,
    pub radius_ctrl: f32,
    pub radius_opt: f32,
}

const CURSOR_TOKENS: Tokens = Tokens {
    page: Color::hex(0x0f0f0f),
    sidebar: Color::hex(0x141414),
    well: Color::hex(0x1a1a1a),
    inset: Color::hex(0x121212),
    hover: white(0.05),
    line: white(0.08),
    line_strong: white(0.14),
    text: Color::hex(0xf2f2f2),
    muted: Color::hex(0x8a8a8a),
    faint: Color::hex(0x5c5c5c),
    accent: Color::hex(0xffffff),
    accent_fill: Color::hex(0xffffff),
    accent_text: Color::hex(0x0a0a0a),
    focus: white(0.4),
    selected: white(0.10),
    ok: Color::hex(0x22c55e),
    bad: Color::hex(0xef4444),
    close_confirm: Color::hex(0xc45454),
    warn: Color::hex(0xe8a33d),
    switch_off: Color::hex(0x2a2a2a),
    switch_off_border: white(0.10),
    switch_on: Color::hex(0xffffff),
    switch_on_border: Color::hex(0xffffff),
    knob_off: Color::hex(0xe8e8e8),
    knob_on: Color::hex(0x0a0a0a),
    btn_solid: Color::hex(0x3a3a3a),
    shadow: black(0.55),
    scrim: black(0.28),
    chrome: Color::hex(0x252526),
    chrome_hover: Color::hex(0x1c1c1c),
    chrome_text: Color::hex(0xcccccc),
    chrome_muted: Color::hex(0x888888),
    tab_bar: Color::hex(0x141414),
    tab_idle: Color::hex(0x141414),
    tab_active: white(0.10),
    tab_seam: Color::hex(0x141414),
    radius: 12.,
    radius_sm: 8.,
    radius_ctrl: 7.,
    radius_opt: 5.,
};

const VSCODE_TOKENS: Tokens = Tokens {
    page: Color::hex(0x1e1e1e),
    sidebar: Color::hex(0x252526),
    well: Color::hex(0x252526),
    inset: Color::hex(0x1e1e1e),
    hover: white(0.06),
    line: Color::hex(0x3e3e42),
    line_strong: Color::hex(0x3e3e42),
    text: Color::hex(0xcccccc),
    muted: Color::hex(0x888888),
    faint: Color::hex(0x6a6a6a),
    accent: Color::hex(0x3794ff),
    accent_fill: Color::hex(0x0e639c),
    accent_text: Color::hex(0xffffff),
    focus: Color::hex(0x007fd4),
    selected: Color::hex(0x094771),
    ok: Color::hex(0x22c55e),
    bad: Color::hex(0xf14c4c),
    close_confirm: Color::hex(0xc45454),
    warn: Color::hex(0xe8a33d),
    switch_off: Color::hex(0x1e1e1e),
    switch_off_border: Color::hex(0x3e3e42),
    switch_on: Color::hex(0x094771),
    switch_on_border: Color::hex(0x094771),
    knob_off: Color::hex(0x888888),
    knob_on: Color::hex(0xffffff),
    btn_solid: Color::hex(0x3a3a3a),
    shadow: black(0.55),
    scrim: black(0.28),
    chrome: Color::hex(0x252526),
    chrome_hover: Color::hex(0x323232),
    chrome_text: Color::hex(0xcccccc),
    chrome_muted: Color::hex(0x888888),
    tab_bar: Color::hex(0x252526),
    tab_idle: Color::hex(0x2d2d2d),
    tab_active: Color::hex(0x1e1e1e),
    tab_seam: Color::hex(0x1e1e1e),
    radius: 6.,
    radius_sm: 4.,
    radius_ctrl: 3.,
    radius_opt: 3.,
};

const CURSOR: TerminalTheme = TerminalTheme {
    fg: rgb(0xf0f0f0),
    bg: rgb(0x141414),
    cursor: rgb(0xf0f0f0),
    palette: [
        rgb(0x242424),
        rgb(0xfc6b83),
        rgb(0x3fa266),
        rgb(0xd2943e),
        rgb(0x81a1c1),
        rgb(0xb48ead),
        rgb(0x88c0d0),
        rgb(0xf0f0f0),
        rgb(0x989898),
        rgb(0xfc6b83),
        rgb(0x70b489),
        rgb(0xf1b467),
        rgb(0x87a6c4),
        rgb(0xb48ead),
        rgb(0x88c0d0),
        rgb(0xffffff),
    ],
};
const VSCODE: TerminalTheme = TerminalTheme {
    fg: rgb(0xd4d4d4),
    bg: rgb(0x1e1e1e),
    cursor: rgb(0xffffff),
    palette: [
        rgb(0x000000),
        rgb(0xcd3131),
        rgb(0x0dbc79),
        rgb(0xe5e510),
        rgb(0x2472c8),
        rgb(0xbc3fbc),
        rgb(0x11a8cd),
        rgb(0xe5e5e5),
        rgb(0x666666),
        rgb(0xf14c4c),
        rgb(0x23d18b),
        rgb(0xf5f543),
        rgb(0x3b8eea),
        rgb(0xd670d6),
        rgb(0x29b8db),
        rgb(0xffffff),
    ],
};

impl Skin {
    pub fn tokens(self) -> Tokens {
        match self {
            Self::Cursor => CURSOR_TOKENS,
            Self::VsCode => VSCODE_TOKENS,
        }
    }

    // Indexed cells, history, and replies to OSC queries share one palette.
    pub fn terminal(self) -> &'static TerminalTheme {
        match self {
            Self::Cursor => &CURSOR,
            Self::VsCode => &VSCODE,
        }
    }

    pub fn terminal_selection(self) -> Color {
        Color::hex(match self {
            Self::Cursor => 0x2e2e2e,
            Self::VsCode => 0x264f78,
        })
    }

    pub fn highlight(self) -> Color {
        self.tokens().accent
    }

    /// The CPUI theme every built-in widget reads: inputs and buttons take
    /// `--tt-inset` / `--tt-line-strong` / `--tt-radius-ctrl` from it.
    pub fn ui(self) -> Theme {
        let t = self.tokens();
        Theme {
            background: t.page,
            foreground: t.text,
            surface: t.inset,
            muted: t.hover,
            muted_foreground: t.muted,
            border: t.line,
            border_strong: t.line_strong,
            accent: t.accent_fill,
            accent_hover: t.accent,
            accent_active: t.accent_fill,
            accent_foreground: t.accent_text,
            switch_thumb_off: t.knob_off,
            secondary: t.btn_solid,
            secondary_foreground: t.text,
            danger: t.bad,
            danger_hover: t.bad,
            danger_active: t.bad,
            danger_foreground: Color::hex(0xffffff),
            success: t.ok,
            success_foreground: Color::hex(0x052e16),
            warning: t.warn,
            warning_foreground: Color::hex(0x451a03),
            ring: t.focus,
            shadow: t.shadow,
            scrim: t.scrim,
            tooltip: t.chrome,
            tooltip_foreground: t.text,
            selection: t.selected,
            font_size: FS_BODY,
            font_size_sm: FS_DESC,
            font_size_heading: FS_LG,
            font_size_title: FS_XL,
            text_scale: 1.,
            radius_sm: t.radius_opt,
            radius: t.radius_ctrl,
            radius_lg: t.radius_sm,
            control_height_sm: 24.,
            control_height: CTRL_H,
            control_height_lg: 32.,
            row_height: 28.,
            spacing: 8.,
            motion: 0.16,
            motion_effects: Theme::dark().motion_effects,
            disabled_opacity: 0.45,
        }
    }
}
