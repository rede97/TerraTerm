// SPDX-License-Identifier: GPL-3.0-or-later
#![windows_subsystem = "windows"]
use std::{env, io, process::ExitCode};
use terraterm::{Launch, Options};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

const HELP: &str = "TerraTerm · ReConsole\n\nterraterm [--instance NAME] [--cwd DIR] [--new | -- PROGRAM ARGS...]\nterraterm [--instance NAME] --attach NAME\nterraterm [--instance NAME] --ssh USER@HOST\n\nWithout arguments, reconnect regular tabs left open at window close.\n-- PROGRAM and --ssh are temporary and never auto-reconnect.\nCtrl+Shift+P opens commands. Ctrl+W offers end or detach. Ctrl+] detaches.\nArguments are stored by ReConsole; do not put credentials in them.";

fn parse(mut args: impl Iterator<Item = String>) -> io::Result<Option<Options>> {
    let mut opts = Options::default();
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, HELP);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--instance" => opts.instance = args.next().ok_or_else(invalid)?,
            "--cwd" => opts.cwd = Some(std::path::absolute(args.next().ok_or_else(invalid)?)?),
            "--" => {
                let cmd: Vec<_> = args.collect();
                if cmd.first().is_none_or(String::is_empty) {
                    return Err(invalid());
                }
                opts.launch = Launch::Local(cmd);
                break;
            }
            "--attach" | "--new" | "--ssh" => {
                opts.launch = match arg.as_str() {
                    "--new" => Launch::New,
                    "--attach" => Launch::Attach(args.next().ok_or_else(invalid)?),
                    _ => Launch::Ssh(args.next().ok_or_else(invalid)?),
                };
                if args.next().is_some() {
                    return Err(invalid());
                }
                break;
            }
            _ => return Err(invalid()),
        }
    }
    if opts.cwd.is_some() {
        match opts.launch {
            Launch::Restore => opts.launch = Launch::New,
            Launch::Attach(_) | Launch::Ssh(_) => return Err(invalid()),
            _ => {}
        }
    }
    Ok(Some(opts))
}

fn main() -> ExitCode {
    let result = parse(env::args().skip(1)).and_then(|opts| match opts {
        Some(opts) => terraterm::run(opts).map(|_| true),
        None => Ok(false),
    });
    if matches!(result, Ok(true)) {
        return ExitCode::SUCCESS;
    }
    let error = result.err();
    let message = error
        .as_ref()
        .map_or_else(|| HELP.to_owned(), ToString::to_string);
    let wide: Vec<u16> = message.encode_utf16().chain([0]).collect();
    // SAFETY: both strings are terminated and live for the duration of the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            windows_sys::w!("TerraTerm"),
            if error.is_some() { MB_ICONERROR } else { MB_OK },
        );
    }
    if error.is_some() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_attach_never_accepts_a_fallback_program() {
        assert!(
            parse(
                ["--attach", "work", "--", "cmd"]
                    .map(String::from)
                    .into_iter()
            )
            .is_err()
        );
        let opts = parse(
            ["--", "cmd", "--attach", "work"]
                .map(String::from)
                .into_iter(),
        )
        .unwrap()
        .unwrap();
        assert!(matches!(opts.launch,Launch::Local(args) if args == ["cmd","--attach","work"]));
    }
}
