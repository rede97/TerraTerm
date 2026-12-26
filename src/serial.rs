// SPDX-License-Identifier: GPL-3.0-or-later
//! Serial sessions, line discipline and COM handles belong to ReConsole.
use crate::{i18n::tr, profiles::Profile};
pub use reconsole::serial::{
    Enter, Flow, Input, Mode, Newline, Parity, Settings, from_command, ports,
};
use serde::{Deserialize, Serialize};
use std::{fmt, io, sync::Arc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Term,
    #[serde(rename = "RAW")]
    Raw,
}

// Shared templates may have the same name as a built-in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    #[default]
    Log,
    #[serde(rename = "AT")]
    At,
    Shared(String),
}

impl Choice {
    pub fn name(&self) -> &str {
        match self {
            Self::Log => "Log",
            Self::At => "AT",
            Self::Shared(name) => name,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedDefault")]
pub struct Defaults {
    pub mode: Kind,
    pub raw: Choice,
}

// Earlier settings stored a single Term, Log, AT or shared name.
#[derive(Deserialize)]
enum SavedDefault {
    Term,
    #[serde(untagged)]
    Current {
        mode: Kind,
        raw: Choice,
    },
    #[serde(untagged)]
    Raw(Choice),
}

impl From<SavedDefault> for Defaults {
    fn from(value: SavedDefault) -> Self {
        match value {
            SavedDefault::Term => Self::default(),
            SavedDefault::Current { mode, raw } => Self { mode, raw },
            SavedDefault::Raw(raw) => Self {
                mode: Kind::Raw,
                raw,
            },
        }
    }
}

impl Defaults {
    pub fn name(&self) -> &str {
        match self.mode {
            Kind::Term => "Term",
            Kind::Raw => self.raw.name(),
        }
    }
}

pub struct Preset {
    pub choice: Choice,
    pub link: Settings,
    pub source: Option<usize>,
}

impl fmt::Display for Preset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.choice.name();
        f.write_str(name)?;
        if self.source.is_some()
            && ["Term", "Log", "AT"]
                .iter()
                .any(|v| name.eq_ignore_ascii_case(v))
        {
            f.write_str(" · ReConsole")?;
        }
        Ok(())
    }
}

/// Decode the host snapshot once, not on each settings or palette frame.
#[derive(Clone)]
pub struct Catalog(pub Arc<[(usize, Preset)]>);

impl Catalog {
    pub fn new(profiles: &[Profile]) -> Self {
        let classics = [(Choice::Log, Mode::LOG), (Choice::At, Mode::AT)]
            .into_iter()
            .map(|(choice, mode)| Preset {
                choice,
                link: Settings {
                    mode,
                    ..Default::default()
                },
                source: None,
            });
        let shared = profiles.iter().enumerate().filter_map(|(i, p)| {
            let mut link = from_command(&p.command)?;
            // Existing VT templates become direct, unmodified text presets in
            // this picker. Never rewrite the host catalog or a replay recipe.
            link.mode.vt = false;
            Some(Preset {
                choice: Choice::Shared(p.name.clone()),
                link,
                source: Some(i),
            })
        });
        Self(classics.chain(shared).enumerate().collect())
    }

    pub fn index(&self, choice: &Choice) -> Option<usize> {
        self.0.iter().position(|(_, p)| p.choice == *choice)
    }

    pub fn for_device(&self, defaults: &Defaults, port: String) -> io::Result<Settings> {
        // Mode changes don't change the UART. Only the text discipline is
        // replaced when a named link is used with Term.
        let mut link = match self.index(&defaults.raw) {
            Some(i) => self.0[i].1.on(port),
            None if defaults.mode == Kind::Term => Settings {
                port,
                ..Default::default()
            },
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{}: {}", tr("Profile not found"), defaults.raw.name()),
                ));
            }
        };
        if defaults.mode == Kind::Term {
            link.mode = Mode::TERM;
        }
        Ok(link)
    }

    pub fn draft(&self, defaults: &Defaults, link: Settings) -> Draft {
        let preferred = self.index(&defaults.raw).unwrap_or(0);
        let index = if link.mode.vt || self.0[preferred].1.matches(&link) {
            preferred
        } else {
            self.0
                .iter()
                .position(|(_, p)| p.matches(&link))
                .unwrap_or(preferred)
        };
        let preset = &self.0[index].1;
        Draft {
            link,
            choice: preset.choice.clone(),
            last_raw: preset.link.mode,
        }
    }
}

