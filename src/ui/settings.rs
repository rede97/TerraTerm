// SPDX-License-Identifier: GPL-3.0-or-later
//! Contents of the native settings window. Font and shortcut edits take
//! effect on confirmation; other controls apply their changes immediately.
mod colors;
mod fontpicker;
mod profiles;
mod shortcuts;

use super::{
    kit::{self, ButtonKind, CLEAR},
    theme::{
        CTRL_H, FS_BODY, FS_CAPTION, FS_CTRL, FS_DESC, FS_LABEL, FS_XL, SETTINGS_BOTTOM,
        SETTINGS_BUTTON_W, SETTINGS_CHOICE_W, SETTINGS_CONTROL_H, SETTINGS_GROUP_GAP,
        SETTINGS_HEADER, SETTINGS_INSET, SETTINGS_NAV_GAP, SETTINGS_NAV_ROW, SETTINGS_NAV_W,
        SETTINGS_PAD, SETTINGS_ROW, SETTINGS_ROW_TALL, Skin, Tokens, WEIGHT_TITLE, WEIGHT_UI,
    },
};
use crate::{
    i18n::{Lang, tr},
    profiles::{Profile, SshHost},
    serial::Kind,
    settings::{Alignment, ImeMode, MAX_PADDING, Settings, UI_FONT_SIZES},
};
use cpui::{IconName as Icon, Key, LineCap, Path, Rect, StrokeStyle, Style, Ui};
use fontpicker::{FontPicker, Outcome};
use std::sync::LazyLock;

const REPOSITORY_URL: &str = env!("CARGO_PKG_REPOSITORY");
const ABOUT_BUTTON_W: f32 = 148.;

