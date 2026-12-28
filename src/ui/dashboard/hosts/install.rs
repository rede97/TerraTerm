// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::ui::kit::ButtonKind;
use remote::catalog::{InstalledKey, Request};
use russh::keys::ssh_key::{HashAlg, PublicKey};
use std::{
    fs::File,
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};
use zeroize::Zeroizing;

const MAX_LINE: usize = 16 * 1024;

struct Preview {
    line: String,
    fingerprint: String,
}

fn parse(input: &str) -> Option<Preview> {
    if input.len() > MAX_LINE || input.trim().contains(['\r', '\n']) {
        return None;
    }
    // Neither comments nor authorized_keys options belong in the request.
    let mut fields = input.split_ascii_whitespace();
    let algorithm = fields.next()?;
    if !matches!(algorithm, "ssh-ed25519" | "ecdsa-sha2-nistp256" | "ssh-rsa") {
        return None;
    }
    let line = format!("{algorithm} {}", fields.next()?);
    let key = PublicKey::from_openssh(&line).ok()?;
    Some(Preview {
        line: key.to_openssh().ok()?,
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
    })
}

fn invalid_key() -> &'static str {
    tr("Enter one Ed25519, ECDSA P-256 or RSA public key.")
}

fn read_public(path: PathBuf) -> io::Result<Option<(PathBuf, Preview)>> {
    // Only open the public sibling, never a private identity or a link to one.
    let file = match File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(invalid_key()));
    }
    let mut input = Zeroizing::new(String::new());
    file.take(MAX_LINE as u64 + 1).read_to_string(&mut input)?;
    let key = parse(&input).ok_or_else(|| io::Error::other(invalid_key()))?;
    Ok(Some((path, key)))
}

fn suggestion(host: &crate::ssh::Host) -> io::Result<Option<(PathBuf, Preview)>> {
    if !host.identity_file.is_empty() {
        let mut path = host.key_path()?;
        path.as_mut_os_string().push(".pub");
        return read_public(path);
    }
    if let Some(home) = crate::profiles::directory_var("USERPROFILE") {
        let dir = home.join(".ssh");
        for name in ["id_ed25519.pub", "id_ecdsa.pub", "id_rsa.pub"] {
            if let Some(found) = read_public(dir.join(name))? {
                return Ok(Some(found));
            }
        }
    }
    Ok(None)
}

enum State {
    Edit,
    Installing(Request<InstalledKey>),
    Done(bool),
}

pub(super) struct Form {
    pin: Pin,
    target: remote::Target,
    path: Option<PathBuf>,
    input: Zeroizing<String>,
    preview: Option<Preview>,
    state: State,
    error: Option<String>,
}

impl Form {
    pub fn new(pin: Pin, target: remote::Target) -> Self {
        let (path, preview, error) = match suggestion(&target.host) {
            Ok(Some((path, key))) => (Some(path), Some(key), None),
            Ok(None) => (None, None, None),
            Err(e) => (None, None, Some(e.to_string())),
        };
        let input = preview
            .as_ref()
            .map(|key| key.line.clone())
            .unwrap_or_default();
        Self {
            pin,
            target,
            path,
            input: Zeroizing::new(input),
            preview,
            state: State::Edit,
            error,
        }
    }

    pub fn check(&self, settings: &Settings, catalog: &Catalog, hosts: &[Host]) -> io::Result<()> {
        if !hosts.iter().any(|h| h.pin == self.pin) {
            return Err(io::Error::other(tr(
                "SSH profile missing, changed or disabled",
            )));
        }
        self.pin
            .check_target(settings, &catalog.hosts, &self.target)
    }

