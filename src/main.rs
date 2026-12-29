// SPDX-License-Identifier: GPL-3.0-or-later
#![windows_subsystem = "windows"]
use std::{env, io, process::ExitCode};
use terraterm::{Launch, Options};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

const HELP: &str = "TerraTerm · ReConsole\n\nterraterm [--instance NAME] [--cwd DIR] [--profile NAME | --new | -- PROGRAM ARGS...]\nterraterm [--instance NAME] --attach NAME\nterraterm [--instance NAME] --recent ID\nterraterm [--instance NAME] --ssh USER@HOST\n\nClick a tab number to keep its session running in the background.\nWithout arguments, reconnect persistent tabs left open at window close.\nDefault shortcuts: Ctrl+Shift+P opens commands. Ctrl+W offers end or detach. Ctrl+] detaches.\nArguments are stored by ReConsole; do not put credentials in them.";

fn parse(mut args: impl Iterator<Item = String>) -> io::Result<Option<Options>> {
    let mut opts = Options::default();
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, HELP);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--instance" => opts.instance = args.next().ok_or_else(invalid)?,
            "--cwd" => {
                let path = args.next().filter(|s| !s.is_empty()).ok_or_else(invalid)?;
                opts.cwd = Some(std::path::absolute(path)?);
            }
            "--profile" if matches!(opts.launch, Launch::Restore) => {
                let name = args
                    .next()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(invalid)?;
                opts.launch = Launch::Profile(name);
            }
            "--" if matches!(opts.launch, Launch::Restore) => {
                let cmd: Vec<_> = args.collect();
                if cmd.first().is_none_or(String::is_empty) {
                    return Err(invalid());
                }
                opts.launch = Launch::Local(cmd);
                break;
            }
            "--attach" | "--new" | "--ssh" | "--recent"
                if matches!(opts.launch, Launch::Restore) =>
            {
                opts.launch = match arg.as_str() {
                    "--new" => Launch::New,
                    "--recent" => Launch::Recent(
                        args.next()
                            .filter(|id| reconsole::valid_name(id))
                            .ok_or_else(invalid)?,
                    ),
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
            Launch::Attach(_) | Launch::Ssh(_) | Launch::Recent(_) => return Err(invalid()),
            _ => {}
        }
    }
    Ok(Some(opts))
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--setup-review") {
        args.next();
        return terraterm::review_installation(args);
    }
    let result = parse(args).and_then(|opts| match opts {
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
    fn named_profile_and_working_directory_are_independent_launch_options() {
        for args in [
            ["--cwd", r"C:\work tree", "--profile", "omp dev"],
            ["--profile", "omp dev", "--cwd", r"C:\work tree"],
        ] {
            let options = parse(args.map(String::from).into_iter()).unwrap().unwrap();
            assert!(matches!(options.launch, Launch::Profile(name) if name == "omp dev"));
            assert_eq!(options.cwd.unwrap(), std::path::Path::new(r"C:\work tree"));
        }
        for args in [
            ["--profile", "dev", "--", "cmd"],
            ["--profile", "dev", "--attach", "work"],
        ] {
            assert!(parse(args.map(String::from).into_iter()).is_err());
        }
    }

    #[test]
    fn explorer_directories_never_restore_old_tabs_or_become_commands() {
        for (arg, directory) in [
            (r"C:\\.", r"C:\"),
            (r"D:\工作 & notes (1)\.", r"D:\工作 & notes (1)"),
        ] {
            let options = parse(["--cwd", arg].map(String::from).into_iter())
                .unwrap()
                .unwrap();
            assert!(matches!(options.launch, Launch::New));
            assert_eq!(
                options.cwd.as_deref(),
                Some(std::path::Path::new(directory))
            );
        }
    }

    #[test]
    fn recent_replay_cannot_override_the_server_launch() {
        let options = parse(
            ["--instance", "local", "--recent", "abc-1"]
                .map(String::from)
                .into_iter(),
        )
        .unwrap()
        .unwrap();
        assert!(matches!(options.launch, Launch::Recent(id) if id == "abc-1"));
        for args in [
            ["--cwd", "x", "--recent", "id"],
            ["--recent", "id", "--", "cmd"],
        ] {
            assert!(parse(args.map(String::from).into_iter()).is_err());
        }
        assert!(parse(["--recent", "../bad"].map(String::from).into_iter()).is_err());
    }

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
