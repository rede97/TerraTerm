// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::remote::pins::Source;
use cpui::Key;
use std::path::Path;

pub(super) struct Form {
    pub(super) original: Option<Pin>,
    selected: Option<Source>,
    filter: String,
    cursor: usize,
    service: String,
    compression: Compression,
    error: Option<String>,
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, body: impl FnOnce(&mut Ui<'_>)) {
    kit::field(ui, t, label, 92., FS_LABEL, |ui| kit::editors(ui, body));
}

fn compression(ui: &mut Ui<'_>, t: &Tokens, mode: &mut Compression) {
    let title = tr("Compression");
    field(ui, t, title, |ui| {
        kit::segmented(ui, t, mode, title, true, |group| {
            group.item(Compression::Auto, tr("Auto"));
            group.item(Compression::Off, tr("Off"));
            group.item(Compression::On, tr("On"));
        });
    });
    note(
        ui,
        t,
        tr(
            "Auto avoids double compression. On requires Zstd for terminals. Both can compress large history pages, session lists and read-only views.",
        ),
        false,
    );
}

impl Form {
    pub fn new(instance: &str) -> Self {
        Self {
            original: None,
            selected: None,
            filter: String::new(),
            cursor: 0,
            service: instance.into(),
            compression: Compression::Auto,
            error: None,
        }
    }

    pub fn edit(pin: &Pin) -> Self {
        Self {
            original: Some(pin.clone()),
            selected: Some(pin.source.clone()),
            compression: pin.compression,
            ..Self::new(&pin.service)
        }
    }

