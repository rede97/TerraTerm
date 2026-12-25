// SPDX-License-Identifier: GPL-3.0-or-later
//! Folder history is independent of live sessions and of the settings draft.
//! Only names go into shell links: launching one resolves today's profile.
use crate::{
    profiles::Profile,
    settings::{load, save},
    ui::chrome::jump_list,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

const LIMIT: usize = 20;

pub fn app_id(instance: &str) -> String {
    let mut id = String::from("ReConsole.TerraTerm");
    if instance != "default" {
        id.push('.');
        id.push_str(instance);
    }
    id
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub directory: PathBuf,
    pub profile: String,
}

pub enum Change {
    Refresh,
    Opened(Entry),
    Forget(PathBuf),
    Profile { old: String, new: Option<String> },
    Language,
}

impl Change {
    /// The editor commits one addition, removal or in-place edit at a time.
    pub fn profile_edit(before: &[Profile], after: &[Profile]) -> Option<Self> {
        let (i, old) = before
            .iter()
            .enumerate()
            .find(|(_, p)| !after.iter().any(|q| p.name == q.name))?;
        let new = (before.len() == after.len()).then(|| after[i].name.clone());
        Some(Self::Profile {
            old: old.name.clone(),
            new,
        })
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || a.as_os_str()
            .as_encoded_bytes()
            .eq_ignore_ascii_case(b.as_os_str().as_encoded_bytes())
}

impl Entry {
    pub fn folder_name(&self) -> std::borrow::Cow<'_, str> {
        self.directory
            .file_name()
            .unwrap_or_else(|| self.directory.as_os_str())
            .to_string_lossy()
    }

    fn same_pair(&self, other: &Entry) -> bool {
        self.profile == other.profile && same_folder(&self.directory, &other.directory)
    }
}

fn change(entries: &mut Vec<Entry>, edit: Change) {
    match edit {
        Change::Refresh | Change::Language => return,
        Change::Opened(entry) => {
            entries.retain(|e| !entry.same_pair(e));
            entries.insert(0, entry);
        }
        Change::Forget(dir) => entries.retain(|e| !same_folder(&e.directory, &dir)),
        Change::Profile { old, new } => {
            entries.retain_mut(|e| {
                if e.profile != old {
                    return true;
                }
                let Some(name) = &new else {
                    return false;
                };
                e.profile.clone_from(name);
                true
            });
        }
    }
    entries.truncate(LIMIT);
}

/// Present each directory once, with its latest profile as the quick action.
/// The taskbar still offers every distinct directory + profile pair.
pub fn folders(mut entries: Vec<Entry>) -> Vec<Entry> {
    let mut kept = 0;
    for i in 0..entries.len() {
        if !entries[..kept]
            .iter()
            .any(|e| same_folder(&e.directory, &entries[i].directory))
        {
            entries.swap(kept, i);
            kept += 1;
        }
    }
    entries.truncate(kept);
    entries
}

pub struct History {
    path: PathBuf,
    instance: String,
    published: Option<Vec<Entry>>,
}

impl History {
    pub fn new(dir: &Path, instance: &str) -> Self {
        Self {
            path: dir.join(format!("recent-{instance}.json")),
            instance: instance.into(),
            published: None,
        }
    }

    // Lock a stable sibling; the JSON file itself is atomically replaced.
    fn lock(&self) -> io::Result<File> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.path.with_extension("lock"))?;
        file.lock()?;
        Ok(file)
    }

    pub fn import(&self, profiles: &mut [Profile]) -> io::Result<()> {
        let _lock = self.lock()?;
        let mut entries: Vec<Entry> = load(&self.path)?;
        for profile in profiles {
            if let Some(cwd) = profile.cwd.take() {
                let entry = Entry {
                    directory: std::path::absolute(cwd)?,
                    profile: profile.name.clone(),
                };
                if !entries.iter().any(|e| e.same_pair(&entry)) {
                    entries.push(entry);
                }
            }
        }
        save(&self.path, &entries)
    }

    /// Serialized with other windows' updates on the workspace worker. Windows
    /// may disable recent destinations; that must not disable our folder list.
    pub fn update(&mut self, edit: Change) -> io::Result<Vec<Entry>> {
        let _lock = self.lock()?;
        let mut entries: Vec<Entry> = load(&self.path)?;
        let write = !matches!(edit, Change::Refresh | Change::Language);
        let force = matches!(edit, Change::Language);
        change(&mut entries, edit);
        if write {
            save(&self.path, &entries)?;
        }
        if force || self.published.as_ref() != Some(&entries) {
            if let Ok(removed) =
                jump_list::publish(&app_id(&self.instance), &self.instance, &entries)
            {
                if !removed.is_empty() {
                    entries.retain(|e| !removed.contains(e));
                    save(&self.path, &entries)?;
                }
            }
            self.published = Some(entries.clone());
        }
        Ok(folders(entries))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(dir: &str, name: &str) -> Entry {
        Entry {
            directory: dir.into(),
            profile: name.into(),
        }
    }

    #[test]
    fn folder_menu_and_shell_destinations_have_different_identity() {
        let mut entries = Vec::new();
        for entry in [
            pair("C:/Repo", "omp"),
            pair("C:/Repo", "cmd"),
            pair("D:/Repo", "cmd"),
            pair("c:/repo", "omp"),
        ] {
            change(&mut entries, Change::Opened(entry));
        }
        assert_eq!(
            entries,
            [
                pair("c:/repo", "omp"),
                pair("D:/Repo", "cmd"),
                pair("C:/Repo", "cmd")
            ]
        );
        assert_eq!(folders(entries.clone()), entries[..2]);
        change(
            &mut entries,
            Change::Profile {
                old: "omp".into(),
                new: Some("Agent".into()),
            },
        );
        assert_eq!(entries[0].profile, "Agent");
        change(&mut entries, Change::Forget("C:/REPO".into()));
        assert_eq!(entries, [pair("D:/Repo", "cmd")]);
    }

    #[test]
    fn legacy_profile_paths_are_preserved_once_without_copying_commands() {
        let dir = std::env::temp_dir().join(format!("terra-migrate-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let history = History::new(&dir, "isolated");
        let mut p = Profile {
            name: "omp".into(),
            command: vec!["program".into(), "private argument".into()],
            cwd: Some(dir.clone()),
        };
        for _ in 0..2 {
            p.cwd = Some(dir.clone());
            history.import(std::slice::from_mut(&mut p)).unwrap();
            assert!(p.cwd.is_none());
        }
        let entries: Vec<Entry> = load(&history.path).unwrap();
        assert_eq!(
            entries,
            [Entry {
                directory: dir.clone(),
                profile: "omp".into()
            }]
        );
        assert!(
            !std::fs::read_to_string(history.path)
                .unwrap()
                .contains("private argument")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
