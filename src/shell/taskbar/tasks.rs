//! Only static commands go to Explorer. In particular no per-profile URLs,
//! search text or names of the user's documents are included.
use super::{APP_ID, PKEY_AppUserModel_ID, string_value};
use std::{
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Storage::{EnhancedStorage::PKEY_Title, FileSystem::MoveFileW},
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateGuid, CoCreateInstance, CoTaskMemFree, IPersistFile,
            STGM_READ,
        },
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, FOLDERID_Programs, ICustomDestinationList,
            IShellLinkDataList, IShellLinkW, KF_FLAG_DEFAULT,
            PropertiesSystem::IPropertyStore,
            SHCNE_CREATE, SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify, SHGetKnownFolderPath,
            SLDF_RUNAS_USER, SLGP_RAWPATH, ShellLink,
        },
    },
    core::{HSTRING, Interface, Result},
};

const TASKS: [(&str, &str); 5] = [
    ("Nytt fönster", "--new-window"),
    ("Nytt inkognitofönster", "--incognito"),
    ("Bokmärken", "--bookmarks"),
    ("Historik", "--history"),
    ("Inställningar", "--settings"),
];

fn link(exe: &Path, id: &HSTRING, task: Option<(&str, &str)>) -> Result<IShellLinkW> {
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let target = HSTRING::from(exe);
        shortcut.SetPath(&target)?;
        shortcut.SetIconLocation(&target, 0)?;
        if let Some(dir) = exe.parent() {
            shortcut.SetWorkingDirectory(&HSTRING::from(dir))?;
        }
        let store: IPropertyStore = shortcut.cast()?;
        store.SetValue(&PKEY_AppUserModel_ID, &string_value(id)?)?;
        if let Some((title, arg)) = task {
            shortcut.SetArguments(&HSTRING::from(arg))?;
            store.SetValue(&PKEY_Title, &string_value(&HSTRING::from(title))?)?;
        }
        store.Commit()?;
        Ok(shortcut)
    }
}

fn user_tasks(exe: &Path, id: &HSTRING) -> Result<IObjectArray> {
    unsafe {
        let tasks: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for (title, arg) in TASKS {
            tasks.AddObject(&link(exe, id, Some((crate::i18n::tr(title), arg)))?)?;
        }
        tasks.cast()
    }
}

fn commit(id: &HSTRING, tasks: &IObjectArray) -> Result<()> {
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(id)?;
        // Removed items are destinations. This list contains tasks only.
        let mut slots = 0;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        if let Err(error) = list.AddUserTasks(tasks).and_then(|_| list.CommitList()) {
            let _ = list.AbortList();
            return Err(error);
        }
        Ok(())
    }
}

fn programs_folder() -> Result<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)?;
        let path = OsString::from_wide(raw.as_wide());
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(path.into())
    }
}

// A user may have copied our AppID into a personalized shortcut. Only upgrade
// the original, argument-free launcher with its matching icon and working dir.
fn managed_target(path: &Path, id: &HSTRING) -> Result<Option<PathBuf>> {
    let wide_path = |buf: &[u16]| {
        let len = buf.iter().position(|&n| n == 0).unwrap_or(buf.len());
        PathBuf::from(OsString::from_wide(&buf[..len]))
    };
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut
            .cast::<IPersistFile>()?
            .Load(&HSTRING::from(path), STGM_READ)?;
        let store: IPropertyStore = shortcut.cast()?;
        if store.GetValue(&PKEY_AppUserModel_ID)?.to_string() != id.to_string()
            || shortcut.GetHotkey()? != 0
            || shortcut.GetShowCmd()? != windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL
            || shortcut.cast::<IShellLinkDataList>()?.GetFlags()? & SLDF_RUNAS_USER.0 as u32 != 0
        {
            return Ok(None);
        }
        let mut buf = vec![0u16; 32768];
        shortcut.GetArguments(&mut buf)?;
        if buf[0] != 0 {
            return Ok(None);
        }
        shortcut.GetDescription(&mut buf)?;
        if buf[0] != 0 {
            return Ok(None);
        }
        shortcut.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        let target = wide_path(&buf);
        shortcut.GetWorkingDirectory(&mut buf)?;
        if target.parent() != Some(wide_path(&buf).as_path()) {
            return Ok(None);
        }
        let mut index = -1;
        shortcut.GetIconLocation(&mut buf, &mut index)?;
        Ok((index == 0 && wide_path(&buf) == target).then_some(target))
    }
}

