// SPDX-License-Identifier: GPL-3.0-or-later
//! One bounded, private directory per process. Never format terminal data, paths,
//! connection parameters or error messages into a report.
mod crash;
mod export;

use std::{
    fs::{self, File},
    io::{self, BufWriter, ErrorKind, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::{
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::{
        Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ},
        System::SystemInformation::OSVERSIONINFOW,
    },
};

pub(crate) use export::{export, has_dump};
const DETAILED: bool = cfg!(debug_assertions) || !env!("CARGO_PKG_VERSION_PRE").is_empty();
const KEEP: usize = 6;
const LOG_BYTES: usize = 256 * 1024;
const REPORTS: &[&str] = &[
    "build.txt",
    "previous.log",
    "events.log",
    "perf.log",
    "crash.log",
];
const DUMP: &str = "crash.dmp";
// Only the desktop entry point opts in to process-global crash hooks and
// storage. Library users and tests may call the same event sites without it.
static RUN: OnceLock<Run> = OnceLock::new();

fn millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn metadata(out: &mut File) -> io::Result<()> {
    writeln!(
        out,
        "TerraTerm {} ({})",
        crate::VERSION,
        std::env::consts::ARCH
    )?;
    writeln!(
        out,
        "built_unix={} started_ms={} detailed={} perf={}",
        env!("TERRATERM_BUILD_UNIX"),
        millis(),
        DETAILED,
        cfg!(terra_perf)
    )?;
    for (name, value) in [
        ("commit", option_env!("GITHUB_SHA")),
        ("reconsole", option_env!("TERRATERM_SDK_VERSION")),
        ("reconsole_commit", option_env!("TERRATERM_SDK_SHA")),
        ("openconsole_core_commit", option_env!("TERRATERM_CORE_SHA")),
    ] {
        if let Some(value) = value {
            writeln!(out, "{name}={value}")?;
        }
    }
    let mut os = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: the supplied structure has the size requested by ntdll.
    if unsafe { RtlGetVersion(&mut os) } == 0 {
        writeln!(
            out,
            "windows={}.{}.{}",
            os.dwMajorVersion, os.dwMinorVersion, os.dwBuildNumber
        )?;
    }
    Ok(())
}

fn plain_dir(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

fn runs(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    if !plain_dir(root) {
        return Err(ErrorKind::InvalidInput.into());
    }
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if let Some((time, pid)) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|s| s.strip_prefix("run-")?.split_once('-'))
            && time.len() == 13
            && time.bytes().all(|c| c.is_ascii_digit())
            && pid.parse::<u32>().is_ok()
            && plain_dir(&path)
        {
            dirs.push(path);
        }
    }
    dirs.sort_unstable_by(|a, b| b.cmp(a));
    Ok(dirs)
}

fn prune(root: &Path) -> io::Result<()> {
    for dir in runs(root)?.into_iter().skip(KEEP) {
        // The owner holds build.txt without delete sharing for its lifetime.
        // Never recurse into an unknown directory or remove unrelated files.
        if fs::remove_file(dir.join("build.txt")).is_ok() {
            for name in REPORTS[1..].iter().chain([&DUMP]) {
                let _ = fs::remove_file(dir.join(name));
            }
            let _ = fs::remove_dir(dir);
        }
    }
    Ok(())
}

struct Run {
    dir: PathBuf,
    _lease: File,
    events: Mutex<Option<Events>>,
}

impl Run {
    fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        if !plain_dir(root) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let dir = root.join(format!("run-{}-{}", millis(), std::process::id()));
        fs::create_dir(&dir)?;
        let mut lease = File::options()
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ)
            .open(dir.join("build.txt"))?;
        metadata(&mut lease)?;
        let _ = prune(root);
        Ok(Self {
            dir,
            _lease: lease,
            events: Mutex::new(None),
        })
    }
}

pub(crate) fn init() {
    let Some(base) = crate::profiles::directory_var("LOCALAPPDATA") else {
        return;
    };
    let data = base.join("TerraTerm");
    if fs::create_dir_all(&data).is_err() || !plain_dir(&data) {
        return;
    }
    if let Ok(run) = Run::open(&data.join("diagnostics")) {
        crash::install(&run.dir);
        if RUN.set(run).is_ok() {
            event("app.start");
        }
    }
}

pub(super) fn directory() -> io::Result<&'static Path> {
    RUN.get()
        .map(|r| r.dir.as_path())
        .ok_or_else(|| ErrorKind::NotFound.into())
}

struct Events {
    out: BufWriter<File>,
    bytes: usize,
}

impl Events {
    fn open(dir: &Path) -> io::Result<Self> {
        let file = File::create_new(dir.join("events.log"))?;
        Ok(Self {
            out: BufWriter::with_capacity(256, file),
            bytes: 0,
        })
    }

    fn record(
        &mut self,
        dir: &Path,
        code: impl std::fmt::Display,
        kind: Option<ErrorKind>,
    ) -> io::Result<()> {
        if self.bytes >= LOG_BYTES {
            fs::rename(dir.join("events.log"), dir.join("previous.log"))?;
            *self = Self::open(dir)?;
        }
        write!(self.out, "{} {code}", millis())?;
        if let Some(kind) = kind {
            write!(self.out, " error={kind:?}")?;
        }
        writeln!(self.out)?;
        self.bytes += self.out.buffer().len();
        self.out.flush()
    }
}

