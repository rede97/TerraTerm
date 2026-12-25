use std::collections::HashSet;
use std::env;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

use serde::{Deserialize, Serialize};
use windows::core::PWSTR;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

mod openssh;
mod wt;

pub use openssh::{ssh, ssh_hosts};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub name: String,
    pub command: Vec<String>,
    pub cwd: Option<PathBuf>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, crate::i18n::tr(message))
}

fn system_directory() -> io::Result<PathBuf> {
    let mut dir = [0u16; 260];
    // SAFETY: the size passed is the capacity in UTF-16 code units.
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
    if n == 0 {
        return Err(io::Error::last_os_error());
    }
    if n >= dir.len() {
        return Err(invalid("系统目录路径过长"));
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&dir[..n])))
}

// Don't probe UNC shares or device namespaces while enumerating profiles.
fn local_path(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
}

fn directory_var(key: &str) -> Option<PathBuf> {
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
        return Err(invalid("展开配置时环境变量已更改"));
    }
    Ok(String::from_utf16_lossy(&output[..n as usize - 1]))
}

fn arguments(line: &str) -> io::Result<Vec<String>> {
    let line = line.trim();
    if line.is_empty() || line.contains(['\0', '\r', '\n']) {
        return Err(invalid("请输入一行命令"));
    }
    if let Some(quoted) = line.strip_prefix('"') {
        let Some((_, rest)) = quoted.split_once('"') else {
            return Err(invalid("程序路径的引号未闭合"));
        };
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            return Err(invalid("程序路径后需要空格"));
        }
    }
    let wide: Vec<_> = line.encode_utf16().chain([0]).collect();
    let mut count = 0;
    // Expand after splitting: spaces in %ProgramFiles% must not introduce
    // extra arguments or change where the executable name ends.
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
            .map(expand)
            .collect::<io::Result<Vec<_>>>();
        LocalFree(argv.cast());
        args?
    };
    if args
        .first()
        .is_none_or(|s| s.trim().is_empty() || s.contains('"'))
    {
        return Err(invalid("请输入程序名称"));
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
        return Err(invalid("工作目录无效"));
    }
    let cwd = expand(cwd.to_owned())?;
    let path = PathBuf::from(cwd);
    if let Ok(rest) = path.strip_prefix("~") {
        let home = directory_var("USERPROFILE").ok_or_else(|| invalid("找不到用户目录"))?;
        return Ok(Some(home.join(rest)));
    }
    Ok(Some(path))
}

pub fn custom(name: &str, command_line: &str, cwd: &str) -> io::Result<Profile> {
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_control) {
        return Err(invalid("请输入配置名称"));
    }
    let command = arguments(command_line)?;
    let cwd = working_directory(cwd)?;
    if let Some(path) = &cwd {
        let absolute = std::path::absolute(path)?;
        if !local_path(&absolute) || !absolute.is_dir() {
            return Err(invalid("请选择已存在的本地工作目录"));
        }
    }
    Ok(Profile {
        name: name.into(),
        command,
        cwd,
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
                cwd: p.cwd.clone(),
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
            " ",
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
    fn rejects_missing_executable_and_invalid_directory() {
        for line in [" ", "\"\" arg", "\"open", "cmd.exe\0ignored"] {
            assert!(custom("profile", line, "").is_err());
        }
        assert!(custom("profile", "cmd.exe", "a\0b").is_err());
        assert!(custom("profile", "cmd.exe", r"\\host\share").is_err());
    }
}
