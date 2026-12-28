// SPDX-License-Identifier: GPL-3.0-or-later
//! First failure only. Keep the text report independent of DbgHelp and the app's logger.
use std::{
    ffi::c_void,
    io::Write,
    mem::MaybeUninit,
    ops::Range,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    panic::{self, Location},
    path::Path,
    ptr::{null, null_mut},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CREATE_NEW, CreateFileW, DeleteFileW, FILE_ATTRIBUTE_NORMAL, WriteFile},
    System::{
        Diagnostics::Debug::{
            CONTEXT, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, EXCEPTION_RECORD,
            LPTOP_LEVEL_EXCEPTION_FILTER, MINIDUMP_EXCEPTION_INFORMATION, MiniDumpFilterMemory,
            MiniDumpFilterModulePaths, MiniDumpWithoutOptionalData, MiniDumpWriteDump,
            RtlCaptureStackBackTrace, SetUnhandledExceptionFilter,
        },
        LibraryLoader::GetModuleHandleW,
        ProcessStatus::{K32GetModuleInformation, MODULEINFO},
        Threading::{
            CreateThread, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
            WaitForSingleObject,
        },
    },
};

struct Destination {
    log: Vec<u16>,
    dump: Vec<u16>,
    image: Range<usize>,
}

static DESTINATION: OnceLock<Destination> = OnceLock::new();
static PREVIOUS: OnceLock<LPTOP_LEVEL_EXCEPTION_FILTER> = OnceLock::new();
static CLAIMED: AtomicBool = AtomicBool::new(false);

pub(super) fn install(dir: &Path) {
    let wide = |name: &str| {
        dir.join(name)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect()
    };
    let mut module = MODULEINFO::default();
    // SAFETY: query only our executable. An empty range omits RVAs if the query fails.
    let found = unsafe {
        K32GetModuleInformation(
            GetCurrentProcess(),
            GetModuleHandleW(null()),
            &mut module,
            size_of::<MODULEINFO>() as u32,
        )
    };
    let image = if found != 0 {
        let base = module.lpBaseOfDll as usize;
        base..base.saturating_add(module.SizeOfImage as usize)
    } else {
        0..0
    };
    let destination = Destination {
        log: wide("crash.log"),
        dump: wide("crash.dmp"),
        image,
    };
    if DESTINATION.set(destination).is_err() {
        return;
    }
    // SAFETY: the callback and destination live until process exit.
    let previous = unsafe { SetUnhandledExceptionFilter(Some(exception_filter)) };
    let _ = PREVIOUS.set(previous);
    // Do not forward to the default hook: it prints the payload and full source path.
    // Returning leaves abort vs. unwind to Rust, including for caught panics.
    panic::set_hook(Box::new(|info| {
        if let Some(destination) = claim() {
            destination.log(Cause::Panic(info.location()));
            // SAFETY: no SEH record for a Rust panic. The dumping thread is separate
            // so the panicking thread's stack is still present in the dump.
            unsafe { start_dump(null()) };
        }
    }));
}

fn claim() -> Option<&'static Destination> {
    // Neither recurse nor wait for another thread already in the crash path.
    if CLAIMED.swap(true, Ordering::Relaxed) {
        return None;
    }
    DESTINATION.get()
}

// A worker that times out must never retain a pointer into the faulting thread's stack.
#[repr(align(16))]
struct Fault {
    context: CONTEXT,
    record: EXCEPTION_RECORD,
    thread: u32,
}

unsafe extern "system" fn exception_filter(info: *const EXCEPTION_POINTERS) -> i32 {
    if let Some(destination) = claim() {
        static mut FAULT: MaybeUninit<Fault> = MaybeUninit::uninit();
        let fault = (&raw mut FAULT).cast::<Fault>();
        // SAFETY: Windows supplies both records for this callback. Only claim's winner
        // writes FAULT, before handing it to the worker. Don't retain a nested record.
        unsafe {
            let record = (*info).ExceptionRecord;
            destination.log(Cause::Exception {
                code: (*record).ExceptionCode,
                pc: (*record).ExceptionAddress as usize,
            });
            record.copy_to_nonoverlapping(&raw mut (*fault).record, 1);
            (*fault).record.ExceptionRecord = null_mut();
            (*info)
                .ContextRecord
                .copy_to_nonoverlapping(&raw mut (*fault).context, 1);
            (*fault).thread = GetCurrentThreadId();
            start_dump(fault);
        }
    }
    if let Some(Some(previous)) = PREVIOUS.get() {
        // SAFETY: pass the original, unmodified exception back to the displaced filter.
        unsafe { previous(info) }
    } else {
        EXCEPTION_CONTINUE_SEARCH
    }
}

