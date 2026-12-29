use cpui::Waker;
use reconsole::{Boundary, HistoryPage, StyleRun, View};
use std::io::{self, ErrorKind};
use std::sync::{Weak, mpsc};
use tokio::sync::mpsc as channel;
use winc_pty::protocol::{Attrs, Color, Line, Run, Style, Underline};
use winc_pty::width::cells;

// Historical lines are never fed back into Winc. Its local Attrs format
// leaves bit 10 free, separate from FILLER, WIDE, SPACER and underline bits.
pub const OVERLINE: u16 = 1 << 10;

pub struct Page {
    pub boundary: Boundary,
    pub lines: Vec<(u64, Line)>,
}

impl Page {
    // The SDK has validated the identity, cutoff, text and style runs. Only
    // convert to display columns on this worker; move the strings into Winc.
    fn from_history(page: HistoryPage) -> io::Result<Self> {
        let mut lines = Vec::with_capacity(page.lines.len());
        for row in page.lines {
            let mut line = Line {
                text: row.text,
                wrapped: row.wrapped,
                ..Line::default()
            };
            fill_runs(&line.text, row.runs.into_iter(), &mut line.runs)?;
            lines.push((row.line_id, line));
        }
        Ok(Self {
            boundary: page.boundary,
            lines,
        })
    }
}

pub(crate) struct Request {
    pub generation: u64,
    pub before: u64,
    pub rows: usize,
}

pub struct Pages {
    source: Source,
    pending: bool,
}

enum Source {
    Local(Weak<View>, Waker),
    Active {
        requests: channel::Sender<Request>,
        replies: mpsc::Receiver<io::Result<Page>>,
    },
}

// One outstanding request bounds both queues. The native worker blocks on
// this endpoint; the bridge awaits it alongside VT and input on its runtime.
pub(crate) struct Server {
    inbox: channel::Receiver<Request>,
    outbox: mpsc::Sender<io::Result<Page>>,
}

impl Pages {
    pub fn new(host: Weak<View>, wake: Waker) -> Self {
        Self {
            source: Source::Local(host, wake),
            pending: false,
        }
    }

    pub(crate) fn channel() -> (Self, Server) {
        let (requests, inbox) = channel::channel(1);
        let (outbox, replies) = mpsc::channel();
        let pages = Self {
            source: Source::Active { requests, replies },
            pending: false,
        };
        (pages, Server { inbox, outbox })
    }

    pub fn request(&mut self, generation: u64, before: u64, rows: usize) -> io::Result<()> {
        if self.pending {
            return Err(ErrorKind::WouldBlock.into());
        }
        if let Source::Local(host, wake) = &self.source {
            let (pages, server) = Self::channel();
            let host = host.clone();
            let wake = wake.clone();
            std::thread::Builder::new()
                .name("history".into())
                .spawn(move || server.run(host, wake))?;
            *self = pages;
        }
        let Source::Active { requests, .. } = &self.source else {
            unreachable!()
        };
        requests
            .try_send(Request {
                generation,
                before,
                rows,
            })
            .map_err(|_| ErrorKind::BrokenPipe)?;
        self.pending = true;
        Ok(())
    }

    pub fn poll(&mut self) -> Option<io::Result<Page>> {
        if !self.pending {
            return None;
        }
        let Source::Active { replies, .. } = &self.source else {
            unreachable!()
        };
        let result = match replies.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(ErrorKind::BrokenPipe.into()),
        };
        self.pending = false;
        Some(result)
    }
}

impl Server {
    pub(crate) async fn next(&mut self) -> Option<Request> {
        self.inbox.recv().await
    }

    pub(crate) fn reply(&self, page: io::Result<HistoryPage>) -> bool {
        self.outbox.send(page.and_then(Page::from_history)).is_ok()
    }

    fn run(mut self, host: Weak<View>, wake: Waker) {
        while let Some(request) = self.inbox.blocking_recv() {
            // Neither an idle worker nor style conversion holds the seat.
            let Some(view) = host.upgrade() else {
                break;
            };
            let page = view.history_page(request.generation, request.before, request.rows);
            drop(view);
            if !self.reply(page) {
                break;
            }
            wake.wake();
        }
    }
}

fn malformed() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "style cannot be represented in the terminal grid",
    )
}

