use crate::i18n::tr;
use cpui::Waker;
use reconsole::{
    Activity, Boundary, Capabilities, HistoryLimits, MAX_HISTORY_ROWS, Output, OutputDecoder, View,
};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use winc_pty::protocol::{Cursor, Modes, Size, Theme};
use winc_pty::{Event, Line};

use crate::{
    activity,
    pages::Pages,
    schemes::{self, Colors},
    scrollback::Archive,
    shared::{Frame, Stream},
    ui::theme::Skin,
};

const SYNC_TIMEOUT: Duration = Duration::from_millis(150);

// Indexed cells (including history) and responses to OSC queries use the same palette.
impl From<Colors> for Theme {
    fn from(colors: Colors) -> Self {
        Self {
            fg: colors.foreground,
            bg: colors.background,
            cursor: colors.cursor,
            palette: colors.ansi,
        }
    }
}

pub struct Screen {
    term: winc_pty::Terminal,
    pub links: std::collections::HashMap<u16, String>,
    pub(crate) file_root: Option<crate::text::links::Folder>,
    pub skin: Skin,
    pub theme: Theme,
    pub cursor_text: [u8; 3],
    pub selection: [u8; 3],
    size: Size,
    lines: Vec<Line>,
    history: (u64, u64),
    scrolled: Vec<Line>,
    archive: Option<Archive>,
    pending_boundary: Option<Boundary>,
    pan: usize,
    deadline: Option<Instant>,
    pub revision: u64,
    // CPUI keeps damage per element. A live VT update touches only its rows;
    // changes to the viewport or overlays invalidate the whole surface.
    pub surface_revision: u64,
    pub row_revisions: Vec<u64>,
    // Fraction clipped by the whole-cell grid. Spare space above that grid
    // can expose one more history line without scrolling away from live output.
    pub clipped: f64,
    slack: f64,
    pub leading: usize,
    // Output changes invalidate search; only renumbering invalidates absolute selections.
    pub content_revision: u64,
    pub epoch: u64,
    pub closed: bool,
    pub modes: Modes,
    pub keyboard: u8,
    pub cursor: Cursor,
    pub offset: usize,
}

impl Screen {
    #[cfg(test)]
    fn new(size: Size) -> Self {
        Self::with_history(size, false, HistoryLimits::default().rows)
    }

    /// Feed a local ANSI transcript through the same parser as a live session,
    /// without registering a host or delivering its terminal events.
    pub fn preview(size: Size, colors: Colors, transcript: &str) -> Self {
        let mut screen = Self::with_history(size, false, HistoryLimits::default().rows);
        screen.set_appearance(screen.skin, colors);
        screen.feed(transcript.as_bytes());
        screen.publish();
        screen
    }

    fn emulator(size: Size, theme: Theme, rows: u32) -> winc_pty::Terminal {
        let mut term = winc_pty::Terminal::new(
            size.cols.into(),
            size.rows.into(),
            rows.min(MAX_HISTORY_ROWS) as usize,
        );
        term.set_theme(Some(theme));
        term.resize(size); // Also supplies the pixel dimensions for window queries.
        term
    }

    fn with_history(size: Size, host: bool, scrollback_rows: u32) -> Self {
        let skin = Skin::default();
        let colors = schemes::resolve("", &[], skin);
        let theme = colors.into();
        let mut screen = Self {
            term: Self::emulator(size, theme, if host { 0 } else { scrollback_rows }),
            links: Default::default(),
            file_root: None,
            skin,
            theme,
            cursor_text: colors.cursor_text,
            selection: colors.selection,
            size,
            lines: Vec::new(),
            history: (0, 0),
            scrolled: Vec::new(),
            archive: host.then(Archive::default),
            pending_boundary: None,
            pan: 0,
            deadline: None,
            revision: 0,
            surface_revision: 0,
            row_revisions: Vec::new(),
            clipped: 0.,
            slack: 0.,
            leading: 0,
            content_revision: 0,
            epoch: 0,
            closed: false,
            modes: Modes::default(),
            keyboard: 0,
            cursor: Cursor::default(),
            offset: 0,
        };
        screen.publish();
        screen
    }

    // A remote view starts with only the live grid. On a legacy or activity-only
    // ACK the parser is still empty, but the UI may have resized or recolored it.
    fn attach(&mut self, paged: bool, scrollback_rows: u32) {
        if paged {
            self.archive = Some(Archive::default());
        } else if scrollback_rows != 0 {
            self.term = Self::emulator(self.size, self.theme, scrollback_rows);
            self.publish();
        }
    }