enum Cause<'a> {
    Panic(Option<&'a Location<'a>>),
    Exception { code: i32, pc: usize },
}

impl Destination {
    fn log(&self, cause: Cause<'_>) {
        let mut bytes = [0u8; 1024];
        let mut out = &mut bytes[..];
        match cause {
            Cause::Exception { code, pc } => {
                let _ = writeln!(out, "exception=0x{code:08x}");
                if self.image.contains(&pc) {
                    let _ = writeln!(out, "fault=exe+0x{:x}", pc - self.image.start);
                }
            }
            Cause::Panic(location) => {
                let _ = writeln!(out, "panic");
                if let Some(location) = location {
                    let name = location
                        .file()
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or_default();
                    if name.len() <= 96
                        && name.ends_with(".rs")
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                    {
                        let _ = writeln!(out, "source={name}:{}", location.line());
                    }
                }
            }
        }
        let mut frames = [null_mut(); 48];
        // SAFETY: the array has space for the requested frames. No symbol lookup,
        // absolute addresses, DLL names or stack contents go into the text report.
        let count = unsafe {
            RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), null_mut())
        };
        for frame in frames.into_iter().take(count as usize) {
            let pc = frame as usize;
            if self.image.contains(&pc) {
                let _ = writeln!(out, "exe+0x{:x}", pc - self.image.start);
            }
        }
        let remaining = out.len();
        if let Some(file) = create(&self.log) {
            let mut written = 0;
            // SAFETY: synchronous file, live buffer and byte count bounded by its size.
            unsafe {
                WriteFile(
                    file.as_raw_handle(),
                    bytes.as_ptr(),
                    (bytes.len() - remaining) as u32,
                    &mut written,
                    null_mut(),
                );
            }
        }
    }
}

fn create(path: &[u16]) -> Option<OwnedHandle> {
    // SAFETY: both paths were NUL-terminated during install. CREATE_NEW never
    // overwrites an existing file; ownership transfers only for a valid handle.
    unsafe {
        let handle = CreateFileW(
            path.as_ptr(),
            GENERIC_WRITE,
            0,
            null(),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        );
        (handle != INVALID_HANDLE_VALUE).then(|| OwnedHandle::from_raw_handle(handle))
    }
}

// SAFETY: fault is null or the exclusively transferred, process-lifetime snapshot.
unsafe fn start_dump(fault: *const Fault) {
    // Run DbgHelp on a fresh stack only after a crash. A lock held by the failing
    // thread (e.g. the loader lock) must not make us wait indefinitely for DbgHelp.
    unsafe {
        let thread = CreateThread(null(), 0, Some(dump), fault.cast(), 0, null_mut());
        if !thread.is_null() {
            WaitForSingleObject(thread, 5_000);
            CloseHandle(thread);
        }
    }
}

