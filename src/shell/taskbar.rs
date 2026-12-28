//! Window identity, Start shortcut and Explorer Jump List.
mod tasks;

use std::{ffi::OsString, path::Path};
use windows::{
    Win32::{
        Foundation::{HWND, PROPERTYKEY},
        Storage::EnhancedStorage::{
            PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
            PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
        },
        System::{Com::StructuredStorage::PROPVARIANT, Variant::VT_LPWSTR},
        UI::Shell::{
            PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
            SHStrDupW,
        },
    },
    core::{HSTRING, Result},
};

const APP_ID: &str = "Norr.Browser";

pub(super) fn identify() -> Result<()> {
    if cfg!(test) || std::env::var_os("NORR_PROFILE").is_some() {
        return Ok(());
    }
    unsafe {
        windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID))
    }
}

// Shell extension work can block. Keep it off the WebView2 thread and
// create all the shortcut COM objects in the same short-lived apartment.
pub(super) fn publish_on_start() {
    if cfg!(test) || std::env::var_os("NORR_PROFILE").is_some() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("Norr Start".into())
        .spawn(|| {
            use windows::Win32::System::Com::{
                COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
            };
            unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
                    if let Err(error) = publish() {
                        eprintln!("Norr Windows-meny: {error}");
                    }
                    CoUninitialize();
                }
            }
        });
}

/// Only regular profiles publish a persistent shortcut and menu.
pub(super) fn publish() -> Result<()> {
    if cfg!(test) || std::env::var_os("NORR_PROFILE").is_some() {
        return Ok(());
    }
    tasks::publish(&std::env::current_exe()?)
}

// Setting the ID tells Explorer to read the other properties, so set it last.
const KEYS: [PROPERTYKEY; 4] = [
    PKEY_AppUserModel_RelaunchCommand,
    PKEY_AppUserModel_RelaunchDisplayNameResource,
    PKEY_AppUserModel_RelaunchIconResource,
    PKEY_AppUserModel_ID,
];

fn relaunch_values(exe: &Path) -> [OsString; 4] {
    let mut command = OsString::from("\"");
    command.push(exe);
    command.push("\"");
    let mut icon = exe.as_os_str().to_owned();
    icon.push(",-1"); // Resource 1 in assets/norr.rc.
    [command, "Norr".into(), icon, APP_ID.into()]
}

fn string_value(text: &HSTRING) -> Result<PROPVARIANT> {
    let mut value = PROPVARIANT::default();
    unsafe {
        // Match InitPropVariantFromString. PROPVARIANT frees the copy on drop.
        let data = &mut *value.Anonymous.Anonymous;
        data.Anonymous.pwszVal = SHStrDupW(text)?;
        data.vt = VT_LPWSTR;
    }
    Ok(value)
}

pub(super) fn configure(hwnd: HWND) -> Result<()> {
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd)? };
    for (key, text) in KEYS.iter().zip(relaunch_values(&std::env::current_exe()?)) {
        let value = string_value(&HSTRING::from(text))?;
        unsafe {
            store.SetValue(key, &value)?;
            #[cfg(test)]
            assert_eq!(store.GetValue(key)?, value);
        }
    }
    Ok(())
}

pub(super) fn clear(hwnd: HWND) {
    if let Ok(store) = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) } {
        for key in KEYS.iter().rev() {
            let _ = unsafe { store.SetValue(key, &PROPVARIANT::default()) };
        }
    }
}

#[test]
fn taskbar_quotes_only_the_program_path() {
    let path = Path::new(r"C:\Mina program\Åre\Norr.exe");
    let [command, name, icon, id] = relaunch_values(path);
    assert_eq!(command, r#""C:\Mina program\Åre\Norr.exe""#);
    assert_eq!(name, "Norr");
    assert_eq!(icon, r"C:\Mina program\Åre\Norr.exe,-1");
    assert_eq!(id, "Norr.Browser");
}