fn color(value: i32) -> io::Result<Color> {
    match value {
        -1 => Ok(Color::Default),
        n @ 0..=255 => Ok(Color::Indexed(n as u8)),
        n @ 0x1000000..=0x1ffffff => Ok(Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)),
        _ => Err(malformed()),
    }
}

fn fill_runs(
    text: &str,
    runs: impl ExactSizeIterator<Item = StyleRun>,
    out: &mut Vec<Run>,
) -> io::Result<()> {
    let mut runs = runs.peekable();
    let Some(first) = runs.peek() else {
        return Ok(());
    };
    let prefix = first.offset != 0;
    out.reserve(runs.len() + usize::from(prefix));
    // Use Winc's own widths for combining characters and wide glyphs.
    let mut chars = cells(text);
    let mut byte = 0;
    let mut col = 0u16;
    for run in runs {
        let offset = run.offset as usize;
        while byte < offset {
            let (ch, w) = chars.next().ok_or_else(malformed)?;
            byte += ch.len_utf8();
            col = col.checked_add(w as u16).ok_or_else(malformed)?;
        }
        let flags = u16::try_from(run.flags).map_err(|_| malformed())?;
        let mut attrs = Attrs(flags & 0x7f);
        attrs.set(OVERLINE, flags & 0x80 != 0);
        attrs.set_underline(match flags >> 8 {
            0 => Underline::None,
            1 => Underline::Single,
            2 => Underline::Double,
            3 => Underline::Curly,
            4 => Underline::Dotted,
            5 => Underline::Dashed,
            _ => return Err(malformed()),
        });
        let style = Style {
            attrs,
            fg: color(run.foreground)?,
            bg: color(run.background)?,
            underline_color: color(run.underline)?,
            link: 0,
        };
        if out.is_empty() && col != 0 {
            out.push(Run {
                start: 0,
                style: Style::default(),
            });
        }
        if let Some(last) = out.last_mut().filter(|last| last.start == col) {
            last.style = style;
        } else {
            out.push(Run { start: col, style });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reconsole::HistoryLine;

    #[test]
    fn history_runs_follow_wide_cells_accents_and_resets() {
        let style = |offset, flags, foreground, background, underline| StyleRun {
            offset,
            flags,
            foreground,
            background,
            underline,
        };
        let page = HistoryPage {
            boundary: Boundary {
                first: 3,
                next: 7,
                generation: 4,
                sequence: 12,
            },
            lines: vec![
                HistoryLine {
                    line_id: 5,
                    text: "界e\u{301}XY  ".into(),
                    wrapped: true,
                    runs: vec![
                        style(3, 0x305, 0x01010203, 25, 196),
                        style(6, 0x50, 9, -1, -1),
                        style(7, 0, -1, -1, -1),
                        style(8, 0x80, -1, 4, -1),
                    ],
                },
                HistoryLine {
                    line_id: 6,
                    text: "tail".into(),
                    wrapped: false,
                    runs: Vec::new(),
                },
            ],
        };
        let parsed = Page::from_history(page).unwrap();
        assert_eq!(parsed.lines[0].0, 5);
        let line = &parsed.lines[0].1;
        assert!(line.wrapped);
        let runs = &line.runs;
        assert_eq!(
            runs.iter().map(|r| r.start).collect::<Vec<_>>(),
            [0, 2, 3, 4, 5]
        );
        assert_eq!(runs[0].style, Style::default());
        let style = runs[1].style;
        assert_eq!(style.fg, Color::Rgb(1, 2, 3));
        assert_eq!(style.bg, Color::Indexed(25));
        assert_eq!(style.underline_color, Color::Indexed(196));
        assert_eq!(style.attrs.underline(), Underline::Curly);
        assert!(style.attrs.has(Attrs::BOLD | Attrs::ITALIC));
        assert!(runs[2].style.attrs.has(Attrs::INVERSE | Attrs::STRIKE));
        assert_eq!(runs[3].style, Style::default());
        assert_eq!(runs[4].style.bg, Color::Indexed(4));
        assert!(runs[4].style.attrs.has(OVERLINE));
        assert!(!runs[4].style.attrs.has(Attrs::FILLER));
        assert!(parsed.lines[1].1.runs.is_empty());
    }
}
