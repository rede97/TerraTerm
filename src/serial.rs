// SPDX-License-Identifier: GPL-3.0-or-later
//! Serial sessions, line discipline and COM handles belong to ReConsole.
use crate::{i18n::tr, profiles::Profile};
pub use reconsole::serial::{
    Enter, Flow, Input, Mode, Newline, Parity, Settings, from_command, ports,
};
use serde::{Deserialize, Serialize};
use std::{fmt, io, sync::Arc};

// A user may already have a shared template called Term, Log or AT. Keep
// those names distinct from the built-ins even when their settings match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    #[default]
    Term,
    Log,
    #[serde(rename = "AT")]
    At,
    Shared(String),
}

impl Choice {
    pub fn name(&self) -> &str {
        match self {
            Self::Term => "Term",
            Self::Log => "Log",
            Self::At => "AT",
            Self::Shared(name) => name,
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
        let classics = [
            (Choice::Term, Mode::TERM),
            (Choice::Log, Mode::LOG),
            (Choice::At, Mode::AT),
        ]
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
            let link = from_command(&p.command)?;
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

    pub fn for_device(&self, choice: &Choice, port: String) -> io::Result<Settings> {
        let i = self.index(choice).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{}: {}", tr("Profile not found"), choice.name()),
            )
        })?;
        Ok(self.0[i].1.on(port))
    }

    pub fn matching(&self, link: &Settings, preferred: &Choice) -> Option<usize> {
        self.index(preferred)
            .filter(|&i| self.0[i].1.matches(link))
            .or_else(|| self.0.iter().position(|(_, p)| p.matches(link)))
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

pub fn description(mode: Mode) -> &'static str {
    match mode {
        Mode::TERM => tr("Term · VT handles input, Enter and display for Linux and U-Boot."),
        Mode::LOG => tr("Log · Device output with bare LF normalized to CRLF."),
        Mode::AT => tr("AT · Local line editing and echo. Enter sends CRLF."),
        _ => tr("Plain text ignores terminal controls. Newline conversion applies only to output."),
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
        Mode::LOG => "Log",
        Mode::AT => "AT",
        _ => tr("Plain text"),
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
