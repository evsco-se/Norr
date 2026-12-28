//! WebView2 opens its inspector as a top-level window. Keep the native
//! frontend (including the context-menu selection) in a clipped child host.
use super::*;
use std::time::{Duration, Instant};
use windows::Win32::UI::{Accessibility::*, HiDpi::*};

#[derive(Default)]
pub(super) struct Watch {
    hooks: OnceCell<Hooks>,
    pending: Cell<Option<Instant>>,
    candidate: Cell<HWND>,
    pub width: Cell<Option<f32>>,
}

struct Hooks {
    pid: u32,
    events: [HWINEVENTHOOK; 2],
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in self.events {
            if !hook.is_invalid() {
                let _ = unsafe { UnhookWinEvent(hook) };
            }
        }
    }
}

impl Watch {
    pub fn expect(&self, tab: &Tab) {
        if tab.inspector.docked() || !self.subscribe(tab) {
            return;
        }
        // A shared browser process can only tell us which DevTools window was
        // just opened. Do not let an old, dismissed menu claim another one.
        for a in crate::windows_open() {
            a.inspector.cancel();
        }
        self.pending.set(Some(Instant::now()));
    }

    fn subscribe(&self, tab: &Tab) -> bool {
        let Some(web) = tab.page() else { return false };
        let mut pid = 0;
        unsafe {
            if web.BrowserProcessId(&mut pid).is_err() || pid == 0 {
                return false;
            }
            let hooks = self.hooks.get_or_init(|| {
                let watch = |start, end| {
                    SetWinEventHook(
                        start,
                        end,
                        None,
                        Some(window_event),
                        pid,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    )
                };
                Hooks {
                    pid,
                    events: [
                        watch(EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW),
                        watch(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
                    ],
                }
            });
            hooks.pid == pid && !hooks.events[0].is_invalid()
        }
    }

    fn waiting(&self) -> bool {
        // A dismissed native menu has no completion callback.
        self.pending
            .get()
            .is_some_and(|start| start.elapsed() < Duration::from_secs(120))
    }

    pub fn cancel(&self) {
        self.pending.take();
        self.candidate.take();
    }

    fn owns(&self, hwnd: HWND) -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        self.hooks.get().is_some_and(|hooks| hooks.pid == pid)
    }

    // Windows sharing Norr's profile can share a WebView2 browser process.
    pub fn deactivated(&self, next: HWND) {
        if self.waiting() && !self.owns(next) {
            self.cancel();
        }
    }
}

unsafe extern "system" fn window_event(
    hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 || child != 0 || hwnd.is_invalid() {
        return;
    }
    let Some(a) = crate::windows_open().into_iter().find(|a| {
        a.inspector
            .hooks
            .get()
            .is_some_and(|h| h.events.contains(&hook))
    }) else {
        return;
    };
    let relevant = match event {
        EVENT_OBJECT_DESTROY => true,
        EVENT_OBJECT_SHOW => a.inspector.waiting(),
        EVENT_OBJECT_NAMECHANGE => a.inspector.candidate.get() == hwnd,
        _ => false,
    };
    if relevant {
        // Avoid re-entering WebView2 or changing the window tree inside a hook.
        a.post(Command::InspectorWindow(hwnd, event));
    }
}

#[derive(Default)]
pub(super) struct Inspector {
    dock: Cell<Option<Dock>>,
}

#[derive(Clone, Copy)]
struct Dock {
    host: HWND,
    tools: HWND,
    style: WINDOW_STYLE,
    original: RECT,
}

