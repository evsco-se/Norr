//! Startup and secondary-link routing. Compiled into both the launcher and
//! core. The receiving window independently checks the URL and profile.
use std::path::PathBuf;
use url::Url;
use windows::{
    Win32::{
        Foundation::{HANDLE, LPARAM, WPARAM},
        System::DataExchange::COPYDATASTRUCT,
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

#[allow(dead_code)]
pub(crate) fn profile() -> PathBuf {
    std::env::var_os("NORR_PROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("Norr")
        })
}
/// Register Shell commands without starting a browser session.
pub(crate) fn register_only() -> bool {
    std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsStr::new("--register-start-menu")])
}
pub(crate) fn web_url(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || text.chars().any(char::is_control)
    {
        return None;
    }
    Some(url)
}

pub(crate) const PROFILE_PROP: PCWSTR = w!("Norr.Profile");
pub(crate) const OPEN_URL: usize = 0x4e6f7272;
const OPEN_FRAME: usize = 0x4e6f7246;
const OPEN_PRIVATE_FRAME: usize = 0x4e6f7250;

// Window requests carry only an opcode. Older builds accept OPEN_URL only,
// so the launcher falls back to its own window if none understands the opcode.
#[allow(dead_code)] // Receiver in the core only.
pub(crate) fn frame_request(data: &COPYDATASTRUCT) -> Option<bool> {
    match (data.dwData, data.cbData) {
        (OPEN_FRAME, 0) => Some(false),
        (OPEN_PRIVATE_FRAME, 0) => Some(true),
        _ => None,
    }
}

/// Tells windows of different profiles apart without exposing the path.
pub(crate) fn profile_mark(profile: &std::path::Path) -> HANDLE {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    profile.to_string_lossy().to_lowercase().hash(&mut hash);
    HANDLE((hash.finish() as usize | 1) as *mut _)
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Delivery {
    NoRecipient,
    Attempted,
    Accepted,
}

/// A timed-out WM_COPYDATA may still complete. Never send it to the same
/// window a second time when the full core starts.
pub(crate) fn hand_over(profile: &std::path::Path, url: &str) -> Delivery {
    let text: Vec<u16> = url.encode_utf16().collect();
    deliver(profile, OPEN_URL, &text)
}

#[allow(dead_code)] // Sender in the launcher only.
pub(crate) fn hand_over_frame(profile: &std::path::Path, private: bool) -> Delivery {
    let opcode = if private {
        OPEN_PRIVATE_FRAME
    } else {
        OPEN_FRAME
    };
    deliver(profile, opcode, &[])
}

fn deliver(profile: &std::path::Path, opcode: usize, text: &[u16]) -> Delivery {
    let mut result = Delivery::NoRecipient;
    let mark = profile_mark(profile);
    let data = COPYDATASTRUCT {
        dwData: opcode,
        cbData: std::mem::size_of_val(text) as u32,
        lpData: if text.is_empty() {
            std::ptr::null_mut()
        } else {
            text.as_ptr().cast_mut().cast()
        },
    };
    let mut last = None;
    unsafe {
        while let Ok(hwnd) = FindWindowExW(None, last, w!("NorrWindow"), None) {
            last = Some(hwnd);
            if GetPropW(hwnd, PROFILE_PROP) != mark {
                continue;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let mut answer = 0;
            result = Delivery::Attempted;
            let sent = SendMessageTimeoutW(
                hwnd,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM(&raw const data as isize),
                SMTO_ABORTIFHUNG,
                3000,
                Some(&mut answer),
            );
            if sent.0 != 0 && answer == 1 {
                return Delivery::Accepted;
            }
        }
    }
    result
}

#[test]
fn frames_accept_only_empty_known_messages() {
    let mut data = COPYDATASTRUCT {
        dwData: OPEN_FRAME,
        cbData: 0,
        lpData: std::ptr::null_mut(),
    };
    assert_eq!(frame_request(&data), Some(false));
    data.dwData = OPEN_PRIVATE_FRAME;
    assert_eq!(frame_request(&data), Some(true));
    data.cbData = 2;
    assert_eq!(frame_request(&data), None);
    data.cbData = 0;
    data.dwData = OPEN_URL;
    assert_eq!(frame_request(&data), None);
    data.dwData = 0;
    assert_eq!(frame_request(&data), None);
}
