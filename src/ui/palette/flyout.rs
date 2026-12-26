// SPDX-License-Identifier: GPL-3.0-or-later
//! Mouse-oriented launcher for terminals hosted by the local ReConsole runtime.
use super::{Action, Page};
use crate::{
    i18n::tr,
    profiles::{self, Profile},
    ui::{
        kit::{self, CLEAR},
        pane::render::CHROME_MONO,
        theme::{BAR_H, COMPACT_W, FS_BODY, FS_CAPTION, Tokens},
    },
};
use cpui::{Align, IconName as Icon, Key, Place, Rect, Response, Side, Sizing, Style, Ui};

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
                    .w(if detail.is_empty() {
                        Sizing::FILL
                    } else {
                        Sizing::Fit
                    })
                    .truncate()
                    .text_color(if over { t.text } else { t.chrome_text });
                if !detail.is_empty() {
                    ui.text(detail)
                        .font(CHROME_MONO)
                        .text_size(FS_CAPTION)
                        .w_fill()
                        .text_align(Align::End)
                        .truncate()
                        .text_color(if over { t.chrome_text } else { t.chrome_muted });
                }
            });
    });
    if !detail.is_empty() {
        ui.tooltip(&hit, format_args!("{label}\n{detail}"));
    }
    hit
}

fn column(
    ui: &mut Ui<'_>,
    t: &Tokens,
    title: &str,
    hint: &str,
    width: f32,
    rows: usize,
    body: impl FnOnce(&mut Ui<'_>),
) {
    let height = (rows as f32 * (ui.theme().row_height + 1.) + 26.)
        .min(360.)
        .min(ui.window_size().1 - 90.);
    ui.column().w(width).children(|ui| {
        ui.row()
            .w_fill()
            .items_center()
            .px(12.)
            .pt(10.)
            .pb(4.)
            .children(|ui| {
                kit::group_title(ui, title, t.chrome_muted);
                if !hint.is_empty() {
                    let ink = if ui.input().shift {
                        t.accent
                    } else {
                        t.chrome_text
                    };
                    ui.text(hint)
                        .w_fill()
                        .truncate()
                        .text_align(Align::End)
                        .text_size(FS_CAPTION)
                        .text_color(ink);
                }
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
        settings: &crate::settings::Settings,
        local: &[Profile],
        hosts: &[profiles::SshHost],
        ports: &[String],
    ) -> Option<Action> {
        if !self.open {
            return None;
        }
        let t = settings.skin.tokens();
        let local = settings.disabled.shells(local);
        let hosts = settings.disabled.hosts(hosts);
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
        let width = ((ui.window_size().0 - 20.) / 3.).floor().min(296.);
        let embedded = ui.input().shift;
        ui.overlay(Place::Anchored {
            anchor: self.anchor,
            side: Side::Bottom,
            align: Align::Center,
        })
        .bg(t.tab_bar)
        .border(1., t.line)
        .rounded(t.radius_sm)
        .shadow(20., 8., t.shadow)
        .children(|ui| {
            ui.row().items_start().children(|ui| {
                column(
                    ui,
                    &t,
                    tr("Local Shell"),
                    "",
                    width,
                    local.clone().count() + 2,
                    |ui| {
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
                    },
                );
                ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
                let (title, hint) = if embedded {
                    ("russh", tr("Temporary · forwarding"))
                } else {
                    (tr("Local OpenSSH"), "Shift · russh")
                };
                column(
                    ui,
                    &t,
                    title,
                    hint,
                    width,
                    hosts.clone().count() + 2,
                    |ui| {
                        for (index, host) in hosts {
                            ui.key(index, |ui| {
                                if item(ui, &t, Icon::Globe, &host.spec.alias, &host.endpoint)
                                    .clicked()
                                {
                                    action = Some(Action::StartSsh(index));
                                }
                            });
                        }
                        if item(ui, &t, Icon::ArrowUpRight, tr("Connect by address…"), "").clicked()
                        {
                            action = Some(Action::Show(Page::QuickSsh));
                        }
                        if item(ui, &t, Icon::Plus, tr("New SSH host…"), "ssh.json").clicked() {
                            action = Some(Action::NewSsh);
                        }
                    },
                );
                ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
                column(
                    ui,
                    &t,
                    tr("Local Serial"),
                    settings.serial_profile.name(),
                    width,
                    ports.len() + 1,
                    |ui| {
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
                                action = Some(Action::SerialPort(port.clone()));
                            }
                        }
                        if item(ui, &t, Icon::Plus, tr("Configure port…"), "").clicked() {
                            action = Some(Action::Show(Page::Serial));
                        }
                    },
                );
            });
        });
        if action.is_some() {
            self.open = false;
        }
        action
    }
}