    pub fn set_appearance(&mut self, skin: Skin, colors: Colors) {
        let theme = Theme::from(colors);
        if self.theme == theme
            && self.skin == skin
            && self.cursor_text == colors.cursor_text
            && self.selection == colors.selection
        {
            return;
        }
        self.skin = skin;
        self.theme = theme;
        self.cursor_text = colors.cursor_text;
        self.selection = colors.selection;
        self.term.set_theme(Some(theme));
        self.invalidate();
    }

    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.surface_revision = self.revision;
    }

    fn feed(&mut self, data: &[u8]) {
        if let Some(folder) = &mut self.file_root
            && folder.feed(data)
        {
            // The same visible relative link can now name a different file.
            self.content_revision = self.content_revision.wrapping_add(1);
        }
        self.term.feed(data);
    }

    #[cfg(test)]
    pub(crate) fn feed_frame(&mut self, data: &[u8]) {
        self.feed(data);
        self.publish();
    }

    pub fn resize(&mut self, size: Size) {
        let reflow = self.size.cols != size.cols || self.size.rows != size.rows;
        self.size = size;
        self.term.resize(size);
        if reflow {
            self.pan = 0;
            // The painter needs the new row count even during synchronized output.
            self.publish();
        }
        self.invalidate();
    }

    pub fn set_slack(&mut self, slack: f64) {
        if self.slack == slack {
            return;
        }
        if self.offset != 0 && self.top() == self.range().start && self.clipped == self.slack {
            self.clipped = slack;
        }
        self.slack = slack;
        self.viewport(self.history, self.top(), false);
        self.invalidate();
    }

    pub fn visible_rows(&self) -> usize {
        self.leading + self.lines.len() + usize::from(self.clipped > 0.)
    }

    pub fn first_visible(&self) -> u64 {
        self.top() - self.leading as u64
    }

    pub fn line(&self, row: usize) -> &Line {
        if row < self.offset + self.leading {
            match &self.archive {
                Some(a) => a.line(self.first_visible() + row as u64),
                None => &self.scrolled[row],
            }
        } else {
            &self.lines[row - self.offset - self.leading]
        }
    }

    pub fn top(&self) -> u64 {
        self.history.1 - self.offset as u64
    }

    pub fn range(&self) -> std::ops::Range<u64> {
        let (first, end) = self.history;
        let start = if self.modes.has(Modes::ALT_SCREEN) {
            end
        } else {
            first
        };
        start..end + self.lines.len() as u64
    }

    // Search and copy only cover a contiguous loaded range. Never silently
    // concatenate the two sides of an unloaded page.
    pub fn loaded(&self) -> std::ops::Range<u64> {
        let range = self.range();
        if let Some(a) = &self.archive
            && !self.modes.has(Modes::ALT_SCREEN)
        {
            return a.loaded(self.top(), range.end);
        }
        range
    }

    fn visible_history(&self) -> std::ops::Range<u64> {
        let start = self.first_visible();
        start..(start + self.visible_rows() as u64).min(self.history.1)
    }

    pub fn pan_at(&self, row: usize) -> usize {
        if row < self.offset + self.leading {
            self.pan
        } else {
            0
        }
    }

    pub fn pan_by(&mut self, delta: i32) {
        if self.archive.is_none() || self.offset == 0 {
            return;
        }
        let width = (0..(self.offset + self.leading).min(self.visible_rows()))
            .map(|row| {
                winc_pty::width::cells(&self.line(row).text)
                    .map(|(_, n)| n)
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        let limit = width.saturating_sub(self.size.cols.into());
        let next = self.pan.saturating_add_signed(delta as isize).min(limit);
        if self.pan != next {
            self.pan = next;
            self.invalidate();
        }
    }

    pub fn reveal_column(&mut self, row: u64, col: usize) {
        let cols = usize::from(self.size.cols);
        if row < self.history.1 && (col < self.pan || col >= self.pan + cols) {
            self.pan_by(col.saturating_sub(cols / 2) as i32 - self.pan as i32);
        }
    }

    pub fn history_status(&self) -> Option<&'static str> {
        let a = self.archive.as_ref()?;
        if self.modes.has(Modes::ALT_SCREEN) {
            return None;
        }
        if a.failed && self.offset != 0 {
            return Some(tr("History is unavailable · scroll to retry"));
        }
        if a.lost {
            return Some(tr("History was truncated · at the oldest kept line"));
        }
        if self.offset == 0 {
            return None;
        }
        if a.missing(self.visible_history()).is_some() {
            return Some(tr("Reading history…"));
        }
        if self.top() == a.mark.first && (a.mark.first > 0 || a.mark.generation > 0) {
            return Some(tr("Older history was dropped"));
        }
        None
    }

    pub fn visit(&self, rows: std::ops::Range<u64>, mut visit: impl FnMut(u64, &Line)) {
        let available = self.loaded();
        let start = rows.start.max(available.start);
        let end = rows.end.min(available.end);
        let live = self.history.1;
        if let Some(a) = &self.archive {
            for row in start..end.min(live) {
                visit(row, a.line(row));
            }
        } else if start < end.min(live) && !self.term.renumbered() {
            let (actual, lines) = self.term.history(start, end.min(live));
            for (row, line) in (actual..).zip(&lines) {
                visit(row, line);
            }
        }
        for row in start.max(live)..end {
            visit(row, &self.lines[(row - live) as usize]);
        }
    }

    pub fn scroll_limit(&self) -> f64 {
        ((self.history.1 - self.range().start) as f64 - self.slack).max(0.)
    }

    pub fn scroll_position(&self) -> f64 {
        self.offset as f64 - self.clipped
    }

    pub fn scroll_by(&mut self, delta: f64) {
        self.set_scroll(self.scroll_position() + delta);
    }

    pub fn scroll(&mut self, delta: i32) {
        self.set_scroll(self.offset as f64 + f64::from(delta));
    }

    fn set_scroll(&mut self, position: f64) {
        if let Some(a) = &mut self.archive
            && (a.failed || a.lost)
        {
            a.failed = false;
            a.lost = false;
            self.invalidate();
        }
        let position = position.clamp(0., self.scroll_limit());
        let rows = position.ceil();
        let old = self.offset;
        let clipped = rows - position;
        if old == rows as usize && self.clipped == clipped {
            return;
        }
        let previous = self.clipped;
        self.clipped = clipped;
        self.viewport(self.history, self.history.1 - rows as u64, false);
        if self.offset != rows as usize {
            // An unpublished synchronized frame evicted the requested lines.
            self.clipped = previous;
            return;
        }
        self.invalidate();
        if self.archive.is_some() && self.offset != old {
            self.content_revision += 1;
        }
    }

    pub fn bottom(&mut self) {
        self.scroll(-(self.offset as i32));
    }

    // Offset changes as output arrives; an already scrolled viewport stays
    // anchored to its absolute first row until the host evicts it.
    fn viewport(&mut self, history: (u64, u64), top: u64, reset: bool) {
        let (first, end) = history;
        let top = if self.modes.has(Modes::ALT_SCREEN) {
            end
        } else {
            top.clamp(first, end)
        };
        let offset = (end - top) as usize;
        if offset == 0 || reset || self.top() < first {
            self.clipped = 0.;
        }
        // Stop when the oldest retained line reaches the top of the pane.
        if offset != 0 && top == first {
            self.clipped = self.clipped.max(self.slack);
        }
        let leading = usize::from(
            self.slack > self.clipped && top > first && !self.modes.has(Modes::ALT_SCREEN),
        );
        if self.archive.is_none() {
            let start = top - leading as u64;
            let count = leading + offset.min(self.lines.len() + usize::from(self.clipped > 0.));
            if count == 0 {
                self.scrolled.clear();
            } else if reset || self.first_visible() != start || self.scrolled.len() != count {
                let (actual, lines) = self.term.history(start, start + count as u64);
                if actual != start {
                    // A still-unpublished sync frame evicted the requested line.
                    return;
                }
                self.scrolled = lines;
            }
        }
        self.leading = leading;
        self.offset = offset;
        self.history = history;
        if offset == 0 {
            self.pan = 0;
        } else if self.pan != 0 {
            self.pan_by(0);
        }
    }

    fn advance(&mut self, mark: Boundary) {
        let old = self.top();
        let a = self.archive.as_mut().unwrap();
        let reset = a.mark.generation != mark.generation;
        if reset || (self.offset != 0 && old < mark.first) {
            self.epoch += 1;
            a.lost = self.offset != 0;
        }
        a.advance(mark);
        let history = (mark.first, mark.next);
        if self.history != history || reset {
            self.viewport(
                history,
                if self.offset == 0 { mark.next } else { old },
                reset,
            );
            self.invalidate();
            self.content_revision += 1;
        }
    }

    fn commit(&mut self, mark: Boundary) -> io::Result<()> {
        // The scrollbar uses signed offsets; reserve space for the live grid
        // even if the next resize grows it to the maximum 300 rows.
        if mark.next > u64::MAX - 300 || mark.next - mark.first > i32::MAX as u64 - 300 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Older byte-only hosts can advertise a larger range. Keep the newest
        // bounded window without renumbering host IDs or rejecting the session.
        self.pending_boundary = Some(Boundary {
            first: mark
                .first
                .max(mark.next.saturating_sub(MAX_HISTORY_ROWS.into())),
            ..mark
        });
        if !self.term.syncing() {
            self.publish();
        } else {
            self.deadline
                .get_or_insert_with(|| Instant::now() + SYNC_TIMEOUT);
        }
        Ok(())
    }

    fn publish(&mut self) {
        self.deadline = None;
        // Synchronized output can span several commits. Advancing the seam
        // sooner would display a scrolled-out row in both history and the grid.
        if let Some(mark) = self.pending_boundary.take() {
            self.advance(mark);
        }
        let Some(frame) = self.term.take_frame() else {
            return;
        };
        let switched = self.modes.has(Modes::ALT_SCREEN) != frame.modes.has(Modes::ALT_SCREEN);
        if frame.full || switched {
            self.epoch = self.epoch.wrapping_add(1);
        }
        let history = if self.archive.is_some() {
            self.history
        } else {
            frame.history
        };
        let full = frame.full
            || switched
            || frame.scroll != 0
            || self.lines.len() != usize::from(frame.rows)
            || self.history != history
            || self.modes.has(Modes::REVERSE) != frame.modes.has(Modes::REVERSE);
        self.revision = self.revision.wrapping_add(1);
        if full {
            self.surface_revision = self.revision;
        }
        self.lines.resize_with(frame.rows.into(), Line::default);
        self.row_revisions.resize(self.lines.len(), 0);
        self.lines.rotate_left(frame.scroll.into());
        let mut changed = 0;
        for (row, line) in frame.lines {
            let row = usize::from(row);
            if !full && self.lines[row] == line {
                continue;
            }
            self.lines[row] = line;
            changed += 1;
            let visible = row + self.offset;
            if let Some(stamp) = self.row_revisions.get_mut(visible) {
                *stamp = self.revision;
            }
            // A clipped row straddles two fixed background bands.
            if self.clipped > 0. && visible <= self.lines.len() {
                self.row_revisions[visible - 1] = self.revision;
            }
        }
        if changed != 0 || frame.full || switched || self.history != history || frame.scroll != 0 {
            self.content_revision = self.content_revision.wrapping_add(1);
        }
        if self.cursor != frame.cursor && self.offset == 0 && !full {
            for cursor in [self.cursor, frame.cursor] {
                if cursor.visible {
                    self.row_revisions[usize::from(cursor.row)] = self.revision;
                }
            }
        }
        #[cfg(terra_perf)]
        crate::perf::publish(changed);
        self.cursor = frame.cursor;
        self.modes = frame.modes;
        self.keyboard = frame.keyboard;
        if (changed != 0 || full)
            && !self.modes.has(Modes::ALT_SCREEN)
            && let Some(folder) = &mut self.file_root
        {
            folder.prompt(&self.lines, usize::from(self.cursor.row));
        }
        let top = if self.offset == 0 {
            history.1
        } else {
            self.top()
        };
        self.viewport(history, top, frame.full || switched);
    }

    fn flush(&mut self, now: Instant) -> Option<Duration> {
        if self.term.syncing() && !self.closed {
            let deadline = *self.deadline.get_or_insert(now + SYNC_TIMEOUT);
            if now < deadline {
                return Some(deadline - now);
            }
            crate::diagnostics::event("render.sync.timeout");
        }
        self.publish();
        None
    }
}