    fn choose_host(&mut self, ui: &mut Ui<'_>, t: &Tokens, settings: &Settings, catalog: &Catalog) {
        let choices = settings.disabled.hosts(&catalog.hosts);
        if self.selected.is_none() && choices.clone().next().is_none() {
            note(
                ui,
                t,
                tr("Save a host in Settings → SSH or ~/.ssh/config first."),
                false,
            );
            return;
        }
        let placeholder = tr("Choose a saved host");
        let trigger = kit::editors(ui, |ui| {
            ui.stack().w_fill().children(|ui| {
                let label = self
                    .selected
                    .as_ref()
                    .map_or(placeholder, |s| s.alias.as_str());
                let hit = ui.button("").ghost().w_fill().aria_label(label).response();
                let border = if hit.focused() {
                    ui.theme().accent
                } else {
                    t.line_strong
                };
                ui.row()
                    .absolute()
                    .inset(0.)
                    .px(10.)
                    .gap(8.)
                    .items_center()
                    .rounded(t.radius_ctrl)
                    .bg(if hit.hovered() {
                        t.chrome_hover
                    } else {
                        t.inset
                    })
                    .border(1., border)
                    .children(|ui| {
                        if let Some(source) = &self.selected {
                            choice::host_line(
                                ui,
                                t,
                                &source.alias,
                                &source.endpoint,
                                source.imported,
                            );
                        } else {
                            ui.icon(Icon::Server).size(15.).text_color(t.muted);
                            ui.text(placeholder)
                                .text_size(FS_BODY)
                                .text_color(t.muted)
                                .w_fill();
                        }
                        ui.icon(Icon::ChevronDown).size(13.).text_color(t.muted);
                    });
                hit
            })
        });
        if let Some(source) = &self.selected {
            let file = if source.imported {
                "SSH config"
            } else {
                "ssh.json"
            };
            ui.tooltip(
                &trigger,
                format_args!("{} · {file}\n{}", source.alias, source.endpoint),
            );
        }
        if trigger.clicked() {
            self.filter.clear();
            self.cursor = self
                .selected
                .as_ref()
                .and_then(|s| s.resolve(settings, &catalog.hosts))
                .and_then(|selected| choices.clone().position(|(_, h)| std::ptr::eq(h, selected)))
                .unwrap_or(0);
        }
        let width = trigger.rect().w;
        let mut theme = ui.theme();
        theme.spacing = 4.;
        ui.with_theme(theme, |ui| {
            ui.popover(&trigger).w(width).children(|ui| {
                let keys = ui.input().preedit.is_empty();
                let down = keys && ui.take_key(Key::Down);
                let up = keys && ui.take_key(Key::Up);
                let enter = keys && ui.take_key(Key::Enter);
                let search = kit::editors(ui, |ui| {
                    ui.text_input(&mut self.filter)
                        .w_fill()
                        .autofocus()
                        .placeholder(tr("Search hosts…"))
                        .response()
                });
                if search.changed() {
                    self.cursor = 0;
                }
                let query = self.filter.trim().to_lowercase();
                let filtered = choices.filter(|(_, h)| {
                    query.is_empty()
                        || h.spec.alias.to_lowercase().contains(&query)
                        || h.endpoint.to_lowercase().contains(&query)
                });
                let count = filtered.clone().count();
                choice::advance(&mut self.cursor, count, up, down);
                if count == 0 {
                    note(ui, t, tr("No matches"), false);
                    return;
                }
                let height = ui.theme().row_height + 4.;
                let list_height = (height * count.min(6) as f32).min(ui.window_size().1 * 0.4);
                ui.scroll().w_fill().h(list_height).children(|ui| {
                    for (index, (id, h)) in filtered.enumerate() {
                        let picked = self.cursor == index;
                        let (_, hit) = ui.key(id, |ui| {
                            kit::interactive_keyed(
                                ui,
                                &h.spec.alias,
                                Style::row().w_fill().h(height),
                                |ui, over| {
                                    ui.row()
                                        .fill()
                                        .items_center()
                                        .px(8.)
                                        .gap(8.)
                                        .rounded(t.radius_ctrl)
                                        .bg(if over {
                                            t.hover
                                        } else if picked {
                                            t.selected
                                        } else {
                                            CLEAR
                                        })
                                        .children(|ui| {
                                            choice::host_line(
                                                ui,
                                                t,
                                                &h.spec.alias,
                                                &h.endpoint,
                                                h.imported,
                                            );
                                        });
                                },
                            )
                        });
                        let source = if h.imported { "SSH config" } else { "ssh.json" };
                        ui.tooltip(
                            &hit,
                            format_args!("{} · {source}\n{}", h.spec.alias, h.endpoint),
                        );
                        if picked && (trigger.clicked() || up || down || search.changed()) {
                            ui.scroll_into_view(&hit);
                        }
                        if hit.clicked() || (picked && enter) {
                            self.selected = Some(Source::from_host(h));
                            self.error = None;
                            ui.close_popover();
                            ui.request_repaint();
                        }
                    }
                });
            });
        });
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        settings: &Settings,
        catalog: &Catalog,
        path: &Path,
    ) -> Option<(Vec<Pin>, Option<remote::Target>)> {
        let mut saved = None;
        let editing = self.original.is_some();
        ui.dialog(DIALOG)
            .title(if editing {
                tr("Edit remote host")
            } else {
                tr("Add remote host")
            })
            .children(|ui| {
                ui.column().w_fill().gap(10.).children(|ui| {
                    self.choose_host(ui, t, settings, catalog);
                    field(ui, t, tr("Service name"), |ui| {
                        ui.text_input(&mut self.service).w_fill();
                    });
                    field(ui, t, tr("Client name"), |ui| {
                        let name = settings.device_name();
                        let line = ui
                            .text(name)
                            .font(CHROME_MONO)
                            .text_size(FS_LABEL)
                            .text_color(t.text)
                            .w_fill()
                            .truncate()
                            .response();
                        ui.tooltip(&line, name);
                    });
                    compression(ui, t, &mut self.compression);
                    ui.text(if editing {
                        tr("Saving does not connect to a new destination or move open terminals.")
                    } else {
                        tr("Built-in SSH · Verify the host key and sign in when prompted.")
                    })
                    .text_size(FS_CAPTION)
                    .text_color(t.muted)
                    .w_fill();
                    if let Some(err) = &self.error {
                        note(ui, t, err, true);
                    }
                });
                ui.row().w_fill().gap(6.).pt(12.).children(|ui| {
                    ui.spacer();
                    let service = self.service.trim();
                    let enabled = self.selected.as_ref().is_some_and(|source| {
                        if let Some(pin) = &self.original
                            && pin.matches_service(source, service)
                        {
                            return self.compression != pin.compression;
                        }
                        !service.is_empty() && source.resolve(settings, &catalog.hosts).is_some()
                    });
                    let cancel = ui.button(tr("Cancel")).ghost().clicked();
                    let accept = ui
                        .button(if editing {
                            tr("Save")
                        } else {
                            tr("Add and connect")
                        })
                        .primary()
                        .disabled(!enabled)
                        .clicked();
                    if cancel {
                        ui.close_dialog(DIALOG);
                    } else if accept && let Some(source) = &self.selected {
                        let pin = Pin {
                            source: source.clone(),
                            service: service.to_ascii_lowercase(),
                            compression: self.compression,
                        };
                        match pin.save(path, self.original.as_ref(), settings, &catalog.hosts) {
                            Ok(result) => {
                                saved = Some(result);
                                ui.close_dialog(DIALOG);
                            }
                            Err(e) => self.error = Some(e.to_string()),
                        }
                        ui.request_repaint();
                    }
                });
            });
        saved
    }
}
