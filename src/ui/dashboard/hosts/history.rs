// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::ui::settings::history::{Editor, TITLE};
use reconsole::MAX_HISTORY_ROWS;
use remote::catalog::Request;
use serde_json::{Value, json};

pub(super) struct Form {
    pub(super) pin: Pin,
    pub(super) target: remote::Target,
    editor: Editor<Request<u32>>,
}

fn decode(value: Value) -> io::Result<u32> {
    value["rows"]
        .as_u64()
        .filter(|&n| n <= u64::from(MAX_HISTORY_ROWS))
        .map(|n| n as u32)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                tr("Invalid scrollback settings from the remote service."),
            )
        })
}

impl Form {
    pub fn new(pin: Pin, target: remote::Target) -> Self {
        Self {
            pin,
            target,
            editor: Editor::dialog(DIALOG),
        }
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, t: &Tokens, client: &remote::Client) {
        ui.dialog(DIALOG).title(tr(TITLE)).children(|ui| {
            ui.column().w_fill().gap(10.).children(|ui| {
                let endpoint = &self.pin.source.endpoint;
                let label = ui
                    .text(endpoint)
                    .w_fill()
                    .truncate()
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.text)
                    .response();
                ui.tooltip(&label, endpoint);
                ui.text(format_args!(
                    "{} · {}",
                    self.pin.source.alias, self.pin.service
                ))
                .w_fill()
                .text_size(FS_LABEL)
                .text_color(t.muted);
                self.editor.draw(ui, t, Request::poll, |_, change| {
                    let payload = match change {
                        None => json!({"op":"history.get"}),
                        Some((expected, rows)) => json!({
                            "op":"history.set", "rows":rows, "expected":expected
                        }),
                    };
                    Request::start(&self.target, payload, decode, client)
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_scrollback_rejects_incomplete_or_oversized_limits() {
        assert!(decode(json!(true)).is_err());
        assert!(decode(json!({})).is_err());
        assert!(decode(json!({"rows":100001})).is_err());
        assert!(decode(json!({"rows":-1})).is_err());
        assert_eq!(decode(json!({"rows":0})).unwrap(), 0);
    }
}