fn record(code: impl std::fmt::Display, kind: Option<ErrorKind>) {
    let Some(run) = RUN.get() else { return };
    let Ok(mut sink) = run.events.lock() else {
        return;
    };
    if sink.is_none() {
        *sink = Events::open(&run.dir).ok();
    }
    if let Some(log) = &mut *sink
        && log.record(&run.dir, code, kind).is_err()
    {
        *sink = None;
    }
}

pub(crate) fn event(code: &'static str) {
    if DETAILED {
        record(code, None);
    }
}

pub(crate) fn error(code: &'static str, kind: ErrorKind) {
    record(code, Some(kind));
}

/// Only numeric counters from the authenticated local host. The same process
/// can outlive many attachments, so report its cumulative counters on rejoin.
pub(crate) fn attached(host: &reconsole::HostInfo) {
    if !DETAILED {
        return;
    }
    let pid = host.pid;
    let vt = host.extra.get("telemetry").and_then(|v| v.get("vt"));
    let counter = |key: &str| vt?.get(key)?.as_u64();
    if let (Some(waits), Some(stalls), Some(timeouts)) = (
        counter("pressure_waits"),
        counter("stall_disconnects"),
        counter("write_timeouts"),
    ) {
        record(
            format_args!(
                "vt.attach pid={pid} waits={waits} stalls={stalls} write_timeouts={timeouts}"
            ),
            None,
        );
    } else {
        record(format_args!("vt.attach pid={pid} flow=unreported"), None);
    }
}

/// Per-view counters, not application output. No allocation or disk I/O per chunk.
pub(crate) struct ViewLog {
    pid: u32,
    opened: std::time::Instant,
    bytes: u64,
    chunks: u64,
    peak: usize,
}

impl ViewLog {
    pub fn new(pid: u32) -> Self {
        Self {
            pid,
            opened: std::time::Instant::now(),
            bytes: 0,
            chunks: 0,
            peak: 0,
        }
    }

    pub fn received(&mut self, n: usize) {
        self.bytes += n as u64;
        self.chunks += 1;
        self.peak = self.peak.max(n);
    }

    pub fn end(&self, stage: &'static str, error: Option<&io::Error>) {
        if DETAILED || error.is_some() {
            record(
                format_args!("vt.{stage} {self}"),
                error.map(io::Error::kind),
            );
        }
    }
}

impl std::fmt::Display for ViewLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "pid={} age_ms={} bytes={} chunks={} peak={}",
            self.pid,
            self.opened.elapsed().as_millis(),
            self.bytes,
            self.chunks,
            self.peak
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_retains_preceding_events_without_exposing_error_messages() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut events = Events::open(dir)?;
        let e = io::Error::new(ErrorKind::PermissionDenied, "private-host.example");
        events.record(dir, "ssh.auth", Some(e.kind()))?;
        events.bytes = LOG_BYTES;
        events.record(dir, "app.exit", None)?;
        let previous = fs::read_to_string(dir.join("previous.log"))?;
        assert!(previous.ends_with(" ssh.auth error=PermissionDenied\n"));
        assert!(!previous.contains("private-host"));
        let current = fs::read_to_string(dir.join("events.log"))?;
        assert!(current.ends_with(" app.exit\n") && !current.contains("ssh.auth"));
        Ok(())
    }

    #[test]
    fn truncated_view_is_correlated_by_pid_without_terminal_or_error_text() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut events = Events::open(dir.path())?;
        let mut view = ViewLog::new(918);
        view.received(16_384);
        view.received(23);
        let err = io::Error::new(ErrorKind::UnexpectedEof, "private window title");
        events.record(
            dir.path(),
            format_args!("vt.truncated {view}"),
            Some(err.kind()),
        )?;
        let log = fs::read_to_string(dir.path().join("events.log"))?;
        assert!(log.contains("vt.truncated pid=918 age_ms="));
        assert!(log.ends_with(" bytes=16407 chunks=2 peak=16384 error=UnexpectedEof\n"));
        assert!(!log.contains("private"));
        Ok(())
    }

    #[test]
    fn cleanup_preserves_other_processes_and_unrelated_files() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let other = Run::open(root)?;
        for i in 0..=KEEP {
            let dir = root.join(format!("run-9000000000000-{i}"));
            fs::create_dir(&dir)?;
            fs::write(dir.join("build.txt"), b"build")?;
            fs::write(dir.join("user.txt"), b"keep")?;
            fs::write(dir.join(DUMP), b"sensitive")?;
        }
        prune(root)?;
        assert!(other.dir.join("build.txt").exists());
        let oldest = root.join("run-9000000000000-0");
        assert!(!oldest.join(DUMP).exists());
        assert_eq!(fs::read(oldest.join("user.txt"))?, b"keep");
        Ok(())
    }
}