impl Preset {
    pub fn on(&self, port: String) -> Settings {
        Settings { port, ..self.link }
    }

    fn matches(&self, s: &Settings) -> bool {
        let p = &self.link;
        (p.mode, p.baud, p.flow, p.bits, p.parity, p.stops)
            == (s.mode, s.baud, s.flow, s.bits, s.parity, s.stops)
    }
}

/// Only link is sent to the host. The other fields remember this tab's
/// RAW selection and unsaved overrides when temporarily switching to VT.
#[derive(Clone)]
pub struct Draft {
    pub link: Settings,
    choice: Choice,
    last_raw: Mode,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            link: Settings::default(),
            choice: Choice::Log,
            last_raw: Mode::LOG,
        }
    }
}

impl Draft {
    pub fn from_preset(p: &Preset) -> Self {
        Self {
            link: p.link.clone(),
            choice: p.choice.clone(),
            last_raw: p.link.mode,
        }
    }

    pub fn switch(&mut self, kind: Kind) {
        match kind {
            Kind::Term if !self.link.mode.vt => {
                self.last_raw = self.link.mode;
                self.link.mode = Mode::TERM;
            }
            Kind::Raw if self.link.mode.vt => self.link.mode = self.last_raw,
            _ => {}
        }
    }

    pub fn selected(&self, catalog: &Catalog) -> Option<usize> {
        let mode = self.link.mode;
        catalog
            .index(&self.choice)
            .filter(|&i| catalog.0[i].1.link.mode == mode)
            .or_else(|| {
                catalog
                    .0
                    .iter()
                    .position(|(_, p)| p.source.is_none() && p.link.mode == mode)
            })
    }

    pub fn choose(&mut self, preset: &Preset) {
        self.choice.clone_from(&preset.choice);
        if preset.source.is_some() {
            self.link = preset.on(std::mem::take(&mut self.link.port));
        } else {
            self.link.mode = preset.link.mode;
        }
    }
}

pub fn description(mode: Mode) -> &'static str {
    match mode {
        Mode::TERM => tr("Term · VT handles input, Enter and display for Linux and U-Boot."),
        Mode::LOG => tr("Log · Device output with bare LF normalized to CRLF."),
        Mode::AT => tr("AT · Local line editing and echo. Enter sends CRLF."),
        _ => tr("RAW · Text processing without VT interpretation, not binary passthrough."),
    }
}

pub fn profile(s: &Settings) -> String {
    let flow = match s.flow {
        Flow::None => tr("No flow control"),
        Flow::Hardware => "RTS/CTS",
        Flow::Software => "XON/XOFF",
    };
    let parity = match s.parity {
        Parity::None => 'N',
        Parity::Odd => 'O',
        Parity::Even => 'E',
    };
    let mode = match s.mode {
        Mode::TERM => "Term",
        Mode::LOG => "RAW · Log",
        Mode::AT => "RAW · AT",
        _ => "RAW",
    };
    let mut label = format!(
        "{mode} · {} · {}{parity}{} · {flow}",
        s.baud, s.bits, s.stops
    );
    if !matches!(s.mode, Mode::TERM | Mode::LOG | Mode::AT) {
        use fmt::Write;
        let input = match s.mode.input {
            Input::Direct => tr("Direct"),
            Input::Echo => tr("Local echo"),
            Input::Line => tr("Line editing"),
        };
        let enter = match s.mode.enter {
            Enter::Cr => "CR",
            Enter::Lf => "LF",
            Enter::CrLf => "CRLF",
        };
        let _ = write!(label, " · {input} / {enter} / {}", newline(s.mode.newline));
    }
    label
}

pub fn newline(n: Newline) -> &'static str {
    match n {
        Newline::Keep => tr("Keep unchanged"),
        Newline::CrInLf => tr("Bare LF → CRLF"),
        Newline::LfInCr => tr("Every CR → CRLF"),
        Newline::CrLf => tr("Force CRLF"),
        Newline::Lf => tr("Force LF"),
        Newline::Cr => tr("Force CR"),
        Newline::Strip => tr("Remove CR and LF"),
    }
}

