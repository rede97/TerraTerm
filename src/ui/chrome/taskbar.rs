// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright 2026 ConView contributors

use cpui::Ui;
use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use reconsole::{Activity, ActivityKind as Kind};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RPC_E_CHANGED_MODE, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TBPF_ERROR,
    TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TBPFLAG, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetForegroundWindow,
    MSGFLT_ALLOW, RegisterWindowMessageW, WM_KEYUP, WM_NCDESTROY, WM_SYSKEYUP,
};
use windows::core::w;

/// Apply the same native sizing policy and application icon to each window.
pub fn configure_window(ui: &Ui<'_>) {
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SendMessageW, WM_SETICON,
        },
    };

    let Ok(handle) = ui.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    // SAFETY: the window is live on this thread. winresource assigns ID 1;
    // LR_SHARED keeps both handles valid without transferring ownership.
    unsafe {
        let _ = SetWindowSubclass(HWND(window.hwnd.get() as _), Some(limit_size), 0, 0);
        let module = GetModuleHandleW(std::ptr::null());
        for (kind, size) in [(ICON_SMALL, 16.), (ICON_BIG, 32.)] {
            let px = (size * ui.scale_factor()).round() as i32;
            let icon = LoadImageW(module, 1 as _, IMAGE_ICON, px, px, LR_SHARED);
            if !icon.is_null() {
                SendMessageW(window.hwnd.get() as _, WM_SETICON, kind as _, icon as _);
            }
        }
    }
}

// MoveWindow and window managers can bypass interactive tracking limits on
// frameless windows. Ask CPUI for the actual track size, including DPI and
// the invisible sizing frame, rather than maintaining another size constant.
unsafe extern "system" fn limit_size(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongW, MINMAXINFO, SWP_NOSIZE, SendMessageW, WINDOWPOS,
        WM_GETMINMAXINFO, WM_WINDOWPOSCHANGING, WS_MINIMIZE, WS_THICKFRAME,
    };
    // SAFETY: Windows supplies a writable WINDOWPOS for this message. The
    // synchronous query completes before the stack-local limits go away.
    unsafe {
        if message == WM_WINDOWPOSCHANGING {
            let pos = lparam.0 as *mut WINDOWPOS;
            if (*pos).flags & SWP_NOSIZE == 0
                && GetWindowLongW(hwnd.0, GWL_STYLE) as u32 & (WS_THICKFRAME | WS_MINIMIZE)
                    == WS_THICKFRAME
            {
                let mut limits = MINMAXINFO::default();
                SendMessageW(hwnd.0, WM_GETMINMAXINFO, 0, (&raw mut limits) as isize);
                (*pos).cx = (*pos).cx.max(limits.ptMinTrackSize.x);
                (*pos).cy = (*pos).cy.max(limits.ptMinTrackSize.y);
            }
        } else if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(limit_size), id);
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

#[derive(Default)]
pub struct Taskbar {
    button: Rc<Button>,
    pending_flash: bool,
    last_flash: Option<Instant>,
}

// The UI thread and its window subclass share the desired progress, never a borrow
// into the app. Shell calls can pump messages and reenter the subclass.
#[derive(Default)]
struct Button {
    hwnd: Cell<HWND>,
    progress: Cell<(TBPFLAG, u8)>,
    shell: Cell<Option<Shell>>,
}

impl Taskbar {
    pub fn bind(&mut self, ui: &mut Ui<'_>) {
        let Ok(handle) = ui.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(window) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(window.hwnd.get() as _);
        if self.button.hwnd.get() == hwnd {
            return;
        }
        self.detach();
        configure_window(ui);
        // SAFETY: CPUI owns this live window on our thread. The subclass owns a
        // strong reference until detach or WM_NCDESTROY, whichever comes first.
        unsafe {
            let created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
            let id = Rc::into_raw(self.button.clone()) as usize;
            if !SetWindowSubclass(hwnd, Some(subclass), id, created as usize).as_bool() {
                drop(Rc::from_raw(id as *const Button));
                return;
            }
            self.button.hwnd.set(hwnd);
            if created != 0 {
                // Explorer may have a lower integrity level than this window.
                let _ = ChangeWindowMessageFilterEx(hwnd, created, MSGFLT_ALLOW, None);
            }
        }
        // The taskbar button may already exist by the first CPUI frame.
        self.button.restore();
        if self.pending_flash {
            self.flash();
        }
    }

    pub fn set(&mut self, activity: Activity, notify: bool) {
        let progress = match activity.kind {
            Kind::Progress => (TBPF_NORMAL, activity.value),
            Kind::Error => (TBPF_ERROR, activity.value),
            Kind::Busy => (TBPF_INDETERMINATE, 0),
            Kind::Paused => (TBPF_PAUSED, activity.value),
            Kind::Success => (TBPF_NORMAL, 100),
            Kind::Failure => (TBPF_ERROR, 100),
            Kind::Idle | Kind::Finished => (TBPF_NOPROGRESS, 0),
        };
        if self.button.progress.replace(progress) != progress {
            self.button.apply();
        }
        // A standalone notification need not change progress at all.
        if notify {
            self.flash();
        }
    }

