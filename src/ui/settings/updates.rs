// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    ButtonKind, FS_BODY, FS_DESC, Page, SETTINGS_INSET, Tokens, Ui, WEIGHT_TITLE, kit, tr,
};
use crate::update::{Client, State};

const RELEASE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/tag/v");
const CHANNEL: &str = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
    "Stable"
} else {
    "Beta"
};
const AUTOMATIC: &str = "Background updates";
const PORTABLE: &str = "Portable copy · check GitHub for a newer release.";

pub(super) fn matches(query: &str) -> bool {
    query.is_empty()
        || [
            "General",
            "Updates",
            CHANNEL,
            AUTOMATIC,
            PORTABLE,
            "Check for updates",
        ]
        .into_iter()
        .any(|s| tr(s).to_lowercase().contains(query))
}

pub(super) fn panel(ui: &mut Ui<'_>, t: &Tokens, client: &mut Client) {
    Page::group(ui, t, tr("Updates"), |ui| {
        ui.row().w_fill().items_center().gap(14.).px(SETTINGS_INSET).py(12.).children(|ui| {
            let state = client.state();
            let detail = match state {
                State::Idle => PORTABLE,
                State::Checking => "Checking GitHub Releases…",
                State::Current if client.installed() => "Up to date. New versions download automatically and install on exit.",
                State::Current => "No newer release is available.",
                State::PortableRelease(_) => "New release available.",
                State::Downloading(_) => "Downloading and verifying the installer…",
                State::Ready(..) => "Ready to install on exit. Detached sessions and a running ReConsole service can postpone the update.",
                State::Failed(message) => message,
            };
            ui.column().w_fill().gap(3.).children(|ui| {
                let title = match state {
                    State::PortableRelease(v) | State::Ready(v, _) => ui.text(format_args!("TerraTerm {v}")),
                    _ => {
                        let method = if client.installed() { AUTOMATIC } else { "Manual check" };
                        ui.text(format_args!("{} · {}", tr(method), tr(CHANNEL)))
                    }
                };
                title.text_size(FS_BODY).font_weight(WEIGHT_TITLE).text_color(t.text);
                ui.text(tr(detail)).w_fill().text_size(FS_DESC).line_height(17.)
                    .text_color(if matches!(state,State::Failed(_)) { t.bad } else { t.muted });
            });
            match state {
                State::Downloading(percent) => { ui.text(format_args!("{percent}%")).text_size(FS_BODY).text_color(t.muted); }
                State::Ready(..) => { ui.icon(super::Icon::Check).size(16.).text_color(t.ok); }
                State::PortableRelease(v) => {
                    if kit::button(ui,t,tr("Open release"),ButtonKind::Link,0.,None,false) { kit::open_url(ui,&format!("{RELEASE}{v}")); }
                }
                _ => {
                    if kit::button(ui,t,tr("Check for updates"),ButtonKind::Link,0.,None,matches!(state,State::Checking)) { client.check(ui); }
                }
            }
        });
    });
}
