// SPDX-License-Identifier: GPL-3.0-or-later
use super::{DUMP, KEEP, REPORTS, directory, millis, runs};
use std::{
    fs::File,
    io::{self, ErrorKind, Read},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn reports(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut dirs = runs(root)?;
    dirs.retain(|dir| dir.join("build.txt").is_file());
    dirs.truncate(KEEP);
    Ok(dirs)
}

// Read only the named regular files themselves. A link to a user's key or
// terminal history must not turn an otherwise safe report into a data leak.
fn source(path: &Path) -> io::Result<Option<File>> {
    let file = match File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: query the handle we will read, not the path checked before opening.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || info.nNumberOfLinks != 1
    {
        return Ok(None);
    }
    Ok(Some(file))
}

fn latest_dump(dirs: &[PathBuf]) -> Option<(&Path, File)> {
    dirs.iter()
        .filter_map(|dir| {
            let file = source(&dir.join(DUMP)).ok()??;
            let meta = file.metadata().ok()?;
            (meta.len() >= 32).then_some((meta.modified().ok()?, dir.as_path(), file))
        })
        .max_by_key(|(time, ..)| *time)
        .map(|(_, dir, file)| (dir, file))
}

fn recent() -> io::Result<Vec<PathBuf>> {
    reports(directory()?.parent().ok_or(ErrorKind::NotFound)?)
}

pub(crate) fn has_dump() -> bool {
    recent().is_ok_and(|dirs| latest_dump(&dirs).is_some())
}

pub(crate) fn export(directory: &Path, include_dump: bool) -> io::Result<PathBuf> {
    if !crate::profiles::local_path(directory) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let name = format!("TerraTerm-{}-{}.zip", crate::VERSION, millis());
    let path = directory.join(name);
    write(&recent()?, &path, include_dump)?;
    Ok(path)
}

fn write(dirs: &[PathBuf], path: &Path, include_dump: bool) -> io::Result<()> {
    if dirs.is_empty() {
        return Err(ErrorKind::NotFound.into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let mut zip = ZipWriter::new(tmp.as_file_mut());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut add = |dir: &Path, name: &str, file: File| -> io::Result<()> {
        let run = dir
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(ErrorKind::InvalidInput)?;
        let limit = if name == DUMP { 32 << 20 } else { 4 << 20 };
        let len = file.metadata()?.len();
        if len > limit {
            return Err(ErrorKind::FileTooLarge.into());
        }
        zip.start_file(format!("{run}/{name}"), options)?;
        io::copy(&mut file.take(len), &mut zip)?;
        Ok(())
    };
    for dir in dirs {
        for name in REPORTS {
            if let Some(file) = source(&dir.join(name))? {
                add(dir, name, file)?;
            }
        }
    }
    if include_dump {
        let (dir, file) = latest_dump(dirs).ok_or(ErrorKind::NotFound)?;
        add(dir, DUMP, file)?;
    }
    zip.finish()?;
    tmp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use zip::ZipArchive;

    #[test]
    fn export_excludes_unrelated_files_and_requires_fresh_dump_consent() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let private = root.join("ssh.json");
        fs::write(&private, b"secret")?;
        for (run, age) in [("run-1700000000000-1", 2), ("run-1700000000001-2", 1)] {
            let dir = root.join(run);
            fs::create_dir(&dir)?;
            fs::write(dir.join("build.txt"), b"TerraTerm")?;
            fs::write(dir.join("events.log"), b"ssh.auth error=PermissionDenied")?;
            fs::write(dir.join("terminal.txt"), b"secret")?;
            fs::hard_link(&private, dir.join("perf.log"))?;
            let path = dir.join(DUMP);
            fs::write(&path, [age; 64])?;
            File::options()
                .write(true)
                .open(path)?
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(age.into()))?;
        }
        let dirs = reports(root)?;
        for (index, opt_in) in [false, true, false].into_iter().enumerate() {
            let path = root.join(format!("export-{index}.zip"));
            write(&dirs, &path, opt_in)?;
            let mut zip = ZipArchive::new(File::open(&path)?)?;
            assert_eq!(zip.len(), 4 + usize::from(opt_in));
            assert!(zip.file_names().all(|n| n.ends_with("/build.txt")
                || n.ends_with("/events.log")
                || (opt_in && n.ends_with("/crash.dmp"))));
            let mut text = String::new();
            zip.by_name("run-1700000000001-2/events.log")?
                .read_to_string(&mut text)?;
            assert_eq!(text, "ssh.auth error=PermissionDenied");
            if opt_in {
                let mut data = Vec::new();
                zip.by_name("run-1700000000000-1/crash.dmp")?
                    .read_to_end(&mut data)?;
                assert_eq!(data, [2; 64]);
            }
        }
        Ok(())
    }

    #[test]
    fn a_failed_export_cannot_clobber_a_file_or_leave_a_partial_archive() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let run = super::super::Run::open(tmp.path())?;
        let dirs = reports(tmp.path())?;
        let dest = tmp.path().join("report.zip");
        assert_eq!(
            write(&dirs, &dest, true).unwrap_err().kind(),
            ErrorKind::NotFound
        );
        assert!(!dest.exists());
        fs::write(&dest, b"existing")?;
        assert!(write(&dirs, &dest, false).is_err());
        assert_eq!(fs::read(dest)?, b"existing");
        assert!(run.dir.join("build.txt").exists());
        Ok(())
    }
}