impl App {
    pub(super) fn inspector_window(&self, hwnd: HWND, event: u32) {
        let watch = &self.inspector;
        if event == EVENT_OBJECT_DESTROY {
            if watch.candidate.get() == hwnd {
                watch.cancel();
            }
            for tab in self.tab_list() {
                if let Some(dock) = tab.inspector.dock.get()
                    && dock.tools == hwnd
                {
                    tab.inspector.dock.take();
                    let _ = unsafe { DestroyWindow(dock.host) };
                    if self.is_current(&tab) {
                        self.reflow_inspector();
                    }
                    break;
                }
            }
            return;
        }
        if !watch.waiting() || !watch.owns(hwnd) {
            return;
        }
        unsafe {
            // Only consider a newly shown, unowned browser window. Chromium
            // can set its title after SHOW, when the frontend finishes loading.
            if event == EVENT_OBJECT_SHOW {
                let mut class = [0; 64];
                let len = GetClassNameW(hwnd, &mut class) as usize;
                if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0
                    || !class[..len]
                        .iter()
                        .copied()
                        .eq("Chrome_WidgetWin_1".encode_utf16())
                {
                    return;
                }
                watch.candidate.set(hwnd);
            }
            if watch.candidate.get() != hwnd || GetParent(hwnd).is_ok() {
                return;
            }
            let mut title = [0; 32];
            let n = GetWindowTextW(hwnd, &mut title) as usize;
            let title = String::from_utf16_lossy(&title[..n]);
            if title != "DevTools" && !title.starts_with("DevTools - ") {
                return;
            }
        }
        watch.cancel();
        if let Some(tab) = self.current()
            && !tab.inspector.docked()
            && let Some(dock) = Dock::attach(self.hwnd, hwnd)
        {
            tab.inspector.dock.set(Some(dock));
            self.reflow_inspector();
        }
    }

