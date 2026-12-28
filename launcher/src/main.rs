#![windows_subsystem = "windows"]
mod integrity;
#[path = "../../src/routing.rs"]
mod routing;
mod startup;
// Small, version-paired launcher for the full Norr window and existing profiles.
// It does not create, warm, or retain any controller. It loads the full app.
use std::{
    ffi::{OsStr, OsString, c_void},
    fs::OpenOptions,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    ptr::null_mut,
};
const EXPECTED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/core.sha256"));
const FILE_SHARE_READ: u32 = 1;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
type Ptr = *mut c_void;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: Ptr, flags: u32) -> Ptr;
    fn GetProcAddress(module: Ptr, name: *const u8) -> Ptr;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(owner: Ptr, text: *const u16, title: *const u16, flags: u32) -> i32;
}
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
type Entry = unsafe extern "system" fn(bool, Ptr, Ptr, Option<startup::Bind>, startup::Install);

fn load_core() -> Option<(std::fs::File, Entry)> {
    let path = std::env::current_exe()
        .ok()?
        .with_file_name("norr_core.dll");
    let mut locked = OpenOptions::new()
        .read(true)
        .custom_flags(0x00200000) // FILE_FLAG_OPEN_REPARSE_POINT
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .ok()?;
    if !locked.metadata().ok()?.is_file() {
        return None;
    }
    if integrity::digest(&mut locked)?.as_slice() != EXPECTED {
        return None;
    }
    // Absolute adjacent path, no current-directory fallback, system DLLs only.
    // Keep write and delete sharing disabled through LoadLibraryEx and execution.
    // SAFETY: a verified, same-build Rust cdylib exports this precise ABI.
    unsafe {
        let handle = LoadLibraryExW(
            wide(path.as_os_str()).as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if handle.is_null() {
            return None;
        }
        let entry = GetProcAddress(handle, c"norr_entry".as_ptr().cast());
        if entry.is_null() {
            return None;
        }
        let start = std::mem::transmute::<Ptr, Entry>(entry);
        Some((locked, start))
    }
}
fn run(attempted: bool) -> Option<()> {
    // Keep the worker away from UI and WebView2. It only locks, checks and
    // loads our own program module. It is always joined before the entry call.
    let load = std::thread::Builder::new().spawn(load_core);
    let desktop = if routing::register_only() {
        None
    } else {
        startup::Desktop::enter()
    };
    let frame = desktop.as_ref().and_then(|_| startup::frame());
    let env = desktop.as_ref().and_then(|_| startup::environment());
    let loaded = match load {
        Ok(join) => join.join().ok().flatten(),
        Err(_) => load_core(),
    };
    let Some((locked, start)) = loaded else {
        if let Some(window) = frame {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window);
            }
        }
        return None;
    };
    startup::dispatch(start, attempted, frame, env);
    drop(locked);
    Some(())
}

enum Shortcut {
    Frame(bool),
    Link(url::Url),
}

// Keep searches, files and combinations like --incognito URL in the core.
// A frame request never sends a command line or address to another process.
fn shortcut(mut args: impl Iterator<Item = OsString>) -> Option<Shortcut> {
    let arg = args.next();
    if args.next().is_some() {
        return None;
    }
    match arg.as_deref() {
        None => Some(Shortcut::Frame(false)),
        Some(a) if a == "--new-window" => Some(Shortcut::Frame(false)),
        Some(a) if a == "--incognito" => Some(Shortcut::Frame(true)),
        Some(a) => routing::web_url(a.to_str()?.trim()).map(Shortcut::Link),
    }
}

fn main() {
    let delivery = match shortcut(std::env::args_os().skip(1)) {
        Some(Shortcut::Frame(private)) => routing::hand_over_frame(&routing::profile(), private),
        Some(Shortcut::Link(url)) => routing::hand_over(&routing::profile(), url.as_str()),
        None => routing::Delivery::NoRecipient,
    };
    if delivery == routing::Delivery::Accepted {
        return;
    }
    if run(delivery == routing::Delivery::Attempted).is_none() {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(OsStr::new(
                    "Installationen av Norr är skadad eller ofullständig.",
                ))
                .as_ptr(),
                wide(OsStr::new("Norr")).as_ptr(),
                16,
            );
        }
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_dll_is_required() {
        let dir = std::env::current_exe().unwrap();
        let core = dir
            .ancestors()
            .map(|p| p.join("norr_core.dll"))
            .find(|p| p.is_file())
            .expect("built norr_core.dll");
        let mut file = std::fs::File::open(core).unwrap();
        assert_eq!(integrity::digest(&mut file).unwrap().as_slice(), EXPECTED);
        let mut wrong = std::fs::File::open(dir).unwrap();
        assert_ne!(integrity::digest(&mut wrong).unwrap().as_slice(), EXPECTED);
    }
    #[test]
    fn only_ordinary_web_addresses_can_use_the_shortcut() {
        assert!(routing::web_url("https://example.org/Å").is_some());
        for addr in [
            "https://user:pass@example.org",
            "file:///c:/",
            "javascript:alert(1)",
            "https://bad\nname",
            "about:blank",
        ] {
            assert!(routing::web_url(addr).is_none());
        }
    }
    #[test]
    fn only_exact_frame_commands_are_forwarded() {
        let parse = |args: &[&str]| shortcut(args.iter().map(|arg| OsString::from(*arg)));
        assert!(matches!(parse(&[]), Some(Shortcut::Frame(false))));
        assert!(matches!(
            parse(&["--new-window"]),
            Some(Shortcut::Frame(false))
        ));
        assert!(matches!(
            parse(&["--incognito"]),
            Some(Shortcut::Frame(true))
        ));
        assert!(matches!(
            parse(&["https://example.org"]),
            Some(Shortcut::Link(_))
        ));
        for flag in ["--new-window", "--incognito"] {
            assert!(parse(&[flag, "https://example.org"]).is_none());
            assert!(parse(&["https://example.org", flag]).is_none());
        }
        for flag in [
            "--register-start-menu",
            "--settings",
            "--incognito ",
            "--unknown",
            "",
        ] {
            assert!(parse(&[flag]).is_none());
        }
    }
}
