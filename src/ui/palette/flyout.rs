// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm new-tab flyout (`.profile-menu`): the LOCAL / SSH / SERIAL columns.
use super::{Action, Page};
use crate::{
    i18n::tr,
    profiles::{self, Profile},
    ui::{
        kit::{self, CLEAR},
        pane::render::CHROME_MONO,
        theme::{FS_BODY, FS_CAPTION, Skin, Tokens},
    },
};
use cpui::{IconName as Icon, Key, Place, Rect, Response, Sizing, Style, Ui};

#[derive(Default)]
pub struct Flyout {
    pub open: bool,
    /// The ▾ button's rectangle, kept for the next frame's placement.
    pub anchor: Rect,
}

#[track_caller]
fn item(
    ui: &mut Ui<'_>,
    t: &Tokens,
    icon: Icon,
    label: &str,
    detail: &str,
    subline: Option<&str>,
) -> Response {
    let (_, hit) = kit::interactive_keyed(ui, label, Style::row().w_fill(), |ui, over| {
        ui.row()
            .absolute()
            .inset(0.)
            .bg(if over { t.chrome_hover } else { CLEAR })
            .children(|_| {});
        ui.row()
            .w_fill()
            .items_center()
            .gap(8.)
            .px(12.)
            .py(6.)
            .children(|ui| {
                ui.icon(icon)
                    .size(16.)
                    .text_color(if over { t.text } else { t.chrome_text });
                ui.column().fill().gap(0.).children(|ui| {
                    ui.text(label)
                        .font(CHROME_MONO)
                        .text_size(FS_BODY)
                        .truncate()
                        .text_color(if over { t.text } else { t.chrome_text });
                    if let Some(subline) = subline {
                        ui.text(subline)
                            .text_size(FS_CAPTION)
                            .truncate()
                            .text_color(t.chrome_muted);
                    }
                });
                if !detail.is_empty() {
                    ui.text(detail)
                        .font(CHROME_MONO)
                        .text_size(FS_CAPTION)
                        .w(Sizing::Percent(0.5))
                        .truncate()
                        .text_color(if over { t.chrome_text } else { t.chrome_muted });
                }
            });
    });
    hit
}

fn column(ui: &mut Ui<'_>, t: &Tokens, title: &str, rows: usize, body: impl FnOnce(&mut Ui<'_>)) {
    let height = (rows as f32 * 29. + 26.).min(360.);
    let width = ((ui.window_size().0 - 20.) / 3.).floor().min(248.);
    ui.column().w(width).children(|ui| {
        ui.column().px(12.).pt(4.).pb(2.).children(|ui| {
            kit::group_title(ui, title, t.chrome_muted);
        });
        ui.scroll().w_fill().h(height).pb(4.).children(body);
    });
}

impl Flyout {
    pub fn ui(
        &mut self,
        ui: &mut Ui<'_>,
        skin: Skin,
        local: &[Profile],
        hosts: &[String],
        ports: &[String],
    ) -> Option<Action> {
        if !self.open {
            return None;
        }
        let t = skin.tokens();
        let mut action = None;
        let mut dismiss = ui.take_key(Key::Escape);
        let (_, away) = ui.overlay(Place::Fill).children_with_response(|_| {});
        if away.clicked() {
            dismiss = true;
        }
        ui.overlay(Place::Below(self.anchor))
            .bg(t.tab_bar)
            .border(1., t.line)
            .rounded(t.radius_sm)
            .shadow(20., 8., t.shadow)
            .children(|ui| {
                ui.row().items_start().children(|ui| {
                    column(ui, &t, tr("本地"), local.len() + 2, |ui| {
                        for p in local {
                            if item(ui, &t, Icon::Terminal, &p.name, "", None).clicked() {
                                action = Some(Action::Start(p.clone()));
                            }
                        }
                        if item(ui, &t, Icon::Terminal, tr("新建临时终端"), "", None).clicked()
                        {
                            action = Some(Action::Temporary);
                        }
                        if item(ui, &t, Icon::Plus, tr("自定义 Shell…"), "", None).clicked() {
                            action = Some(Action::Show(Page::Custom));
                        }
                    });
                    ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
                    column(ui, &t, "SSH", hosts.len() + 1, |ui| {
                        for host in hosts {
                            let Ok(profile) = profiles::ssh(host) else {
                                continue;
                            };
                            if item(ui, &t, Icon::Globe, host, "~/.ssh/config", None).clicked() {
                                action = Some(Action::Start(profile));
                            }
                        }
                        if item(ui, &t, Icon::Plus, tr("临时连接…"), "user@host:port", None)
                            .clicked()
                        {
                            action = Some(Action::Show(Page::Temporary));
                        }
                    });
                    ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
                    column(ui, &t, tr("串口"), ports.len().max(1), |ui| {
                        if ports.is_empty() {
                            ui.column().px(12.).py(6.).children(|ui| {
                                ui.text(tr("未检测到串口"))
                                    .font(CHROME_MONO)
                                    .text_size(FS_BODY)
                                    .text_color(t.chrome_muted);
                            });
                        }
                        for port in ports {
                            if item(ui, &t, Icon::Usb, port, "", None).clicked() {
                                action = Some(Action::Show(Page::Serial));
                            }
                        }
                    });
                });
            });
        if dismiss {
            self.open = false;
            return None;
        }
        if action.is_some() {
            self.open = false;
        }
        action
    }
}