pub(super) fn visibility(
    ui: &mut Ui<'_>,
    t: &Tokens,
    hidden: &mut std::collections::BTreeSet<String>,
    name: &str,
) -> bool {
    let mut shown = !hidden.contains(name);
    if !kit::switch(ui, t, &mut shown, name) {
        return false;
    }
    if shown {
        hidden.remove(name);
    } else {
        hidden.insert(name.to_owned());
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Panel {
    General,
    Service,
    Appearance,
    Shortcuts,
    Profile,
    Ssh,
    Serial,
}

impl Panel {
    const ALL: [Panel; 7] = [
        Panel::General,
        Panel::Service,
        Panel::Appearance,
        Panel::Shortcuts,
        Panel::Profile,
        Panel::Ssh,
        Panel::Serial,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => tr("General"),
            Self::Service => tr("Service"),
            Self::Appearance => tr("Appearance"),
            Self::Shortcuts => tr("Shortcuts"),
            Self::Profile => tr("Profiles"),
            Self::Ssh => "SSH",
            Self::Serial => tr("Serial"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Checklist,
            Self::Service => Icon::Server,
            Self::Appearance => Icon::Palette,
            Self::Shortcuts => Icon::Keyboard,
            Self::Profile => Icon::FileShell,
            Self::Ssh => Icon::Globe,
            Self::Serial => Icon::Usb,
        }
    }
}

/// Every setting the page edits, in the order its page lists it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Setting {
    Language,
    DeviceName,
    Restore,
    InlineTabConfirm,
    History,
    Ime,
    Skin,
    UiFontSize,
    Fonts,
    Size,
    Padding,
    Alignment,
    PartialHistory,
    DefaultProfile,
    SerialMode,
    SerialProfile,
}

fn segments<V: PartialEq, const N: usize>(
    ui: &mut Ui<'_>,
    t: &Tokens,
    setting: Setting,
    value: &mut V,
    options: [(V, &str); N],
) -> bool {
    kit::segmented(ui, t, value, setting.label(), false, |group| {
        for (choice, label) in options {
            group.item(choice, label);
        }
    })
}

impl Setting {
    const ALL: [Setting; 16] = [
        Setting::Language,
        Setting::DeviceName,
        Setting::Restore,
        Setting::InlineTabConfirm,
        Setting::History,
        Setting::Ime,
        Setting::Skin,
        Setting::UiFontSize,
        Setting::Fonts,
        Setting::Size,
        Setting::Padding,
        Setting::Alignment,
        Setting::PartialHistory,
        Setting::DefaultProfile,
        Setting::SerialMode,
        Setting::SerialProfile,
    ];

    fn panel(self) -> Panel {
        match self {
            Self::Language
            | Self::DeviceName
            | Self::Restore
            | Self::InlineTabConfirm
            | Self::History
            | Self::Ime => Panel::General,
            Self::Skin
            | Self::UiFontSize
            | Self::Fonts
            | Self::Size
            | Self::Padding
            | Self::Alignment
            | Self::PartialHistory => Panel::Appearance,
            Self::DefaultProfile => Panel::Profile,
            Self::SerialMode | Self::SerialProfile => Panel::Serial,
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::Language => tr("Language"),
            Self::DeviceName => tr("Device pairing"),
            Self::Restore | Self::InlineTabConfirm | Self::History => tr("Session"),
            Self::Ime => tr("Input method"),
            Self::Skin | Self::UiFontSize => tr("Interface"),
            Self::Fonts | Self::Size => tr("Terminal font"),
            Self::Padding | Self::Alignment | Self::PartialHistory => tr("Terminal layout"),
            Self::DefaultProfile => tr("Default terminal"),
            Self::SerialMode | Self::SerialProfile => tr("Quick connect"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Language => tr("Interface language"),
            Self::DeviceName => tr("Device name"),
            Self::Restore => tr("Reconnect tabs on startup"),
            Self::InlineTabConfirm => tr("Inline tab confirmation"),
            Self::History => tr("New session history"),
            Self::Ime => tr("Input method position"),
            Self::Skin => tr("Interface skin"),
            Self::UiFontSize => tr("Interface font size"),
            Self::Fonts => tr("Font family"),
            Self::Size => tr("Terminal font size"),
            Self::Padding => tr("Padding"),
            Self::Alignment => tr("Terminal alignment"),
            Self::PartialHistory => tr("Fill top gap"),
            Self::DefaultProfile => tr("Default terminal for new tabs"),
            Self::SerialMode => tr("Default serial mode"),
            Self::SerialProfile => tr("Default RAW profile"),
        }
    }

    fn description(self) -> Option<&'static str> {
        Some(match self {
            Self::Language => tr("The language of the interface and of these settings."),
            Self::DeviceName => tr("Shown to remote hosts for new pairings. Use up to 64 letters (A–Z), digits, - or _. Clear to use the computer name."),
            Self::Restore => {
                tr("Reconnect persistent tabs left open at window close. Click a tab number to toggle persistence. Manually detached tabs stay in Sessions.")
            }
            Self::InlineTabConfirm => tr("Click × to show Detach and Abort on the tab instead of opening a dialog."),
            Self::History => tr("How much scrollback each new session keeps, in MiB."),
            Self::Ime => tr("The candidate window follows the terminal cursor, or stays in the bottom left."),
            Self::Skin => tr("Applies to settings, menus, the command palette and the tab bar."),
            Self::UiFontSize => tr("Tabs, menus and settings, in pixels. Reset to follow the system."),
            Self::Fonts => "",
            Self::Size => tr("Terminal text and font preview, in pixels."),
            Self::Padding => tr("Space on all four sides of the terminal, in pixels (0–10)."),
            Self::Alignment => tr("Keep the first or last row flush with the padding."),
            Self::PartialHistory => {
                tr("When bottom-aligned, fill the gap above the first row with scrollback.")
            }
            Self::DefaultProfile => tr("Used by the + button and the command palette."),
            Self::SerialMode => tr("Used when you click a detected COM port in the new tab menu."),
            Self::SerialProfile=>tr("RAW processes text without interpreting VT sequences."),
        })
        .filter(|text| !text.is_empty())
    }

    /// Whether the row's name or description holds `query`, lowercased.
    fn matches(self, query: &str) -> bool {
        self.label().to_lowercase().contains(query)
            || self
                .description()
                .is_some_and(|text| text.to_lowercase().contains(query))
    }

    fn key(self) -> &'static str {
        match self {
            Self::Language => "language",
            Self::DeviceName => "device-name",
            Self::Restore => "restore",
            Self::InlineTabConfirm => "inline-tab-confirm",
            Self::History => "history",
            Self::Ime => "ime",
            Self::Skin => "skin",
            Self::UiFontSize => "ui-font-size",
            Self::Fonts => "fonts",
            Self::Size => "size",
            Self::Padding => "terminal-padding",
            Self::Alignment => "terminal-alignment",
            Self::PartialHistory => "terminal-partial-history",
            Self::DefaultProfile => "default-profile",
            Self::SerialMode => "serial-mode",
            Self::SerialProfile => "serial-profile",
        }
    }
}

pub(super) enum SettingsTarget {
    Manage,
    Service,
    NewShell,
    NewSsh,
}

pub enum Event {
    None,
    Apply(Settings),
    ReloadSsh(Option<Settings>),
    Close,
}

pub struct Page {
    panel: Panel,
    draft: Settings,
    defaults: Settings,
    query: String,
    shortcuts: shortcuts::Editor,
    service: super::sharing::Panel,
    picker: Option<FontPicker>,
    colors: colors::Gallery,
    profiles: profiles::Profiles,
    ssh: super::ssh::Profiles,
}