// A normal launch of a second portable copy must not take over the shortcut
// or redirect the Jump List belonging to the explicitly registered copy.
fn ensure_shortcut(dir: &Path, exe: &Path, id: &HSTRING, upgrade: bool) -> Result<bool> {
    let mut vacant = None;
    for name in ["Norr.lnk", "Norr webbläsare.lnk"] {
        let path = dir.join(name);
        let meta = match path.symlink_metadata() {
            Ok(meta) if meta.is_file() && meta.len() <= 1024 * 1024 => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                vacant.get_or_insert(path);
                continue;
            }
            _ => continue,
        };
        let before = if upgrade && !meta.permissions().readonly() {
            fs::read(&path).ok()
        } else {
            None
        };
        let Ok(Some(target)) = managed_target(&path, id) else {
            continue;
        };
        if target == exe {
            return Ok(true);
        }
        if !target
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("norr.exe"))
        {
            continue;
        }
        let Some(before) = before else {
            return Ok(false);
        };
        return save_shortcut(&path, exe, id, Some(&before));
    }
    match vacant {
        Some(path) => save_shortcut(&path, exe, id, None),
        None => Ok(false),
    }
}

fn save_shortcut(path: &Path, exe: &Path, id: &HSTRING, before: Option<&[u8]>) -> Result<bool> {
    let file: IPersistFile = link(exe, id, None)?.cast()?;
    let tmp = path.with_file_name(format!(".Norr-{:?}.lnk", unsafe { CoCreateGuid()? }));
    let dest = HSTRING::from(path);
    let save = || unsafe {
        let src = HSTRING::from(tmp.as_path());
        file.Save(&src, false)?;
        let event = if let Some(expected) = before {
            // Recheck after COM has pumped messages and written the new link.
            if !path.symlink_metadata()?.is_file() || fs::read(path)? != expected {
                return Ok(false);
            }
            fs::rename(&tmp, path)?;
            SHCNE_UPDATEITEM
        } else {
            // Never replace a destination created by a concurrent launch.
            if let Err(error) = MoveFileW(&src, &dest) {
                return if path.try_exists()? {
                    Ok(false)
                } else {
                    Err(error)
                };
            }
            SHCNE_CREATE
        };
        SHChangeNotify(event, SHCNF_PATHW, Some(dest.as_ptr().cast()), None);
        Ok(true)
    };
    let result = save();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn publish(exe: &Path) -> Result<()> {
    let id = HSTRING::from(APP_ID);
    let upgrade = crate::routing::register_only();
    let shortcut = programs_folder().and_then(|dir| ensure_shortcut(&dir, exe, &id, upgrade));
    if matches!(shortcut, Ok(false)) {
        if upgrade {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        return Ok(());
    }
    // A read-only or redirected Start folder should not prevent the window
    // and taskbar from receiving their own Jump List.
    commit(&id, &user_tasks(exe, &id)?)?;
    shortcut.map(|_| ())
}

#[test]
#[ignore = "Uses Explorer COM with a unique, temporary AppID and shortcut directory."]
fn jump_list_smoke() -> Result<()> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    struct Cleanup {
        dir: PathBuf,
        id: HSTRING,
        list: ICustomDestinationList,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = unsafe { self.list.DeleteList(&self.id) };
            for name in ["Norr.lnk", "Norr webbläsare.lnk", "norr.exe"] {
                let _ = fs::remove_file(self.dir.join(name));
            }
            let _ = fs::remove_dir(&self.dir);
        }
    }

    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
    let unique = format!("Norr.Test.{:?}", unsafe { CoCreateGuid()? });
    let dir = std::env::temp_dir().join(&unique);
    let list = unsafe { CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)? };
    fs::create_dir(&dir)?;
    let guard = Cleanup {
        dir,
        id: HSTRING::from(unique.as_str()),
        list,
    };
    let exe = std::env::current_exe()?;
    let tasks = user_tasks(&exe, &guard.id)?;
    assert_eq!(unsafe { tasks.GetCount()? } as usize, TASKS.len());
    let mut path = vec![0u16; 32768];
    let wide_path = |buf: &[u16]| {
        let len = buf.iter().position(|&n| n == 0).unwrap();
        PathBuf::from(OsString::from_wide(&buf[..len]))
    };
    for (i, (name, args)) in TASKS.iter().enumerate() {
        let task: IShellLinkW = unsafe { tasks.GetAt(i as u32)? };
        let store: IPropertyStore = task.cast()?;
        let mut buffer = [0; 128];
        unsafe {
            assert_eq!(store.GetValue(&PKEY_Title)?.to_string(), *name);
            assert_eq!(store.GetValue(&PKEY_AppUserModel_ID)?.to_string(), unique);
            task.GetPath(&mut path, std::ptr::null_mut(), 0)?;
            assert_eq!(wide_path(&path).canonicalize()?, exe.canonicalize()?);
            let mut index = -1;
            task.GetIconLocation(&mut path, &mut index)?;
            assert_eq!(wide_path(&path).canonicalize()?, exe.canonicalize()?);
            assert_eq!(index, 0);
            task.GetArguments(&mut buffer)?;
        }
        let len = buffer.iter().position(|&n| n == 0).unwrap();
        assert_eq!(String::from_utf16(&buffer[..len]).unwrap(), *args);
    }

    let register =
        |target: &Path, explicit| ensure_shortcut(&guard.dir, target, &guard.id, explicit);
    let old = guard.dir.join("norr.exe");
    fs::write(&old, b"temporary old target")?;
    assert!(register(&old, false)?);
    let path = guard.dir.join("Norr.lnk");
    let fallback = guard.dir.join("Norr webbläsare.lnk");
    let original = fs::read(&path)?;
    assert_eq!(managed_target(&path, &guard.id)?.as_ref(), Some(&old));
    assert!(!register(&exe, false)?);
    assert_eq!(fs::read(&path)?, original);
    assert!(register(&exe, true)?);
    assert_eq!(managed_target(&path, &guard.id)?.as_ref(), Some(&exe));
    let upgraded = fs::read(&path)?;
    assert!(register(&exe, true)?);
    assert_eq!(fs::read(&path)?, upgraded);
    assert!(!fallback.try_exists()?);
    // A changed file or concurrent creator wins over a stale proposal.
    assert!(!save_shortcut(&path, &old, &guard.id, Some(&original))?);
    assert!(!save_shortcut(&path, &old, &guard.id, None)?);
    assert_eq!(fs::read(&path)?, upgraded);
    // Even a shortcut retaining Norr's ID must survive user customizations.
    let custom: IPersistFile = link(&old, &guard.id, Some(TASKS[1]))?.cast()?;
    unsafe { custom.Save(&HSTRING::from(path.as_path()), false)? };
    let personalized = fs::read(&path)?;
    assert!(register(&old, true)?);
    assert_eq!(fs::read(&path)?, personalized);
    assert_eq!(managed_target(&fallback, &guard.id)?.as_ref(), Some(&old));
    fs::write(&path, b"existing shortcut")?;
    assert!(register(&exe, true)?);
    assert_eq!(fs::read(path)?, b"existing shortcut");
    assert_eq!(managed_target(&fallback, &guard.id)?.as_ref(), Some(&exe));
    commit(&guard.id, &tasks)?;
    unsafe { guard.list.DeleteList(&guard.id)? };
    Ok(())
}
