// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashSet;
use std::env;
use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

use serde::{Deserialize, Serialize};
use windows::core::PWSTR;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

mod openssh;
pub mod shared;
mod wt;

pub(crate) use openssh::openssh_host;
pub use openssh::{SshHost, embedded_host, ssh, ssh_hosts};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub name: String,
    pub command: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, crate::i18n::tr(message))
}

pub(crate) fn system_directory() -> io::Result<PathBuf> {
    let mut dir = [0u16; 260];
    // SAFETY: the size passed is the capacity in UTF-16 code units.
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
    if n == 0 {
        return Err(io::Error::last_os_error());
    }
    if n >= dir.len() {
        return Err(invalid("System directory path is too long"));
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&dir[..n])))
}

// Don't probe UNC shares or device namespaces while enumerating profiles.
pub(crate) fn local_path(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
}

pub(crate) fn directory_var(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| local_path(p))
}

fn expand(text: String) -> io::Result<String> {
    if !text.contains('%') {
        return Ok(text);
    }
    let input: Vec<_> = text.encode_utf16().chain([0]).collect();
    // SAFETY: input is terminated, and the first call only queries the size.
    let size = unsafe { ExpandEnvironmentStringsW(input.as_ptr(), std::ptr::null_mut(), 0) };
    if size == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut output = vec![0u16; size as usize];
    // SAFETY: output holds exactly `size` UTF-16 code units.
    let n = unsafe { ExpandEnvironmentStringsW(input.as_ptr(), output.as_mut_ptr(), size) };
    if n == 0 {
        return Err(io::Error::last_os_error());
    }
    if n > size {
        return Err(invalid(
            "Environment variable changed while expanding profile",
        ));
    }
    Ok(String::from_utf16_lossy(&output[..n as usize - 1]))
}

/// Quote one argument for a Windows command line, not for cmd.exe.
pub fn quote_arg(arg: &str) -> String {
    let mut line = String::with_capacity(arg.len() + 2);
    write_arg(&mut line, arg).unwrap();
    line
}

fn write_arg(out: &mut impl fmt::Write, arg: &str) -> fmt::Result {
    if !arg.is_empty() && !arg.contains(char::is_whitespace) && !arg.contains('"') {
        return out.write_str(arg);
    }
    out.write_char('"')?;
    // Backslashes are literal except immediately before a quote. Double
    // those (including before the closing quote) and escape literal quotes.
    let mut slashes = 0;
    for c in arg.chars() {
        if c == '"' {
            for _ in 0..=slashes {
                out.write_char('\\')?;
            }
        }
        out.write_char(c)?;
        slashes = if c == '\\' { slashes + 1 } else { 0 };
    }
    for _ in 0..slashes {
        out.write_char('\\')?;
    }
    out.write_char('"')
}

/// Editable form of a parsed command. CommandLineToArgvW treats the
/// executable specially: backslashes inside its quotes are always literal.
pub(crate) struct CommandLine<'a>(pub &'a [String]);

impl fmt::Display for CommandLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some((program, args)) = self.0.split_first() else {
            return Ok(());
        };
        if program.is_empty() || program.contains(char::is_whitespace) {
            write!(f, "\"{program}\"")?;
        } else {
            f.write_str(program)?;
        }
        for arg in args {
            f.write_str(" ")?;
            write_arg(f, arg)?;
        }
        Ok(())
    }
}

fn arguments(line: &str) -> io::Result<Vec<String>> {
    // Expand after splitting: spaces in %ProgramFiles% must not introduce
    // extra arguments or change where the executable name ends.
    windows_arguments(line, expand)
}

/// Use Windows quoting without substituting this PC's environment on a remote host.
pub(crate) fn literal_windows_arguments(line: &str) -> io::Result<Vec<String>> {
    windows_arguments(line, Ok)
}

fn windows_arguments(
    line: &str,
    convert: impl Fn(String) -> io::Result<String>,
) -> io::Result<Vec<String>> {
    let line = line.trim();
    if line.is_empty() || line.contains(['\0', '\r', '\n']) {
        return Err(invalid("Enter a single command line"));
    }
    if let Some(quoted) = line.strip_prefix('"') {
        let Some((_, rest)) = quoted.split_once('"') else {
            return Err(invalid("Unclosed executable path quote"));
        };
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            return Err(invalid("Expected a space after the executable path"));
        }
    }
    let wide: Vec<_> = line.encode_utf16().chain([0]).collect();
    let mut count = 0;
    // SAFETY: wide is terminated. The result is one LocalAlloc block containing
    // count pointers to terminated strings. Copy them before freeing the block.
    let args = unsafe {
        let argv = CommandLineToArgvW(wide.as_ptr(), &mut count);
        if argv.is_null() {
            return Err(io::Error::last_os_error());
        }
        let args = std::slice::from_raw_parts(argv, count as usize)
            .iter()
            .map(|&p| String::from_utf16_lossy(PWSTR(p).as_wide()))
            .map(convert)
            .collect::<io::Result<Vec<_>>>();
        LocalFree(argv.cast());
        args?
    };
    if args
        .first()
        .is_none_or(|s| s.trim().is_empty() || s.contains('"'))
    {
        return Err(invalid("Enter an executable name"));
    }
    Ok(args)
}

fn working_directory(cwd: &str) -> io::Result<Option<PathBuf>> {
    let cwd = cwd.trim();
    if cwd.is_empty() {
        return Ok(None);
    }
    let cwd = cwd
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(cwd);
    if cwd.is_empty() || cwd.contains(['\0', '"', '\r', '\n']) {
        return Err(invalid("Invalid working directory"));
    }
    let cwd = expand(cwd.to_owned())?;
    let path = PathBuf::from(cwd);
    if let Ok(rest) = path.strip_prefix("~") {
        let home = directory_var("USERPROFILE").ok_or_else(|| invalid("No user directory"))?;
        return Ok(Some(home.join(rest)));
    }
    Ok(Some(path))
}