impl Page {
    pub fn new(settings: &Settings, instance: &str) -> Self {
        Self {
            panel: Panel::General,
            draft: settings.clone(),
            defaults: Settings::default(),
            query: String::new(),
            shortcuts: shortcuts::Editor::default(),
            service: super::sharing::Panel::new(instance.to_owned()),
            picker: None,
            colors: colors::Gallery::default(),
            profiles: profiles::Profiles::default(),
            ssh: super::ssh::Profiles::default(),
        }
    }

    pub(super) fn show_target(&mut self, ui: &mut Ui<'_>, target: SettingsTarget) {
        if self.picker.is_none()
            && !self.colors.open()
            && !self.profiles.open()
            && !self.ssh.open()
            && !self.service.confirming()
        {
            self.query.clear();
            self.panel = match target {
                SettingsTarget::Manage => Panel::Profile,
                SettingsTarget::Service => Panel::Service,
                SettingsTarget::NewShell => {
                    self.profiles.new_profile(ui);
                    Panel::Profile
                }
                SettingsTarget::NewSsh => {
                    self.ssh.new_host(ui);
                    Panel::Ssh
                }
            };
        }
    }

    pub fn take_launch(&mut self) -> Option<(Profile, bool)> {
        self.profiles.take_launch()
    }

    /// External changes must not reset navigation, search, or a pending edit.
    pub fn sync(&mut self, settings: &Settings) {
        self.draft.clone_from(settings);
    }

    fn changed(&self, setting: Setting) -> bool {
        let (d, s) = (&self.draft, &self.defaults);
        match setting {
            Setting::Language => d.language != s.language,
            Setting::DeviceName => !d.device_name.is_empty(),
            Setting::Restore => d.restore != s.restore,
            Setting::InlineTabConfirm => d.inline_tab_confirm != s.inline_tab_confirm,
            Setting::History => d.history_mib != s.history_mib,
            Setting::Ime => d.ime != s.ime,
            Setting::Skin => d.skin != s.skin,
            Setting::UiFontSize => d.ui_font_size != s.ui_font_size,
            Setting::Fonts => d.fonts != s.fonts,
            Setting::Size => d.size != s.size,
            Setting::Padding => d.terminal_layout.padding != s.terminal_layout.padding,
            Setting::Alignment => d.terminal_layout.alignment != s.terminal_layout.alignment,
            Setting::PartialHistory => {
                d.terminal_layout.partial_history != s.terminal_layout.partial_history
            }
            Setting::DefaultProfile => d.default_profile != s.default_profile,
            Setting::SerialMode => d.serial_profile.mode != s.serial_profile.mode,
            Setting::SerialProfile => d.serial_profile.raw != s.serial_profile.raw,
        }
    }

    fn reset(&mut self, setting: Setting) {
        let s = &self.defaults;
        let d = &mut self.draft;
        match setting {
            Setting::Language => d.language = s.language,
            Setting::DeviceName => d.device_name.clear(),
            Setting::Restore => d.restore = s.restore,
            Setting::InlineTabConfirm => d.inline_tab_confirm = s.inline_tab_confirm,
            Setting::History => d.history_mib = s.history_mib,
            Setting::Ime => d.ime = s.ime,
            Setting::Skin => d.skin = s.skin,
            Setting::UiFontSize => d.ui_font_size = s.ui_font_size,
            Setting::Fonts => d.fonts.clone_from(&s.fonts),
            Setting::Size => d.size = s.size,
            Setting::Padding => d.terminal_layout.padding = s.terminal_layout.padding,
            Setting::Alignment => d.terminal_layout.alignment = s.terminal_layout.alignment,
            Setting::PartialHistory => {
                d.terminal_layout.partial_history = s.terminal_layout.partial_history
            }
            Setting::DefaultProfile => d.default_profile.clone_from(&s.default_profile),
            Setting::SerialMode => d.serial_profile.mode = Kind::Term,
            Setting::SerialProfile => d.serial_profile.raw = Default::default(),
        }
    }

