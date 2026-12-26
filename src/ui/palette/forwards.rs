// SPDX-License-Identifier: GPL-3.0-or-later
//! Live russh listeners. Keep the input focused while navigating active rules.
use super::{Action, CHROME_MONO, FS_BODY, FS_LABEL, Icon, Key, Palette, Tokens, Ui, kit, tr};
use crate::ssh::{Connection, Direction, Forward};

#[derive(Default)]
pub(super) struct State {
    direction: Direction,
    armed: Option<Forward>,
    adding: bool,
}

impl State {
    pub fn cancel_remove(&mut self) -> bool {
        self.armed.take().is_some()
    }
}

// The listener is always local to the chosen end. Accept port:port as
// shorthand for forwarding to that end's loopback, or port:host:port.
fn parse(text: &str, kind: Direction) -> Result<Forward, String> {
    let invalid = || tr("Use listen-port:host:target-port or listen-port:target-port.").to_owned();
    let (listen, rest) = text.trim().split_once(':').ok_or_else(invalid)?;
    let (host, port) = rest.rsplit_once(':').unwrap_or(("127.0.0.1", rest));
    let host = if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        inner.parse::<std::net::Ipv6Addr>().map_err(|_| invalid())?;
        inner
    } else {
        host
    };
    let rule = Forward {
        kind,
        listen_host: "127.0.0.1".into(),
        listen_port: listen.parse().map_err(|_| invalid())?,
        target_host: host.into(),
        target_port: port.parse().map_err(|_| invalid())?,
    };
    rule.validate().map_err(|e| e.to_string())?;
    Ok(rule)
}

