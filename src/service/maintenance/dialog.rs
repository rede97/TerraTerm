// SPDX-License-Identifier: GPL-3.0-or-later
use super::Inventory;
use crate::i18n::tr;
use std::{path::Path, ptr::null};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Controls::{
            TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_WARNING_ICON,
            TDF_ALLOW_DIALOG_CANCELLATION, TDM_ENABLE_BUTTON, TDN_CREATED,
            TDN_VERIFICATION_CLICKED, TaskDialogIndirect,
        },
        WindowsAndMessaging::{IDCANCEL, SendMessageW},
    },
};

const RECHECK: i32 = 101;
const END: i32 = 102;

pub(super) enum Choice {
    Cancel,
    Recheck,
    Close,
    Failed,
}

unsafe extern "system" fn verification(
    hwnd: HWND,
    msg: u32,
    checked: WPARAM,
    _: LPARAM,
    _: isize,
) -> i32 {
    if msg == TDN_CREATED as u32 || msg == TDN_VERIFICATION_CLICKED as u32 {
        // SAFETY: this notification belongs to our live dialog. A new dialog always
        // starts unchecked, even if the previous review ended with a stale selection.
        let enable = msg == TDN_VERIFICATION_CLICKED as u32 && checked != 0;
        unsafe {
            SendMessageW(
                hwnd,
                TDM_ENABLE_BUTTON as u32,
                END as usize,
                enable as isize,
            )
        };
    }
    0
}

fn summary(dir: &Path, inventory: Option<&Inventory>) -> String {
    let folder = dir.display();
    let Some(plan) = inventory.filter(|plan| !plan.is_empty()) else {
        return format!(
            "{folder}\n\n{}",
            tr(
                "No running ReConsole sessions or services could be verified for this installation. Close TerraTerm and any programs using this folder, then recheck."
            )
        );
    };
    let detached = plan.seats.values().filter(|s| !s.attached).count();
    let clients: usize = plan.managers.values().map(|m| m.clients.len()).sum();
    let channels: u128 = plan
        .managers
        .values()
        .flat_map(|m| &m.clients)
        .map(|c| u128::from(c.connections.get()))
        .sum();
    format!(
        "{folder}\n\n{}: {}\n{}: {} ({}: {detached})\n{}: {clients} ({}: {channels})\n\n{}\n\n{}",
        tr("ReConsole services"),
        plan.managers.len(),
        tr("Running terminal sessions"),
        plan.seats.len(),
        tr("Detached"),
        tr("SSH clients"),
        tr("Connections"),
        tr(
            "Only verified sessions and services for this Windows sign-in and installation will be stopped. Remote hosts and other installations are not included."
        ),
        tr(
            "Save your work first. Ending sessions stops their programs, disconnects clients and may permanently lose unsaved data. Close TerraTerm before continuing."
        )
    )
}

pub(super) fn review(dir: &Path, removing: bool, inventory: Option<&Inventory>) -> Choice {
    let actionable = inventory.is_some_and(|p| !p.is_empty());
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let headline = wide(tr("TerraTerm files are in use"));
    let body = wide(&summary(dir, inventory));
    let risk = wide(tr("I understand that unsaved work may be lost"));
    let cancel = wide(if removing {
        tr("Cancel uninstall")
    } else {
        tr("Cancel installation")
    });
    let retry = wide(tr("Recheck"));
    let end = wide(tr("End all and continue"));
    let buttons = [
        TASKDIALOG_BUTTON {
            nButtonID: IDCANCEL,
            pszButtonText: cancel.as_ptr(),
        },
        TASKDIALOG_BUTTON {
            nButtonID: RECHECK,
            pszButtonText: retry.as_ptr(),
        },
        TASKDIALOG_BUTTON {
            nButtonID: END,
            pszButtonText: end.as_ptr(),
        },
    ];
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION,
        pszWindowTitle: windows_sys::w!("TerraTerm"),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_WARNING_ICON,
        },
        pszMainInstruction: headline.as_ptr(),
        pszContent: body.as_ptr(),
        cButtons: if actionable { 3 } else { 2 },
        pButtons: buttons.as_ptr(),
        nDefaultButton: IDCANCEL,
        pszVerificationText: if actionable { risk.as_ptr() } else { null() },
        pfCallback: if actionable { Some(verification) } else { None },
        ..Default::default()
    };
    let mut selected = IDCANCEL;
    let mut acknowledged = 0;
    // SAFETY: the dialog is synchronous; its strings, buttons and result pointers
    // remain valid until it closes. Do not rely solely on the button's visual state.
    let result = unsafe {
        TaskDialogIndirect(
            &config,
            &mut selected,
            std::ptr::null_mut(),
            &mut acknowledged,
        )
    };
    if result != 0 {
        return Choice::Failed;
    }
    match selected {
        END if actionable && acknowledged != 0 => Choice::Close,
        RECHECK => Choice::Recheck,
        _ => Choice::Cancel,
    }
}