    fn flash(&mut self) {
        const INTERVAL: Duration = Duration::from_secs(2);
        let hwnd = self.button.hwnd.get();
        self.pending_flash = hwnd.is_invalid();
        if self.pending_flash || self.last_flash.is_some_and(|t| t.elapsed() < INTERVAL) {
            return;
        }
        // SAFETY: the subclass tracks the HWND lifetime. Flash the button only,
        // for a bounded count; never activate or restore the window.
        unsafe {
            if GetForegroundWindow() != hwnd {
                self.last_flash = Some(Instant::now());
                let _ = FlashWindowEx(&FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd,
                    dwFlags: FLASHW_TRAY,
                    uCount: 2,
                    dwTimeout: 0,
                });
            }
        }
    }

    fn detach(&self) {
        let hwnd = self.button.hwnd.take();
        if !hwnd.is_invalid() {
            let ptr = Rc::as_ptr(&self.button);
            // SAFETY: release the subclass reference only after removal succeeds.
            unsafe {
                if RemoveWindowSubclass(hwnd, Some(subclass), ptr as usize).as_bool() {
                    drop(Rc::from_raw(ptr));
                }
            }
            if let Some(mut shell) = self.button.shell.take() {
                let _ = shell.show(hwnd, TBPF_NOPROGRESS, 0);
            }
        }
    }
}

#[test]
#[ignore = "release check: Explorer progress states and attention requests"]
fn terminal_taskbar_feedback() {
    use crate::activity::{IDLE, alert};

    let mut previous = IDLE;
    for (kind, value, flag, percent, attention) in [
        (Kind::Busy, 0, TBPF_INDETERMINATE, 0, false),
        (Kind::Progress, 42, TBPF_NORMAL, 42, false),
        (Kind::Paused, 60, TBPF_PAUSED, 60, false),
        (Kind::Error, 75, TBPF_ERROR, 75, true),
        (Kind::Error, 80, TBPF_ERROR, 80, false),
        (Kind::Progress, 100, TBPF_NORMAL, 100, false),
        (Kind::Success, 0, TBPF_NORMAL, 100, true),
        (Kind::Failure, 0, TBPF_ERROR, 100, true),
        (Kind::Finished, 0, TBPF_NOPROGRESS, 0, true),
        (Kind::Idle, 0, TBPF_NOPROGRESS, 0, false),
    ] {
        let current = Activity { kind, value };
        // Before HWND binding, pending_flash records a request without
        // flashing an unrelated window on the developer's desktop.
        let mut taskbar = Taskbar::default();
        taskbar.set(current, alert(current, previous, false));
        assert_eq!(taskbar.button.progress.get(), (flag, percent), "{kind:?}");
        assert_eq!(taskbar.pending_flash, attention, "{kind:?}");
        let mut restored = Taskbar::default();
        restored.set(current, alert(current, IDLE, true));
        assert!(!restored.pending_flash, "replayed {kind:?}");
        previous = current;
    }
}

impl Drop for Taskbar {
    fn drop(&mut self) {
        self.detach();
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    created: usize,
) -> LRESULT {
    // SAFETY: id is the Rc retained by bind. Keep a local reference across
    // shell calls even if they dispatch WM_NCDESTROY recursively.
    unsafe {
        let ptr = id as *const Button;
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(subclass), id);
            let button = Rc::from_raw(ptr);
            if button.hwnd.get() == hwnd {
                button.hwnd.take();
                button.shell.take();
            }
        } else if matches!(message, WM_KEYUP | WM_SYSKEYUP)
            && wparam.0 == usize::from(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_MENU)
        {
            // CPUI redraws for Ctrl/Shift changes and key presses, but not Alt
            // release. Refresh the stationary tab hover without polling.
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd.0, std::ptr::null(), 0);
        } else if created != 0 && message as usize == created {
            Rc::increment_strong_count(ptr);
            let button = Rc::from_raw(ptr);
            if button.hwnd.get() == hwnd {
                button.restore();
            }
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

impl Button {
    fn restore(&self) {
        // Explorer creates a new button on restart. Restore only persistent
        // progress, never a notification, even when the window is minimized.
        self.shell.take();
        if self.progress.get().0 != TBPF_NOPROGRESS {
            self.apply();
        }
    }

    fn apply(&self) {
        let hwnd = self.hwnd.get();
        if hwnd.is_invalid() {
            return;
        }
        let Some(mut shell) = self.shell.take().or_else(Shell::new) else {
            return;
        };
        let (state, value) = self.progress.get();
        if shell.show(hwnd, state, value).is_ok() && self.hwnd.get() == hwnd {
            self.shell.set(Some(shell));
        }
    }
}

// Fields drop in declaration order: Release before CoUninitialize. The Rc
// containing this cache keeps creation, calls and destruction on the UI thread.
struct Shell {
    list: ITaskbarList3,
    _apartment: Apartment,
    state: Option<TBPFLAG>,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balance one successful CoInitializeEx, including S_FALSE.
        unsafe { CoUninitialize() }
    }
}

impl Shell {
    fn new() -> Option<Self> {
        // SAFETY: join the UI thread's apartment without changing its model.
        unsafe {
            let mut result = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if result == RPC_E_CHANGED_MODE {
                result = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            if result.is_err() {
                return None;
            }
            let apartment = Apartment;
            let list: ITaskbarList3 =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            list.HrInit().ok()?;
            Some(Self {
                list,
                _apartment: apartment,
                state: None,
            })
        }
    }

    fn show(&mut self, hwnd: HWND, state: TBPFLAG, value: u8) -> windows::core::Result<()> {
        // SAFETY: initialized interface and window belong to this UI thread.
        unsafe {
            if self.state != Some(state) {
                self.list.SetProgressState(hwnd, state)?;
                self.state = Some(state);
            }
            if state != TBPF_NOPROGRESS && state != TBPF_INDETERMINATE {
                self.list.SetProgressValue(hwnd, u64::from(value), 100)?;
            }
        }
        Ok(())
    }
}