pub fn custom(name: &str, command_line: &str) -> io::Result<Profile> {
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_control) {
        return Err(invalid("Enter a profile name"));
    }
    Ok(Profile {
        name: name.into(),
        command: arguments(command_line)?,
        cwd: None,
    })
}

fn shell(name: &str, path: PathBuf) -> Profile {
    Profile {
        name: name.into(),
        command: vec![path.to_string_lossy().into_owned()],
        cwd: None,
    }
}

fn installed(program: &str, location: &str) -> Option<PathBuf> {
    let candidates = ["ProgramFiles", "LocalAppData"]
        .into_iter()
        .filter_map(directory_var)
        .map(|root| root.join(location));
    let path = env::var_os("PATH").unwrap_or_default();
    candidates
        .chain(
            env::split_paths(&path)
                .filter(|dir| local_path(dir))
                .map(|dir| dir.join(program)),
        )
        .find(|exe| exe.is_file())
}

/// The startup slot is always cmd, never a command from an imported document.
/// An explicitly saved profile wins over an import with the same display name.
pub fn local(custom: &[Profile]) -> Vec<Profile> {
    let system = system_directory().unwrap_or_else(|_| {
        directory_var("SystemRoot")
            .expect("Windows system directory unavailable")
            .join("System32")
    });
    let mut profiles = Vec::with_capacity(1 + custom.len());
    profiles.push(shell("Command Prompt", system.join("cmd.exe")));
    let mut names = HashSet::new();
    for p in custom {
        if crate::serial::from_command(&p.command).is_some() {
            continue;
        }
        let name = p.name.trim();
        if !name.is_empty()
            && !name.contains(char::is_control)
            && p.command.first().is_some_and(|s| !s.trim().is_empty())
            && !p.command.iter().any(|s| s.contains('\0'))
            && names.insert(name.to_lowercase())
        {
            profiles.push(Profile {
                name: name.into(),
                command: p.command.clone(),
                cwd: None,
            });
        }
    }
    if !names.insert("command prompt".into()) {
        let mut n = 2;
        while !names.insert(format!("command prompt ({n})")) {
            n += 1;
        }
        profiles[0].name = format!("Command Prompt ({n})");
    }
    let pwsh = installed("pwsh.exe", r"PowerShell\7\pwsh.exe");
    wt::load(&system, pwsh.as_deref(), &mut names, &mut profiles);
    let mut add = |profile: Profile| {
        if names.insert(profile.name.to_lowercase()) {
            profiles.push(profile);
        }
    };
    if let Some(path) = pwsh {
        add(shell("PowerShell", path));
    }
    for (name, exe) in [
        (
            "Windows PowerShell",
            r"WindowsPowerShell\v1.0\powershell.exe",
        ),
        ("WSL", "wsl.exe"),
    ] {
        let path = system.join(exe);
        if path.is_file() {
            add(shell(name, path));
        }
    }
    if let Some(path) = installed("nu.exe", r"nu\bin\nu.exe") {
        add(shell("Nushell", path));
    }
    for (root, path) in [
        ("ProgramFiles", r"Git\bin\bash.exe"),
        ("LocalAppData", r"Programs\Git\bin\bash.exe"),
    ] {
        if let Some(exe) = directory_var(root)
            .map(|dir| dir.join(path))
            .filter(|p| p.is_file())
        {
            let mut bash = shell("Git Bash", exe);
            bash.command.extend(["--login".into(), "-i".into()]);
            add(bash);
            break;
        }
    }
    profiles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_windows_argument_boundaries_without_a_shell() {
        let p = custom(
            " 测试 ",
            r#"  "D:\My Tools\shell.exe" "" "a b" "a\"b" & whoami "#,
        )
        .unwrap();
        assert_eq!(p.name, "测试");
        assert_eq!(
            p.command,
            [r"D:\My Tools\shell.exe", "", "a b", "a\"b", "&", "whoami"]
        );
        assert_eq!(p.cwd, None);
    }

    #[test]
    fn rejects_invalid_names_and_missing_executables() {
        for line in [" ", "\"\" arg", "\"open", "cmd.exe\0ignored"] {
            assert!(custom("profile", line).is_err());
        }
        for name in ["  ", "a\0b", "a\nb"] {
            assert!(custom(name, "cmd.exe").is_err());
        }
    }

    #[test]
    fn command_editor_and_shortcut_arguments_round_trip() {
        let command = [
            r"C:\Program Files\我的终端.exe",
            "",
            "a\tb",
            r#"a""b"#,
            r#"say \"hello\\""#,
            r"C:\a b\\",
            r"C:\plain\",
            " padded ",
        ]
        .map(str::to_owned);
        let line = CommandLine(&command).to_string();
        assert_eq!(custom("edited", &line).unwrap().command, command);
        for arg in &command {
            let args = arguments(&format!("app.exe {} next", quote_arg(arg))).unwrap();
            assert_eq!(args, ["app.exe", arg.as_str(), "next"]);
        }
    }

    #[test]
    fn only_legacy_settings_contain_a_custom_working_directory() {
        let legacy: Profile =
            serde_json::from_str(r#"{"name":"A","command":["cmd.exe"],"cwd":"D:\\project"}"#)
                .unwrap();
        assert_eq!(legacy.cwd.as_deref(), Some(Path::new(r"D:\project")));
        let saved = serde_json::to_value(custom("A", "cmd.exe").unwrap()).unwrap();
        assert!(saved.get("cwd").is_none());
    }
}
