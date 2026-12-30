// SPDX-License-Identifier: GPL-3.0-or-later
//! Start or reattach on the registry FIFO before any optional discovery.
use super::*;
use crate::workspace::Work;

pub(super) struct Restore {
    remaining: usize,
    active: Option<String>,
    groups: Vec<SavedGroup>,
    size: Size,
}

impl Restore {
    fn completed(&mut self, work: Work) -> bool {
        if work == Work::Restore {
            self.remaining -= 1;
        }
        self.remaining == 0
    }
}

#[derive(Default)]
enum Scan {
    #[default]
    Idle,
    Pending,
    // A template edit invalidated the snapshot already in flight.
    Restart,
}

#[derive(Default)]
pub(super) struct Discovery {
    scan: Scan,
    shells: Vec<Shell>,
    recent: bool,
}

struct Shell {
    specified: Option<String>,
    cwd: Option<PathBuf>,
    size: Size,
}

impl Shell {
    fn resolve(self, settings: &Settings, local: &[Profile]) -> io::Result<Option<Profile>> {
        // Explicit --profile is independent of menu visibility. A miss must
        // never silently start the user's default instead.
        let p = if let Some(name) = self.specified {
            local.iter().find(|p| p.name == name).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{}: {name}", tr("Profile not found")),
                )
            })?
        } else if let Some(p) = settings.default_shell(local) {
            p
        } else {
            return Ok(None);
        };
        Ok(Some(Profile {
            name: p.name.clone(),
            command: p.command.clone(),
            cwd: self.cwd.or_else(|| p.cwd.clone()),
        }))
    }
}

impl Workspace {
    pub(super) fn connect(&mut self, ui: &Ui<'_>) -> io::Result<()> {
        self.worker = Some(Worker::new(
            self.runtime.clone(),
            ui.waker(),
            History::new(self.instance.clone(), self.catalog.local.clone()),
        )?);
        Ok(())
    }

