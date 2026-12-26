// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared templates have no working directory. Only send the edited record;
//! another client may have changed unrelated entries since this snapshot.
use super::Profile;
use crate::settings::Settings;
use reconsole::{Profile as Template, Runtime};
use std::io;

pub fn load(runtime: &Runtime) -> io::Result<Vec<Profile>> {
    Ok(runtime
        .profiles()?
        .into_iter()
        .map(|p| Profile {
            name: p.name,
            command: p.command,
            cwd: None,
        })
        .collect())
}

fn template(p: &Profile) -> Template {
    Template {
        name: p.name.clone(),
        command: p.command.clone(),
    }
}

pub fn apply(runtime: &Runtime, old: &[Profile], new: &[Profile]) -> io::Result<()> {
    let i = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    match (&old[i..], &new[i..]) {
        ([], [added]) => runtime.create_profile(&template(added)),
        ([deleted, tail @ ..], rest) if tail == rest => runtime.remove_profile(&template(deleted)),
        ([original, a @ ..], [updated, b @ ..]) if a == b => {
            runtime.update_profile(&template(original), &template(updated))
        }
        _ => Err(io::Error::other("Expected a single profile edit")),
    }
}

pub fn migrate(runtime: &Runtime, settings: &mut Settings) -> io::Result<()> {
    let mut saved = runtime.profiles()?;
    if let Some(link) = settings.legacy_serial.take() {
        use crate::serial::{Choice, Kind, Mode};
        let normal = crate::serial::Settings {
            port: link.port.clone(),
            mode: link.mode,
            ..Default::default()
        };
        settings.serial_profile.mode = if link.mode.vt { Kind::Term } else { Kind::Raw };
        settings.serial_profile.raw =
            if normal == link && matches!(link.mode, Mode::TERM | Mode::LOG | Mode::AT) {
                if link.mode == Mode::AT {
                    Choice::At
                } else {
                    Choice::Log
                }
            } else {
                let command = reconsole::serial::profile_command(&link)?;
                if let Some(p) = saved.iter().find(|p| p.command == command) {
                    Choice::Shared(p.name.clone())
                } else {
                    let p = Template {
                        name: format!("Serial {}", link.baud),
                        command,
                    };
                    Choice::Shared(import(runtime, &mut saved, p)?)
                }
            };
    }
    for original in &settings.profiles {
        let name = import(runtime, &mut saved, template(original))?;
        if settings.default_profile == original.name.trim() {
            settings.default_profile = name;
        }
    }
    Ok(())
}

fn import(runtime: &Runtime, saved: &mut Vec<Template>, mut p: Template) -> io::Result<String> {
    let original = std::mem::take(&mut p.name);
    let name = original.trim();
    for n in 1.. {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        p.name = name.chars().take(64 - suffix.len()).collect();
        p.name.push_str(&suffix);
        if let Some(other) = saved.iter().find(|t| t.matches(&p.name)) {
            if other.command != p.command {
                continue;
            }
            p.name.clone_from(&other.name);
        } else if let Err(e) = runtime.create_profile(&p) {
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(e);
            }
            // A second window may have just imported this same profile.
            *saved = runtime.profiles()?;
            let Some(other) = saved
                .iter()
                .find(|t| t.matches(&p.name) && t.command == p.command)
            else {
                continue;
            };
            p.name.clone_from(&other.name);
        } else {
            saved.push(p.clone());
        }
        return Ok(p.name);
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_is_repeatable_and_never_replaces_another_clients_default() {
        let id = format!(
            "terra-migrate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let runtime = Runtime::open(&id).unwrap();
        let remote = Template {
            name: "TOOLS".into(),
            command: vec!["other.exe".into()],
        };
        runtime.create_profile(&remote).unwrap();
        let legacy = r#"{"default_profile":"tools","profiles":[{"name":"tools","command":["cmd.exe","/d"]}]}"#;
        for _ in 0..2 {
            let mut settings: Settings = serde_json::from_str(legacy).unwrap();
            migrate(&runtime, &mut settings).unwrap();
            assert_eq!(settings.default_profile, "tools (2)");
            assert!(
                serde_json::to_value(settings)
                    .unwrap()
                    .get("profiles")
                    .is_none()
            );
        }
        let old_serial = r#"{"serial":{"port":"COM14","baud":9600,"bits":8,"parity":"None","stops":1,"mode":"At","flow":"Hardware"}}"#;
        let mut s: Settings = serde_json::from_str(old_serial).unwrap();
        migrate(&runtime, &mut s).unwrap();
        s.replace_profiles(load(&runtime).unwrap());
        let next = s
            .serials
            .for_device(&s.serial_profile, "COM18".into())
            .unwrap();
        assert_eq!(next.port, "COM18");
        assert_eq!(next.baud, 9600);
        assert_eq!(next.flow, crate::serial::Flow::Hardware);
        assert_eq!(next.mode, crate::serial::Mode::AT);
        let persisted = serde_json::to_string(&s).unwrap();
        assert!(!persisted.contains("COM14"));
        let imported = runtime
            .profiles()
            .unwrap()
            .into_iter()
            .find(|p| p.name == s.serial_profile.name())
            .unwrap();
        runtime.remove_profile(&imported).unwrap();
        let other = Runtime::open(&id).unwrap();
        let old = load(&other).unwrap();
        assert_eq!(old.len(), 2);
        let mut new = old.clone();
        let index = new.iter().position(|p| p.name == "tools (2)").unwrap();
        new[index].command.push("/q".into());
        apply(&runtime, &old, &new).unwrap();
        assert!(apply(&other, &old, &new).is_err());
        new.remove(index);
        apply(&other, &load(&other).unwrap(), &new).unwrap();
        assert_eq!(runtime.profiles().unwrap(), [remote.clone()]);
        runtime.remove_profile(&remote).unwrap();
        let _ = std::fs::remove_dir_all(runtime.directory());
    }
}
