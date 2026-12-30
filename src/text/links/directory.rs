// SPDX-License-Identifier: GPL-3.0-or-later
//! Local Ctrl+click context only. Never changes a process directory, launch
//! profile or bookmark. The host, not the output, grants local file access.
use super::{drive, file_uri, valid_path};
use std::path::{Path, PathBuf};
use winc_pty::{Line, protocol::Attrs};

const OSC7: &[u8] = b"\x1b]7;file://";
const OSC9: &[u8] = b"\x1b]9;9;";
const LIMIT: usize = 8192;

pub(crate) struct Folder {
    path: PathBuf,
    reported: bool,
    partial: Vec<u8>,
}

impl Folder {
    pub(crate) fn new(launch: PathBuf) -> Self {
        Self {
            path: launch,
            reported: false,
            partial: Vec::new(),
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    // Winc's Cwd event strips the authority and does not include Windows
    // Terminal's OSC 9;9. Keep only matching reports, even across pipe reads.
    pub(crate) fn feed(&mut self, mut bytes: &[u8]) -> bool {
        let mut changed = false;
        let seq = &mut self.partial;
        while !bytes.is_empty() {
            if seq.is_empty() {
                let Some(i) = memchr::memmem::find(bytes, b"\x1b]") else {
                    if bytes.last() == Some(&0x1b) {
                        seq.push(0x1b);
                    }
                    break;
                };
                seq.extend_from_slice(b"\x1b]");
                bytes = &bytes[i + 2..];
                continue;
            }
            let b = bytes[0];
            bytes = &bytes[1..];
            if b == b'\x07' || (b == b'\\' && seq.last() == Some(&0x1b)) {
                if b == b'\\' {
                    seq.pop();
                }
                if let Some(path) = report(seq) {
                    self.reported = true;
                    if self.path != path {
                        self.path = path;
                        changed = true;
                    }
                }
                seq.clear();
            } else if seq.len() > 1 && seq.last() == Some(&0x1b) {
                // An interrupted OSC is not a complete directory report.
                seq.clear();
                if b == b']' {
                    seq.extend_from_slice(b"\x1b]");
                }
            } else {
                seq.push(b);
                if seq.len() > LIMIT
                    || (seq.len() <= OSC7.len()
                        && !OSC7.starts_with(seq)
                        && !OSC9.starts_with(seq)
                        && !seq.starts_with(OSC9))
                {
                    seq.clear();
                    if b == 0x1b {
                        seq.push(b);
                    }
                }
            }
        }
        changed
    }

    // Default cmd.exe and PowerShell prompts carry a drive-qualified path
    // even without shell integration. Retain it while a TUI owns the screen.
    pub(crate) fn prompt(&mut self, lines: &[Line], row: usize) {
        if self.reported || !lines[row].text.contains('>') {
            return;
        }
        let mut start = row;
        while start > 0 && lines[start - 1].wrapped {
            start -= 1;
        }
        let rows = &lines[start..=row];
        if rows
            .iter()
            .any(|line| line.runs.iter().any(|r| r.style.attrs.has(Attrs::HIDDEN)))
        {
            return;
        }
        let joined;
        let text = if start == row {
            &lines[row].text
        } else {
            joined = rows
                .iter()
                .map(|line| line.text.as_str())
                .collect::<String>();
            &joined
        };
        let text = text.trim_start();
        let text = text.strip_prefix("PS ").unwrap_or(text);
        if let Some((path, _)) = text.split_once('>') {
            let path = path.trim_end();
            if drive(path) && valid_path(path) && self.path != Path::new(path) {
                self.path = PathBuf::from(path);
            }
        }
    }
}

fn report(seq: &[u8]) -> Option<PathBuf> {
    if let Some(raw) = seq.strip_prefix(OSC9) {
        let raw = std::str::from_utf8(raw).ok()?;
        let path = raw
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(raw);
        return (drive(path) && valid_path(path)).then(|| PathBuf::from(path));
    }
    let uri = std::str::from_utf8(seq.strip_prefix(OSC7)?).ok()?;
    Some(PathBuf::from(file_uri(uri)?.as_ref()))
}
