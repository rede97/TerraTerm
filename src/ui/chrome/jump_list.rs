// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from WinC's windows/jump_list.rs (Apache-2.0),
// Copyright 2026 Chenyme and DEEIX AI.
//! Explorer links carry a ReConsole launch ID, never a saved command line.

use crate::{i18n::tr, profiles::quote_arg, recent::Entry};
use std::collections::HashSet;
use windows::Win32::Foundation::{E_ACCESSDENIED, RPC_E_CHANGED_MODE};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_Link_Arguments, PKEY_Title,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
};
use windows::core::{HSTRING, Interface, Result};

struct Apartment;

impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: initialize the workspace thread or join its existing apartment.
        unsafe {
            let mut hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if hr == RPC_E_CHANGED_MODE {
                hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            hr.ok()?;
        }
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balance one successful CoInitializeEx (including S_FALSE) on this thread.
        unsafe { CoUninitialize() }
    }
}

/// Run on the workspace thread. A successful commit clears Explorer's removals;
/// return the IDs so the workspace can ask ReConsole to remove them.
pub(crate) fn publish(app_id: &str, instance: &str, recent: &[Entry]) -> Result<Vec<String>> {
    let _apartment = Apartment::enter()?;
    let exe = HSTRING::from(std::env::current_exe()?.as_os_str());
    let instance = quote_arg(instance);
    // SAFETY: all interfaces are created and released before the apartment guard
    // drops. The strings, property values and collections outlive the calls.
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(app_id))?;
        let app_id = PROPVARIANT::from(app_id);
        let mut slots = 0;
        let dropped: IObjectArray = list.BeginList(&mut slots)?;
        let result = (|| {
            let dismissed = removed_arguments(&dropped)?;
            let (visible, removed) = select(&instance, recent, slots as usize, &dismissed);
            if !visible.is_empty() {
                let items: IObjectCollection =
                    CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
                for (entry, args) in &visible {
                    let title = title(entry, visible.iter().map(|(entry, _)| *entry));
                    let tip = entry.directory.to_string_lossy();
                    items.AddObject(&link(&exe, &app_id, args, &title, &tip)?)?;
                }
                // History can be disabled by the user or group policy. Explorer
                // still expects the non-personalized tasks and a commit then.
                let category = HSTRING::from(tr("Recent launches"));
                if let Err(err) = list.AppendCategory(&category, &items)
                    && err.code() != E_ACCESSDENIED
                {
                    return Err(err);
                }
            }
            let tasks: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            let new_window = tr("New window");
            tasks.AddObject(&link(
                &exe,
                &app_id,
                &arguments(&instance, None),
                new_window,
                new_window,
            )?)?;
            list.AddUserTasks(&tasks)?;
            list.CommitList()?;
            Ok(removed)
        })();
        if result.is_err() {
            let _ = list.AbortList();
        }
        result
    }
}

fn link(
    exe: &HSTRING,
    app_id: &PROPVARIANT,
    args: &str,
    title: &str,
    tip: &str,
) -> Result<IShellLinkW> {
    // SAFETY: called in the publishing apartment. Each input lives through
    // its setter, and the property store belongs to this link.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(exe)?;
        link.SetArguments(&HSTRING::from(args))?;
        link.SetIconLocation(exe, 0)?;
        link.SetDescription(&HSTRING::from(tip))?;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&PKEY_Title, &PROPVARIANT::from(title))?;
        store.SetValue(&PKEY_AppUserModel_ID, app_id)?;
        store.Commit()?;
        Ok(link)
    }
}

fn removed_arguments(dropped: &IObjectArray) -> Result<HashSet<String>> {
    let mut args = HashSet::new();
    // SAFETY: the array and its links live in this apartment. Non-link shell
    // items are not ours. The property store avoids GetArguments truncation.
    unsafe {
        for index in 0..dropped.GetCount()? {
            if let Ok(link) = dropped.GetAt::<IShellLinkW>(index) {
                let store: IPropertyStore = link.cast()?;
                args.insert(store.GetValue(&PKEY_Link_Arguments)?.to_string());
            }
        }
    }
    Ok(args)
}

fn arguments(quoted_instance: &str, entry: Option<&Entry>) -> String {
    match entry {
        Some(entry) => format!(
            "--instance {quoted_instance} --recent {}",
            quote_arg(&entry.id)
        ),
        None => format!("--instance {quoted_instance} --new"),
    }
}

