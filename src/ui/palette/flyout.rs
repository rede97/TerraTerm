// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm new-tab flyout (`.profile-menu`): the LOCAL / SSH / SERIAL columns.
use super::{Action, Page};
use crate::{
    i18n::tr,
    profiles::{self, Profile},
    recent::Entry,
    ui::{
        kit::{self, CLEAR},
        pane::render::CHROME_MONO,
        theme::{FS_BODY, FS_CAPTION, Skin, Tokens},
    },
};
use cpui::{Align, IconName as Icon, Key, Place, Rect, Response, Side, Sizing, Style, Ui};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Flyout {
    pub open: bool,
    /// The ▾ button's rectangle, kept for the next frame's placement.
    pub anchor: Rect,
    pub folders: Vec<Entry>,
    // A newly picked folder opens directly at the toolbar. A recent folder
    // opens its profile submenu next to that row instead.
    folder: Option<(PathBuf, Option<Rect>)>,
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
    pub fn show(&mut self, folder: Option<PathBuf>) {
        self.open = true;
        self.folder = folder.map(|dir| (dir, None));
    }

    fn folders(&mut self, ui: &mut Ui<'_>, t: &Tokens, local: &[Profile]) -> Option<Action> {
        if self.folders.is_empty() {
            return None;
        }
        ui.column().px(12.).pt(12.).pb(4.).children(|ui| {
            kit::group_title(ui, tr("Recent folders"), t.chrome_muted);
        });
        let mut action = None;
        for entry in &self.folders {
            ui.key(&entry.directory, |ui| {
                ui.row().w_fill().items_center().pr(6.).children(|ui| {
                    let hit = item(
                        ui,
                        t,
                        Icon::FolderOpen,
                        &entry.folder_name(),
                        "",
                        Some(&entry.profile),
                    );
                    ui.tooltip(&hit, entry.directory.display());
                    let (_, more) =
                        kit::interactive(ui, Style::row().size(30., 32.), |ui, over| {
                            ui.row()
                                .fill()
                                .center()
                                .rounded(t.radius_opt)
                                .bg(if over { t.chrome_hover } else { CLEAR })
                                .children(|ui| {
                                    ui.icon(Icon::ChevronRight).size(14.).text_color(if over {
                                        t.text
                                    } else {
                                        t.chrome_text
                                    });
                                });
                        });
                    ui.tooltip(&more, tr("Open with profile…"));
                    if hit.clicked()
                        && let Some(profile) = local.iter().find(|p| p.name == entry.profile)
                    {
                        action = Some(in_folder(profile, &entry.directory));
                    } else if more.clicked() || hit.clicked() {
                        self.folder = Some((entry.directory.clone(), Some(more.rect())));
                        ui.request_repaint();
                    }
                });
            });
        }
        action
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
        if away.clicked() || escape {
            let nested = self.folder.take().is_some_and(|(_, row)| row.is_some());
            if !escape || !nested {
                self.open = false;
                return None;
            }
        }
        if !matches!(self.folder, Some((_, None))) {
            ui.overlay(Place::Below(self.anchor))
                .bg(t.tab_bar)
                .border(1., t.line)
                .rounded(t.radius_sm)
                .shadow(20., 8., t.shadow)
                .children(|ui| {
                    ui.row().items_start().children(|ui| {
                        column(
                            ui,
                            &t,
                            tr("Local"),
                            local.len() + 3 + self.folders.len() * 2,
                            |ui| {
                                if item(ui, &t, Icon::FolderOpen, tr("Open folder…"), "", None)
                                    .clicked()
                                {
                                    action = Some(Action::OpenFolder);
                                }
                                for p in local {
                                    if item(ui, &t, Icon::Terminal, &p.name, "", None).clicked() {
                                        action = Some(Action::Start(p.clone()));
                                    }
                                }
                                if item(
                                    ui,
                                    &t,
                                    Icon::Terminal,
                                    tr("New temporary terminal"),
                                    "",
                                    None,
                                )
                                .clicked()
                                {
                                    action = Some(Action::Temporary);
                                }
                                if item(ui, &t, Icon::Plus, tr("New profile…"), "", None).clicked()
                                {
                                    action = Some(Action::NewProfile);
                                }
                                if action.is_none() {
                                    action = self.folders(ui, &t, local);
                                }
                            },
                        );
                        ui.column().w(1.).h_fill().bg(t.line).children(|_| {});
                        column(ui, &t, "SSH", hosts.len() + 1, |ui| {
                            for host in hosts {
                                let Ok(profile) = profiles::ssh(host) else {
                                    continue;
                                };
                                if item(ui, &t, Icon::Globe, host, "~/.ssh/config", None).clicked()
                                {
                                    action = Some(Action::Start(profile));
                                }
                            }
                            if item(
                                ui,
                                &t,
                                Icon::Plus,
                                tr("Quick connect…"),
                                "user@host:port",
                                None,
                            )
                            .clicked()
                            {
                                action = Some(Action::Show(Page::Temporary));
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
                                if item(ui, &t, Icon::Usb, port, "", None).clicked() {
                                    action = Some(Action::Show(Page::Serial));
                                }
                            }
                        });
                    });
                });
        }
        if let Some((folder, anchor)) = &self.folder {
            let place = match anchor {
                Some(row) => Place::Anchored {
                    anchor: *row,
                    side: Side::Right,
                    align: Align::Start,
                },
                None => Place::Below(self.anchor),
            };
            let height = ((local.len().max(1) as f32) * (ui.theme().row_height + 3.) + 6.)
                .min(ui.window_size().1 - 158.)
                .min(360.);
            ui.overlay(place)
                .w(294.)
                .bg(t.tab_bar)
                .border(1., t.line_strong)
                .rounded(t.radius_sm)
                .shadow(20., 8., t.shadow)
                .children(|ui| {
                    ui.column().w_fill().px(12.).py(10.).gap(4.).children(|ui| {
                        kit::group_title(ui, tr("Open with profile"), t.chrome_muted);
                        let label = ui
                            .text(folder.display())
                            .w_fill()
                            .truncate()
                            .text_size(FS_BODY)
                            .text_color(t.text)
                            .response();
                        ui.tooltip(&label, folder.display());
                    });
                    kit::hairline(ui, &t);
                    ui.scroll().w_fill().h(height).py(3.).children(|ui| {
                        if local.is_empty() {
                            ui.text(tr("Loading profiles…"))
                                .text_size(FS_BODY)
                                .text_color(t.muted);
                        }
                        for profile in local {
                            if item(ui, &t, Icon::Terminal, &profile.name, "", None).clicked() {
                                action = Some(in_folder(profile, folder));
                            }
                        }
                    });
                    if anchor.is_some() {
                        kit::hairline(ui, &t);
                        if item(
                            ui,
                            &t,
                            Icon::Close,
                            tr("Remove from recent folders"),
                            "",
                            None,
                        )
                        .clicked()
                        {
                            action = Some(Action::ForgetFolder(folder.clone()));
                        }
                    }
                });
        }
        if action.is_some() {
            self.open = false;
            self.folder = None;
        }
        action
    }
}

fn in_folder(profile: &Profile, directory: &Path) -> Action {
    let mut launch = profile.clone();
    launch.cwd = Some(directory.into());
    Action::Start(launch)
}