    fn poll(&mut self) {
        if let State::Installing(request) = &mut self.state
            && let Some(result) = request.poll()
        {
            self.state = State::Edit;
            match result {
                Ok(reply)
                    if self
                        .preview
                        .as_ref()
                        .is_some_and(|key| key.fingerprint == reply.fingerprint) =>
                {
                    self.state = State::Done(reply.added);
                }
                Ok(_) => {
                    self.error =
                        Some(tr("The returned fingerprint does not match the selected key.").into())
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, t: &Tokens, client: &remote::Client) {
        self.poll();
        ui.dialog(DIALOG).title(tr("Install SSH public key")).children(|ui| {
            let mut changed = false;
            ui.column().w_fill().gap(10.).children(|ui| {
                ui.text(&self.pin.source.endpoint)
                    .w_fill()
                    .text_size(FS_BODY)
                    .font_weight(WEIGHT_TITLE)
                    .text_color(t.text);
                ui.text(format_args!("{} · {}", self.pin.source.alias, self.pin.service))
                    .w_fill()
                    .text_size(FS_LABEL)
                    .text_color(t.muted);
                if matches!(self.state, State::Edit) {
                    kit::notice(ui, tr("Install only your own key. Its private key will allow SSH login to this account."), t.warn);
                    changed = kit::editors(ui, |ui| {
                        ui.text_input(&mut self.input)
                            .w_fill()
                            .placeholder(tr("Paste your OpenSSH public key"))
                            .response()
                            .changed()
                    });
                    if changed {
                        self.path = None;
                        self.preview = parse(&self.input);
                        self.error = None;
                    }
                }
                if let Some(path) = &self.path {
                    let line = ui.text(path.display()).w_fill().truncate().text_size(FS_CAPTION).text_color(t.muted).response();
                    ui.tooltip(&line, path.display());
                }
                if let Some(key) = &self.preview {
                    ui.row().w_fill().gap(6.).items_center().children(|ui| {
                        ui.text(&key.fingerprint).w_fill().mono().text_size(FS_LABEL).text_color(t.text);
                        if kit::square_button(ui, t, Icon::Copy, 24., tr("Copy fingerprint"), false) {
                            ui.copy_text(&key.fingerprint);
                        }
                    });
                } else if !self.input.trim().is_empty() {
                    note(ui, t, invalid_key(), true);
                }
                match self.state {
                    State::Installing(_) => kit::notice(ui, tr("Installing…"), t.muted),
                    State::Done(true) => kit::notice(ui, tr("SSH public key installed."), t.ok),
                    State::Done(false) => kit::notice(ui, tr("SSH public key already installed."), t.ok),
                    State::Edit => {}
                }
                if let Some(error) = &self.error {
                    note(ui, t, error, true);
                }
            });
            ui.row().w_fill().gap(6.).pt(12.).children(|ui| {
                ui.spacer();
                if matches!(self.state, State::Done(_)) {
                    if kit::button(ui, t, tr("Done"), ButtonKind::Primary, 80., None, false) {
                        ui.close_dialog(DIALOG);
                    }
                    return;
                }
                if kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 80., None, false) {
                    ui.close_dialog(DIALOG);
                    return;
                }
                if matches!(self.state, State::Edit)
                    && kit::button(ui, t, tr("Install"), ButtonKind::Primary, 80., None, changed || self.preview.is_none())
                    && let Some(key) = &self.preview
                {
                    self.error = None;
                    match remote::catalog::install_key(&self.target, key.line.clone(), client) {
                        Ok(request) => self.state = State::Installing(request),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                    ui.request_repaint();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_is_one_parsed_public_key_without_comments_or_options() {
        const KEY: &str =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAINdamAGCsQq31Uv+08lkBzoO4XLz2qYjJa8CGmj3B1Ea";
        assert_eq!(parse(&format!("{KEY} user@local\r\n")).unwrap().line, KEY);
        assert!(parse(&format!("{KEY}\n{KEY}")).is_none());
        assert!(parse(&format!("restrict {KEY}")).is_none());
        assert!(parse("-----BEGIN OPENSSH PRIVATE KEY-----").is_none());
        assert!(parse("ssh-ed25519 not-a-key").is_none());
    }
}