impl Palette {
    pub(super) fn forward_list(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        client: &Connection,
    ) -> Option<Action> {
        let ready = client.ready && !client.busy;
        let keys = ready && ui.input().preedit.is_empty() && ui.window_focused();
        let mut toggle = keys && ui.take_key(Key::Tab);
        let mut add = keys && ui.take_key(Key::Enter);
        let up = keys && ui.take_key(Key::Up);
        let down = keys && ui.take_key(Key::Down);
        let rules = &client.rules;
        let mut remove = keys && self.query.is_empty() && self.delete_pressed(ui);
        let state = &mut self.forwards;
        if ready && state.adding {
            state.adding = false;
            if client.error.is_none() {
                self.query.clear();
                self.selected = rules.len().saturating_sub(1);
            }
            self.focus_search = true;
        }
        self.selected = self.selected.min(rules.len().saturating_sub(1));
        if (up || down) && !rules.is_empty() {
            self.selected = if up {
                (self.selected + rules.len() - 1) % rules.len()
            } else {
                (self.selected + 1) % rules.len()
            };
            state.armed = None;
        }
        ui.row()
            .w_fill()
            .px(12.)
            .pt(10.)
            .items_center()
            .gap(8.)
            .children(|ui| {
                ui.icon(Icon::ArrowLeftRight).size(15.).text_color(t.muted);
                ui.text(tr("Port forwarding"))
                    .text_size(FS_BODY)
                    .text_color(t.text);
                ui.text(&client.endpoint)
                    .w_fill()
                    .truncate()
                    .text_align(cpui::Align::End)
                    .mono()
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
            });
        ui.row()
            .w_fill()
            .items_center()
            .gap(8.)
            .p(10.)
            .children(|ui| {
                let label = match state.direction {
                    Direction::Local => tr("Local (-L)"),
                    Direction::Remote => tr("Remote (-R)"),
                };
                toggle |= kit::button(
                    ui,
                    t,
                    label,
                    kit::ButtonKind::Ghost,
                    0.,
                    Some(Icon::ArrowLeftRight),
                    !ready,
                );
                if toggle {
                    state.direction = match state.direction {
                        Direction::Local => Direction::Remote,
                        Direction::Remote => Direction::Local,
                    };
                    self.focus_search = true;
                    self.error.clear();
                    state.armed = None;
                    ui.request_repaint();
                }
                let input = kit::editors(ui, |ui| {
                    ui.text_input(&mut self.query)
                        .w_fill()
                        .mono()
                        .placeholder("8080:127.0.0.1:80")
                        .autofocus()
                        .disabled(client.busy)
                        .response()
                });
                if std::mem::take(&mut self.focus_search) || up || down {
                    ui.focus(&input);
                }
                if input.changed() {
                    state.armed = None;
                    self.error.clear();
                }
                add |= kit::button(
                    ui,
                    t,
                    tr("Add"),
                    kit::ButtonKind::Primary,
                    0.,
                    Some(Icon::Plus),
                    !ready || self.query.is_empty(),
                );
            });
        let mut action = None;
        if add && !self.query.is_empty() {
            state.armed = None;
            match parse(&self.query, state.direction) {
                Err(e) => self.error = e,
                Ok(rule) if rules.iter().any(|r| r.conflicts(&rule)) => {
                    self.error = tr("This listening port is already assigned.").into()
                }
                Ok(rule) => {
                    self.error.clear();
                    state.adding = true;
                    action = Some(Action::Forward(self.target.clone(), rule, true));
                }
            }
        }
        let notice = if !client.ready {
            Some(tr("Connecting…"))
        } else if client.busy {
            Some(tr("Updating port forwarding…"))
        } else if !self.error.is_empty() {
            Some(self.error.as_str())
        } else {
            client.error.as_deref()
        };
        if let Some(text) = notice {
            ui.text(text)
                .w_fill()
                .mx(12.)
                .mb(8.)
                .text_size(FS_LABEL)
                .text_color(if ready { t.bad } else { t.muted });
        }
        kit::hairline(ui, t);
        if rules.is_empty() {
            ui.text(tr(
                "No active forwards. Enter a listener and a target above.",
            ))
            .w_fill()
            .mx(12.)
            .my(14.)
            .text_size(FS_LABEL)
            .text_color(t.muted);
        } else {
            let height = (rules.len() as f32 * 36. + 8.).min(ui.window_size().1 * 0.5);
            ui.scroll().w_fill().h(height).children(|ui| {
                for (i, rule) in rules.iter().enumerate() {
                    let armed = state.armed.as_ref() == Some(rule);
                    let selected = self.selected == i;
                    ui.key(i, |ui| {
                        ui.row().w_fill().items_center().pr(6.).children(|ui| {
                            let (_, row) = kit::interactive_keyed(
                                ui,
                                "forward",
                                cpui::Style::row().w_fill().mx(4.),
                                |ui, over| {
                                    ui.row()
                                        .w_fill()
                                        .h(36.)
                                        .px(10.)
                                        .gap(8.)
                                        .items_center()
                                        .rounded(t.radius_ctrl)
                                        .bg(if armed {
                                            t.close_confirm
                                        } else if selected {
                                            t.selected
                                        } else if over {
                                            t.hover
                                        } else {
                                            kit::CLEAR
                                        })
                                        .children(|ui| {
                                            ui.text(rule.flag()).mono().text_color(t.text);
                                            let spec = rule.spec();
                                            ui.text(&spec)
                                                .font(CHROME_MONO)
                                                .text_size(FS_BODY)
                                                .w_fill()
                                                .truncate()
                                                .text_color(t.text);
                                        });
                                },
                            );
                            if row.clicked() && !remove {
                                self.selected = i;
                                state.armed = None;
                                self.focus_search = true;
                            }
                            if selected && (up || down || self.focus_search) {
                                ui.scroll_into_view(&row);
                            }
                            if kit::square_button(ui, t, Icon::Trash, 26., tr("Remove"), !ready) {
                                self.selected = i;
                                remove = true;
                            }
                        })
                    });
                }
            });
        }
        if remove
            && action.is_none()
            && let Some(rule) = rules.get(self.selected)
        {
            if state.armed.as_ref() == Some(rule) {
                state.armed = None;
                self.error.clear();
                action = Some(Action::Forward(self.target.clone(), rule.clone(), false));
            } else {
                state.armed = Some(rule.clone());
            }
            self.focus_search = true;
            ui.request_repaint();
        }
        kit::hairline(ui, t);
        ui.row()
            .w_fill()
            .items_center()
            .px(12.)
            .py(8.)
            .gap(7.)
            .children(|ui| {
                let hint = |ui: &mut Ui<'_>, key: &str, label: &str| {
                    kit::kbd(ui, t, key, None, true);
                    ui.text(label).text_size(FS_LABEL).text_color(t.muted);
                };
                if state.armed.is_some() {
                    hint(ui, "Del", tr("Confirm removal"));
                } else {
                    hint(ui, "Tab", tr("Direction"));
                    kit::divider(ui, t);
                    hint(ui, "Enter", tr("Add"));
                    if !rules.is_empty() && self.query.is_empty() {
                        kit::divider(ui, t);
                        hint(ui, "↑↓", tr("Select"));
                        hint(ui, "Del", tr("Remove"));
                    }
                }
                ui.spacer();
                hint(ui, "Esc", tr("Cancel"));
            });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listener_is_always_loopback_and_bracketed_ipv6_is_one_target() {
        let rule = parse("8080:[::1]:80", Direction::Remote).unwrap();
        assert_eq!(rule.spec(), "127.0.0.1:8080:[::1]:80");
        assert_eq!(rule.kind, Direction::Remote);
        assert_eq!(
            parse("8080:80", Direction::Local).unwrap(),
            Forward::default()
        );
        assert_eq!(
            parse("1010:lab.test:22", Direction::Local)
                .unwrap()
                .target_host,
            "lab.test"
        );
        for s in [
            "80",
            "0:22",
            "1:65536",
            "2::80",
            "2:[bad]:80",
            "0.0.0.0:80:host:12",
        ] {
            assert!(parse(s, Direction::Local).is_err(), "{s}");
        }
    }
}
