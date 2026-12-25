// SPDX-License-Identifier: GPL-3.0-or-later
//! Contents of the native settings window. Edits take effect immediately;
//! only the font picker keeps its own draft until Apply.
mod fontpicker;

use super::{
    kit::{self, ButtonKind, CLEAR},
    pane::render::CHROME_MONO,
    theme::{
        CTRL_H, FS_BODY, FS_CAPTION, FS_CTRL, FS_DESC, FS_LABEL, FS_XL, SETTINGS_BOTTOM,
        SETTINGS_BUTTON_W, SETTINGS_CHOICE_W, SETTINGS_CONTROL_H, SETTINGS_GROUP_GAP,
        SETTINGS_HEADER, SETTINGS_INSET, SETTINGS_NAV_GAP, SETTINGS_NAV_ROW, SETTINGS_NAV_W,
        SETTINGS_PAD, SETTINGS_ROW, SETTINGS_ROW_TALL, Skin, Tokens, WEIGHT_TITLE, WEIGHT_UI,
    },
};
use crate::{
    i18n::{Lang, tr},
    profiles::Profile,
    serial::{Flow, Mode, Parity},
    settings::{ImeMode, Settings},
};
use cpui::{IconName as Icon, Key, LineCap, Path, Rect, StrokeStyle, Style, Theme, Ui};
use fontpicker::{FontPicker, Outcome};
use std::sync::LazyLock;

const REPOSITORY_URL: &str = env!("CARGO_PKG_REPOSITORY");
const ABOUT_BUTTON_W: f32 = 148.;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Panel {
    General,
    Appearance,
    Profile,
    Ssh,
    Serial,
}

