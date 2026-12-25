// SPDX-License-Identifier: GPL-3.0-or-later
use super::Mode;
use std::collections::VecDeque;
use std::io::{self, Write};

#[derive(Default)]
enum Escape {
    #[default]
    None,
    Esc,
    Sequence,
}

#[derive(Default)]
pub(super) struct AtLine {
    text: String,
    after_cr: bool,
    escape: Escape,
}

impl AtLine {
    pub(super) fn key(
        &mut self,
        ch: char,
        crlf: bool,
        tx: &mut VecDeque<u8>,
        echo: &mut impl Write,
    ) -> io::Result<()> {
        if std::mem::replace(&mut self.after_cr, ch == '\r') && ch == '\n' {
            return Ok(());
        }
        // A cursor/function key can span multiple console reads. Don't append
        // the printable part of its CSI or SS3 sequence to a modem command.
        match std::mem::take(&mut self.escape) {
            Escape::Esc if matches!(ch, '[' | 'O') => {
                self.escape = Escape::Sequence;
                return Ok(());
            }
            Escape::Sequence if (' '..='~').contains(&ch) => {
                if ch < '@' {
                    self.escape = Escape::Sequence;
                }
                return Ok(());
            }
            _ => {}
        }
        match ch {
            '\x1b' => self.escape = Escape::Esc,
            '\r' | '\n' => {
                tx.extend(self.text.bytes());
                tx.push_back(b'\r');
                if crlf {
                    tx.push_back(b'\n');
                }
                self.text.clear();
                echo.write_all(b"\r\n")?;
            }
            '\x08' | '\x7f' | '\x15' if !self.text.is_empty() => {
                if ch == '\x15' {
                    self.text.clear();
                } else {
                    self.text.pop();
                }
                // Redraw instead of assuming that the removed character was
                // a single column (IME input, non-BMP characters and tabs).
                echo.write_all(b"\r\x1b[K")?;
                echo.write_all(self.text.as_bytes())?;
            }
            '\x03' | '\x04' | '\x1a' => {
                self.text.clear();
                tx.push_back(ch as u8);
                echo.write_all(b"\r\n")?;
            }
            _ if ch == '\t' || !ch.is_control() => {
                // An unterminated paste must not grow the resident helper
                // indefinitely or leave a truncated command ready to send.
                if self.text.len() + ch.len_utf8() > 64 * 1024 {
                    return Err(io::Error::other("AT command exceeds 64 KiB"));
                }
                self.text.push(ch);
                echo.write_all(ch.encode_utf8(&mut [0; 4]).as_bytes())?;
            }
            _ => {}
        }
        Ok(())
    }
}

// The console's Unicode writer requires complete UTF-8. Retain a split code
// point in the same buffer the driver reads into, not in a per-read String.
pub(super) struct Display {
    bytes: [u8; 8192],
    pending: usize,
    after_cr: bool,
}

impl Display {
    pub(super) fn new() -> Self {
        Self {
            bytes: [0; 8192],
            pending: 0,
            after_cr: false,
        }
    }

    pub(super) fn available(&mut self) -> &mut [u8] {
        &mut self.bytes[self.pending..]
    }

    pub(super) fn show(
        &mut self,
        count: usize,
        mode: Mode,
        out: &mut impl Write,
    ) -> io::Result<()> {
        let end = self.pending + count;
        let mut bytes = &self.bytes[..end];
        while !bytes.is_empty() {
            let (text, error) = match str::from_utf8(bytes) {
                Ok(text) => (text, None),
                Err(err) => (
                    str::from_utf8(&bytes[..err.valid_up_to()]).unwrap(),
                    Some(err),
                ),
            };
            if mode == Mode::Terminal {
                out.write_all(text.as_bytes())?;
            } else {
                plain(text, &mut self.after_cr, out)?;
            }
            bytes = &bytes[text.len()..];
            if let Some(err) = error {
                let Some(len) = err.error_len() else { break };
                out.write_all("�".as_bytes())?;
                bytes = &bytes[len..];
                self.after_cr = false;
            }
        }
        self.pending = bytes.len();
        if self.pending != 0 {
            self.bytes.copy_within(end - self.pending..end, 0);
        }
        Ok(())
    }
}

// Log and AT are text displays. Allow only tabs and normalized newlines among
// C0/C1 controls; even a UTF-8 encoded CSI or OSC cannot reach the VT parser.
fn plain(text: &str, after_cr: &mut bool, out: &mut impl Write) -> io::Result<()> {
    let mut start = 0;
    for (i, c) in text.char_indices() {
        let previous_cr = std::mem::replace(after_cr, c == '\r');
        if !c.is_control() || c == '\t' {
            continue;
        }
        out.write_all(&text.as_bytes()[start..i])?;
        if c == '\r' || (c == '\n' && !previous_cr) {
            out.write_all(b"\r\n")?;
        }
        start = i + c.len_utf8();
    }
    out.write_all(&text.as_bytes()[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_edits_unicode_and_treats_split_crlf_as_one_submission() {
        let mut line = AtLine::default();
        let mut tx = VecDeque::new();
        let mut echo = Vec::new();
        for c in "AT中\x7f\x1b[1;5D+测".chars() {
            line.key(c, true, &mut tx, &mut echo).unwrap();
        }
        assert!(tx.is_empty());
        assert!(echo.ends_with("AT+测".as_bytes()));
        for c in "\r\nAT\n".chars() {
            line.key(c, true, &mut tx, &mut echo).unwrap();
        }
        for c in "cancel\x03ATZ\r".chars() {
            line.key(c, false, &mut tx, &mut echo).unwrap();
        }
        assert_eq!(tx.make_contiguous(), "AT+测\r\nAT\r\n\x03ATZ\r".as_bytes());
    }

    fn display(mode: Mode, input: &[u8]) -> String {
        let mut display = Display::new();
        let mut out = Vec::new();
        for &byte in input {
            display.available()[0] = byte;
            display.show(1, mode, &mut out).unwrap();
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn terminal_preserves_split_vt_and_utf8_but_log_cannot_execute_controls() {
        let input = "你好\x1b]52;c;YQ==\x07\u{9b}2J\x08\r\nnext\nend\r";
        assert_eq!(display(Mode::Terminal, input.as_bytes()), input);
        assert_eq!(
            display(Mode::Log, input.as_bytes()),
            "你好]52;c;YQ==2J\r\nnext\r\nend\r\n"
        );
        assert_eq!(display(Mode::Log, b"\x9b\xe4z\x1b[H"), "��z[H");
    }
}
