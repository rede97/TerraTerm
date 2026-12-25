use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Profile, arguments, directory_var, working_directory};

// Blank comments in place rather than concatenating tokens around them. A
// pending comma is trailing only if the next real token ends its container.
fn jsonc(input: &mut [u8]) -> Option<Value> {
    let mut comma = None;
    let mut i = 0;
    while i < input.len() {
        match input[i] {
            b'"' => {
                comma = None;
                i += 1;
                while i < input.len() && input[i] != b'"' {
                    i += if input[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'/' if input.get(i + 1) == Some(&b'/') => {
                while i < input.len() && !matches!(input[i], b'\r' | b'\n') {
                    input[i] = b' ';
                    i += 1;
                }
            }
            b'/' if input.get(i + 1) == Some(&b'*') => {
                let end = input[i + 2..].windows(2).position(|p| p == b"*/")? + i + 4;
                input[i..end].fill(b' ');
                i = end;
                continue;
            }
            b',' => comma = Some(i),
            b']' | b'}' => {
                if let Some(index) = comma.take() {
                    input[index] = b' ';
                }
            }
            b if b.is_ascii_whitespace() => {}
            _ => comma = None,
        }
        i += 1;
    }
    serde_json::from_slice(input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input)).ok()
}

#[derive(Default)]
struct Imports {
    entries: Vec<Value>,
    by_guid: HashMap<String, usize>,
}

impl Imports {
    fn read(&mut self, path: &Path) {
        if let Ok(mut data) = fs::read(path) {
            if let Some(root) = jsonc(&mut data) {
                self.merge(root);
            }
        }
    }

    fn merge(&mut self, mut root: Value) {
        let Some(profiles) = root.get_mut("profiles") else {
            return;
        };
        let defaults = profiles
            .get_mut("defaults")
            .map(Value::take)
            .unwrap_or_default();
        let entries = if profiles.is_array() {
            profiles.take()
        } else if let Some(list) = profiles.get_mut("list") {
            list.take()
        } else {
            return;
        };
        let Value::Array(entries) = entries else {
            return;
        };
        for mut entry in entries {
            let Some(fields) = entry.as_object_mut() else {
                continue;
            };
            for key in ["hidden", "startingDirectory"] {
                if let Some(value) = defaults.get(key) {
                    fields.entry(key).or_insert_with(|| value.clone());
                }
            }
            // Settings commonly only override a fragment's name or visibility.
            // Merge by identity before filtering; otherwise a hidden fragment
            // could reappear under its original name.
            let id = fields
                .get("guid")
                .or_else(|| fields.get("updates"))
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty());
            if let Some(id) = id {
                let pos = *self
                    .by_guid
                    .entry(id.to_ascii_lowercase())
                    .or_insert(self.entries.len());
                if let Some(prior) = self.entries.get_mut(pos) {
                    for (key, value) in std::mem::take(fields) {
                        if prior.get(&key).is_none() {
                            prior[key] = value;
                        }
                    }
                    continue;
                }
            }
            self.entries.push(entry);
        }
    }
}

fn profile(entry: &Value, system: &Path, pwsh: Option<&Path>) -> Option<Profile> {
    if entry
        .get("hidden")
        .is_some_and(|v| v.as_bool() != Some(false))
    {
        return None;
    }
    let name = entry["name"].as_str()?.trim();
    if name.is_empty() || name.contains(char::is_control) {
        return None;
    }
    let command = if let Some(line) = entry["commandline"].as_str() {
        arguments(line).ok()?
    } else {
        // Dynamic profiles don't always store their command line. Never treat
        // an unknown profile's display name as an executable.
        let source = entry["source"].as_str().unwrap_or_default();
        let guid = entry["guid"].as_str().unwrap_or_default();
        if guid.eq_ignore_ascii_case("{0caa0dad-35be-5f56-a8ff-afceeeaa6101}") {
            vec![system.join("cmd.exe").to_string_lossy().into_owned()]
        } else if guid.eq_ignore_ascii_case("{61c54bbd-c2c6-5271-96e7-009a87ff44bf}") {
            vec![
                system
                    .join(r"WindowsPowerShell\v1.0\powershell.exe")
                    .to_string_lossy()
                    .into_owned(),
            ]
        } else if source.eq_ignore_ascii_case("Windows.Terminal.Wsl") {
            vec![
                system.join("wsl.exe").to_string_lossy().into_owned(),
                "--distribution".into(),
                name.into(),
            ]
        } else if source.eq_ignore_ascii_case("Windows.Terminal.PowershellCore") {
            vec![pwsh?.to_string_lossy().into_owned()]
        } else {
            return None;
        }
    };
    let cwd = working_directory(entry["startingDirectory"].as_str().unwrap_or_default()).ok()?;
    Some(Profile {
        name: name.into(),
        command,
        cwd,
    })
}

fn fragments(dir: &Path, nested: bool, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if nested && kind.is_dir() {
            fragments(&path, false, files);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            files.push(path);
        }
    }
}

pub(super) fn load(
    system: &Path,
    pwsh: Option<&Path>,
    names: &mut HashSet<String>,
    profiles: &mut Vec<Profile>,
) {
    let mut imports = Imports::default();
    let mut files = Vec::new();
    if let Some(local) = directory_var("LOCALAPPDATA") {
        for subdir in [
            r"Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState",
            r"Packages\Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe\LocalState",
            r"Microsoft\Windows Terminal",
            r"Microsoft\Windows Terminal Preview",
        ] {
            let dir = local.join(subdir);
            imports.read(&dir.join("settings.json"));
            fragments(&dir.join("Fragments"), true, &mut files);
        }
    }
    if let Some(shared) = directory_var("ProgramData") {
        fragments(
            &shared.join(r"Microsoft\Windows Terminal\Fragments"),
            true,
            &mut files,
        );
    }
    files.sort();
    for path in files {
        imports.read(&path);
    }
    for entry in imports.entries {
        let Some(name) = entry["name"].as_str() else {
            continue;
        };
        let key = name.trim().to_lowercase();
        if entry["hidden"] == true {
            names.insert(key);
        } else if !names.contains(&key) {
            if let Some(p) = profile(&entry, system, pwsh) {
                names.insert(key);
                profiles.push(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_override_fragments_without_resurrecting_hidden_profiles() {
        let mut settings = br#"{
            // User overrides of fragment profiles
            "profiles": {
                "defaults": {"startingDirectory": "D:\\workspace",},
                "list": [
                    {"guid": "{a}", "hidden": true},
                    {"guid": "{b}", "name": "Friendly"}, /* keep */
                ],
            },
        }"#
        .to_vec();
        let mut fragments = br#"{"profiles":[
            {"guid":"{A}", "name":"Hidden", "commandline":"secret.exe"},
            {"guid":"{B}", "name":"Tool", "commandline":"tool.exe \"https://test/a/*b*/,]\""},
            {"name":"Not an executable"}
        ]}"#
        .to_vec();
        let mut imports = Imports::default();
        imports.merge(jsonc(&mut settings).unwrap());
        imports.merge(jsonc(&mut fragments).unwrap());
        let profiles: Vec<_> = imports
            .entries
            .iter()
            .filter_map(|p| profile(p, Path::new(""), None))
            .collect();
        assert_eq!(
            profiles,
            [Profile {
                name: "Friendly".into(),
                command: vec!["tool.exe".into(), "https://test/a/*b*/,]".into()],
                cwd: Some(PathBuf::from(r"D:\workspace")),
            }]
        );
    }
}