    fn nav(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        let width = (ui.window_size().0 * 0.235)
            .round()
            .clamp(184., SETTINGS_NAV_W);
        ui.column()
            .w(width)
            .h_fill()
            .bg(t.sidebar)
            .px(12.)
            .py(16.)
            .gap(SETTINGS_NAV_GAP)
            .children(|ui| {
                kit::editors(ui, |ui| {
                    ui.text_input(&mut self.query)
                        .icon(Icon::Search)
                        .placeholder(tr("Search settings"))
                        .clearable()
                        .w_fill();
                });
                ui.column().h(6.).children(|_| {});
                for panel in Panel::ALL {
                    let active = panel == self.panel && self.query.trim().is_empty();
                    let (_, hit) = kit::interactive_keyed(
                        ui,
                        panel.label(),
                        Style::row().w_fill().h(SETTINGS_NAV_ROW),
                        |ui, over| {
                            let ink = if active || over { t.text } else { t.muted };
                            ui.row()
                                .w_fill()
                                .h_fill()
                                .items_center()
                                .px(12.)
                                .gap(10.)
                                .rounded(t.radius_opt)
                                .bg(if active {
                                    t.selected
                                } else if over {
                                    t.hover
                                } else {
                                    CLEAR
                                })
                                .children(|ui| {
                                    ui.icon(panel.icon()).size(15.).text_color(ink);
                                    ui.text(panel.label())
                                        .text_size(FS_BODY)
                                        .font_weight(if active { WEIGHT_TITLE } else { WEIGHT_UI })
                                        .text_color(ink);
                                });
                        },
                    );
                    if hit.clicked() {
                        self.panel = panel;
                        self.query.clear();
                    }
                }
            });
    }