    pub(super) fn toggle_inspector(&self) {
        let Some(tab) = self.current() else { return };
        if let Some(dock) = tab.inspector.dock.get() {
            let _ = unsafe { PostMessageW(Some(dock.tools), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            tab.focus();
        } else if let Some(web) = tab.page() {
            self.inspector.expect(&tab);
            if unsafe { web.OpenDevToolsWindow() }.is_err() {
                self.inspector.cancel();
            }
        }
    }

    pub(super) fn undock_inspector(&self) {
        if let Some(tab) = self.current()
            && let Some(dock) = tab.inspector.dock.take()
        {
            dock.detach(false);
            self.reflow_inspector();
        }
    }

    pub(super) fn inspector_rect(&self) -> Option<RECT> {
        if !self.current()?.inspector.docked() {
            return None;
        }
        let mut area = self.client();
        area.top = self.px(self.top());
        area.right -= self.dock_width();
        let left = self.px(self.rail_width());
        area.left = left
            + page_width(
                (area.right - left).max(0),
                self.scale.get(),
                self.inspector.width.get(),
            );
        Some(area)
    }

    pub(super) fn reflow_inspector(&self) {
        if let Some(tab) = self.current() {
            tab.resized(self.bounds());
        }
        self.place_panel();
        self.redraw();
    }
}

fn page_width(available: i32, scale: f32, requested: Option<f32>) -> i32 {
    let width = (requested.unwrap_or(480.).max(300.) * scale).round() as i32;
    // At very narrow widths the script editor may already take half the window.
    let minimum = ((260. * scale).round() as i32).min(available / 2);
    (available - width).max(minimum)
}

#[test]
fn inspector_leaves_room_for_the_page() {
    assert_eq!(page_width(1280, 1., None), 800);
    assert_eq!(page_width(1920, 1.5, None), 1200);
    assert_eq!(page_width(1280, 1., Some(560.)), 720);
    assert_eq!(page_width(1280, 1., Some(10.)), 980);
    assert_eq!(page_width(620, 1., Some(900.)), 260);
    assert_eq!(page_width(320, 1., None), 160);
}

impl Inspector {
    pub fn docked(&self) -> bool {
        self.dock.get().is_some()
    }

    pub fn hide(&self) {
        if let Some(dock) = self.dock.get() {
            let _ = unsafe { ShowWindow(dock.host, SW_HIDE) };
        }
    }

    pub fn close(&self) {
        if let Some(dock) = self.dock.take() {
            dock.detach(true);
        }
    }

    /// Keep a docked inspector attached to the live page. Fall back to the
    /// native standalone DevTools window if the host cannot be transferred.
    pub fn move_to(&self, dest: &App, tab: &Tab) {
        let Some(dock) = self.dock.get() else { return };
        if dest.inspector.subscribe(tab) && unsafe { SetParent(dock.host, Some(dest.hwnd)) }.is_ok()
        {
            return;
        }
        self.dock.take();
        dock.detach(false);
    }

    pub fn place(&self) {
        let Some(dock) = self.dock.get() else { return };
        let Some(a) = unsafe { GetParent(dock.host) }
            .ok()
            .and_then(crate::app_for)
        else {
            return;
        };
        let Some(mut r) = a.inspector_rect() else {
            return;
        };
        r.left += a.px(chrome::DIVIDER);
        r.top += a.px(chrome::INSPECTOR_BAR);
        let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        unsafe {
            let _ = SetWindowPos(
                dock.host,
                None,
                r.left,
                r.top,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            // Chromium paints a custom title bar even without WS_CAPTION.
            // Measure the actual web content instead of assuming frame sizes.
            if let Some(frame) = content_insets(dock.tools) {
                let _ = SetWindowPos(
                    dock.tools,
                    None,
                    -frame.left,
                    -frame.top,
                    w + frame.left + frame.right,
                    h + frame.top + frame.bottom,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

fn content_insets(tools: HWND) -> Option<RECT> {
    unsafe {
        let view =
            FindWindowExW(Some(tools), None, w!("Chrome_RenderWidgetHostHWND"), None).ok()?;
        let mut outer = RECT::default();
        let mut inner = RECT::default();
        GetWindowRect(tools, &mut outer).ok()?;
        GetWindowRect(view, &mut inner).ok()?;
        Some(RECT {
            left: inner.left - outer.left,
            top: inner.top - outer.top,
            right: outer.right - inner.right,
            bottom: outer.bottom - inner.bottom,
        })
    }
}

impl Dock {
    fn attach(parent: HWND, tools: HWND) -> Option<Self> {
        unsafe {
            if !AreDpiAwarenessContextsEqual(
                GetWindowDpiAwarenessContext(parent),
                GetWindowDpiAwarenessContext(tools),
            )
            .as_bool()
            {
                return None;
            }
            content_insets(tools)?;
            let mut original = RECT::default();
            GetWindowRect(tools, &mut original).ok()?;
            let host = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Granska"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                Some(parent),
                None,
                None,
                None,
            )
            .ok()?;
            let style = WINDOW_STYLE(GetWindowLongW(tools, GWL_STYLE) as u32);
            let child = (style & !(WS_POPUP | WS_OVERLAPPEDWINDOW | WS_MAXIMIZE)) | WS_CHILD;
            SetWindowLongW(tools, GWL_STYLE, child.0 as i32);
            let _ = SetParent(tools, Some(host));
            if GetParent(tools).ok() != Some(host) {
                SetWindowLongW(tools, GWL_STYLE, style.0 as i32);
                let _ = DestroyWindow(host);
                return None;
            }
            let _ = SetWindowPos(
                tools,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
            );
            Some(Self {
                host,
                tools,
                style,
                original,
            })
        }
    }

    fn detach(self, close: bool) {
        unsafe {
            if GetParent(self.tools).ok() == Some(self.host) {
                let _ = ShowWindow(self.tools, SW_HIDE);
                let _ = SetParent(self.tools, None);
                SetWindowLongW(self.tools, GWL_STYLE, (self.style & !WS_VISIBLE).0 as i32);
                if close {
                    let _ = PostMessageW(Some(self.tools), WM_CLOSE, WPARAM(0), LPARAM(0));
                } else {
                    let r = self.original;
                    let _ = SetWindowPos(
                        self.tools,
                        Some(HWND_TOP),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                    );
                }
            }
            let _ = DestroyWindow(self.host);
        }
    }
}