pub fn title(s: &Settings) -> String {
    format!("{} - {}", s.port, profile(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_defaults_load_and_term_keeps_its_previous_raw_choice() {
        for (old, kind, choice) in [
            (r#""Term""#, Kind::Term, Choice::Log),
            (r#""Log""#, Kind::Raw, Choice::Log),
            (r#""AT""#, Kind::Raw, Choice::At),
            (
                r#"{"Shared":"Modem"}"#,
                Kind::Raw,
                Choice::Shared("Modem".into()),
            ),
        ] {
            let mut defaults: Defaults = serde_json::from_str(old).unwrap();
            assert_eq!(
                defaults,
                Defaults {
                    mode: kind,
                    raw: choice.clone()
                }
            );
            defaults.mode = Kind::Term;
            let restored: Defaults =
                serde_json::from_slice(&serde_json::to_vec(&defaults).unwrap()).unwrap();
            assert_eq!(restored.raw, choice);
            assert_eq!(restored.mode, Kind::Term);
        }
    }

    #[test]
    fn term_round_trip_preserves_custom_raw_edits_and_physical_link() {
        let link = Settings {
            port: "COM4".into(),
            mode: Mode {
                input: Input::Echo,
                enter: Enter::Lf,
                newline: Newline::Strip,
                vt: false,
            },
            baud: 57600,
            flow: Flow::Hardware,
            bits: 7,
            parity: Parity::Odd,
            stops: 2,
        };
        let profile = Profile {
            name: "sensor".into(),
            command: reconsole::serial::profile_command(&link).unwrap(),
            cwd: None,
        };
        let catalog = Catalog::new(&[profile]);
        let mut defaults = Defaults {
            mode: Kind::Raw,
            raw: Choice::Shared("sensor".into()),
        };
        let mut draft = catalog.draft(
            &defaults,
            catalog.for_device(&defaults, "COM4".into()).unwrap(),
        );
        assert_eq!(draft.link, link);
        assert_eq!(draft.selected(&catalog), catalog.index(&defaults.raw));
        draft.link.mode.newline = Newline::LfInCr;
        assert_eq!(draft.selected(&catalog), None);
        draft.switch(Kind::Term);
        defaults.mode = Kind::Term;
        assert_eq!(
            draft.link,
            catalog.for_device(&defaults, "COM4".into()).unwrap()
        );
        assert_eq!(draft.link.mode, Mode::TERM);
        draft.link.baud = 9600;
        draft.switch(Kind::Raw);
        assert_eq!(
            draft.link,
            Settings {
                baud: 9600,
                mode: Mode {
                    newline: Newline::LfInCr,
                    ..link.mode
                },
                ..link.clone()
            }
        );
        for (choice, mode) in [(Choice::At, Mode::AT), (Choice::Log, Mode::LOG)] {
            draft.choose(&catalog.0[catalog.index(&choice).unwrap()].1);
            assert_eq!(
                draft.link,
                Settings {
                    baud: 9600,
                    mode,
                    ..link.clone()
                }
            );
        }
    }

    #[test]
    fn vt_templates_are_projected_as_raw_without_mutating_host_or_history() {
        let link = Settings {
            baud: 38400,
            ..Default::default()
        };
        let host = Profile {
            name: "Term".into(),
            command: reconsole::serial::profile_command(&link).unwrap(),
            cwd: None,
        };
        let catalog = Catalog::new(std::slice::from_ref(&host));
        assert!(catalog.0.iter().all(|(_, p)| !p.link.mode.vt));
        let mut draft = catalog.draft(&Defaults::default(), link.clone());
        assert_eq!(draft.link.mode, Mode::TERM);
        draft.switch(Kind::Raw);
        draft.choose(&catalog.0[catalog.index(&Choice::Shared("Term".into())).unwrap()].1);
        assert_eq!(
            draft.link.mode,
            Mode {
                vt: false,
                ..Mode::TERM
            }
        );
        assert_eq!(from_command(&host.command).unwrap(), link);
    }
}