fn select<'a>(
    quoted_instance: &str,
    recent: &'a [Entry],
    slots: usize,
    dismissed: &HashSet<String>,
) -> (Vec<(&'a Entry, String)>, Vec<String>) {
    let mut visible = Vec::with_capacity(slots.min(recent.len()));
    let mut removed = Vec::new();
    for entry in recent {
        // Newly opened folders may have pushed a dismissed item off the list.
        if visible.len() == slots && dismissed.is_empty() {
            break;
        }
        let args = arguments(quoted_instance, Some(entry));
        if dismissed.contains(&args) {
            removed.push(entry.id.clone());
        } else if visible.len() < slots {
            visible.push((entry, args));
        }
    }
    (visible, removed)
}

fn title<'a>(entry: &Entry, mut peers: impl Iterator<Item = &'a Entry>) -> String {
    let dir = &entry.directory;
    let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
    let profile = &entry.profile;
    if let Some(parent) = dir.parent()
        && peers
            .any(|other| other.directory != *dir && other.directory.file_name() == dir.file_name())
    {
        format!("{name} - {profile} ({})", parent.display())
    } else {
        format!("{name} - {profile}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(directory: &str, profile: &str) -> Entry {
        Entry {
            id: profile.to_owned(),
            serial: None,
            directory: directory.into(),
            profile: profile.into(),
            command: profile.into(),
        }
    }

    #[test]
    fn titles_preserve_roots_and_only_qualify_different_folders() {
        let entries = [
            entry(r"C:\src\reconsole", "omp"),
            entry(r"C:\src\reconsole", "pwsh"),
            entry(r"D:\src\reconsole", "omp"),
            entry(r"E:\", "omp"),
        ];
        assert_eq!(title(&entries[0], entries[..2].iter()), "reconsole - omp");
        assert_eq!(
            title(&entries[0], entries.iter()),
            r"reconsole - omp (C:\src)"
        );
        assert_eq!(
            title(&entries[2], entries.iter()),
            r"reconsole - omp (D:\src)"
        );
        assert_eq!(title(&entries[3], entries.iter()), r"E:\ - omp");
    }

    #[test]
    fn launch_arguments_use_the_id_not_mutable_profile_or_command_text() {
        let instance = quote_arg("work group");
        let folder = Entry {
            id: "stable-42".into(),
            ..entry(r"C:\my work\", r#"终端 "A""#)
        };
        assert_eq!(
            arguments(&instance, Some(&folder)),
            r#"--instance "work group" --recent stable-42"#
        );
        assert_eq!(
            arguments(&instance, None),
            r#"--instance "work group" --new"#
        );
    }

    #[test]
    fn removals_are_profile_specific_even_beyond_the_slot_limit() {
        let recent = [
            entry(r"C:\src", "omp"),
            entry(r"C:\src", "pwsh"),
            Entry {
                id: "other".into(),
                ..entry(r"D:\src", "omp")
            },
        ];
        let dismissed = HashSet::from([
            arguments("work", Some(&recent[0])),
            arguments("work", Some(&recent[2])),
        ]);
        let (visible, removed) = select("work", &recent, 1, &dismissed);
        assert_eq!(visible[0].0, &recent[1]);
        assert_eq!(removed, [recent[0].id.clone(), recent[2].id.clone()]);
    }

    #[test]
    #[ignore = "publishes and deletes a temporary Windows Explorer Jump List"]
    fn publish_to_temporary_app_id() -> Result<()> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = format!("TerraTerm.Tests.JumpList.{}.{stamp}", std::process::id());
        let recent = [Entry {
            directory: std::env::temp_dir(),
            ..entry("", "test profile")
        }];
        let _apartment = Apartment::enter()?;
        // SAFETY: this test owns the temporary ID. Delete its list on both
        // success and error before making any assertions about the result.
        unsafe {
            let list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            let published = publish(&id, "test", &recent);
            let cleanup = list.DeleteList(&HSTRING::from(id.as_str()));
            let removed = published?;
            cleanup?;
            assert!(removed.is_empty());

            // Explorer returns removed links as an object array. Exercise the
            // property round trip with a real shell link and native collection.
            let exe = HSTRING::from(std::env::current_exe()?.as_os_str());
            let args = arguments(&quote_arg("test"), Some(&recent[0]));
            let item = link(&exe, &PROPVARIANT::from(id.as_str()), &args, "Test", "Test")?;
            let props: IPropertyStore = item.cast()?;
            assert_eq!(props.GetValue(&PKEY_AppUserModel_ID)?.to_string(), id);
            assert_eq!(props.GetValue(&PKEY_Title)?.to_string(), "Test");
            let items: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            items.AddObject(&item)?;
            assert!(removed_arguments(&items)?.contains(&args));
        }
        Ok(())
    }
}
