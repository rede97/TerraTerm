// SPDX-License-Identifier: GPL-3.0-or-later
//! Display projection of the local ReConsole catalog. No client-owned history.
use crate::{
    profiles::{CommandLine, Profile},
    ui::chrome::jump_list,
};
use reconsole::{LaunchInfo, Runtime};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

pub fn app_id(instance: &str) -> String {
    let mut id = String::from("ReConsole.TerraTerm");
    if instance != "default" {
        id.push('.');
        id.push_str(instance);
    }
    id
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub directory: PathBuf,
    pub profile: String,
    pub command: String,
    pub serial: Option<crate::serial::Settings>,
}

pub enum Change {
    Refresh,
    Forget(String),
    Clear,
    Language,
}

pub fn folder_name(path: &Path) -> &str {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_str()
        .unwrap_or_default()
}

// Labels can change when the user renames or edits a profile. Never replay
// by its label: a launch ID always resolves to the original argv at the host.
pub fn profile_name<'a>(profiles: &'a [Profile], command: &'a [String]) -> &'a str {
    profiles
        .iter()
        .find(|p| p.command == command)
        .map(|p| p.name.as_str())
        .or_else(|| Path::new(command.first()?).file_stem()?.to_str())
        .unwrap_or_default()
}

impl Entry {
    fn new(launch: LaunchInfo, profiles: &[Profile]) -> Self {
        if let Some(s) = crate::serial::from_command(&launch.command) {
            return Self {
                id: launch.id,
                directory: PathBuf::from(&s.port),
                profile: crate::serial::profile(&s),
                command: crate::serial::title(&s),
                serial: Some(s),
            };
        }
        let profile = profile_name(profiles, &launch.command).replace(char::is_control, " ");
        Self {
            id: launch.id,
            serial: None,
            directory: launch.cwd,
            profile,
            command: CommandLine(&launch.command)
                .to_string()
                .replace(char::is_control, " "),
        }
    }
}

pub struct History {
    instance: String,
    pub local: Arc<[Profile]>,
    published: Option<Arc<[Entry]>>,
}

impl History {
    pub fn new(instance: String, local: Arc<[Profile]>) -> Self {
        Self {
            instance,
            local,
            published: None,
        }
    }

    pub fn update(&mut self, runtime: &Runtime, edit: Change) -> io::Result<Arc<[Entry]>> {
        match edit {
            Change::Forget(id) => runtime.forget_recent(&id)?,
            Change::Clear => runtime.clear_recent()?,
            Change::Language => self.published = None,
            Change::Refresh => {}
        }
        let mut entries: Vec<_> = runtime
            .recent()?
            .into_iter()
            .map(|launch| Entry::new(launch, &self.local))
            .collect();
        if let Some(previous) = &self.published
            && **previous == entries
        {
            return Ok(previous.clone());
        }
        // Explorer's recent destinations may be disabled by policy. The in-app
        // menu still comes from ReConsole and must remain usable in that case.
        let result = jump_list::publish(&app_id(&self.instance), &self.instance, &entries);
        if let Ok(removed) = &result {
            for id in removed {
                if let Err(error) = runtime.forget_recent(id)
                    && error.kind() != io::ErrorKind::NotFound
                {
                    return Err(error);
                }
            }
            entries.retain(|entry| !removed.contains(&entry.id));
        }
        let entries: Arc<[Entry]> = entries.into();
        if result.is_ok() {
            self.published = Some(entries.clone());
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_history_projects_the_port_not_the_host_directory() {
        let s = crate::serial::Settings {
            port: "COM17".into(),
            mode: crate::serial::Mode::AT,
            baud: 9600,
            flow: crate::serial::Flow::Hardware,
            ..Default::default()
        };
        let launch = LaunchInfo {
            id: "legacy".into(),
            cwd: "D:/old".into(),
            command: vec![
                "terraterm-serial.exe".into(),
                serde_json::to_string(&s).unwrap(),
            ],
            history: 0,
            last_used_ms: 1,
        };
        let row = Entry::new(launch, &[]);
        assert_eq!(row.directory, Path::new("COM17"));
        assert_eq!(row.profile, "RAW · AT · 9600 · 8N1 · RTS/CTS");
        assert_eq!(row.serial, Some(s));
    }

    #[test]
    fn renamed_profiles_match_only_the_original_argument_vector() {
        let mut profile = Profile {
            name: "Build".into(),
            command: vec![r"C:\tools\omp.exe".into(), "a b".into()],
            cwd: None,
        };
        let mut launch = LaunchInfo {
            id: "old".into(),
            cwd: "D:/project".into(),
            command: profile.command.clone(),
            history: 0,
            last_used_ms: 1,
        };
        profile.name = "Renamed".into();
        assert_eq!(
            Entry::new(launch.clone(), std::slice::from_ref(&profile)).profile,
            "Renamed"
        );
        launch.command = vec![r"C:\tools\omp.exe".into(), "a".into(), "b".into()];
        let entry = Entry::new(launch, &[profile]);
        assert_eq!(entry.profile, "omp");
        assert_eq!(entry.command, r"C:\tools\omp.exe a b");
    }
}