    pub(super) fn initialize(&mut self, ui: &mut Ui<'_>, size: Size) -> io::Result<()> {
        let Some((launch, cwd)) = self.initial.take() else {
            return Ok(());
        };
        self.connect(ui)?;
        let layout = std::mem::take(&mut self.store.startup);
        match launch {
            Launch::Recent(id) => self.send(Job::Replay(id, size))?,
            Launch::Attach(name) => self.send(Job::Join(name, None, size))?,
            Launch::Local(command) => {
                let name = command
                    .first()
                    .and_then(|p| std::path::Path::new(p).file_stem())
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| io::Error::other(tr("The program name is missing")))?
                    .to_owned();
                self.start(Profile { name, command, cwd }, LaunchHistory::Skip, size)?;
            }
            Launch::Ssh(dest) => self.start(profiles::ssh(&dest)?, LaunchHistory::Skip, size)?,
            Launch::Restore if self.settings.restore && !layout.tabs.is_empty() => {
                crate::diagnostics::event("layout.restore.begin");
                let remaining = layout.tabs.len();
                for mark in layout.tabs {
                    self.send(Job::Join(mark.name.clone(), Some(mark), size))?;
                }
                self.restoring = Some(Restore {
                    remaining,
                    active: layout.active,
                    groups: layout.groups,
                    size,
                });
                self.dirty = true;
            }
            Launch::Restore if !self.settings.open_default_on_startup => {}
            Launch::Profile(name) => self.start_shell(ui, Some(name), cwd, size)?,
            Launch::Restore | Launch::New => self.start_shell(ui, None, cwd, size)?,
        }
        self.warm_catalog()
    }

    pub(super) fn warm_catalog(&mut self) -> io::Result<()> {
        self.refresh_recent();
        if self.catalog.local.is_empty() {
            self.discover()?;
        }
        Ok(())
    }

    pub(super) fn discover(&mut self) -> io::Result<()> {
        if matches!(self.discovery.scan, Scan::Idle) {
            self.send(Job::Local)?;
            self.discovery.scan = Scan::Pending;
        }
        Ok(())
    }

    pub(super) fn reload_profiles(&mut self) -> io::Result<()> {
        self.catalog.local = Default::default();
        if !matches!(self.discovery.scan, Scan::Idle) {
            self.discovery.scan = Scan::Restart;
        }
        self.warm_catalog()
    }

    pub(super) fn refresh_recent(&mut self) {
        self.discovery.recent = true;
    }

    pub(super) fn busy(&self) -> bool {
        !self.discovery.shells.is_empty() || self.worker.as_ref().is_some_and(Worker::busy)
    }

    pub(super) fn cancel_shells(&mut self) {
        self.discovery.shells.clear();
    }

    pub(super) fn start_shell(
        &mut self,
        ui: &mut Ui<'_>,
        specified: Option<String>,
        cwd: Option<PathBuf>,
        size: Size,
    ) -> io::Result<()> {
        let shell = Shell {
            specified,
            cwd,
            size,
        };
        // A completed scan always includes the built-in Command Prompt. Before
        // that, preserve every + / Ctrl+T in order, including the initial CLI.
        if self.catalog.local.is_empty() {
            self.discover()?;
            self.discovery.shells.push(shell);
            return Ok(());
        }
        self.launch_shell(ui, shell)
    }

    fn launch_shell(&mut self, ui: &mut Ui<'_>, shell: Shell) -> io::Result<()> {
        let size = shell.size;
        if let Some(profile) = shell.resolve(&self.settings, &self.catalog.local)? {
            self.start(profile, LaunchHistory::Record, size)
        } else {
            self.settings_target = Some(SettingsTarget::Manage);
            self.action(ui, Action::Settings, size)
        }
    }

    pub(super) fn local_ready(
        &mut self,
        ui: &mut Ui<'_>,
        shared: Vec<Profile>,
        local: std::sync::Arc<[Profile]>,
    ) {
        if self.settings.profiles != shared {
            let first_snapshot = self.catalog.local.is_empty() && self.settings.profiles.is_empty();
            Rc::make_mut(&mut self.settings).replace_profiles(shared);
            if first_snapshot {
                // A restored serial tab already has its live link. Only now
                // can we match its RAW selection against the shared presets.
                for draft in self.tabs.iter_mut().filter_map(|tab| tab.serial.as_mut()) {
                    *draft = self
                        .settings
                        .serials
                        .draft(&self.settings.serial_profile, draft.link.clone());
                }
            }
            if let Some(page) = &mut self.page {
                page.sync(&self.settings);
            }
            self.refresh_recent();
        }
        self.catalog.local = local;
        for shell in std::mem::take(&mut self.discovery.shells) {
            if let Err(e) = self.launch_shell(ui, shell) {
                self.message = Some(e.to_string());
            }
        }
    }

    fn restored(&mut self, ui: &mut Ui<'_>, batch: Restore) -> io::Result<()> {
        crate::diagnostics::event("layout.restore.end");
        if self.tabs.is_empty() && self.settings.open_default_on_startup && !self.close_pending {
            // All saved seats were stale or busy. Never replay those commands.
            return self.start_shell(ui, None, None, batch.size);
        }
        if SPLIT_PANES && !batch.groups.is_empty() {
            let names: Vec<_> = self.tabs.iter().map(|t| t.mark.name.as_str()).collect();
            self.groups.restore(&names, &batch.groups);
        }
        if let Some(name) = batch.active {
            self.select(&name);
        }
        if let Some(i) = self.current() {
            self.groups.select(i);
        }
        self.chrome.reset();
        Ok(())
    }

    pub(super) fn receive(&mut self, ui: &mut Ui<'_>) -> io::Result<()> {
        let mut refresh = false;
        while let Some((work, event)) = self.worker.as_mut().and_then(Worker::receive) {
            if work == Work::Local && matches!(self.discovery.scan, Scan::Restart) {
                self.discovery.scan = Scan::Idle;
                self.discover()?;
                continue;
            }
            match event.and_then(|event| self.apply_event(ui, event)) {
                Ok(changed) => refresh |= changed,
                Err(e) => {
                    if work == Work::Change {
                        self.close_pending = false;
                    } else if work == Work::Local {
                        self.cancel_shells();
                    }
                    self.message = Some(e.to_string());
                }
            }
            if work == Work::Local {
                self.discovery.scan = Scan::Idle;
            }
            // Count the reply even if the bookmark or terminal open failed.
            if let Some(batch) = self.restoring.take_if(|batch| batch.completed(work)) {
                self.restored(ui, batch)?;
            }
        }
        if refresh && self.palette.open() {
            self.palette
                .populate(&self.tabs, &self.settings, &self.catalog);
        }
        // Allow discovery-dependent launches to enter the FIFO before Explorer.
        // Coalesce the startup publication and any newly recorded launches.
        if self.discovery.recent
            && !self.close_pending
            && self.worker.as_ref().is_some_and(|w| w.pending == 0)
        {
            self.send(Job::History(Change::Refresh))?;
            self.discovery.recent = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size {
        cols: 80,
        rows: 24,
        width: 800,
        height: 480,
    };

    #[test]
    fn explorer_directory_and_hidden_named_profile_survive_deferred_selection() {
        let mut settings = Settings {
            default_profile: "tools".into(),
            open_default_on_startup: false,
            ..Default::default()
        };
        let local = [
            Profile {
                name: "cmd".into(),
                command: vec!["cmd.exe".into()],
                cwd: None,
            },
            Profile {
                name: "tools".into(),
                command: vec!["tool.exe".into(), "a b".into()],
                cwd: Some("D:/template".into()),
            },
        ];
        let request = |specified: Option<&str>| Shell {
            specified: specified.map(str::to_owned),
            cwd: Some("C:/work tree".into()),
            size: SIZE,
        };
        let expected = Profile {
            cwd: Some("C:/work tree".into()),
            ..local[1].clone()
        };
        assert_eq!(
            request(None).resolve(&settings, &local).unwrap().unwrap(),
            expected
        );
        settings.disabled.shells.insert("tools".into());
        assert_eq!(
            request(Some("tools"))
                .resolve(&settings, &local)
                .unwrap()
                .unwrap(),
            expected
        );
        assert_eq!(
            request(None)
                .resolve(&settings, &local)
                .unwrap()
                .unwrap()
                .name,
            "cmd"
        );
        assert_eq!(
            request(Some("removed"))
                .resolve(&settings, &local)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        settings.disabled.shells.insert("cmd".into());
        assert!(request(None).resolve(&settings, &local).unwrap().is_none());
    }

    #[test]
    fn failed_bookmarks_release_restore_and_close_before_background_reads() -> io::Result<()> {
        use std::{
            sync::mpsc,
            time::{SystemTime, UNIX_EPOCH},
        };
        let instance = format!(
            "terra-restore-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let runtime = Runtime::open(&instance)?;
        let (tx, rx) = mpsc::channel();
        let wake = cpui::Waker::new(move || {
            let _ = tx.send(());
        });
        let mut worker = Worker::new(
            runtime.clone(),
            wake,
            History::new(instance, Default::default()),
        )?;
        let mut batch = Some(Restore {
            remaining: 2,
            active: None,
            groups: vec![],
            size: SIZE,
        });
        for name in ["gone", "stale"] {
            let mark = Bookmark {
                name: name.into(),
                label: name.into(),
                pid: 42,
                session_id: None,
            };
            worker.send(Job::Join(name.into(), Some(mark), SIZE))?;
            worker.send(Job::Dashboard)?;
        }
        // Consume replies individually, independent of how far the real worker
        // has progressed. Neither an intervening query nor the final pending
        // query belongs to the restore batch.
        for i in 0..4 {
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let (work, event) = worker.receive().unwrap();
            if i % 2 == 0 {
                assert!(event.is_err());
            }
            let finished = batch.take_if(|batch| batch.completed(work));
            assert_eq!(finished.is_some(), i == 2);
            assert_eq!(worker.busy(), i < 2);
        }
        assert!(runtime.is_empty()?);
        drop(worker);
        let directory = runtime.directory().to_owned();
        drop(runtime);
        let _ = std::fs::remove_dir_all(directory);
        Ok(())
    }
}
