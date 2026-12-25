// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm new-tab flyout (`.profile-menu`): the LOCAL / SSH / SERIAL columns.
use super::{Action, Page};
use crate::{
    i18n::tr,
    profiles::{self, Profile},
    ui::{
        kit::{self, CLEAR},
        pane::render::CHROME_MONO,
        theme::{BAR_H, COMPACT_W, FS_BODY, FS_CAPTION, Skin, Tokens},
    },
};
use cpui::{IconName as Icon, Key, Place, Rect, Response, Sizing, Style, Ui};

#[derive(Default)]
pub struct Flyout {
    pub open: bool,
    /// The ▾ button's rectangle, kept for the next frame's placement.
    pub anchor: Rect,
    pub recent_anchor: Rect,
}

#[track_caller]
fn item(ui: &mut Ui<'_>, t: &Tokens, icon: Icon, label: &str, detail: &str) -> Response {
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
                ui.text(label)
                    .font(CHROME_MONO)
                    .text_size(FS_BODY)
                    .w_fill()
                    .truncate()
                    .text_color(if over { t.text } else { t.chrome_text });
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
    let height = (rows as f32 * (ui.theme().row_height + 1.) + 26.)
        .min(360.)
        .min(ui.window_size().1 - 90.);
    let width = ((ui.window_size().0 - 20.) / 3.).floor().min(248.);
    ui.column().w(width).children(|ui| {
        ui.column().px(12.).pt(10.).pb(4.).children(|ui| {
            kit::group_title(ui, title, t.chrome_muted);
        });
        ui.scroll().w_fill().h(height).pb(4.).children(body);
    });
}

impl Flyout {
    pub fn toolbar_action(&self, ui: &Ui<'_>) -> Option<Action> {
        let (x, y) = ui.pointer()?;
        if self.recent_anchor.contains(x, y) {
            Some(Action::Show(Page::Recent))
        } else if Rect::new(0., 0., COMPACT_W, BAR_H).contains(x, y) {
            Some(Action::Show(Page::Sessions))
        } else if !self.open && self.anchor.contains(x, y) {
            Some(Action::Flyout)
        } else {
            None
        }
    }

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
        let escape = ui.take_key(Key::Escape);
        let (_, away) = ui.overlay(Place::Fill).children_with_response(|_| {});
        if escape || away.clicked() {
            let action = if escape {
                None
            } else {
                self.toolbar_action(ui)
            };
            self.open = false;
            return action;
        }
        ui.overlay(Place::Below(self.anchor))
            .bg(t.tab_bar)
            .border(1., t.line)
            .rounded(t.radius_sm)
            .shadow(20., 8., t.shadow)
            .children(|ui| {
                ui.row().items_start().children(|ui| {
                    column(ui, &t, tr("Local"), local.len() + 2, |ui| {
                        if item(ui, &t, Icon::FolderOpen, tr("Open folder…"), "").clicked() {
                            action = Some(Action::OpenFolder(None));
                        }
                        for p in local {
                            ui.key(&p.name, |ui| {
                                ui.row().w_fill().pr(6.).items_center().children(|ui| {
                                    if item(ui, &t, Icon::Terminal, &p.name, "").clicked() {
                                        action = Some(Action::Start(p.clone()));
                                    }
                                    if kit::chrome_button(
                                        ui,
                                        &t,
                                        Icon::FolderOpen,
                                        tr("Choose a folder for this shell"),
                                        "",
                                    ) {
                                        action = Some(Action::OpenFolder(Some(p.clone())));
                                    }
                                });
                            });
                        }
                        if item(ui, &t, Icon::Plus, tr("New profile…"), "").clicked() {
                            action = Some(Action::NewProfile);
                        }
                    });
                    ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
                    column(ui, &t, "SSH", hosts.len() + 1, |ui| {
                        for host in hosts {
                            let Ok(profile) = profiles::ssh(host) else {
                                continue;
                            };
                            if item(ui, &t, Icon::Globe, host, "~/.ssh/config").clicked() {
                                action = Some(Action::StartSsh(profile));
                            }
                        }
                        if item(ui, &t, Icon::Plus, tr("Quick connect…"), "user@host:port")
                            .clicked()
                        {
                            action = Some(Action::Show(Page::QuickSsh));
                        }
                    });
                    ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
                    column(ui, &t, tr("Serial"), ports.len().max(1), |ui| {
                        if ports.is_empty() {
                            ui.column().px(12.).py(6.).children(|ui| {
                                ui.text(tr("No serial ports found"))
                                    .font(CHROME_MONO)
                                    .text_size(FS_BODY)
                                    .text_color(t.chrome_muted);
                            });
                        }
                        for port in ports {
                            if item(ui, &t, Icon::Usb, port, "").clicked() {
                                action = Some(Action::Show(Page::Serial));
                            }
                        }
                    });
                });
            });
        if action.is_some() {
            self.open = false;
        }
        action
    }
}
