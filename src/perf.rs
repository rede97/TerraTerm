// SPDX-License-Identifier: GPL-3.0-or-later
//! Opt-in, process-wide counters. All panes report on the same UI thread.
use std::{
    cell::RefCell,
    env,
    fs::{self, File},
    io::{self, BufWriter, Seek, Write},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
struct Timing {
    calls: u64,
    total: Duration,
    max: Duration,
}

impl Timing {
    fn add(&mut self, elapsed: Duration) {
        self.calls += 1;
        self.total += elapsed;
        self.max = self.max.max(elapsed);
    }

    fn log(&self, out: &mut impl Write, name: &str) -> io::Result<()> {
        write!(
            out,
            " {name}_n={} {name}_avg_us={:.1} {name}_max_us={:.1}",
            self.calls,
            self.total.as_secs_f64() * 1e6 / self.calls.max(1) as f64,
            self.max.as_secs_f64() * 1e6
        )
    }
}

#[derive(Default)]
struct Sample {
    builds: u64,
    wheels: u64,
    reports: u64,
    in_bytes: u64,
    out_bytes: u64,
    chunks: u64,
    commits: u64,
    publishes: u64,
    changed_rows: u64,
    painted_rows: u64,
    visible_rows: u64,
    write: Timing,
    update: Timing,
    paint_region: Timing,
    frame: Timing,
    layout: Timing,
    paint: Timing,
    wheel_to_output_proxy: Timing,
}

impl Sample {
    fn active(&self) -> bool {
        self.wheels != 0
            || self.write.calls != 0
            || self.out_bytes != 0
            || self.chunks != 0
            || self.commits != 0
            || self.publishes != 0
            || self.paint_region.calls != 0
    }
}

struct Log {
    out: BufWriter<File>,
    lines: u32,
}

impl Log {
    fn open() -> io::Result<Self> {
        let dir = PathBuf::from(
            env::var_os("LOCALAPPDATA")
                .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))?,
        )
        .join("TerraTerm");
        fs::create_dir_all(&dir)?;
        let file = File::create(dir.join(format!("perf-{}.log", std::process::id())))?;
        Ok(Self {
            out: BufWriter::with_capacity(1024, file),
            lines: 0,
        })
    }

    fn record(&mut self, s: &Sample, window: Duration) -> io::Result<()> {
        // Keep one bounded file, restarting after an hour of continuous samples.
        let out = &mut self.out;
        if self.lines == 3600 {
            out.rewind()?;
            out.get_ref().set_len(0)?;
            self.lines = 0;
        }
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        write!(
            out,
            "unix_ms={} window_ms={} builds={} wheels={} reports={} \
            in_bytes={} out_bytes={} chunks={} commits={} publishes={} changed_rows={} \
            painted_rows={} visible_rows={}",
            timestamp.as_millis(),
            window.as_millis(),
            s.builds,
            s.wheels,
            s.reports,
            s.in_bytes,
            s.out_bytes,
            s.chunks,
            s.commits,
            s.publishes,
            s.changed_rows,
            s.painted_rows,
            s.visible_rows
        )?;
        s.write.log(out, "write")?;
        s.update.log(out, "update")?;
        s.paint_region.log(out, "paint_region")?;
        s.frame.log(out, "frame")?;
        s.layout.log(out, "layout")?;
        s.paint.log(out, "paint")?;
        s.wheel_to_output_proxy.log(out, "wheel_to_output_proxy")?;
        writeln!(out)?;
        out.flush()?;
        self.lines += 1;
        Ok(())
    }
}

struct Counters {
    log: Option<Log>,
    since: Instant,
    pending_wheel: Option<Instant>,
    last_frame: Option<Duration>,
    sample: Sample,
}

thread_local! {
    static COUNTERS: RefCell<Counters> = RefCell::new(Counters {
        log: if cfg!(test) { None } else { Log::open().ok() },
        since: Instant::now(),
        pending_wheel: None,
        last_frame: None,
        sample: Sample::default(),
    });
}

impl Counters {
    fn emit(&mut self, now: Instant, shutdown: bool) {
        let window = now.duration_since(self.since);
        self.since = now;
        if (shutdown || self.sample.active())
            && let Some(log) = &mut self.log
            && log.record(&self.sample, window).is_err()
        {
            // A logging failure must not interrupt terminal IO or retry every frame.
            self.log = None;
        }
        self.sample = Sample::default();
    }
}

pub fn wheel(reports: usize) {
    COUNTERS.with_borrow_mut(|c| {
        c.sample.wheels += 1;
        c.sample.reports += reports as u64;
        if reports != 0 {
            c.pending_wheel.get_or_insert_with(Instant::now);
        }
    });
}

pub fn output(bytes: usize, chunks: usize, commits: usize, elapsed: Duration) {
    COUNTERS.with_borrow_mut(|c| {
        let s = &mut c.sample;
        s.out_bytes += bytes as u64;
        s.chunks += chunks as u64;
        s.commits += commits as u64;
        s.update.add(elapsed);
        // Oldest outstanding wheel to the first nonempty update, across windows.
        // Any pane's output qualifies; this is not a response or display latency.
        if bytes != 0
            && let Some(start) = c.pending_wheel.take()
        {
            s.wheel_to_output_proxy.add(start.elapsed());
        }
    });
}

pub fn publish(changed_rows: usize) {
    COUNTERS.with_borrow_mut(|c| {
        c.sample.publishes += 1;
        c.sample.changed_rows += changed_rows as u64;
    });
}

pub fn paint(rows: usize, visible_rows: usize, elapsed: Duration) {
    COUNTERS.with_borrow_mut(|c| {
        c.sample.painted_rows += rows as u64;
        c.sample.visible_rows += visible_rows as u64;
        c.sample.paint_region.add(elapsed);
    });
}

pub fn input(bytes: usize, elapsed: Duration) {
    COUNTERS.with_borrow_mut(|c| {
        c.sample.in_bytes += bytes as u64;
        c.sample.write.add(elapsed);
    });
}

pub fn frame(ui: &mut cpui::Ui<'_>) {
    ui.profile_frames(true);
    COUNTERS.with_borrow_mut(|c| {
        // CPUI can lay out the same frame several times. Its timings cover
        // the last completed frame, including all passes and damaged regions.
        let frame = ui.elapsed();
        if c.last_frame.replace(frame) != Some(frame)
            && let Some(time) = ui.frame_times().last()
        {
            c.sample.frame.add(time.total);
            c.sample.layout.add(time.layout);
            c.sample.paint.add(time.paint);
        }
        let now = Instant::now();
        if now.duration_since(c.since) >= Duration::from_secs(1) {
            c.emit(now, false);
        }
        c.sample.builds += 1;
    });
}

pub fn flush() {
    COUNTERS.with_borrow_mut(|c| c.emit(Instant::now(), true));
}
