// SPDX-License-Identifier: GPL-3.0-or-later
use super::discipline::{AtLine, Display};
use super::{Flow, Mode, Parity, Settings};
use serialport::{COMPort, FlowControl, SerialPort};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Devices::Communication::{DCB, GetCommState, SetCommState},
    Foundation::{ERROR_SEM_TIMEOUT, HANDLE},
    System::Console::*,
};

const RETRY: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(10);
const RATES: &[u32] = &[9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct ConsoleMode(HANDLE, u32);

impl ConsoleMode {
    fn set(which: STD_HANDLE, mode: u32) -> io::Result<Self> {
        let mut old = 0;
        // SAFETY: standard handles are borrowed for the life of the client.
        unsafe {
            let handle = GetStdHandle(which);
            check(GetConsoleMode(handle, &mut old))?;
            check(SetConsoleMode(handle, mode))?;
            Ok(Self(handle, old))
        }
    }
}

impl Drop for ConsoleMode {
    fn drop(&mut self) {
        unsafe { SetConsoleMode(self.0, self.1) };
    }
}

enum Key {
    Text(char),
    Reconnect,
    Baud,
    Newline,
    Help,
}

// ReadConsoleW in VT mode returns the actual terminal input stream. Do not
// use cooked stdin: even Ctrl+C and Ctrl+Z are data for the attached device.
fn keyboard(tx: &SyncSender<io::Result<Key>>) -> io::Result<()> {
    let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let mut utf16 = [0u16; 256];
    let mut pending = 0;
    let mut prefix = false;
    loop {
        let mut n = 0;
        let buf = &mut utf16[pending..];
        // SAFETY: ReadConsoleW writes at most buf.len() UTF-16 code units.
        check(unsafe {
            ReadConsoleW(
                handle,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut n,
                std::ptr::null(),
            )
        })?;
        if n == 0 {
            return Ok(());
        }
        let end = pending + n as usize;
        pending = (0xd800..=0xdbff).contains(&utf16[end - 1]) as usize;
        for c in char::decode_utf16(utf16[..end - pending].iter().copied()) {
            let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
            let key = if prefix {
                prefix = false;
                match c.to_ascii_lowercase() {
                    'q' => return Ok(()),
                    'r' => Key::Reconnect,
                    'b' => Key::Baud,
                    'n' => Key::Newline,
                    '\x01' => Key::Text(c),
                    _ => Key::Help,
                }
            } else if c == '\x01' {
                prefix = true;
                continue;
            } else {
                Key::Text(c)
            };
            if tx.send(Ok(key)).is_err() {
                return Ok(());
            }
        }
        utf16[0] = utf16[end - 1];
    }
}

fn open(s: &Settings) -> io::Result<COMPort> {
    let (bits, stops) = s.validate()?;
    let port = serialport::new(s.port.as_str(), s.baud)
        .data_bits(bits)
        .stop_bits(stops)
        .parity(match s.parity {
            Parity::None => serialport::Parity::None,
            Parity::Odd => serialport::Parity::Odd,
            Parity::Even => serialport::Parity::Even,
        })
        .flow_control(match s.flow {
            Flow::Software => FlowControl::Software,
            Flow::None | Flow::Hardware => FlowControl::None,
        })
        .timeout(Duration::from_millis(20))
        .dtr_on_open(true)
        .open_native()?;

    // serialport 4.10 Hardware holds RTS high instead of handshaking. As in
    // TTerm, raise DTR before enabling RTS and preserve it across baud changes.
    let mut dcb = DCB {
        DCBlength: size_of::<DCB>() as u32,
        ..DCB::default()
    };
    let handle = port.as_raw_handle();
    // SAFETY: the open COMPort owns handle; dcb is live for both calls.
    unsafe {
        check(GetCommState(handle, &mut dcb))?;
        dcb._bitfield = (dcb._bitfield & !(3 << 4)) | (1 << 4); // DTR_CONTROL_ENABLE
        if s.flow == Flow::Hardware {
            dcb._bitfield = (dcb._bitfield & !(3 << 12)) | (2 << 12) | (1 << 2); // RTS handshake + CTS
        }
        check(SetCommState(handle, &dcb))?;
    }
    Ok(port)
}

// All buffered data belongs to one physical connection. Never replay a
// half-edited command or a blocked write to the next device on this COM name.
struct Link {
    port: COMPort,
    line: AtLine,
    tx: VecDeque<u8>,
    display: Display,
}

impl Link {
    fn connect(s: &Settings) -> io::Result<Self> {
        Ok(Self {
            port: open(s)?,
            line: AtLine::default(),
            tx: VecDeque::new(),
            display: Display::new(),
        })
    }

    // One owner for the synchronous Windows handle. Reading only queued
    // bytes avoids blocking a keypress behind an idle ReadFile. ClearCommError
    // (bytes_to_read) also detects USB removal while the device is silent.
    fn pump(&mut self) -> io::Result<(usize, Duration)> {
        let mut wait = POLL;
        if !self.tx.is_empty() {
            if self.tx.len() > 1024 * 1024 {
                return Err(io::Error::other("Serial transmit queue full"));
            }
            match self.port.write(self.tx.as_slices().0) {
                Ok(n) => {
                    self.tx.drain(..n);
                    if n != 0 && !self.tx.is_empty() {
                        wait = Duration::ZERO;
                    }
                }
                // A held CTS or XOFF is backpressure, not a disconnection.
                Err(e) if timeout(&e) => {}
                Err(e) => return Err(e),
            }
        }
        let available = self.port.bytes_to_read()? as usize;
        if available == 0 {
            return Ok((0, wait));
        }
        let buf = self.display.available();
        let len = buf.len().min(available);
        match self.port.read(&mut buf[..len]) {
            Ok(n) => Ok((n, Duration::ZERO)),
            Err(e) if timeout(&e) => Ok((0, wait)),
            Err(e) => Err(e),
        }
    }
}

fn timeout(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::TimedOut || e.raw_os_error() == Some(ERROR_SEM_TIMEOUT as i32)
}

fn help(out: &mut impl Write, mode: Mode) -> io::Result<()> {
    write!(
        out,
        "[Ctrl+A then R reconnect, B baud, Q quit, Ctrl+A send Ctrl+A"
    )?;
    if mode == Mode::At {
        write!(out, ", N toggle CRLF/CR")?;
    }
    write!(out, "]\r\n")
}

pub(super) fn run(mut s: Settings) -> io::Result<()> {
    // Explicit modes: no cooked line editing, local echo, quick edit, mouse
    // events or processed Ctrl+C. Both directions use Unicode console APIs.
    let _input = ConsoleMode::set(
        STD_INPUT_HANDLE,
        ENABLE_EXTENDED_FLAGS | ENABLE_VIRTUAL_TERMINAL_INPUT,
    )?;
    let _output = ConsoleMode::set(
        STD_OUTPUT_HANDLE,
        ENABLE_PROCESSED_OUTPUT
            | ENABLE_WRAP_AT_EOL_OUTPUT
            | ENABLE_VIRTUAL_TERMINAL_PROCESSING
            | DISABLE_NEWLINE_AUTO_RETURN,
    )?;
    let (tx, keys) = mpsc::sync_channel(512);
    std::thread::Builder::new().spawn(move || {
        if let Err(e) = keyboard(&tx) {
            let _ = tx.send(Err(e));
        }
    })?;
    let mut out = io::stdout().lock();
    help(&mut out, s.mode)?;
    let mut link = None;
    let mut retry = Instant::now();
    let mut report = true;
    let mut crlf = true;
    let mut rate = s.baud;
    loop {
        if link.is_none() && Instant::now() >= retry {
            match Link::connect(&s) {
                Ok(opened) => {
                    link = Some(opened);
                    write!(
                        out,
                        "[{} connected, {} baud, {:?}]\r\n",
                        s.port, s.baud, s.mode
                    )?;
                }
                Err(error) => {
                    if report {
                        write!(
                            out,
                            "[{} unavailable: {error}; retrying every 2s]\r\n",
                            s.port
                        )?;
                        report = false;
                    }
                    retry = Instant::now() + RETRY;
                }
            }
        }
        let wait = if let Some(active) = &mut link {
            match active.pump() {
                Ok((count, wait)) => {
                    if count > 0 {
                        active.display.show(count, s.mode, &mut out)?;
                    }
                    wait
                }
                Err(error) => {
                    link = None;
                    write!(
                        out,
                        "\r\n[{} disconnected: {error}; retrying every 2s]\r\n",
                        s.port
                    )?;
                    retry = Instant::now() + RETRY;
                    report = false;
                    RETRY
                }
            }
        } else {
            retry.saturating_duration_since(Instant::now())
        };
        out.flush()?;
        let first = match keys.recv_timeout(wait) {
            Ok(key) => key,
            Err(RecvTimeoutError::Timeout) => continue,
            // Intentional quit or console EOF: drop the COM port; don't retry.
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // Bound each batch so a continuous paste cannot starve serial RX.
        for key in std::iter::once(first).chain(keys.try_iter()).take(256) {
            match key? {
                Key::Text(c) => {
                    let Some(active) = &mut link else { continue };
                    if s.mode == Mode::At && c != '\x01' {
                        active.line.key(c, crlf, &mut active.tx, &mut out)?;
                    } else {
                        active.tx.extend(c.encode_utf8(&mut [0; 4]).bytes());
                    }
                }
                Key::Reconnect => {
                    link = None;
                    retry = Instant::now();
                    report = true;
                    write!(out, "\r\n[Reconnecting {}]\r\n", s.port)?;
                }
                Key::Baud => {
                    rate = RATES
                        .iter()
                        .copied()
                        .find(|&b| b > rate)
                        .unwrap_or(RATES[0]);
                    if let Some(active) = &mut link
                        && let Err(error) = active.port.set_baud_rate(rate)
                    {
                        write!(out, "\r\n[{rate} rejected: {error}]\r\n")?;
                        continue;
                    }
                    s.baud = rate;
                    write!(out, "\r\n[{rate} baud]\r\n")?;
                }
                Key::Newline if s.mode == Mode::At => {
                    crlf = !crlf;
                    write!(out, "\r\n[Enter: {}]\r\n", if crlf { "CRLF" } else { "CR" })?;
                }
                Key::Newline | Key::Help => help(&mut out, s.mode)?,
            }
        }
    }
}
