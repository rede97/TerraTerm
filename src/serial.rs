// SPDX-License-Identifier: GPL-3.0-or-later
//! The registration launches a console client, not another copy of the GUI.
//! ReConsole can keep this client and its COM handle alive between attachments.
mod bridge;
mod discipline;

use serde::{Deserialize, Serialize};
use serialport::{DataBits, StopBits};
use std::{env, io, path::Path};

const EXE: &str = "terraterm-serial.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Terminal,
    Log,
    At,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flow {
    None,
    Hardware,
    Software,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Parity {
    None,
    Odd,
    Even,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub port: String,
    pub baud: u32,
    pub mode: Mode,
    pub flow: Flow,
    pub bits: u8,
    pub parity: Parity,
    pub stops: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: "COM1".into(),
            baud: 115200,
            mode: Mode::Terminal,
            flow: Flow::None,
            bits: 8,
            parity: Parity::None,
            stops: 1,
        }
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, crate::i18n::tr(message))
}

// serialport also accepts arbitrary Win32 device paths. Only COM names belong
// in registrations, including when a device isn't currently plugged in.
fn port_number(name: &str) -> Option<u16> {
    let (prefix, digits) = name.split_at_checked(3)?;
    if !prefix.eq_ignore_ascii_case("COM")
        || !matches!(digits.as_bytes().first(), Some(b'1'..=b'9'))
    {
        return None;
    }
    digits.parse().ok()
}

impl Settings {
    fn validate(&self) -> io::Result<(DataBits, StopBits)> {
        port_number(&self.port).ok_or_else(|| invalid("Expected a COM port such as COM1"))?;
        if self.baud == 0 {
            return Err(invalid("Baud rate must be positive"));
        }
        let bits = DataBits::try_from(self.bits).map_err(|_| invalid("Expected 5–8 data bits"))?;
        let stops =
            StopBits::try_from(self.stops).map_err(|_| invalid("Expected 1 or 2 stop bits"))?;
        if bits == DataBits::Five && stops == StopBits::Two {
            return Err(invalid(
                "Windows does not support 5 data bits with 2 stop bits",
            ));
        }
        Ok((bits, stops))
    }
}

pub fn ports() -> io::Result<Vec<String>> {
    let mut ports: Vec<_> = serialport::available_ports()?
        .into_iter()
        .filter_map(|p| port_number(&p.port_name))
        .collect();
    ports.sort_unstable();
    ports.dedup();
    Ok(ports.into_iter().map(|n| format!("COM{n}")).collect())
}

/// Full argv for ReConsole. The SDK handles Windows argv quoting; no shell.
pub fn command(s: &Settings) -> io::Result<Vec<String>> {
    s.validate()?;
    let exe = env::current_exe()?.with_file_name(EXE);
    if !exe.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "{}: {}",
                crate::i18n::tr("Missing serial helper"),
                exe.display()
            ),
        ));
    }
    let exe = exe
        .into_os_string()
        .into_string()
        .map_err(|_| invalid("Invalid helper path"))?;
    Ok(vec![exe, serde_json::to_string(s)?])
}

/// Decode the original registration even if the app moved or the port is gone.
pub fn from_command(args: &[String]) -> Option<Settings> {
    let [exe, options] = args else { return None };
    if !Path::new(exe)
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case(EXE)
    {
        return None;
    }
    let settings: Settings = serde_json::from_str(options).ok()?;
    settings.validate().ok()?;
    Some(settings)
}

/// Entry point of the console-subsystem helper, never called on the UI thread.
pub fn run() -> io::Result<()> {
    let settings = from_command(&env::args().collect::<Vec<_>>())
        .ok_or_else(|| invalid("Invalid TerraTerm serial registration"))?;
    bridge::run(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registrations_are_typed_and_independent_of_the_old_installation() {
        let settings = Settings {
            port: "COM60".into(),
            baud: 921600,
            mode: Mode::At,
            flow: Flow::Hardware,
            bits: 7,
            parity: Parity::Even,
            stops: 2,
        };
        let mut argv = vec![
            r"C:\Old Folder\TerraTerm-Serial.EXE".into(),
            serde_json::to_string(&settings).unwrap(),
        ];
        assert_eq!(from_command(&argv), Some(settings));
        argv[0] = "other.exe".into();
        assert_eq!(from_command(&argv), None);
        argv[0] = EXE.into();
        argv.push("unexpected".into());
        assert_eq!(from_command(&argv), None);
    }

    #[test]
    fn invalid_device_paths_and_unsupported_frames_never_reach_the_driver() {
        for port in [
            "COM0",
            "COM+1",
            "COM1\0x",
            r"\\.\PhysicalDrive0",
            "COM",
            "COM1:",
            "中1",
        ] {
            let s = Settings {
                port: port.into(),
                ..Settings::default()
            };
            assert_eq!(command(&s).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            assert_eq!(
                from_command(&[EXE.into(), serde_json::to_string(&s).unwrap()]),
                None
            );
        }
        for (baud, bits, stops) in [(0, 8, 1), (9600, 4, 1), (9600, 8, 3), (9600, 5, 2)] {
            let s = Settings {
                baud,
                bits,
                stops,
                ..Settings::default()
            };
            assert_eq!(command(&s).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
    }
}
