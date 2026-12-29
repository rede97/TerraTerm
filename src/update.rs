// SPDX-License-Identifier: GPL-3.0-or-later
//! One background job per application, shared by all native windows.
pub(crate) mod install;
mod release;

use cpui::Ui;
use install::{Cache, Prepared};
use semver::Version;
use std::{
    io,
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(24 * 3600);
const WORKER_ERROR: &str = "Could not start the update worker.";

pub(crate) enum State {
    Idle,
    Checking,
    Current,
    PortableRelease(Version),
    Downloading(u8),
    Ready(Version, Prepared),
    Failed(&'static str),
}

fn current_version() -> Version {
    Version::parse(crate::VERSION).expect("Cargo package version")
}

fn fetch(cache: Option<&Cache>, mut progress: impl FnMut(u8) -> io::Result<()>) -> State {
    let current = current_version();
    let version = match release::latest(&current) {
        Ok(version) if version > current => version,
        Ok(_) => return State::Current,
        Err(e) => {
            crate::diagnostics::error("update.check", e.kind());
            return State::Failed(match e.kind() {
                io::ErrorKind::InvalidData => {
                    "The release has no verifiable Windows x64 installer."
                }
                io::ErrorKind::PermissionDenied => {
                    "GitHub limited the update check. Try again later."
                }
                _ => "Could not check GitHub Releases. Check your connection.",
            });
        }
    };
    let Some(cache) = cache else {
        return State::PortableRelease(version);
    };
    let release = match release::installer(version) {
        Ok(release) => release,
        Err(e) => {
            crate::diagnostics::error("update.checksum", e.kind());
            return State::Failed("The release has no verifiable Windows x64 installer.");
        }
    };
    let mut last = None;
    let result = cache.stage(&release, |percent| {
        if last != Some(percent) {
            progress(percent)?;
            last = Some(percent);
        }
        Ok(())
    });
    match result {
        Ok(file) => {
            crate::diagnostics::event("update.ready");
            State::Ready(release.version, file)
        }
        Err(e) => {
            crate::diagnostics::error("update.stage", e.kind());
            State::Failed(if e.kind() == io::ErrorKind::InvalidData {
                "Installer verification failed. Nothing will be installed."
            } else {
                "Could not download the update. Check the connection and available disk space."
            })
        }
    }
}

pub(crate) struct Client {
    cache: Option<Cache>,
    next: Instant,
    state: State,
    worker: Option<Receiver<State>>,
}

impl Client {
    pub fn new(data: &Path) -> Self {
        Self {
            cache: Cache::for_install(data),
            next: Instant::now(),
            state: State::Idle,
            worker: None,
        }
    }

    pub fn installed(&self) -> bool {
        self.cache.is_some()
    }
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn check(&mut self, ui: &mut Ui<'_>) {
        self.next = Instant::now() + INTERVAL;
        let cache = self.cache.clone();
        let wake = ui.waker();
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("TerraTerm update".into())
            .spawn(move || {
                let report = |state| {
                    tx.send(state).map_err(|_| io::ErrorKind::Interrupted)?;
                    wake.wake();
                    Ok(())
                };
                let result = fetch(cache.as_ref(), |percent| {
                    report(State::Downloading(percent))
                });
                let _ = report(result);
            });
        if spawned.is_ok() {
            self.state = State::Checking;
            self.worker = Some(rx);
        } else {
            self.state = State::Failed(WORKER_ERROR);
        }
        ui.request_repaint();
    }

    fn receive(&mut self) {
        while let Some(rx) = &self.worker {
            self.state = match rx.try_recv() {
                Ok(state) => state,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => State::Failed(WORKER_ERROR),
            };
            if !matches!(self.state, State::Downloading(_)) {
                self.worker = None;
            }
        }
    }

    pub fn poll(&mut self, ui: &mut Ui<'_>) {
        self.receive();
        if self.installed() && self.worker.is_none() && !matches!(self.state, State::Ready(..)) {
            let delay = self.next.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                self.check(ui);
            } else {
                ui.request_repaint_after(delay);
            }
        }
    }

    pub fn on_exit(&mut self) {
        // A minimized window can miss the final repaint. Never run a partial
        // download or wait for a network request while the user is closing.
        self.receive();
        if let State::Ready(_, file) = std::mem::replace(&mut self.state, State::Idle)
            && let Err(error) = file.handoff()
        {
            // The next startup retries after a fresh release and digest check.
            crate::diagnostics::error("update.handoff", error.kind());
        }
    }
}