impl Panel {
    const ALL: [Panel; 5] = [
        Panel::General,
        Panel::Appearance,
        Panel::Profile,
        Panel::Ssh,
        Panel::Serial,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => tr("通用"),
            Self::Appearance => tr("外观"),
            Self::Profile => tr("配置"),
            Self::Ssh => "SSH",
            Self::Serial => tr("串口"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Checklist,
            Self::Appearance => Icon::Palette,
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
    Restore,
    History,
    Ime,
    Skin,
    Fonts,
    Size,
    DefaultProfile,
    Port,
    Baud,
    Mode,
    Bits,
    Parity,
    Stops,
    Flow,
}

impl Setting {
    const ALL: [Setting; 15] = [
        Setting::Language,
        Setting::Restore,
        Setting::History,
        Setting::Ime,
        Setting::Skin,
        Setting::Fonts,
        Setting::Size,
        Setting::DefaultProfile,
        Setting::Port,
        Setting::Baud,
        Setting::Mode,
        Setting::Bits,
        Setting::Parity,
        Setting::Stops,
        Setting::Flow,
    ];

    fn panel(self) -> Panel {
        match self {
            Self::Language | Self::Restore | Self::History | Self::Ime => Panel::General,
            Self::Skin | Self::Fonts | Self::Size => Panel::Appearance,
            Self::DefaultProfile => Panel::Profile,
            Self::Port
            | Self::Baud
            | Self::Mode
            | Self::Bits
            | Self::Parity
            | Self::Stops
            | Self::Flow => Panel::Serial,
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::Language => tr("语言"),
            Self::Restore | Self::History => tr("会话"),
            Self::Ime => tr("输入法"),
            Self::Skin => tr("界面皮肤"),
            Self::Fonts | Self::Size => tr("字体"),
            Self::DefaultProfile => tr("默认终端"),
            Self::Port
            | Self::Baud
            | Self::Mode
            | Self::Bits
            | Self::Parity
            | Self::Stops
            | Self::Flow => tr("默认参数"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Language => tr("界面语言"),
            Self::Restore => tr("启动时自动重连标签"),
            Self::History => tr("新会话历史"),
            Self::Ime => tr("输入法定位"),
            Self::Skin => tr("界面皮肤"),
            Self::Fonts => tr("字体族"),
            Self::Size => tr("字号"),
            Self::DefaultProfile => tr("新建标签的默认终端"),
            Self::Port => tr("设备"),
            Self::Baud => tr("波特率"),
            Self::Mode => tr("模式"),
            Self::Bits => tr("数据位"),
            Self::Parity => tr("校验"),
            Self::Stops => tr("停止位"),
            Self::Flow => tr("流控"),
        }
    }

    fn description(self) -> Option<&'static str> {
        Some(match self {
            Self::Language => tr("界面与设置使用的语言。"),
            Self::Restore => {
                tr("仅重连关闭窗口时仍打开的普通标签。临时标签和手动分离的标签不会重连。")
            }
            Self::History => tr("每个新会话保留的回滚内容上限，单位 MiB。"),
            Self::Ime => tr("候选窗跟随终端光标，或固定在左下角。"),
            Self::Skin => tr("作用于设置、菜单、命令面板与标签栏。"),
            Self::Fonts => "",
            Self::Size => tr("终端字体的像素大小。"),
            Self::DefaultProfile => tr("+ 按钮与命令面板使用。"),
            Self::Port => tr("新建串口终端时预填的端口。"),
            Self::Baud | Self::Mode | Self::Bits | Self::Parity | Self::Stops | Self::Flow => "",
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
            Self::Restore => "restore",
            Self::History => "history",
            Self::Ime => "ime",
            Self::Skin => "skin",
            Self::Fonts => "fonts",
            Self::Size => "size",
            Self::DefaultProfile => "default-profile",
            Self::Port => "port",
            Self::Baud => "baud",
            Self::Mode => "mode",
            Self::Bits => "bits",
            Self::Parity => "parity",
            Self::Stops => "stops",
            Self::Flow => "flow",
        }
    }
}

pub enum Event {
    None,
    Apply(Settings),
    Close,
}

pub struct Page {
    panel: Panel,
    draft: Settings,
    defaults: Settings,
    query: String,
    picker: Option<FontPicker>,
}

impl Page {
    pub fn new(settings: &Settings) -> Self {
        Self {
            panel: Panel::General,
            draft: settings.clone(),
            defaults: Settings::default(),
            query: String::new(),
            picker: None,
        }
    }

    /// External changes must not reset navigation, search, or a pending font edit.
    pub fn sync(&mut self, settings: &Settings) {
        self.draft.clone_from(settings);
    }

    fn changed(&self, setting: Setting) -> bool {
        let (d, s) = (&self.draft, &self.defaults);
        match setting {
            Setting::Language => d.language != s.language,
            Setting::Restore => d.restore != s.restore,
            Setting::History => d.history_mib != s.history_mib,
            Setting::Ime => d.ime != s.ime,
            Setting::Skin => d.skin != s.skin,
            Setting::Fonts => d.fonts != s.fonts,
            Setting::Size => d.size != s.size,
            Setting::DefaultProfile => d.default_profile != s.default_profile,
            Setting::Port => d.serial.port != s.serial.port,
            Setting::Baud => d.serial.baud != s.serial.baud,
            Setting::Mode => d.serial.mode != s.serial.mode,
            Setting::Bits => d.serial.bits != s.serial.bits,
            Setting::Parity => d.serial.parity != s.serial.parity,
            Setting::Stops => d.serial.stops != s.serial.stops,
            Setting::Flow => d.serial.flow != s.serial.flow,
        }
    }

    fn reset(&mut self, setting: Setting) {
        let s = &self.defaults;
        let d = &mut self.draft;
        match setting {
            Setting::Language => d.language = s.language,
            Setting::Restore => d.restore = s.restore,
            Setting::History => d.history_mib = s.history_mib,
            Setting::Ime => d.ime = s.ime,
            Setting::Skin => d.skin = s.skin,
            Setting::Fonts => d.fonts.clone_from(&s.fonts),
            Setting::Size => d.size = s.size,
            Setting::DefaultProfile => d.default_profile.clone_from(&s.default_profile),
            Setting::Port => d.serial.port.clone_from(&s.serial.port),
            Setting::Baud => d.serial.baud = s.serial.baud,
            Setting::Mode => d.serial.mode = s.serial.mode,
            Setting::Bits => d.serial.bits = s.serial.bits,
            Setting::Parity => d.serial.parity = s.serial.parity,
            Setting::Stops => d.serial.stops = s.serial.stops,
            Setting::Flow => d.serial.flow = s.serial.flow,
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
                ui.text_input(&mut self.query)
                    .icon(Icon::Search)
                    .placeholder(tr("搜索设置"))
                    .clearable()
                    .w_fill();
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

    fn group(ui: &mut Ui<'_>, t: &Tokens, title: &str, rows: impl FnOnce(&mut Ui<'_>)) {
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
                            ui.tooltip(&hit, tr("恢复默认"));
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
            Setting::Language => {
                // Always expose both languages in their own script, even if
                // the current interface language is unfamiliar.
                let theme = Theme {
                    muted: t.inset,
                    surface: t.btn_solid,
                    ..ui.theme()
                };
                ui.with_theme(theme, |ui| {
                    ui.segmented(&mut d.language)
                        .aria_label(setting.label())
                        .children(|group| {
                            for lang in Lang::ALL {
                                group.item(lang, lang.label());
                            }
                        })
                })
            }
            Setting::Restore => kit::switch(ui, t, &mut d.restore, key),
            Setting::History => kit::stepper(ui, t, &mut d.history_mib, 0..=64, key),
            Setting::Ime => ui
                .select(
                    &mut d.ime,
                    &[
                        (ImeMode::Auto, tr("自动识别")),
                        (ImeMode::Pinned, tr("固定在左下角")),
                        (ImeMode::Native, tr("跟随原生光标")),
                    ],
                )
                .w(width)
                .changed(),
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
                    tr("配置…"),
                    ButtonKind::Link,
                    SETTINGS_BUTTON_W,
                    None,
                    false,
                ) {
                    self.picker = Some(FontPicker::new(ui, d.font_list()));
                }
                false
            }
            Setting::Size => kit::stepper(ui, t, &mut d.size, 8..=36, key),
            Setting::DefaultProfile => {
                let mut options = Vec::with_capacity(local.len().max(1));
                options.push(("", tr("系统 cmd")));
                options.extend(
                    local
                        .iter()
                        .skip(1)
                        .map(|p| (p.name.as_str(), p.name.as_str())),
                );
                let mut selected = d.default_profile.as_str();
                let changed = ui
                    .combobox(&mut selected, &options)
                    .placeholder(tr("请重新选择配置"))
                    .w(width)
                    .changed();
                if changed {
                    d.default_profile = selected.to_owned();
                }
                changed
            }
            Setting::Port => ui
                .text_input(&mut d.serial.port)
                .placeholder("COM1")
                .w(width)
                .changed(),
            Setting::Baud => ui
                .number_input(&mut d.serial.baud, 1..=u32::MAX)
                .no_steppers()
                .w(width)
                .changed(),
            Setting::Mode => ui
                .select(
                    &mut d.serial.mode,
                    &[
                        (Mode::Terminal, "Terminal"),
                        (Mode::Log, tr("Log · 安全日志")),
                        (Mode::At, tr("AT · 指令")),
                    ],
                )
                .w(width)
                .changed(),
            Setting::Bits => ui
                .select(
                    &mut d.serial.bits,
                    &[(5, "5"), (6, "6"), (7, "7"), (8, "8")],
                )
                .w(width)
                .changed(),
            Setting::Parity => ui
                .select(
                    &mut d.serial.parity,
                    &[
                        (Parity::None, tr("无")),
                        (Parity::Odd, tr("奇")),
                        (Parity::Even, tr("偶")),
                    ],
                )
                .w(width)
                .changed(),
            Setting::Stops => ui
                .select(&mut d.serial.stops, &[(1, "1"), (2, "2")])
                .w(width)
                .changed(),
            Setting::Flow => ui
                .select(
                    &mut d.serial.flow,
                    &[
                        (Flow::None, tr("无")),
                        (Flow::Hardware, "RTS / CTS"),
                        (Flow::Software, "XON / XOFF"),
                    ],
                )
                .w(width)
                .changed(),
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
        let (_, hit) =
            kit::interactive(ui, Style::row().size(ABOUT_BUTTON_W, CTRL_H), |ui, over| {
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
        let about = tr("关于");
        let description = tr("基于 ReConsole 的原生终端工作区");
        let show_about = general
            || [
                about,
                description,
                "TerraTerm",
                crate::VERSION,
                tr("版本"),
                "TerraTerm GitHub",
                env!("CARGO_PKG_LICENSE"),
                tr("许可"),
            ]
            .into_iter()
            .any(matches);
        if show_about {
            ui.column().w_fill().gap(12.).children(|ui| {
                kit::group_title(ui, about, t.muted);
                ui.row()
                    .w_fill()
                    .items_start()
                    .gap(16.)
                    .pb(10.)
                    .children(|ui| {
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

        let updates = tr("更新");
        let automatic = tr("自动检查更新");
        let manual = tr("手动检查");
        let check = tr("检查更新");
        let all = general || matches(updates) || matches(tr("暂未开放"));
        let startup = tr("启动时检查是否有新版本。");
        let now = tr("立即检查是否有新版本。");
        let show_auto = all || matches(automatic) || matches(tr("自动更新")) || matches(startup);
        let show_manual = all || matches(manual) || matches(check) || matches(now);
        if show_auto || show_manual {
            ui.column().w_fill().gap(8.).children(|ui| {
                ui.row().items_center().gap(8.).pb(4.).children(|ui| {
                    kit::group_title(ui, updates, t.muted);
                    ui.text(tr("暂未开放"))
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
            let mut rows = group
                .iter()
                .copied()
                .filter(|row| {
                    all || row.group().to_lowercase().contains(query) || row.matches(query)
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
        if searching && !found {
            ui.text(tr("未找到匹配的设置"))
                .text_size(FS_BODY)
                .text_color(t.muted);
        }
        edited
    }

    fn profiles(&mut self, ui: &mut Ui<'_>, t: &Tokens) -> bool {
        let mut remove = None;
        Self::group(ui, t, tr("自定义配置"), |ui| {
            if self.draft.profiles.is_empty() {
                Self::note(
                    ui,
                    t,
                    tr("尚无自定义配置，在命令面板中选择“自定义 Shell…”创建。"),
                );
            }
            for (index, profile) in self.draft.profiles.iter().enumerate() {
                if index > 0 {
                    kit::hairline(ui, t);
                }
                ui.row()
                    .w_fill()
                    .px(SETTINGS_INSET)
                    .py(10.)
                    .gap(14.)
                    .items_center()
                    .children(|ui| {
                        ui.column().w_fill().gap(3.).children(|ui| {
                            ui.text(&profile.name)
                                .w_fill()
                                .text_size(FS_BODY)
                                .text_color(t.text);
                            let command = profile.command.join(" ");
                            let label = ui
                                .text(&command)
                                .font(CHROME_MONO)
                                .text_size(FS_LABEL)
                                .w_fill()
                                .truncate()
                                .text_color(t.muted)
                                .response();
                            ui.tooltip(&label, &command);
                        });
                        if kit::square_button(ui, t, Icon::Trash, 28., tr("移除"), false) {
                            remove = Some(index);
                        }
                    });
            }
        });
        if let Some(index) = remove {
            let removed = self.draft.profiles.remove(index);
            if removed.name == self.draft.default_profile {
                self.draft.default_profile.clear();
            }
        }
        remove.is_some()
    }

    fn note(ui: &mut Ui<'_>, t: &Tokens, text: &str) {
        ui.column().w_fill().p(SETTINGS_INSET).children(|ui| {
            ui.text(text)
                .w_fill()
                .text_size(FS_CTRL)
                .text_color(t.muted);
        });
    }

    fn detail(ui: &mut Ui<'_>, t: &Tokens, index: usize, name: &str, value: &str) {
        if index > 0 {
            kit::hairline(ui, t);
        }
        ui.row()
            .w_fill()
            .min_h(SETTINGS_ROW)
            .px(SETTINGS_INSET)
            .py(9.)
            .gap(16.)
            .items_center()
            .children(|ui| {
                ui.text(name).w_fill().text_size(FS_BODY).text_color(t.text);
                ui.text(value).text_size(FS_CTRL).text_color(t.muted);
            });
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        skin: Skin,
        local: &[Profile],
        hosts: &[String],
        ports: &[String],
    ) -> Event {
        let t = skin.tokens();
        let mut changed = false;
        let language = self.draft.language;
        ui.row().fill().bg(t.page).children(|ui| {
            self.nav(ui, &t);
            ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
            let panel = self.panel;
            let query = self.query.trim().to_lowercase();
            let searching = !query.is_empty();
            ui.column().fill().children(|ui| {
                ui.row()
                    .w_fill()
                    .h(SETTINGS_HEADER)
                    .px(SETTINGS_PAD)
                    .items_center()
                    .children(|ui| {
                        ui.text(if searching {
                            tr("搜索结果")
                        } else {
                            panel.label()
                        })
                        .text_size(FS_XL)
                        .font_weight(WEIGHT_TITLE)
                        .text_color(t.text);
                    });
                ui.key((panel, searching), |ui| {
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
                                    Panel::Profile => changed |= self.profiles(ui, &t),
                                    Panel::Ssh => Self::group(ui, &t, tr("主机"), |ui| {
                                        if hosts.is_empty() {
                                            Self::note(
                                                ui,
                                                &t,
                                                tr("~/.ssh/config 中没有 Host 条目。"),
                                            );
                                        }
                                        for (i, host) in hosts.iter().enumerate() {
                                            Self::detail(ui, &t, i, host, "~/.ssh/config");
                                        }
                                    }),
                                    Panel::Serial if !ports.is_empty() => {
                                        ui.text(
                                            tr("已检测到：{}").replace("{}", &ports.join(", ")),
                                        )
                                        .w_fill()
                                        .text_size(FS_CTRL)
                                        .text_color(t.muted);
                                    }
                                    _ => {}
                                }
                            });
                    });
                });
            });
        });
        if language != self.draft.language {
            // A query in the previous language may no longer match.
            self.query.clear();
            self.panel = Panel::General;
        }
        if let Some(picker) = &mut self.picker {
            match picker.ui(ui, skin, self.draft.size as f32) {
                Outcome::None => {}
                Outcome::Cancel => self.picker = None,
                Outcome::Apply(chain) => {
                    self.draft.fonts = chain.join(", ");
                    self.picker = None;
                    changed = true;
                }
            }
        } else if ui.key_pressed(Key::Escape) {
            // Unlike take_key, this leaves Escape with an open select or combobox.
            return Event::Close;
        }
        if changed {
            Event::Apply(self.draft.clone())
        } else {
            Event::None
        }
    }
}