    pub(super) fn group(ui: &mut Ui<'_>, t: &Tokens, title: &str, rows: impl FnOnce(&mut Ui<'_>)) {
        ui.column().w_fill().gap(7.).children(|ui| {
            if !title.is_empty() {
                ui.text(title)
                    .text_size(FS_CTRL)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.muted);
            }
            ui.column()
                .w_fill()
                .bg(t.well)
                .rounded(t.radius)
                .border(1., t.line)
                .children(rows);
        });
    }

    fn setting_row(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        setting: Setting,
        local: &[Profile],
    ) -> bool {
        let description = setting.description();
        let detailed = description.is_some() || setting == Setting::Fonts;
        let mut reset = false;
        let mut edited = false;
        // Use intrinsic heights: both translations and the user's fallback
        // list can wrap. Theme samples need a row of their own.
        let samples = setting == Setting::Skin;
        let row = if samples {
            ui.column()
        } else {
            ui.row().items_center()
        };
        row.w_fill()
            .min_h(if detailed {
                SETTINGS_ROW_TALL
            } else {
                SETTINGS_ROW
            })
            .px(SETTINGS_INSET)
            .py(if detailed { 12. } else { 8. })
            .gap(14.)
            .children(|ui| {
                ui.column().w_fill().gap(3.).children(|ui| {
                    ui.row().w_fill().items_center().gap(6.).children(|ui| {
                        ui.text(setting.label())
                            .text_size(FS_BODY)
                            .font_weight(WEIGHT_TITLE)
                            .text_color(t.text);
                        // Reserve the same space with or without a reset target so
                        // neither the title's wrapping nor its line height changes.
                        let slot = Style::row().size(20., 20.).items_center().justify_center();
                        if self.changed(setting) {
                            let (_, hit) =
                                kit::interactive_keyed(ui, setting.key(), slot, |ui, over| {
                                    ui.icon(Icon::RotateCcw).size(13.).text_color(if over {
                                        t.accent
                                    } else {
                                        t.muted
                                    });
                                });
                            ui.tooltip(&hit, tr("Restore default"));
                            reset = hit.clicked();
                        } else {
                            ui.row().style(slot).children(|_| {});
                        }
                    });
                    if detailed {
                        ui.text(description.unwrap_or(&self.draft.fonts))
                            .w_fill()
                            .text_size(FS_CTRL)
                            .text_color(t.muted);
                    }
                });
                let control = ui.row().items_center();
                let control = if samples {
                    control.w_fill().gap(14.)
                } else {
                    control.min_h(SETTINGS_CONTROL_H)
                };
                edited = control.children(|ui| self.control(ui, t, setting, local));
            });
        if reset {
            self.reset(setting);
        }
        reset || edited
    }

    fn control(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        setting: Setting,
        local: &[Profile],
    ) -> bool {
        let d = &mut self.draft;
        let key = setting.key();
        let width = SETTINGS_CHOICE_W.max(210.);
        match setting {
            Setting::Language => segments(
                ui,
                t,
                setting,
                &mut d.language,
                Lang::ALL.map(|lang| (lang, lang.label())),
            ),
            Setting::DeviceName => kit::editors(ui, |ui| {
                let changed = ui
                    .text_input(&mut d.device_name)
                    .placeholder(self.defaults.device_name())
                    .max_length(64)
                    .w(264.)
                    .response()
                    .changed();
                if changed {
                    d.device_name
                        .retain(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
                }
                changed
            }),
            Setting::Padding => {
                kit::stepper(ui, t, &mut d.terminal_layout.padding, 0..=MAX_PADDING, key)
            }
            Setting::Alignment => segments(
                ui,
                t,
                setting,
                &mut d.terminal_layout.alignment,
                [
                    (Alignment::Top, tr("Top")),
                    (Alignment::Bottom, tr("Bottom")),
                ],
            ),
            Setting::PartialHistory => {
                kit::switch(ui, t, &mut d.terminal_layout.partial_history, key)
            }
            Setting::Restore => kit::switch(ui, t, &mut d.restore, key),
            Setting::InlineTabConfirm => kit::switch(ui, t, &mut d.inline_tab_confirm, key),
            Setting::History => kit::stepper(ui, t, &mut d.history_mib, 0..=64, key),
            Setting::Ime => kit::select(
                ui,
                &mut d.ime,
                &[
                    (ImeMode::Auto, tr("Automatic")),
                    (ImeMode::Pinned, tr("Bottom left")),
                    (ImeMode::Native, tr("Follow the native cursor")),
                ],
                width,
            ),
            Setting::Skin => {
                let mut changed = false;
                for skin in [Skin::Cursor, Skin::VsCode] {
                    if Self::skin_tile(ui, t, skin, d.skin == skin) && d.skin != skin {
                        d.skin = skin;
                        changed = true;
                    }
                }
                changed
            }
            Setting::Fonts => {
                if kit::button(
                    ui,
                    t,
                    tr("Configure…"),
                    ButtonKind::Link,
                    SETTINGS_BUTTON_W,
                    None,
                    false,
                ) {
                    self.picker = Some(FontPicker::new(ui, d.font_list()));
                }
                false
            }
            Setting::UiFontSize => {
                let mut size = d
                    .ui_font_size
                    .unwrap_or_else(|| ui.theme().font_size.round() as u32);
                let changed = kit::stepper(ui, t, &mut size, UI_FONT_SIZES, key);
                if changed {
                    d.ui_font_size = Some(size.clamp(*UI_FONT_SIZES.start(), *UI_FONT_SIZES.end()));
                }
                changed
            }
            Setting::Size => kit::stepper(ui, t, &mut d.size, 8..=36, key),
            Setting::DefaultProfile => {
                let options: Vec<_> = d
                    .disabled
                    .shells(local)
                    .map(|p| {
                        if local.first() == Some(p) {
                            ("", tr("System cmd"))
                        } else {
                            (p.name.as_str(), p.name.as_str())
                        }
                    })
                    .collect();
                if options.is_empty() {
                    ui.text(tr("Enable a shell below")).text_color(t.warn);
                    return false;
                }
                let mut selected = if options.iter().any(|(id, _)| *id == d.default_profile) {
                    d.default_profile.as_str()
                } else {
                    options[0].0
                };
                let changed = kit::combobox(
                    ui,
                    &mut selected,
                    &options,
                    tr("Choose a profile again"),
                    width,
                );
                if changed {
                    d.default_profile = selected.to_owned();
                }
                changed
            }
            Setting::SerialMode => segments(
                ui,
                t,
                setting,
                &mut d.serial_profile.mode,
                [(Kind::Term, "Term"), (Kind::Raw, "RAW")],
            ),
            Setting::SerialProfile => {
                let mut index = d.serials.index(&d.serial_profile.raw).unwrap_or(usize::MAX);
                let changed = kit::combobox(
                    ui,
                    &mut index,
                    &d.serials.0,
                    tr("Choose a profile again"),
                    width,
                );
                if changed {
                    d.serial_profile
                        .raw
                        .clone_from(&d.serials.0[index].1.choice);
                }
                changed
            }
        }
    }

    fn skin_tile(ui: &mut Ui<'_>, t: &Tokens, skin: Skin, selected: bool) -> bool {
        let title = match skin {
            Skin::Cursor => "Cursor Mono",
            Skin::VsCode => "VS Code Dark",
        };
        let sample = skin.tokens();
        // Clipping removes the sample's intrinsic height from CPUI layout.
        // Reserve the canvas, caption and both border pixels in the hit box.
        let (_, hit) =
            kit::interactive_keyed(ui, title, Style::column().size(174., 106.), |ui, over| {
                let stroke = if selected {
                    t.accent
                } else if over {
                    t.muted
                } else {
                    t.line_strong
                };
                ui.column()
                    .fill()
                    .rounded(t.radius_ctrl)
                    .border(1., stroke)
                    .overflow_hidden()
                    .children(|ui| {
                        ui.canvas(172., 72.).paint(|p| {
                            p.rect(Rect::new(0., 0., 172., 72.), sample.page);
                            p.rect(Rect::new(0., 0., 172., 14.), sample.tab_bar);
                            p.rect(Rect::new(6., 3., 52., 11.), sample.page);
                            p.rect(Rect::new(6., 2., 52., 1.), sample.accent);
                            p.rect(Rect::new(12., 7., 31., 3.), sample.muted);
                            p.rect(Rect::new(66., 7., 23., 3.), sample.faint);
                            p.rect(Rect::new(11., 25., 25., 4.), sample.ok);
                            p.rect(Rect::new(40., 25., 33., 4.), sample.accent);
                            p.rect(Rect::new(11., 36., 79., 4.), sample.muted);
                            p.rect(Rect::new(11., 47., 56., 4.), sample.muted);
                            p.rect(Rect::new(11., 58., 5., 7.), sample.text);
                        });
                        ui.row()
                            .w_fill()
                            .h(32.)
                            .px(10.)
                            .items_center()
                            .justify_between()
                            .bg(if selected {
                                t.selected
                            } else if over {
                                t.hover
                            } else {
                                CLEAR
                            })
                            .children(|ui| {
                                ui.text(title).text_size(FS_CTRL).text_color(t.text);
                                if selected {
                                    ui.icon(Icon::Check).size(14.).text_color(t.accent);
                                }
                            });
                    });
            });
        hit.clicked()
    }

    fn homepage(ui: &mut Ui<'_>, t: &Tokens) {
        // TTerm's 14px outline mark, in logical canvas coordinates.
        static MARK: LazyLock<Path> = LazyLock::new(|| {
            let mut path = Path::new();
            path.move_to(8.75, 12.8)
                .line_to(8.75, 10.5)
                .quad_to(8.85, 9.3, 8.2, 8.5)
                .cubic_to(10., 8.5, 11.7, 7.3, 11.7, 5.25)
                .quad_to(11.75, 4.1, 11.1, 3.2)
                .quad_to(11.4, 2.2, 11.1, 1.2)
                .quad_to(10.4, 1.2, 9.35, 2.05)
                .quad_to(7., 1.6, 4.65, 2.05)
                .quad_to(3.6, 1.2, 2.9, 1.2)
                .quad_to(2.6, 2.2, 2.9, 3.2)
                .quad_to(2.25, 4.1, 2.3, 5.25)
                .cubic_to(2.3, 7.3, 4., 8.5, 5.8, 8.5)
                .quad_to(5.15, 9.3, 5.25, 10.5)
                .line_to(5.25, 12.8)
                .move_to(5.25, 10.5)
                .cubic_to(2.6, 11.7, 2.3, 9.3, 1.2, 9.3);
            path
        });
        let width = (ABOUT_BUTTON_W * ui.theme().text_scale).max(ABOUT_BUTTON_W);
        let (_, hit) = kit::interactive(ui, Style::row().size(width, CTRL_H), |ui, over| {
            ui.row()
                .fill()
                .items_center()
                .justify_center()
                .gap(6.)
                .rounded(t.radius_ctrl)
                .bg(if over {
                    t.btn_solid.mix(t.text, 0.08)
                } else {
                    t.btn_solid
                })
                .children(|ui| {
                    ui.canvas(14., 14.).pointer_events_none().paint(|p| {
                        p.stroke_path(&MARK, StrokeStyle::new(1.2).cap(LineCap::Round), t.text);
                    });
                    ui.text("TerraTerm GitHub")
                        .text_size(FS_CTRL)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text);
                });
        });
        ui.tooltip(&hit, REPOSITORY_URL);
        if hit.clicked() {
            kit::open_url(ui, REPOSITORY_URL);
        }
    }

    fn overview(ui: &mut Ui<'_>, t: &Tokens, query: &str) -> bool {
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(query);
        let general = matches(Panel::General.label());
        let about = tr("About");
        let description = tr("Native terminal workspace powered by ReConsole");
        let show_about = general
            || [
                about,
                description,
                "TerraTerm",
                crate::VERSION,
                tr("Version"),
                "TerraTerm GitHub",
                env!("CARGO_PKG_LICENSE"),
                tr("License"),
            ]
            .into_iter()
            .any(matches);
        if show_about {
            ui.column().w_fill().gap(12.).children(|ui| {
                kit::group_title(ui, about, t.muted);
                ui.row()
                    .w_fill()
                    .items_center()
                    .gap(16.)
                    .pb(10.)
                    .children(|ui| {
                        kit::logo(ui, 44.);
                        ui.column().w_fill().gap(2.).children(|ui| {
                            ui.text(format_args!("TerraTerm {}", crate::VERSION))
                                .text_size(FS_BODY)
                                .font_weight(WEIGHT_TITLE)
                                .text_color(t.text);
                            ui.text(format_args!(
                                "{description} · {}",
                                env!("CARGO_PKG_LICENSE")
                            ))
                            .w_fill()
                            .text_size(FS_DESC)
                            .line_height(17.)
                            .text_color(t.muted);
                        });
                        Self::homepage(ui, t);
                    });
                kit::hairline(ui, t);
            });
        }

        let updates = tr("Updates");
        let automatic = tr("Check for updates automatically");
        let manual = tr("Manual check");
        let check = tr("Check for updates");
        let all = general || matches(updates) || matches(tr("Not yet available"));
        let startup = tr("Check for a new version at startup.");
        let now = tr("Check for a new version now.");
        let show_auto =
            all || matches(automatic) || matches(tr("Automatic updates")) || matches(startup);
        let show_manual = all || matches(manual) || matches(check) || matches(now);
        if show_auto || show_manual {
            ui.column().w_fill().gap(8.).children(|ui| {
                ui.row().items_center().gap(8.).pb(4.).children(|ui| {
                    kit::group_title(ui, updates, t.muted);
                    ui.text(tr("Not yet available"))
                        .text_size(FS_CAPTION)
                        .text_color(t.muted);
                });
                for (show, title, detail, is_toggle) in [
                    (show_auto, automatic, startup, true),
                    (show_manual, manual, now, false),
                ] {
                    if !show {
                        continue;
                    }
                    ui.row()
                        .w_fill()
                        .items_center()
                        .gap(16.)
                        .px(12.)
                        .py(10.)
                        .bg(t.well)
                        .border(1., t.line)
                        .rounded(t.radius_sm)
                        .children(|ui| {
                            ui.column().w_fill().gap(2.).children(|ui| {
                                ui.text(title)
                                    .text_size(FS_BODY)
                                    .font_weight(WEIGHT_TITLE)
                                    .text_color(t.text);
                                ui.text(detail)
                                    .w_fill()
                                    .text_size(FS_DESC)
                                    .line_height(17.)
                                    .text_color(t.muted);
                            });
                            ui.row().disabled(true).opacity(0.5).children(|ui| {
                                if is_toggle {
                                    let mut off = false;
                                    kit::switch(ui, t, &mut off, "auto-update");
                                } else {
                                    kit::button(
                                        ui,
                                        t,
                                        check,
                                        ButtonKind::Link,
                                        ABOUT_BUTTON_W,
                                        None,
                                        true,
                                    );
                                }
                            });
                        });
                }
            });
        }
        show_about || show_auto || show_manual
    }

    /// Settings are ordered by panel, then by group. Search regroups the
    /// same controls under their panel names instead.
    fn groups(&mut self, ui: &mut Ui<'_>, t: &Tokens, local: &[Profile], query: &str) -> bool {
        let searching = !query.is_empty();
        let mut found = (self.panel == Panel::General || searching) && Self::overview(ui, t, query);
        let mut edited = false;
        for group in Setting::ALL
            .chunk_by(|a, b| a.panel() == b.panel() && (searching || a.group() == b.group()))
        {
            let panel = group[0].panel();
            if !searching && panel != self.panel {
                continue;
            }
            let all = !searching || panel.label().to_lowercase().contains(query);
            let raw = self.draft.serial_profile.mode == Kind::Raw;
            let mut rows = group
                .iter()
                .copied()
                .filter(|row| {
                    (*row != Setting::SerialProfile || raw)
                        && (all || row.group().to_lowercase().contains(query) || row.matches(query))
                })
                .peekable();
            if rows.peek().is_none() {
                continue;
            }
            found = true;
            let title = if searching {
                panel.label()
            } else if group[0] == Setting::Skin {
                ""
            } else {
                group[0].group()
            };
            Self::group(ui, t, title, |ui| {
                for (index, setting) in rows.enumerate() {
                    if index != 0 {
                        kit::hairline(ui, t);
                    }
                    edited |= ui.key(setting.key(), |ui| self.setting_row(ui, t, setting, local));
                }
            });
        }
        if (self.panel == Panel::Appearance && !searching)
            || (searching
                && (tr("Color scheme").to_lowercase().contains(query)
                    || Panel::Appearance.label().to_lowercase().contains(query)
                    || crate::schemes::BUILTINS
                        .iter()
                        .any(|(name, _)| name.to_lowercase().contains(query))
                    || self
                        .draft
                        .custom_schemes
                        .iter()
                        .any(|s| s.name.to_lowercase().contains(query))))
        {
            found = true;
            edited |= self.colors.section(ui, t, &mut self.draft);
        }
        if searching {
            if super::sharing::Panel::matches(query) {
                found = true;
                Self::group(ui, t, Panel::Service.label(), |ui| {
                    ui.row()
                        .w_fill()
                        .px(SETTINGS_INSET)
                        .min_h(SETTINGS_ROW)
                        .items_center()
                        .gap(12.)
                        .children(|ui| {
                            ui.text(tr("ReConsole, SSH, sign-in and paired devices"))
                                .w_fill()
                                .text_size(FS_BODY)
                                .text_color(t.text);
                            if kit::button(
                                ui,
                                t,
                                tr("Service settings"),
                                ButtonKind::Link,
                                0.,
                                None,
                                false,
                            ) {
                                self.panel = Panel::Service;
                                self.query.clear();
                                ui.request_repaint();
                            }
                        });
                });
            }
            found |= self.shortcut_matches(ui, t, query);
        }
        if searching && !found {
            ui.text(tr("No matching settings"))
                .text_size(FS_BODY)
                .text_color(t.muted);
        }
        edited
    }

    pub(super) fn note(ui: &mut Ui<'_>, t: &Tokens, text: &str) {
        ui.column().w_fill().p(SETTINGS_INSET).children(|ui| {
            ui.text(text)
                .w_fill()
                .text_size(FS_CTRL)
                .text_color(t.muted);
        });
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        skin: Skin,
        local: &[Profile],
        hosts: &[SshHost],
        ssh_path: &std::path::Path,
        ssh_error: Option<&str>,
    ) -> Event {
        let mut reload = false;
        let t = skin.tokens();
        let mut changed = self.shortcuts.input(ui, &mut self.draft.keybindings);
        let language = self.draft.language;
        ui.row().fill().bg(t.page).children(|ui| {
            self.nav(ui, &t);
            ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
            let panel = self.panel;
            let query = self.query.trim().to_lowercase();
            let searching = !query.is_empty();
            let shortcuts = panel == Panel::Shortcuts && !searching;
            ui.column().fill().children(|ui| {
                let filter_changed = ui
                    .row()
                    .w_fill()
                    .h(SETTINGS_HEADER)
                    .px(SETTINGS_PAD)
                    .items_center()
                    .justify_between()
                    .children(|ui| {
                        ui.text(if searching {
                            tr("Search results")
                        } else {
                            panel.label()
                        })
                        .text_size(FS_XL)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text);
                        shortcuts && self.shortcuts.search(ui)
                    });
                ui.key((panel, searching), |ui| {
                    if shortcuts {
                        changed |= self.shortcuts.ui(
                            ui,
                            &t,
                            &mut self.draft.keybindings,
                            &self.defaults.keybindings,
                            filter_changed,
                        );
                        return;
                    }
                    ui.scroll().fill().children(|ui| {
                        ui.column()
                            .w_fill()
                            .px(SETTINGS_PAD)
                            .pb(SETTINGS_BOTTOM)
                            .gap(SETTINGS_GROUP_GAP)
                            .children(|ui| {
                                changed |= self.groups(ui, &t, local, &query);
                                if searching {
                                    return;
                                }
                                match panel {
                                    Panel::Service => self.service.settings(ui, &t),
                                    Panel::Profile => {
                                        changed |=
                                            self.profiles.section(ui, &t, &mut self.draft, local);
                                    }
                                    Panel::Ssh => {
                                        reload = self.ssh.section(
                                            ui,
                                            &t,
                                            ssh_path,
                                            hosts,
                                            ssh_error,
                                            &mut self.draft.disabled,
                                            &mut changed,
                                        );
                                    }
                                    Panel::Serial => {
                                        self.profiles.serial(ui, &t, &self.draft);
                                    }
                                    _ => {}
                                }
                            });
                    });
                });
            });
        });
        if self.panel != Panel::Service || !self.query.trim().is_empty() {
            self.service.hide();
        }
        if language != self.draft.language {
            // A query in the previous language may no longer match.
            self.query.clear();
            self.panel = Panel::General;
        }
        if self.service.confirming() {
            self.service.confirmation(ui, &t);
        } else if let Some(picker) = &mut self.picker {
            match picker.ui(ui, &self.draft) {
                Outcome::None => {}
                Outcome::Cancel => self.picker = None,
                Outcome::Apply(chain) => {
                    self.draft.fonts = chain.join(", ");
                    self.picker = None;
                    changed = true;
                }
            }
        } else if self.colors.open() {
            changed |= self.colors.dialog(ui, &mut self.draft);
        } else if self.profiles.open() {
            if self.profiles.dialog(ui, &mut self.draft, local) {
                self.draft.serials = crate::serial::Catalog::new(&self.draft.profiles);
                changed = true;
            }
        } else if self.ssh.open() {
            reload |= self
                .ssh
                .dialog(ui, &t, ssh_path, &mut self.draft.disabled, &mut changed);
        } else if ui.key_pressed(Key::Escape) {
            // Unlike take_key, this leaves Escape with an open select or combobox.
            return Event::Close;
        }
        if reload {
            Event::ReloadSsh(changed.then(|| self.draft.clone()))
        } else if changed {
            Event::Apply(self.draft.clone())
        } else {
            Event::None
        }
    }
}