unsafe extern "system" fn dump(param: *mut c_void) -> u32 {
    let Some(destination) = DESTINATION.get() else {
        return 0;
    };
    let Some(file) = create(&destination.dump) else {
        return 0;
    };
    // SAFETY: start_dump passes either null or the stable snapshot. Local wrappers
    // and the file handle remain valid through the synchronous DbgHelp call.
    unsafe {
        let fault = param.cast::<Fault>();
        let mut pointers;
        let info;
        let exception = if fault.is_null() {
            null()
        } else {
            pointers = EXCEPTION_POINTERS {
                ExceptionRecord: &raw mut (*fault).record,
                ContextRecord: &raw mut (*fault).context,
            };
            info = MINIDUMP_EXCEPTION_INFORMATION {
                ThreadId: (*fault).thread,
                ExceptionPointers: &mut pointers,
                ClientPointers: 0,
            };
            &info
        };
        // MiniDumpNormal (zero) with only data-reducing flags. Even this can
        // contain sensitive information and must be treated separately from logs.
        let ok = MiniDumpWriteDump(
            GetCurrentProcess(),
            GetCurrentProcessId(),
            file.as_raw_handle(),
            MiniDumpFilterMemory | MiniDumpFilterModulePaths | MiniDumpWithoutOptionalData,
            exception,
            null(),
            null(),
        );
        drop(file);
        if ok == 0 {
            DeleteFileW(destination.dump.as_ptr());
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, io::Read, process::Command};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    };

    #[test]
    fn panic_writes_private_log_and_minidump() {
        const CHILD: &str = "TERRATERM_TEST_CHILD_PANIC_DIR";
        if let Some(dir) = env::var_os(CHILD) {
            // SAFETY: process-local, only in the isolated libtest child. Libtest
            // catches the real panic, so no abort, WER crash or GUI is necessary.
            unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
            install(Path::new(&dir));
            panic!("sensitive-panic-marker");
        }

        let dir = tempfile::tempdir().unwrap();
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "diagnostics::crash::tests::panic_writes_private_log_and_minidump",
            ])
            .env(CHILD, dir.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(101));
        let log = fs::read_to_string(dir.path().join("crash.log")).unwrap();
        assert!(log.len() <= 1024 && !log.contains("sensitive-panic-marker"));
        let mut lines = log.lines();
        assert_eq!(lines.next(), Some("panic"));
        let line = lines
            .next()
            .unwrap()
            .strip_prefix("source=crash.rs:")
            .unwrap();
        assert!(line.parse::<u32>().unwrap() > 0);
        assert!(lines.clone().next().is_some());
        for frame in lines {
            let rva = frame.strip_prefix("exe+0x").unwrap();
            assert!(u32::from_str_radix(rva, 16).unwrap() > 0);
        }
        let mut header = [0; 32];
        fs::File::open(dir.path().join("crash.dmp"))
            .unwrap()
            .read_exact(&mut header)
            .unwrap();
        assert_eq!(&header[..4], b"MDMP");
        assert!(u32::from_le_bytes(header[8..12].try_into().unwrap()) > 0);
        let flags = u64::from_le_bytes(header[24..32].try_into().unwrap());
        // DbgHelp may add CPU register context on AVX-capable hosts. All
        // privacy filters must still be set and no extra memory requested.
        let avx = windows_sys::Win32::System::Diagnostics::Debug::MiniDumpWithAvxXStateContext;
        assert_eq!(
            flags & !(avx as u64),
            (MiniDumpFilterMemory | MiniDumpFilterModulePaths | MiniDumpWithoutOptionalData) as u64
        );
    }

    #[test]
    fn native_exception_preserves_the_original_fault_and_filter() {
        const CHILD: &str = "TERRATERM_TEST_NATIVE_FAULT_DIR";
        const CODE: u32 = 0xe0424242;
        if let Some(path) = env::var_os(CHILD) {
            // Terminate the isolated child instead of invoking Windows Error Reporting.
            unsafe extern "system" fn finish(_: *const EXCEPTION_POINTERS) -> i32 {
                unsafe { windows_sys::Win32::System::Threading::ExitProcess(42) }
            }
            // SAFETY: only the isolated process installs these handlers and raises
            // this application-defined exception, with no arguments.
            unsafe {
                SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
                SetUnhandledExceptionFilter(Some(finish));
                install(Path::new(&path));
                windows_sys::Win32::System::Diagnostics::Debug::RaiseException(CODE, 0, 0, null());
            }
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let child = Command::new(env::current_exe().unwrap())
            .args(["--exact", "diagnostics::crash::tests::native_exception_preserves_the_original_fault_and_filter"])
            .env(CHILD, dir.path())
            .output()
            .unwrap();
        assert_eq!(child.status.code(), Some(42));
        let log = fs::read_to_string(dir.path().join("crash.log")).unwrap();
        assert!(log.starts_with("exception=0xe0424242\n"));
        let bytes = fs::read(dir.path().join("crash.dmp")).unwrap();
        let u32_at = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        let streams = u32_at(8) as usize;
        let directory = u32_at(12) as usize;
        let entry = (0..streams)
            .map(|n| directory + n * 12)
            .find(|&offset| u32_at(offset) == 6)
            .expect("minidump exception stream");
        assert_eq!(u32_at(u32_at(entry + 8) as usize + 8), CODE);
    }
}
