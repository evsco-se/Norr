//! Launch one real Norr window and the environment it will use. All COM and
//! window calls are confined to the launcher STA. Only the core can navigate.
use std::{cell::OnceCell, rc::Rc};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::*,
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Ole::{OleInitialize, OleUninitialize},
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Interface, PCWSTR, w},
};
pub struct Desktop;
impl Desktop {
    pub fn enter() -> Option<Self> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            OleInitialize(None).ok()?;
        }
        Some(Self)
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe { OleUninitialize() }
    }
}

// Keep any subclass installed by the controller or accessibility software.
// Only the verified core installs the dispatcher for this STA's NorrWindow class.
// This procedure also serves windows created later by detaching tabs.
pub type Install = unsafe extern "system" fn(HWND, WNDPROC);
thread_local! {
    static DISPATCH: std::cell::Cell<WNDPROC> = const {std::cell::Cell::new(None)};
}
unsafe extern "system" fn install(_hwnd: HWND, proc: WNDPROC) {
    DISPATCH.set(proc);
}
unsafe extern "system" fn initial_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(target) = DISPATCH.get() {
        return unsafe { target(hwnd, msg, wp, lp) };
    }
    if msg == WM_NCCALCSIZE && wp.0 != 0 {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
pub fn frame() -> Option<HWND> {
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
        let class = w!("NorrWindow");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(initial_proc),
            hInstance: instance,
            hIcon: LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))
                .unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).ok()?,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return None;
        }
        // No WS_VISIBLE. The core applies the saved rectangle and all normal
        // controls before the first ShowWindow, just like its synchronous path.
        let created = CreateWindowExW(
            WS_EX_APPWINDOW,
            class,
            w!("Norr"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
        .ok();
        if created.is_none() {
            let _ = UnregisterClassW(class, Some(instance));
        }
        created
    }
}

type EnvHandler = ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler;
#[derive(Default)]
struct Init {
    result: OnceCell<(windows::core::HRESULT, Option<ICoreWebView2Environment>)>,
    receiver: OnceCell<EnvHandler>,
}
thread_local! {
    static WAITING: std::cell::RefCell<Option<Rc<Init>>>=const{std::cell::RefCell::new(None)};
}
// Only used if the environment did not finish synchronously. An owned
// completion handler keeps the original async request alive on this STA.
unsafe extern "system" fn bind_environment(ptr: *mut std::ffi::c_void) -> bool {
    let handler = unsafe { EnvHandler::from_raw(ptr) };
    let Some(init) = WAITING.take() else {
        return false;
    };
    if let Some((code, env)) = init.result.get() {
        let _ = unsafe { handler.Invoke(*code, env.as_ref()) };
        return true;
    }
    init.receiver.set(handler).is_ok()
}
pub fn environment() -> Option<ICoreWebView2Environment> {
    let profile = crate::routing::profile();
    std::fs::create_dir_all(&profile).ok()?;
    let folder = HSTRING::from(profile.join("WebView2").as_os_str());
    let cell = Rc::new(Init::default());
    let reply = cell.clone();
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &folder,
            None,
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env| {
                let code = hr.map_or_else(|e| e.code(), |_| windows::Win32::Foundation::S_OK);
                if let Some(target) = reply.receiver.get() {
                    return target.Invoke(code, env.as_ref());
                }
                let _ = reply.result.set((code, env));
                Ok(())
            })),
        )
        .ok()?;
    }
    if let Some((code, env)) = cell.result.get() {
        return code.is_ok().then(|| env.clone()).flatten();
    }
    WAITING.set(Some(cell));
    None
}
// Pass one owned callback between the two hash-matched modules. No Rust
// struct crosses the ABI and no reference leaves the UI apartment.
pub type Bind = unsafe extern "system" fn(*mut std::ffi::c_void) -> bool;
type Handler = ICoreWebView2CreateCoreWebView2ControllerCompletedHandler;

#[derive(Default)]
struct First {
    receiver: OnceCell<Handler>,
    complete: std::cell::Cell<bool>,
}
thread_local! {
    static REQUEST: std::cell::RefCell<Option<Rc<First>>>=const{std::cell::RefCell::new(None)};
}

unsafe extern "system" fn bind(ptr: *mut std::ffi::c_void) -> bool {
    // SAFETY: connect transfers a single AddRef via Interface::into_raw.
    let handler = unsafe { Handler::from_raw(ptr) };
    REQUEST
        .take()
        .is_some_and(|request| !request.complete.get() && request.receiver.set(handler).is_ok())
}

fn request_first(hwnd: HWND, env: &ICoreWebView2Environment) -> Option<Bind> {
    // An existing private rule file (even an empty or unreadable one)
    // requires the normal routing path. Do not send an address to WebView2.
    if !matches!(
        crate::routing::profile()
            .join("private-domains.dpapi")
            .try_exists(),
        Ok(false)
    ) {
        return None;
    }
    let mut args = std::env::args_os().skip(1);
    if let Some(first) = args.next()
        && (args.next().is_some()
            || !first
                .to_str()
                .is_some_and(|s| crate::routing::web_url(s.trim()).is_some()))
    {
        return None;
    }
    let request = Rc::new(First::default());
    let reply = request.clone();
    let callback = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, c| {
        reply.complete.set(true);
        if let Some(target) = reply.receiver.get() {
            let code = hr.map_or_else(|e| e.code(), |_| windows::Win32::Foundation::S_OK);
            return unsafe { target.Invoke(code, c.as_ref()) };
        }
        // A reentrant completion, failed launch, or a late rule change may
        // invalidate the request. No navigation or script has happened.
        if let Some(c) = c {
            let _ = unsafe { c.Close() };
        }
        Ok(())
    }));
    unsafe { env.CreateCoreWebView2Controller(hwnd, &callback) }.ok()?;
    REQUEST.set(Some(request));
    Some(bind)
}

pub fn dispatch(
    start: super::Entry,
    attempted: bool,
    frame: Option<HWND>,
    env: Option<ICoreWebView2Environment>,
) {
    let pending = frame
        .zip(env.as_ref())
        .and_then(|(window, env)| request_first(window, env))
        .or_else(|| {
            WAITING
                .with(|w| w.borrow().is_some())
                .then_some(bind_environment as Bind)
        });
    let frame = frame.unwrap_or_default();
    let raw = env.map_or(std::ptr::null_mut(), Interface::into_raw);
    // SAFETY: the hash-paired core consumes this one owned COM reference on
    // the same STA and owns the frame until DestroyWindow.
    unsafe { start(attempted, frame.0, raw, pending, install) };
    DISPATCH.set(None);
    WAITING.take();
    REQUEST.take();
}
