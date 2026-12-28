// SPDX-License-Identifier: GPL-3.0-or-later
//! Explorer folder picker on its own STA so terminal readers keep draining.
use crate::{i18n::tr, profiles::Profile};
use cpui::{
    Ui,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
};
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::mpsc,
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
            FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
            SIGDN_FILESYSPATH,
        },
    },
    core::{HSTRING, Result},
};
use windows_sys::Win32::{
    Foundation::RECT,
    UI::{
        Input::KeyboardAndMouse::EnableWindow,
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowRect, SetForegroundWindow, WS_EX_TOOLWINDOW,
            WS_POPUP,
        },
    },
};

pub(super) type Selection = mpsc::Receiver<Result<Option<PathBuf>>>;

pub(super) struct Picker {
    pub profile: Option<Profile>,
    pub result: Selection,
}

impl Picker {
    pub fn open(
        ui: &Ui<'_>,
        profile: Option<Profile>,
        initial: Option<PathBuf>,
    ) -> io::Result<Self> {
        let result = select(ui, tr("Open folder…"), initial)?;
        Ok(Self { profile, result })
    }
}

/// Keep the calling window alive until the picker has returned its result.
pub(super) fn select(
    ui: &Ui<'_>,
    title: &'static str,
    initial: Option<PathBuf>,
) -> io::Result<Selection> {
    let Ok(RawWindowHandle::Win32(handle)) = ui.window_handle().map(|h| h.as_raw()) else {
        return Err(io::Error::other(tr("Could not open the folder picker")));
    };
    let main = handle.hwnd.get();
    let wake = ui.waker();
    let (tx, result) = mpsc::channel();
    std::thread::Builder::new()
        .name("TerraTerm folder picker".into())
        .spawn(move || {
            let outcome = choose(main, title, initial.as_deref());
            if tx.send(outcome).is_ok() {
                wake.wake();
            }
        })?;
    Ok(result)
}

fn choose(main: isize, title: &str, initial: Option<&Path>) -> Result<Option<PathBuf>> {
    // SAFETY: this fresh thread owns the apartment. All COM references are
    // released inside show before balancing initialization, including on error.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = show(main, title, initial);
    unsafe { CoUninitialize() };
    result
}

fn show(main: isize, title: &str, initial: Option<&Path>) -> Result<Option<PathBuf>> {
    // SAFETY: the calling window rejects close while the picker is pending. Use a
    // same-thread owner like CPUI to avoid coupling the two input queues.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR,
        )?;
        dialog.SetTitle(&HSTRING::from(title))?;
        // A recent directory may no longer exist. Let Explorer choose in that case.
        if let Some(dir) = initial
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(dir.as_os_str()),
                None,
            )
        {
            dialog.SetFolder(&item)?;
        }
        let main = main as windows_sys::Win32::Foundation::HWND;
        let mut rect = RECT::default();
        if GetWindowRect(main, &mut rect) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            windows_sys::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if owner.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        EnableWindow(main, 0);
        let shown = dialog.Show(Some(HWND(owner)));
        EnableWindow(main, 1);
        SetForegroundWindow(main);
        DestroyWindow(owner);
        match shown {
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            other => other?,
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let directory = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(directory.into()))
    }
}