// Winc's emulator is not Send. Only the blocking read lives on the worker;
// a fixed pool bounds both queued output and the work per UI turn.
const BUFFERS: usize = 4;
const CHUNK: usize = 16 * 1024;
const BURST_CHUNK: usize = 64 * 1024;
type Buffer = Box<[u8]>;

// The SDK cancels its pending pipe read at the deadline. Timeouts never
// interrupt the decoder or wake the UI, and detaching doesn't block the UI.
const READ_TIMEOUT_MS: u32 = 100;

#[derive(Default)]
struct ReaderState {
    stop: AtomicBool,
    wake_pending: AtomicBool,
}

struct Hosted {
    stream: Arc<View>,
    log: crate::diagnostics::ViewLog,
    reader: Arc<ReaderState>,
    output: mpsc::Receiver<io::Result<(Buffer, usize)>>,
    recycle: mpsc::SyncSender<Buffer>,
}

enum Transport {
    Hosted(Hosted),
    Ssh(Box<crate::ssh::Connection>),
    Shared(Box<crate::shared::Connection>),
}

/// A fresh Windows console may report its host executable as the title.
/// Keep the session's display name until the terminal publishes a real one.
pub(crate) fn window_title(text: &str) -> Option<&str> {
    let text = text.trim();
    let path = std::path::Path::new(text);
    if text.is_empty()
        || text.contains(|c: char| {
            c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        || (path.is_absolute()
            && path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("OpenConsole.exe")))
    {
        None
    } else {
        Some(text)
    }
}

pub struct Terminal {
    transport: Transport,
    stream: Stream,
    scrollback_rows: u32,
    pub screen: Screen,
    pub activity: Activity,
    pub notify: bool,
    // Transient, untrusted display text. Never part of the session bookmark.
    pub title: String,
    pub directory: Option<String>,
}

impl Drop for Hosted {
    fn drop(&mut self) {
        // Dropping recycle/output also unblocks a reader waiting on a buffer.
        self.reader.stop.store(true, Ordering::Relaxed);
    }
}

impl Terminal {
    pub fn open(view: View, size: Size, waker: Waker, scrollback_rows: u32) -> io::Result<Self> {
        let stream = Arc::new(view);
        let decoder = stream.decoder();
        let pages = stream
            .capabilities()
            .session_id()
            .map(|_| Pages::new(Arc::downgrade(&stream), waker.clone()));
        let reader = stream.clone();
        let state = Arc::new(ReaderState::default());
        let signal = state.clone();
        let (recycle, free) = mpsc::sync_channel::<Buffer>(BUFFERS);
        let (send, output) = mpsc::sync_channel(BUFFERS);
        for _ in 0..BUFFERS {
            recycle.send(vec![0; CHUNK].into_boxed_slice()).unwrap();
        }
        std::thread::Builder::new()
            .name("vt".into())
            .spawn(move || {
                // Keep quiet tabs small. Once a read fills its entire buffer,
                // let the next four reads drain up to 256 KiB per UI turn.
                let mut capacity = CHUNK;
                'read: for mut buf in free {
                    if buf.len() < capacity {
                        buf = vec![0; capacity].into_boxed_slice();
                    }
                    let n = loop {
                        if signal.stop.load(Ordering::Relaxed) {
                            return;
                        }
                        match reader.read_chunk(&mut buf[..], READ_TIMEOUT_MS) {
                            Ok(0) => break 'read,
                            Ok(n) => break n,
                            Err(err) if err.kind() == io::ErrorKind::TimedOut => continue,
                            Err(err) => {
                                let _ = send.send(Err(err));
                                break 'read;
                            }
                        }
                    };
                    if n == buf.len() {
                        capacity = BURST_CHUNK;
                    }
                    if send.send(Ok((buf, n))).is_err() {
                        return;
                    }
                    // One event covers all chunks queued before the UI drains.
                    if !signal.wake_pending.swap(true, Ordering::AcqRel) {
                        waker.wake();
                    }
                }
                drop(send);
                waker.wake();
            })?;
        Ok(Self::new(
            Transport::Hosted(Hosted {
                log: crate::diagnostics::ViewLog::new(stream.target().1),
                stream,
                reader: state,
                output,
                recycle,
            }),
            size,
            Some(Stream { decoder, pages }),
            scrollback_rows,
        ))
    }

    pub fn participant(
        connection: crate::shared::Connection,
        size: Size,
        scrollback_rows: u32,
    ) -> Self {
        Self::new(
            Transport::Shared(Box::new(connection)),
            size,
            None,
            scrollback_rows,
        )
    }

    pub fn shared(&self) -> Option<&crate::shared::Connection> {
        if let Transport::Shared(connection) = &self.transport {
            Some(connection)
        } else {
            None
        }
    }

    pub fn embedded(connection: crate::ssh::Connection, size: Size, scrollback_rows: u32) -> Self {
        Self::new(
            Transport::Ssh(Box::new(connection)),
            size,
            None,
            scrollback_rows,
        )
    }

    fn new(transport: Transport, size: Size, stream: Option<Stream>, scrollback_rows: u32) -> Self {
        let stream = stream.unwrap_or_else(|| Stream {
            decoder: OutputDecoder::new(&Capabilities::default()),
            pages: None,
        });
        // Observers receive snapshots, not scrollback. An interactive bridge
        // selects its single history authority in FIFO order at the first ACK.
        let rows = if matches!(transport, Transport::Shared(_)) {
            0
        } else {
            scrollback_rows
        };
        Self {
            screen: Screen::with_history(size, stream.pages.is_some(), rows),
            transport,
            stream,
            scrollback_rows,
            activity: activity::IDLE,
            notify: false,
            title: String::new(),
            directory: None,
        }
    }

    pub fn ssh(&self) -> Option<&crate::ssh::Connection> {
        match &self.transport {
            Transport::Ssh(client) => Some(client),
            _ => None,
        }
    }

    pub fn ssh_mut(&mut self) -> Option<&mut crate::ssh::Connection> {
        match &mut self.transport {
            Transport::Ssh(client) => Some(client),
            _ => None,
        }
    }

    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        #[cfg(terra_perf)]
        let start = Instant::now();
        let result = match &self.transport {
            Transport::Hosted(host) => host.stream.input(bytes),
            Transport::Ssh(client) => client.input(bytes),
            Transport::Shared(client) => client.input(bytes),
        };
        #[cfg(terra_perf)]
        crate::perf::input(bytes.len(), start.elapsed());
        result.inspect_err(|e| crate::diagnostics::error("terminal.input", e.kind()))
    }

    pub fn resize(&mut self, size: Size, old: Size) -> io::Result<()> {
        if !self.screen.closed && (size.cols != old.cols || size.rows != old.rows) {
            match &self.transport {
                Transport::Hosted(host) => host.stream.resize(size.cols, size.rows),
                Transport::Ssh(client) => client.resize(size.cols, size.rows),
                Transport::Shared(client) => client.resize(size.cols, size.rows),
            }
            .inspect_err(|e| crate::diagnostics::error("terminal.resize", e.kind()))?;
        }
        self.screen.resize(size);
        Ok(())
    }

    pub fn update(&mut self) -> io::Result<Option<Duration>> {
        let screen = &mut self.screen;
        if screen.closed {
            return Ok(None);
        }
        #[cfg(terra_perf)]
        let (started, mut bytes, mut commits) = (Instant::now(), 0, 0);
        // Rearm before receiving: a concurrent enqueue either belongs to this
        // bounded batch or leaves a wake for the next, even when minimized.
        let mut received = 0;
        let mut receive = |frame: Frame<'_>| -> io::Result<()> {
            let data = match frame {
                Frame::Attached(stream) => {
                    screen.attach(stream.pages.is_some(), self.scrollback_rows);
                    self.stream = *stream;
                    return Ok(());
                }
                Frame::Bytes(data) => data,
            };
            #[cfg(terra_perf)]
            {
                bytes += data.len();
            }
            let mut result = Ok(());
            self.stream.decoder.feed(data, |record| {
                if result.is_err() {
                    return;
                }
                match record {
                    Output::Bytes(data) => screen.feed(data),
                    Output::Commit(mark) => {
                        #[cfg(terra_perf)]
                        {
                            commits += 1;
                        }
                        result = screen.commit(mark);
                    }
                    Output::Activity(state, initial) => {
                        self.notify |= activity::alert(state, self.activity, initial);
                        self.activity = state;
                    }
                }
            })?;
            result
        };
        match &mut self.transport {
            Transport::Ssh(client) => {
                (received, screen.closed) = client.drain(|data| screen.feed(data))?;
            }
            Transport::Shared(client) => {
                (received, screen.closed) = client.drain(receive)?;
            }
            Transport::Hosted(host) => {
                host.reader.wake_pending.swap(false, Ordering::AcqRel);
                for _ in 0..BUFFERS {
                    match host.output.try_recv() {
                        Ok(result) => {
                            let (buf, n) = result.inspect_err(|e| host.log.end("read", Some(e)))?;
                            host.log.received(n);
                            receive(Frame::Bytes(&buf[..n]))
                                .inspect_err(|e| host.log.end("decode", Some(e)))?;
                            let _ = host.recycle.send(buf);
                            received += 1;
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            screen.closed = true;
                            break;
                        }
                    }
                }
            }
        }
        if received != 0 {
            // Titles are display-only. Never surface notification bodies,
            // copy to the clipboard or execute shell actions.
            let mut commands = false;
            for event in screen.term.take_events() {
                match event {
                    Event::Title(mut title) => {
                        // Winc caps OSC titles. Keep them on one line and block
                        // bidi overrides that could reorder the session suffix.
                        title.retain(|c| {
                            !c.is_control()
                                && !matches!(c,
                                    '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                                )
                        });
                        self.title = title;
                    }
                    Event::Link(id, uri) => {
                        // Winc bounds and interns OSC 8 destinations for this emulator.
                        screen.links.insert(id, uri);
                    }
                    Event::Cwd(path) => {
                        // OSC 7 is a display hint, not a trusted path to open or replay.
                        self.directory = String::from_utf8(path).ok().filter(|s| {
                            !s.trim().is_empty() && !s.contains(|c: char| {
                                c.is_control()
                                    || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                            })
                        });
                    }
                    Event::Notify { .. } => self.notify = true,
                    Event::Command(_) => commands = true,
                    _ => {}
                }
            }
            if commands {
                let _ = screen.term.take_blocks();
            }
        }
        // Don't wait for a synchronized frame or another read: changing the
        // palette can itself enqueue a light/dark notification (mode 2031).
        let responses = screen.term.take_responses();
        if !responses.is_empty() && !screen.closed {
            match &self.transport {
                Transport::Hosted(host) => host
                    .stream
                    .input(&responses)
                    .inspect_err(|e| host.log.end("reply", Some(e)))?,
                Transport::Ssh(client) => client.input(&responses)?,
                Transport::Shared(client) => client.input(&responses)?,
            }
        }
        #[cfg(terra_perf)]
        if received != 0 {
            crate::perf::output(bytes, received, commits, started.elapsed());
        }
        if screen.closed {
            let end = self.stream.decoder.finish();
            if let Transport::Hosted(host) = &self.transport {
                match &end {
                    Err(e) => host.log.end("truncated", Some(e)),
                    Ok(()) => host.log.end("eof", None),
                }
            }
            end?;
            if self.stream.pages.take().is_some() {
                screen.pending_boundary = None;
                screen.archive = None;
            } else {
                screen.publish();
            }
            screen.viewport((0, 0), 0, true);
            return Ok(None);
        }
        if let Some(pages) = &mut self.stream.pages {
            // Never flush a split snapshot at the end of an arbitrary read.
            // Only a marker or a synchronized-output deadline may publish.
            let delay = if screen.deadline.is_some() && screen.term.syncing() {
                screen.flush(Instant::now())
            } else {
                None
            };
            let visible = screen.visible_history();
            if let Some(result) = pages.poll() {
                screen
                    .archive
                    .as_mut()
                    .unwrap()
                    .accept(result, visible.clone());
                screen.content_revision += 1;
                screen.invalidate();
            }
            let archive = screen.archive.as_mut().unwrap();
            if let Some((before, rows)) = archive.request(visible) {
                let mark = archive.mark;
                // Following live output needs just the newly exposed line,
                // not a fresh page of overlapping history on every commit.
                let rows = if screen.offset == 0 { 1 } else { rows };
                if pages.request(mark.generation, before, rows).is_ok() {
                    archive.pending = Some((mark.generation, before, mark.sequence));
                } else {
                    archive.failed = true;
                    screen.invalidate();
                }
            }
            return Ok(delay);
        }
        if received == 0 && screen.deadline.is_none() {
            return Ok(None);
        }
        Ok(screen.flush(Instant::now()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(rows: u16) -> Size {
        Size {
            cols: 8,
            rows,
            width: 80,
            height: rows * 16,
        }
    }

    #[test]
    #[ignore = "requires RECONSOLE_TEST_HOST pointing to the persistent OpenConsole.exe"]
    fn cmd_cd_changes_which_file_a_relative_link_opens() -> io::Result<()> {
        use crate::text::{
            Point,
            links::{self, Target},
        };
        use reconsole::{Runtime, windows::WindowsBackend};
        use std::{fs, path::PathBuf, thread};

        let host = PathBuf::from(std::env::var_os("RECONSOLE_TEST_HOST").unwrap());
        let ns = format!("terra-link-{}", std::process::id());
        let runtime = Runtime::from_backend(WindowsBackend::with_host_directory(
            &ns,
            host.parent().unwrap(),
        )?)?;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let child = root.join("next folder");
        fs::create_dir(&child)?;
        fs::write(root.join("marker.txt"), "launch")?;
        fs::write(child.join("marker.txt"), "child")?;
        let session = runtime
            .launch()
            .remember(false)
            .cwd(root)
            .start("cmd.exe", &["/d", "/k", "prompt $P$G"])?;
        let info = session.info()?;
        let pid = info.host.unwrap().pid;
        struct Guard(reconsole::Session, u32);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = self.0.terminate_for(self.1);
            }
        }
        let guard = Guard(session, pid);
        let size = Size {
            cols: 130,
            rows: 18,
            width: 1040,
            height: 360,
        };
        let thread = thread::current();
        let wake = Waker::new(move || thread.unpark());
        let mut term = Terminal::open(
            guard.0.attach_view_for(pid, size.cols, size.rows)?,
            size,
            wake,
            100,
        )?;
        term.screen.file_root = info.cwd.map(links::Folder::new);
        for (command, prompt, expected) in [
            ("echo ./marker.txt\r", root, "launch"),
            (
                "cd \"next folder\"\recho ./marker.txt\r",
                child.as_path(),
                "child",
            ),
            ("cd ..\recho ./marker.txt\r", root, "launch"),
        ] {
            let previous = term.screen.first_visible() + u64::from(term.screen.cursor.row);
            term.input(command.as_bytes())?;
            let until = Instant::now() + Duration::from_secs(5);
            let prompt = format!("{}>", prompt.display());
            loop {
                term.update()?;
                let screen = &term.screen;
                let row = usize::from(screen.cursor.row);
                // cmd separates output and the next prompt with a blank line.
                if screen.line(row).text.trim_end() == prompt
                    && let Some(output) = (0..row).rev().find(|&i| {
                        screen.first_visible() + i as u64 >= previous
                            && screen.line(i).text.trim_end() == "./marker.txt"
                    })
                {
                    let point = Point {
                        row: screen.first_visible() + output as u64,
                        col: 4,
                    };
                    let Target::File(file) = links::at(screen, point).unwrap().target else {
                        panic!("not a file")
                    };
                    assert_eq!(fs::read_to_string(file)?, expected);
                    break;
                }
                assert!(
                    Instant::now() < until && !screen.closed,
                    "missing output or prompt: {prompt}, got {:?}",
                    (0..=row).map(|i| &screen.line(i).text).collect::<Vec<_>>()
                );
                thread::park_timeout(Duration::from_millis(15));
            }
        }
        Ok(())
    }

    #[test]
    fn changing_palette_without_changing_skin_updates_live_color_queries() {
        let mut screen = Screen::new(size(2));
        let mut colors = schemes::resolve("", &[], screen.skin);
        colors.foreground = [0x12, 0x34, 0x56];
        colors.background = [0xff, 0xee, 0xdd];
        colors.cursor = [0x10, 0x20, 0x30];
        colors.ansi[13] = [0xab, 0xcd, 0xef];
        screen.set_appearance(screen.skin, colors);
        screen.feed(b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b]12;?\x1b\\\x1b]4;13;?\x1b\\");
        assert_eq!(
            screen.term.take_responses(),
            b"\x1b]10;rgb:1212/3434/5656\x1b\\\x1b]11;rgb:ffff/eeee/dddd\x1b\\\
              \x1b]12;rgb:1010/2020/3030\x1b\\\x1b]4;13;rgb:abab/cdcd/efef\x1b\\"
        );
    }

    #[test]
    fn local_commands_and_preedit_never_type_into_the_shell() {
        use crate::{
            settings::Settings,
            ui::pane::{controls::Controls, input, render::Layout},
        };
        use cpui::{App, Context, Key, Offscreen, Rect, Shortcut, Sizing, Theme, Ui};

        struct Client {
            screen: Option<Screen>,
            settings: Settings,
            controls: Controls,
            sent: Vec<u8>,
            primary: String,
        }
        impl App for Client {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let rect = Rect::new(0., 0., 640., 340.);
                let layout = Layout::new(ui, rect, &self.settings);
                let screen = self.screen.get_or_insert_with(|| {
                    let mut screen = Screen::new(layout.size);
                    screen.feed("first hit\r\n界e\u{301}".as_bytes());
                    for _ in 0..layout.size.rows {
                        screen.feed(b"\r\n");
                    }
                    screen.feed(b"last hit");
                    screen.publish();
                    screen
                });
                let area = ui
                    .custom_area(0, Sizing::FILL, Sizing::FILL)
                    .keys(input::KEYS)
                    .ime()
                    .response();
                self.controls.update(
                    ui,
                    &area,
                    layout,
                    screen,
                    &self.settings,
                    &mut self.sent,
                    &mut self.primary,
                );
            }
        }
        let mut client = Client {
            screen: None,
            settings: Settings::default(),
            controls: Controls::default(),
            sent: Vec::new(),
            primary: String::new(),
        };
        let mut target = Offscreen::new(640., 340., 1.).unwrap();
        let mut ctx = Context::new(Theme::dark());
        for _ in 0..3 {
            ctx.frame(&mut target, &mut client);
        }
        ctx.input.push_shortcut(Shortcut::command('a').shift());
        ctx.frame(&mut target, &mut client);
        ctx.input.push_shortcut(Shortcut::command('c'));
        let copied = ctx.frame(&mut target, &mut client).clipboard.unwrap();
        assert!(copied.starts_with("first hit\r\n界e\u{301}\r\n") && copied.ends_with("last hit"));
        ctx.input.push_shortcut(Shortcut::command('f').shift());
        for _ in 0..3 {
            ctx.frame(&mut target, &mut client);
        }
        ctx.input.text.push_str("HIT");
        ctx.frame(&mut target, &mut client);
        ctx.input.push_shortcut(Shortcut::new(Key::Enter));
        ctx.frame(&mut target, &mut client);
        assert!(client.screen.as_ref().unwrap().offset > 0);
        ctx.input.push_shortcut(Shortcut::new(Key::Escape));
        for _ in 0..2 {
            ctx.frame(&mut target, &mut client);
        }
        ctx.input.preedit = "ni".into();
        let ime = ctx.frame(&mut target, &mut client);
        assert!(ime.ime_area.is_some());
        assert_eq!(client.controls.ime.text, "ni");
        assert_eq!(client.screen.as_ref().unwrap().offset, 0);
        assert!(client.sent.is_empty(), "{:?}", client.sent);
        ctx.input.preedit.clear();
        ctx.input.text.push('你');
        ctx.frame(&mut target, &mut client);
        ctx.input.push_shortcut(Shortcut::command('c'));
        ctx.frame(&mut target, &mut client);
        assert_eq!(client.sent, "你\x03".as_bytes());

        // A remapped find command is local, but the previous key now belongs
        // to the running shell. CPUI must not steal the new key as text.
        let new_find = Shortcut::command('g').shift();
        assert!(
            client
                .settings
                .keybindings
                .set(crate::keymap::Command::Find, Some(new_find))
        );
        ctx.input.push_shortcut(Shortcut::command('f').shift());
        ctx.frame(&mut target, &mut client);
        assert_eq!(client.sent, "你\x03\x06".as_bytes());
        ctx.input.push_shortcut(new_find);
        ctx.frame(&mut target, &mut client);
        assert!(client.controls.find.is_some());
        assert_eq!(client.sent, "你\x03\x06".as_bytes());
    }

    #[test]
    fn embedded_grid_offsets_mouse_and_ime_but_ignores_the_tab_strip() {
        use crate::{
            settings::{ImeMode, Settings},
            ui::pane::{controls::Controls, input, render::Layout},
        };
        use cpui::{App, Context, Offscreen, Rect, Sizing, Theme, Ui};

        struct Client {
            controls: Controls,
            layout: Option<Layout>,
            screen: Screen,
            settings: Settings,
            sent: Vec<u8>,
            primary: String,
            clipboard: Option<&'static str>,
        }
        impl App for Client {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.column().w_fill().h_fill().gap(0).children(|ui| {
                    ui.custom_area(1, Sizing::FILL, 40);
                    let rect = Rect::new(0., 40., 640., 300.);
                    let layout = Layout::new(ui, rect, &self.settings);
                    if self.layout.is_none() {
                        self.screen.resize(layout.size);
                        // A long inverse heading near the parked cursor and a
                        // separate wide inverse caret after a CJK character.
                        self.screen.feed(
                            "\x1b[?25l\x1b[7mheader\x1b[0m\r\n中\x1b[7m界\x1b[0m\x1b[1;7H"
                                .as_bytes(),
                        );
                        self.screen.feed(b"\x1b[?1000h\x1b[?1006h");
                        self.screen.publish();
                        self.layout = Some(layout);
                    }
                    let area = ui
                        .custom_area(0, Sizing::FILL, Sizing::FILL)
                        .keys(input::KEYS)
                        .ime()
                        .response();
                    if let Some(text) = self.clipboard.take() {
                        ui.copy_text(text);
                    }
                    self.controls.update(
                        ui,
                        &area,
                        layout,
                        &mut self.screen,
                        &self.settings,
                        &mut self.sent,
                        &mut self.primary,
                    );
                });
            }
        }
        let mut client = Client {
            controls: Controls::default(),
            layout: None,
            screen: Screen::new(size(4)),
            settings: Settings::default(),
            sent: Vec::new(),
            primary: String::new(),
            clipboard: None,
        };
        let mut target = Offscreen::new(640., 340., 1.).unwrap();
        let mut ctx = Context::new(Theme::dark());
        for _ in 0..3 {
            ctx.frame(&mut target, &mut client);
        }
        let layout = client.layout.unwrap();
        let (w, h) = (layout.cell_width(), layout.cell_height());
        let (x, y) = (layout.grid.x, 40. + layout.grid.y);
        let auto = ctx.frame(&mut target, &mut client).ime_area.unwrap();
        assert_eq!(auto, Rect::new(x + 2. * w, y + h, 2. * w, h));
        client.settings.ime = ImeMode::Native;
        let native = ctx.frame(&mut target, &mut client).ime_area.unwrap();
        assert_eq!((native.x, native.y), (x + 6. * w, y));
        client.settings.ime = ImeMode::Pinned;
        let pinned = ctx.frame(&mut target, &mut client).ime_area.unwrap();
        assert_eq!((pinned.x, pinned.bottom()), (x, y + layout.grid.h));
        client.settings.ime = ImeMode::Auto;
        client.screen.feed(b"\x1b[?25h");
        client.screen.publish();
        assert_eq!(ctx.frame(&mut target, &mut client).ime_area, Some(native));

        ctx.input.pointer = Some((x + 1., 10.));
        ctx.input.scroll = -h;
        ctx.input.secondary = true;
        ctx.frame(&mut target, &mut client);
        assert!(client.sent.is_empty());
        ctx.input.pointer = Some((x + 1., y - 1.));
        ctx.input.scroll = -h;
        ctx.frame(&mut target, &mut client);
        assert!(
            client.sent.is_empty(),
            "blank padding is not a terminal cell"
        );
        ctx.input.pointer = Some((x + 1., y + 1.));
        ctx.input.scroll = -h;
        ctx.frame(&mut target, &mut client);
        assert_eq!(client.sent, b"\x1b[<64;1;1M");
        // Local bindings cannot steal a mouse-aware application's events.
        use crate::keymap::{MouseCommand, TerminalClick};
        client
            .settings
            .keybindings
            .set_mouse(TerminalClick::Middle, MouseCommand::PasteSelection);
        client.primary.push_str("not for the application");
        client.sent.clear();
        ctx.input.secondary = true;
        ctx.frame(&mut target, &mut client);
        ctx.input.middle_pressed = true;
        ctx.input.middle_down = true;
        ctx.frame(&mut target, &mut client);
        ctx.input.middle_released = true;
        ctx.input.middle_down = false;
        ctx.frame(&mut target, &mut client);
        assert_eq!(
            client.sent,
            b"\x1b[<2;1;1M\x1b[<2;1;1m\x1b[<1;1;1M\x1b[<1;1;1m"
        );
        client.sent.clear();
        client.screen.feed(b"\x1b[?1000l\x1b[?2004h");
        client.screen.publish();
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(&mut target, &mut client);
        ctx.input.pointer = Some((x + 3. * w, y + 1.));
        ctx.input.released = true;
        ctx.input.down = false;
        assert!(ctx.frame(&mut target, &mut client).clipboard.is_none());
        assert_eq!(client.primary, "hea");
        ctx.input.secondary = true;
        let copy = ctx.frame(&mut target, &mut client);
        assert_eq!(copy.clipboard.as_deref(), Some("hea"));
        assert!(client.controls.selection.is_none());
        assert!(client.sent.is_empty());
        ctx.input.middle_pressed = true;
        ctx.input.middle_down = true;
        ctx.frame(&mut target, &mut client);
        ctx.input.middle_released = true;
        ctx.input.middle_down = false;
        ctx.frame(&mut target, &mut client);
        assert_eq!(client.sent, b"\x1b[200~hea\x1b[201~");
        client.sent.clear();
        client.clipboard = Some("paste\r\nsafe");
        ctx.input.secondary = true;
        ctx.frame(&mut target, &mut client);
        assert_eq!(client.sent, b"\x1b[200~paste\nsafe\x1b[201~");
        assert_eq!(client.primary, "hea");
        client.sent.clear();
        client
            .settings
            .keybindings
            .set_mouse(TerminalClick::Middle, MouseCommand::Off);
        ctx.input.middle_pressed = true;
        ctx.input.middle_down = true;
        ctx.frame(&mut target, &mut client);
        ctx.input.middle_released = true;
        ctx.input.middle_down = false;
        ctx.frame(&mut target, &mut client);
        assert!(client.sent.is_empty());
    }

    #[test]
    fn byte_only_hosts_keep_absolute_ids_when_their_row_span_exceeds_the_limit() {
        let mut screen = Screen::with_history(size(2), true, 0);
        let next = u64::from(MAX_HISTORY_ROWS) + 750;
        screen
            .commit(Boundary {
                first: 3,
                next,
                ..Boundary::default()
            })
            .unwrap();
        screen.scroll(i32::MAX);
        assert_eq!(screen.top(), 750);
        assert_eq!(screen.range(), 750..next + 2);
        assert_eq!(
            screen
                .archive
                .as_ref()
                .unwrap()
                .request(screen.visible_history()),
            Some((752, 2))
        );
    }

    #[test]
    fn impossible_scroll_ranges_do_not_move_the_viewport() {
        let mut screen = Screen::with_history(size(3), true, 0);
        for (first, next) in [(0, i32::MAX as u64), (u64::MAX - 1, u64::MAX)] {
            let mark = Boundary {
                first,
                next,
                ..Boundary::default()
            };
            assert_eq!(
                screen.commit(mark).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(screen.range(), 0..3);
        }
    }

    #[test]
    fn host_cutoff_connects_old_lines_to_the_grid_once_and_keeps_reader_anchored() {
        use crate::{
            pages::Page,
            text::{self, Point, Span},
        };
        let mut screen = Screen::with_history(size(3), true, 0);
        let mark = Boundary {
            sequence: 10,
            generation: 0,
            first: 0,
            next: 500,
        };
        screen.feed(b"507\r\n508\r\n509");
        screen.commit(mark).unwrap();
        let a = screen.archive.as_ref().unwrap();
        assert_eq!(a.request(screen.visible_history()), None);
        screen.scroll(2);
        let visible = screen.visible_history();
        let a = screen.archive.as_mut().unwrap();
        assert_eq!(a.request(visible.clone()), Some((500, 128)));
        a.pending = Some((0, 500, 10));
        // While the page is in flight, another row scrolls into history.
        screen.feed(b"\r\n510");
        screen
            .commit(Boundary {
                sequence: 11,
                next: 501,
                ..mark
            })
            .unwrap();
        assert_eq!(screen.top(), 498);
        let visible = screen.visible_history();
        let a = screen.archive.as_mut().unwrap();
        a.accept(
            Ok(Page {
                boundary: Boundary {
                    sequence: 11,
                    next: 501,
                    ..mark
                },
                lines: vec![
                    (
                        498,
                        Line {
                            text: "505".into(),
                            ..Default::default()
                        },
                    ),
                    (
                        499,
                        Line {
                            text: "506".into(),
                            ..Default::default()
                        },
                    ),
                ],
            }),
            visible.clone(),
        );
        assert_eq!(a.request(visible.clone()), Some((501, 128)));
        a.pending = Some((0, 501, 11));
        a.accept(
            Ok(Page {
                boundary: Boundary {
                    sequence: 11,
                    next: 501,
                    ..mark
                },
                lines: vec![(
                    500,
                    Line {
                        text: "507".into(),
                        ..Default::default()
                    },
                )],
            }),
            visible,
        );
        assert_eq!(screen.line(0).text, "505");
        assert_eq!(screen.line(2).text, "507");
        let copy = text::selected(
            &screen,
            Span::between(Point { row: 498, col: 0 }, Point { row: 503, col: 3 }),
        );
        assert_eq!(copy, "505\r\n506\r\n507\r\n508\r\n509\r\n510");
        assert_eq!(text::find(&screen, "507")[0].start.row, 500);
        screen.resize(size(4));
        assert_eq!(screen.line(0).text, "505");
        screen
            .commit(Boundary {
                sequence: 12,
                first: 500,
                next: 501,
                ..mark
            })
            .unwrap();
        assert_eq!(screen.top(), 500);
        assert!(screen.history_status().is_some());
        assert_eq!(screen.line(0).text, "507");
        screen.bottom();
        assert_eq!(screen.offset, 0);
        screen.feed(b"\x1b[?1049h\x1b[Halt");
        screen
            .commit(Boundary {
                sequence: 13,
                first: 500,
                next: 501,
                ..mark
            })
            .unwrap();
        screen.scroll(3);
        assert_eq!(screen.offset, 0);
        assert!(text::find(&screen, "507").is_empty());
    }

    #[test]
    fn partial_history_follows_host_commits_but_never_leaks_into_the_alternate_screen() {
        let mut screen = Screen::with_history(size(3), true, 0);
        let mark = Boundary {
            sequence: 10,
            generation: 0,
            first: 20,
            next: 24,
        };
        screen.feed(b"a\r\nb\r\nc");
        screen.commit(mark).unwrap();
        screen.set_slack(0.5);
        assert_eq!(screen.visible_history(), 23..24);
        assert_eq!(screen.scroll_position(), 0.);
        assert_eq!(screen.line(1).text, "a");
        screen.scroll_by(0.75);
        assert_eq!(screen.visible_history(), 22..24);
        assert_eq!(screen.line(4).text, "c");
        screen.scroll_by(10.);
        assert_eq!(screen.scroll_position(), 3.5);
        assert_eq!(screen.visible_history(), 20..24);
        screen.bottom();
        screen.feed(b"\r\nd");
        let next = Boundary {
            sequence: 11,
            next: 25,
            ..mark
        };
        screen.commit(next).unwrap();
        assert_eq!(screen.visible_history(), 24..25);
        assert_eq!(screen.line(1).text, "b");
        screen.feed(b"\x1b[?1049h\x1b[Halt");
        screen
            .commit(Boundary {
                sequence: 12,
                ..next
            })
            .unwrap();
        assert!(screen.visible_history().is_empty());
        assert_eq!(screen.line(0).text, "alt");
        assert_eq!(screen.scroll_limit(), 0.);
        screen.feed(b"\x1b[?1049l");
        screen
            .commit(Boundary {
                sequence: 13,
                ..next
            })
            .unwrap();
        assert_eq!(screen.visible_history(), 24..25);
        assert_eq!(screen.line(1).text, "b");
    }

    #[test]
    fn synchronized_scroll_publishes_the_host_seam_with_the_live_rows() {
        let mut screen = Screen::with_history(size(2), true, 0);
        screen.feed(b"one\r\ntwo");
        screen.commit(Boundary::default()).unwrap();
        screen.feed(b"\x1b[?2026h\r\nthree");
        let mark = Boundary {
            sequence: 1,
            next: 1,
            ..Boundary::default()
        };
        screen.commit(mark).unwrap();
        assert_eq!(screen.line(0).text, "one");
        assert_eq!(screen.scroll_limit(), 0.);
        screen.feed(b"\x1b[?2026l");
        screen.commit(mark).unwrap();
        assert_eq!(screen.line(0).text, "two");
        assert_eq!(screen.scroll_limit(), 1.);
    }

    #[test]
    fn split_sync_frame_publishes_text_and_cursor_together() {
        let mut screen = Screen::new(size(2));
        let now = Instant::now();
        screen.feed(b"old");
        screen.flush(now);
        screen.feed(b"\x1b[?2026h\rnew\xe7");
        assert_eq!(screen.flush(now), Some(SYNC_TIMEOUT));
        assert_eq!(screen.line(0).text, "old");
        screen.feed(b"\x95\x8c\x1b[?25l\x1b[?2026");
        screen.flush(now);
        assert_eq!(screen.line(0).text, "old");
        assert!(screen.cursor.visible);
        screen.feed(b"l");
        assert_eq!(screen.flush(now), None);
        assert_eq!(screen.line(0).text, "new界");
        assert!(!screen.cursor.visible);
    }

    #[test]
    fn unfinished_sync_expires_without_another_read() {
        let mut screen = Screen::new(size(2));
        let now = Instant::now();
        screen.feed(b"\x1b[?2026ha");
        screen.flush(now);
        screen.feed(b"b");
        screen.flush(now + SYNC_TIMEOUT / 2);
        assert_eq!(screen.line(0).text, "");
        assert_eq!(screen.flush(now + SYNC_TIMEOUT), None);
        assert_eq!(screen.line(0).text, "ab");
    }

    #[test]
    fn fractional_scroll_stays_anchored_across_output_and_clamps_at_both_ends() {
        let mut screen = Screen::new(size(3));
        screen.feed_frame(b"a\r\nb\r\nc\r\nd\r\ne\r\nf\r\ng");
        screen.scroll_by(0.25);
        assert_eq!(screen.line(0).text, "d");
        assert_eq!(screen.line(3).text, "g");
        screen.feed_frame(b"\r\nh");
        assert_eq!(screen.scroll_position(), 1.25);
        assert_eq!(screen.line(0).text, "d");
        assert_eq!(screen.line(3).text, "g");
        screen.scroll_by(2.25);
        assert_eq!(screen.line(0).text, "b");
        assert_eq!(screen.line(3).text, "e");
        screen.scroll_by(100.);
        assert_eq!(screen.line(0).text, "a");
        assert_eq!(screen.visible_rows(), 3);
        screen.scroll_by(-100.);
        assert_eq!(screen.scroll_position(), 0.);
        assert_eq!(screen.line(2).text, "h");
        screen.scroll_by(0.5);
        screen.feed_frame(b"\x1b[?1049h\x1b[Halt");
        assert_eq!(screen.scroll_position(), 0.);
        assert_eq!(screen.visible_rows(), 3);
        assert_eq!(screen.line(0).text, "alt");
    }

    #[test]
    fn scroll_deltas_keep_the_view_anchored_until_history_is_cleared() {
        let mut screen = Screen::new(size(3));
        screen.feed(b"a\r\nb\r\nc");
        screen.publish();
        screen.feed(b"\r\nd");
        screen.publish();
        assert_eq!(screen.line(0).text, "b");
        screen.scroll(1);
        assert_eq!(screen.line(0).text, "a");
        assert_eq!(screen.line(2).text, "c");
        screen.feed(b"\r\ne");
        screen.publish();
        assert_eq!(screen.line(0).text, "a");
        assert_eq!(screen.line(2).text, "c");
        screen.resize(size(4));
        assert_eq!(screen.line(3).text, "d");
        screen.feed(b"\x1b[3J");
        screen.publish();
        assert_eq!(screen.offset, 0);
        assert_eq!(screen.line(0).text, "b");
        assert_eq!(screen.line(3).text, "e");
    }

    #[test]
    fn a_scrolled_view_follows_the_oldest_retained_line_on_eviction() {
        let mut screen = Screen::with_history(size(2), false, 4);
        screen.feed_frame(b"0\r\n1\r\n2\r\n3\r\n4\r\n5");
        screen.scroll(i32::MAX);
        assert_eq!(screen.line(0).text, "0");
        screen.feed_frame(b"\r\n6\r\n7");
        assert_eq!(screen.line(0).text, "2");
        assert_eq!(screen.line(1).text, "3");
        screen.scroll(i32::MIN);
        assert_eq!(screen.line(0).text, "6");
        assert_eq!(screen.line(1).text, "7");
    }

    #[test]
    fn width_reflow_replaces_cached_history_at_the_same_line_number() {
        let mut screen = Screen::new(size(2));
        screen.feed(b"abcdefgh\r\nij\r\nkl");
        screen.publish();
        screen.scroll(1);
        assert_eq!(screen.line(0).text, "abcdefgh");
        screen.resize(Size {
            cols: 4,
            width: 40,
            ..size(2)
        });
        assert_eq!(screen.line(0).text, "abcd");
        assert_eq!(screen.line(1).text, "efgh");
        screen.bottom();
        assert_eq!(screen.line(1).text, "kl");
    }

    #[test]
    fn alternate_screen_never_displays_primary_history() {
        let mut screen = Screen::new(size(2));
        screen.feed(b"one\r\ntwo\r\nthree");
        screen.publish();
        screen.scroll(1);
        screen.feed(b"\x1b[?1049h\x1b[Halt");
        screen.publish();
        screen.scroll(1);
        assert_eq!(screen.offset, 0);
        assert_eq!(screen.line(0).text, "alt");
        screen.feed(b"\x1b[?1049l");
        screen.publish();
        screen.scroll(1);
        assert_eq!(screen.line(0).text, "one");
        screen.bottom();
        assert_eq!(screen.line(1).text, "three");
    }
}
