//! Windows message loop and editable address bar.
mod flight;
mod taskbar;
pub(super) use flight::Flight;

use super::*;
use crate::routing::{OPEN_URL, PROFILE_PROP, hand_over, profile_mark};
use windows::{
    Win32::{
        Foundation::{COLORREF, HINSTANCE, LRESULT, POINT},
        Graphics::{Dwm::*, Gdi::*},
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            Ole::{OleInitialize, OleUninitialize},
            SystemServices::MK_SHIFT,
        },
        UI::{
            Controls::{self, EM_SETCUEBANNER, EM_SETLIMITTEXT, WM_MOUSELEAVE},
            HiDpi::*,
        },
    },
    core::{PCWSTR, PWSTR, Result},
};

const CLOSE_EMPTY: u32 = WM_APP + 16;

pub(super) fn refresh_jump_list() {
    taskbar::publish_on_start();
}
fn bgr(rgb: u32) -> COLORREF {
    let rgb = i18n::palette(rgb);
    COLORREF(rgb.swap_bytes() >> 8)
}

pub fn run(
    attempted: bool,
    frame: Option<HWND>,
    env: Option<Environment>,
    pending: Option<BootstrapBind>,
) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // OLE is COM for a window thread, plus drag and drop.
        OleInitialize(None)?;
        let identity = taskbar::identify();
        if crate::routing::register_only() {
            let pref = database::preferences::load(&crate::routing::profile());
            disk::finish();
            let result = pref.and_then(|pref| {
                i18n::set(&pref);
                identity.and_then(|_| taskbar::publish())
            });
            OleUninitialize();
            return result;
        }
        // A restricted desktop must still be able to open the browser.
        if let Err(error) = identity {
            eprintln!("Windows AppID: {error}");
        }
        let _ = Controls::InitCommonControlsEx(&Controls::INITCOMMONCONTROLSEX {
            dwSize: size_of::<Controls::INITCOMMONCONTROLSEX>() as u32,
            dwICC: Controls::ICC_WIN95_CLASSES,
        });
        let result = run_window(attempted, frame, env, pending);
        disk::finish();
        OleUninitialize();
        result
    }
}
fn run_window(
    attempted: bool,
    frame: Option<HWND>,
    env: Option<Environment>,
    pending: Option<BootstrapBind>,
) -> Result<()> {
    #[cfg(not(test))]
    let profile = crate::routing::profile();
    #[cfg(test)]
    let profile = crate::smoke::profile();
    std::fs::create_dir_all(&profile)?;
    #[cfg(not(test))]
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(test)]
    let args: Vec<String> = Vec::new();
    let incognito = args.iter().any(|a| a == "--incognito");
    let alone = incognito || args.iter().any(|a| a == "--new-window");
    let page = args.iter().find_map(|s| task_page(s));
    // A direct link handed to an existing window needs no local preferences.
    // Resolve search terms with the user's selected engine as before.
    let load = || database::preferences::load(&profile);
    let mut startup = None;
    let start = page.map(navigation::page_url).or_else(|| {
        args.iter().find(|a| !a.starts_with("--")).and_then(|a| {
            navigation::web_url(a.trim()).map(String::from).or_else(|| {
                let settings = startup.get_or_insert_with(load).as_ref().ok()?;
                settings.resolve(a).or_else(|| navigation::local_file(a))
            })
        })
    });
    if !alone
        && let Some(url) = &start
        && !attempted
        && hand_over(&profile, url) == crate::routing::Delivery::Accepted
    {
        return Ok(());
    }
    // Slint and privacy rules can initialize while SQLite opens on the worker.
    // A failed migration must never start a writable profile with defaults.
    let loading = startup
        .is_none()
        .then(|| database::preferences::begin(&profile));
    let interface = interface::Chrome::new()?;
    let domains = privacy::Domains::load(&profile);
    let settings = match loading {
        Some(finish) => finish()?,
        None => startup.expect("search already requested settings")?,
    };
    i18n::set(&settings);
    let saved = settings
        .window
        .filter(|_| !cfg!(test) && !alone)
        .and_then(on_screen);
    let shared = Rc::new(Shared {
        domains: RefCell::new(domains),
        history: RefCell::default(),
        profile_error: Cell::new(false),
        settings: RefCell::new(settings),
        dirty: Cell::new(false),
        blocker: RefCell::default(),
        filter_status: RefCell::default(),
        downloads: RefCell::default(),
        previous: RefCell::default(),
        session: Default::default(),
        settings_revision: Cell::new(0),
        mailbox: database::Mailbox::default(),
        closed: RefCell::default(),
        profile,
    });
    let draft = create_window(shared, frame, env, pending, saved, interface)?;
    let a = &draft.browser;
    {
        let _scope = enter_app(a);
        if a.environment.get().is_none() {
            web::start(&a.profile, pending)?;
        }
        if incognito {
            // Never hand off to a normal tab or restore a saved session.
            a.open_mode(
                start.unwrap_or_else(|| HOME.into()),
                TabFocus::Foreground,
                true,
            );
        } else {
            a.start_session(start, alone)?;
        }
        a.load_filters();
        a.refresh_history();
        draft.prepare()?;
    }
    #[cfg(test)]
    let hwnd = a.hwnd;
    draft.show(saved.is_some_and(|s| s[4] == 1));
    taskbar::publish_on_start();
    unsafe {
        #[cfg(test)]
        let mut test = {
            let first = app_for(hwnd).expect("first test window");
            with_app(&first, || crate::smoke::Scenario::new(&first))
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            #[cfg(test)]
            if msg.message == WM_TIMER && msg.wParam.0 == 42 && msg.hwnd == hwnd {
                if let Some(a) = app_for(hwnd) {
                    with_app(&a, || test.step(&a));
                }
                continue;
            }
            if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                if msg.wParam.0 == VK_ESCAPE.0 as usize
                    && let Some(a) = app_for(GetCapture())
                    && a.cancel_drag()
                {
                    continue;
                }
                let owner = WINDOWS.with(|windows| {
                    windows
                        .borrow()
                        .iter()
                        .find(|a| a.hwnd == msg.hwnd || a.edit == msg.hwnd)
                        .cloned()
                });
                if let Some(a) = owner {
                    let _scope = enter_app(&a);
                    let key = VIRTUAL_KEY(msg.wParam.0 as u16);
                    a.last_key.set(key);
                    if a.popup.kind() != popup::Kind::Closed
                        && !down(VK_CONTROL)
                        && a.popup_key(key)
                    {
                        continue;
                    }
                    if key == VK_ESCAPE && a.fullscreen.get() {
                        a.set_fullscreen(false);
                        continue;
                    }
                    if let Some(action) =
                        shortcut(key.0, a.active.get()).or_else(|| window_shortcut(key))
                    {
                        a.hide_popup();
                        a.act(action);
                        continue;
                    }
                    if msg.hwnd == a.edit && a.edit_key(key) {
                        continue;
                    }
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn task_page(flag: &str) -> Option<&'static str> {
    match flag {
        "--bookmarks" => Some("bokmarken"),
        "--history" => Some("historik"),
        "--settings" => Some("installningar"),
        _ => None,
    }
}

// Create each top-level window hidden. Until show() commits it, failures
// destroy just the new HWND. The source tab remains attached on failure.
enum Transfer {
    Open(WindowDraft),
    Lift(WindowDraft),
    Dock,
    Undo(Option<Rc<Tab>>),
}
struct WindowDraft {
    browser: Rc<App>,
    shown: bool,
}
impl Drop for WindowDraft {
    fn drop(&mut self) {
        if !self.shown {
            unsafe {
                let _ = DestroyWindow(self.browser.hwnd);
            }
        }
    }
}
fn create_window(
    shared: Rc<Shared>,
    frame: Option<HWND>,
    env: Option<Environment>,
    pending: Option<BootstrapBind>,
    saved: Option<[i32; 5]>,
    interface: interface::Chrome,
) -> Result<WindowDraft> {
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("NorrWindow");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            // MAKEINTRESOURCEW(1) names the icon in assets/norr.rc.
            hIcon: LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))
                .unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        if frame.is_none() && WINDOWS.with(|w| w.borrow().is_empty()) && RegisterClassW(&wc) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let dpi = GetDpiForSystem() as f32 / 96.;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let width = (1280. * dpi) as i32;
        let width = width.min(screen_w - 44);
        let height = ((840. * dpi) as i32).min(screen_h - 100);
        let hwnd = if let Some(hwnd) = frame {
            SetWindowPos(
                hwnd,
                None,
                saved.map_or((screen_w - width) / 2, |s| s[0]),
                saved.map_or((screen_h - height) / 2 - 18, |s| s[1]),
                saved.map_or(width, |s| s[2]),
                saved.map_or(height, |s| s[3]),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )?;
            hwnd
        } else {
            CreateWindowExW(
                if cfg!(test) {
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
                } else {
                    WS_EX_APPWINDOW
                },
                class,
                w!("Norr"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                if cfg!(test) {
                    -30_000
                } else {
                    saved.map_or((screen_w - width) / 2, |w| w[0])
                },
                saved.map_or((screen_h - height) / 2 - 18, |w| w[1]),
                saved.map_or(width, |w| w[2]),
                saved.map_or(height, |w| w[3]),
                None,
                None,
                Some(instance),
                None,
            )?
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&i32::from(!i18n::light()) as *const i32).cast(),
            4,
        );
        let edit = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            1,
            1,
            Some(hwnd),
            None,
            Some(instance),
            None,
        )
        .inspect_err(|_| {
            let _ = DestroyWindow(hwnd);
        })?;
        let tips = CreateWindowExW(
            WS_EX_TOPMOST,
            Controls::TOOLTIPS_CLASSW,
            PCWSTR::null(),
            WS_POPUP | WINDOW_STYLE(Controls::TTS_ALWAYSTIP | Controls::TTS_NOPREFIX),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            Some(hwnd),
            None,
            Some(instance),
            None,
        )
        .unwrap_or_default();
        let a = Rc::new(App {
            shared,
            closing: Cell::new(false),
            first_controller: Cell::new(if env.is_some() { pending } else { None }),
            hwnd,
            edit,
            tips,
            font: Cell::new(HFONT::default()),
            brush: Cell::new(CreateSolidBrush(bgr(chrome::FIELD))),
            painter: OnceCell::new(),
            interface,
            scale: Cell::new(GetDpiForWindow(hwnd) as f32 / 96.),
            hover: Cell::default(),
            pressed: Cell::default(),
            minimized: Cell::new(false),
            pressure: resources::Pressure::watch(hwnd).ok(),
            page_paint_pending: Cell::default(),
            caption: RefCell::default(),
            icons: favicon::Cache::default(),
            private_shield: RefCell::default(),
            environment: OnceCell::new(),
            panel: panel::Panel::default(),
            cast: RefCell::default(),
            inspector: inspector::Watch::default(),
            popup: Default::default(),
            bar: RefCell::default(),
            drag: RefCell::default(),
            drop_window: Cell::default(),
            motion: Default::default(),
            flight: RefCell::default(),
            lifting: Cell::default(),
            floating: Cell::default(),
            drop_mark: Cell::default(),
            press_at: Cell::default(),
            fullscreen: Cell::new(false),
            windowed: Cell::new(None),
            typing: Cell::new(true),
            last_key: Cell::default(),
            completed: RefCell::default(),
            ticks: Cell::new(0),
            tabs: RefCell::default(),
            active: Cell::default(),
            tasks: RefCell::default(),
        });
        if let Some(env) = env {
            let _ = a.environment.set(env);
        }
        WINDOWS.with(|w| w.borrow_mut().push(a.clone()));
        Ok(WindowDraft {
            browser: a,
            shown: false,
        })
    }
}
impl WindowDraft {
    fn prepare(&self) -> Result<()> {
        let a = &self.browser;
        let (hwnd, edit) = (a.hwnd, a.edit);
        unsafe {
            a.icons.read(&a.profile, &a.settings.borrow().bookmarks);
            SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(16384)), None);
            a.cue();
            let _ = a.painter.set(Painter::new()?);
            a.update_font();
            a.tooltips(Controls::TTM_ADDTOOLW);
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            )?;
            a.layout_bar();
            if !a.domains.borrow().available() {
                a.post(Command::Notice(
                "Det gick inte att läsa domänlistan. Norr öppnar alla webbplatser i inkognito tills listan kan läsas igen.",
            ));
            }
            a.resize();
            // Explorer owns taskbar middle-click. Give it a URL-free launch command.
            if let Err(error) = taskbar::configure(hwnd) {
                // A restricted shell must not prevent the browser from starting.
                taskbar::clear(hwnd);
                eprintln!("Windows taskbar: {error}");
                #[cfg(test)]
                return Err(error);
            }
        }
        Ok(())
    }
    fn show(mut self, maximized: bool) {
        let a = &self.browser;
        let hwnd = a.hwnd;
        self.shown = true;
        unsafe {
            let _ = ShowWindow(
                hwnd,
                if cfg!(test) {
                    SW_SHOWNOACTIVATE
                } else if maximized {
                    SW_SHOWMAXIMIZED
                } else {
                    SW_SHOW
                },
            );
            a.register_frame();
        }
    }
    fn show_held(mut self) {
        self.shown = true;
        unsafe {
            let hwnd = self.browser.hwnd;
            // Keep the initiating window active with its original mouse capture.
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
            let _ = UpdateWindow(hwnd);
        }
    }
}
impl App {
    fn register_frame(&self) {
        unsafe {
            SetTimer(Some(self.hwnd), 1, 5000, None);
            drop::register(self.hwnd);
            let _ = SetPropW(self.hwnd, PROFILE_PROP, Some(profile_mark(&self.profile)));
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.get().into());
            let _ = DeleteObject(self.brush.get().into());
        }
    }
}

fn window_at(p: POINT, work: RECT, width: i32, height: i32, offset: (i32, i32)) -> [i32; 5] {
    let w = width.min((work.right - work.left).max(1));
    let h = height.min((work.bottom - work.top).max(1));
    let x = (p.x - offset.0).clamp(work.left, work.right - w);
    let y = (p.y - offset.1).clamp(work.top, work.bottom - h);
    [x, y, w, h, 0]
}

// If the original covers most of the display, leave its strip exposed
// so the user has a place to drop the tab back without arranging windows.
fn expose_strip(mut work: RECT, strip_top: i32, gap: i32, minimum: i32) -> RECT {
    let edge = strip_top + gap;
    if strip_top >= work.top && work.bottom - edge >= minimum {
        work.top = edge;
    }
    work
}

#[test]
fn detached_window_exposes_original_strip_if_there_is_room() {
    let work = RECT {
        left: -1920,
        top: -100,
        right: 0,
        bottom: 750,
    };
    assert_eq!(expose_strip(work, -100, 52, 440).top, -48);
    assert_eq!(expose_strip(work, 50, 52, 440).top, 102);
    assert_eq!(expose_strip(work, 410, 52, 440).top, work.top);
    assert_eq!(expose_strip(work, -300, 52, 440).top, work.top);
}

impl App {
    fn cancel_drag(&self) -> bool {
        if self.pressed.get().is_none() && self.drag.borrow().is_none() {
            return false;
        }
        self.pressed.set(None);
        self.drag_end(None);
        unsafe {
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
        true
    }
    pub(super) fn detach_tab(&self, tab: &Rc<Tab>, screen: POINT) {
        if self.closing.get() || self.fullscreen.get() {
            return;
        }
        if let Err(e) = self.move_to_window(tab, screen) {
            eprintln!("Flytta flik: {e}");
            self.post(Command::Notice("Det gick inte att flytta fliken. Den finns kvar i sitt ursprungliga fönster. Försök igen när fliken har laddats."));
        }
    }
    fn move_to_window(&self, tab: &Rc<Tab>, screen: POINT) -> Result<()> {
        let single = self.tabs.borrow().len() == 1;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut r = RECT::default();
        unsafe {
            let monitor = MonitorFromPoint(screen, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info).ok()?;
            if single && IsZoomed(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            GetWindowRect(self.hwnd, &mut r)?;
        }
        let max = unsafe { IsZoomed(self.hwnd).as_bool() };
        let work = if !single
            && screen.y >= r.top + self.px(chrome::TAB_ROW_HEIGHT)
            && r.right > info.rcWork.left
            && r.left < info.rcWork.right
        {
            expose_strip(
                info.rcWork,
                r.top.max(info.rcWork.top),
                self.px(52.),
                self.px(440.),
            )
        } else {
            info.rcWork
        };
        let position = window_at(
            screen,
            work,
            if max {
                self.px(1280.)
            } else {
                r.right - r.left
            },
            if max { self.px(840.) } else { r.bottom - r.top },
            (self.px(120.), self.px(24.)),
        );
        if single {
            // Moving the only tab is an ordinary window move.
            return unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    position[0],
                    position[1],
                    position[2],
                    position[3],
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
        }
        let Some(env) = self.environment.get() else {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        };
        let draft = create_window(
            self.shared.clone(),
            None,
            Some(env.clone()),
            None,
            Some(position),
            interface::Chrome::new()?,
        )?;
        let dest = draft.browser.clone();
        let _scope = enter_app(&dest);
        draft.prepare()?;
        self.transfer_tab(tab, &dest, 0, Transfer::Open(draft))
    }

    pub(super) fn dock_tab(&self, tab: &Rc<Tab>, dest: &Rc<App>, slot: usize) {
        let _scope = enter_app(dest);
        if let Err(e) = self.transfer_tab(tab, dest, slot, Transfer::Dock) {
            eprintln!("Infoga flik: {e}");
            self.post(Command::Notice(
                "Det gick inte att flytta fliken. Försök igen när fliken har laddats.",
            ));
        }
    }

    // One ownership change for both directions. The original controller
    // and document survive. No address, history entry or form is replayed.
    fn transfer_tab(
        &self,
        tab: &Rc<Tab>,
        dest: &Rc<App>,
        slot: usize,
        how: Transfer,
    ) -> Result<()> {
        if self.hwnd == dest.hwnd
            || self.closing.get()
            || dest.closing.get()
            || !Rc::ptr_eq(&self.shared, &dest.shared)
            || self.fullscreen.get()
            || dest.fullscreen.get()
            || (matches!(how, Transfer::Open(_) | Transfer::Lift(_))
                && self.tabs.borrow().len() < 2)
        {
            return Ok(());
        }
        let Some(painter) = dest.painter.get() else {
            return Ok(());
        };
        let Some(index) = self.tabs.borrow().iter().position(|t| Rc::ptr_eq(t, tab)) else {
            return Ok(());
        };
        // Do not remove anything if WebView2 rejects the new parent.
        let previous = self.layout();
        tab.reparent(dest)?;
        let old = self.active.get();
        let moved = self.tabs.borrow_mut().remove(index);
        let remaining = self.tabs.borrow().len();
        self.active.set(if index < old {
            old - 1
        } else {
            old.min(remaining.saturating_sub(1))
        });
        if tab.private {
            if !dest.tabs.borrow().iter().any(|t| t.private) {
                dest.private_shield.borrow_mut().exceptions =
                    self.private_shield.borrow().exceptions.clone();
            }
            if !self.tabs.borrow().iter().any(|t| t.private) {
                self.private_shield.borrow_mut().exceptions.clear();
            }
        }
        let len = dest.tabs.borrow().len();
        let to = ui::tab_slot(slot, tab.pinned.get(), dest.pins(), len);
        // Keep the old selection pointing at its original tab until select()
        // hides that controller, even on insertion at index zero.
        if len > 0 && to <= dest.active.get() {
            dest.active.set(dest.active.get() + 1);
        }
        dest.tabs.borrow_mut().insert(to, moved);
        if let Some(source) = app_for(self.hwnd) {
            with_app(&source, || {
                self.hide_popup();
                self.hide_panel();
                self.inspector.cancel();
                if remaining > 0 {
                    self.animate_departure(previous, index);
                }
                if remaining > 0 && old == index {
                    self.display_tab(self.active.get(), !matches!(how, Transfer::Lift(_)));
                } else if remaining > 0 {
                    self.redraw();
                }
            });
        }
        tab.favicon.recreate(painter);
        tab.inspector.move_to(dest, tab);
        let mut selected = to;
        match how {
            Transfer::Lift(draft) => {
                dest.display_tab(to, false);
                draft.show_held();
                tab.moved();
                return Ok(());
            }
            Transfer::Open(draft) => {
                dest.animate_arrival(true);
                draft.show(false);
            }
            Transfer::Dock => {
                unsafe {
                    let _ = SetForegroundWindow(dest.hwnd);
                }
                dest.animate_arrival(false);
            }
            Transfer::Undo(active) => {
                if let Some(active) = active
                    && !Rc::ptr_eq(&active, tab)
                    && let Some(i) = dest
                        .tabs
                        .borrow()
                        .iter()
                        .position(|t| Rc::ptr_eq(&active, t))
                {
                    selected = i;
                }
                if selected != to {
                    tab.show(false, dest.bounds());
                } else {
                    dest.animate_arrival(false);
                }
            }
        }
        dest.select(selected);
        tab.moved();
        if selected == to && *tab.url.borrow() == HOME {
            dest.focus_address();
        }
        dest.save_session();
        if remaining == 0 {
            // Let mouse capture be released first. Do not send a generic close:
            // a new tab may have arrived in the meantime.
            let _ = unsafe { PostMessageW(Some(self.hwnd), CLOSE_EMPTY, WPARAM(0), LPARAM(0)) };
        }
        Ok(())
    }

    pub(super) fn new_window(&self, private: bool) {
        if self.closing.get() {
            return;
        }
        if let Err(error) = self.create_sibling(private) {
            eprintln!("Nytt fönster: {error}");
            self.post(Command::Notice("Det gick inte att öppna ett nytt fönster."));
        }
    }
    fn create_sibling(&self, private: bool) -> Result<()> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut r = RECT::default();
        unsafe {
            GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .ok()?;
            GetWindowRect(self.hwnd, &mut r)?;
        }
        let pad = self.px(52.);
        let at = if self.minimized.get() {
            POINT {
                x: info.rcWork.left + pad,
                y: info.rcWork.top + pad,
            }
        } else {
            POINT {
                x: r.left + pad,
                y: r.top + pad,
            }
        };
        let pos = window_at(
            at,
            info.rcWork,
            self.px(1280.)
                .min((info.rcWork.right - info.rcWork.left - pad).max(self.px(620.))),
            self.px(840.)
                .min((info.rcWork.bottom - info.rcWork.top - pad).max(self.px(440.))),
            (0, 0),
        );
        let draft = create_window(
            self.shared.clone(),
            None,
            self.environment.get().cloned(),
            None,
            Some(pos),
            interface::Chrome::new()?,
        )?;
        let dest = draft.browser.clone();
        let _scope = enter_app(&dest);
        if dest.environment.get().is_none() {
            web::start(&dest.profile, None)?;
        }
        draft.prepare()?;
        if !private {
            dest.ensure_session_writer();
        }
        dest.open_mode(
            if private {
                HOME.to_owned()
            } else {
                dest.home()
            },
            TabFocus::Foreground,
            private,
        );
        draft.show(false);
        unsafe {
            let _ = SetForegroundWindow(dest.hwnd);
        }
        if dest.current().is_some_and(|t| *t.url.borrow() == HOME) {
            dest.focus_address();
        }
        Ok(())
    }
}

#[test]
fn detached_window_stays_on_target_monitor() {
    let area = RECT {
        left: -1920,
        top: -200,
        right: 0,
        bottom: 840,
    };
    assert_eq!(
        window_at(POINT { x: -1918, y: -199 }, area, 1280, 840, (120, 24)),
        [-1920, -200, 1280, 840, 0]
    );
    assert_eq!(
        window_at(POINT { x: -10, y: 834 }, area, 800, 540, (120, 24)),
        [-800, 300, 800, 540, 0]
    );
    assert_eq!(
        window_at(POINT { x: -1100, y: 300 }, area, 3000, 1800, (120, 24)),
        [-1920, -200, 1920, 1040, 0]
    );
}
#[test]
fn jump_pages_use_only_known_internal_routes() {
    for flag in ["--history", "--settings", "--bookmarks"] {
        let name = task_page(flag).unwrap();
        assert_eq!(
            navigation::page_name(&navigation::page_url(name)),
            Some(name)
        );
    }
    for flag in [
        "--incognito",
        "--new-window",
        "https://example.com/",
        "--unknown",
    ] {
        assert_eq!(task_page(flag), None);
    }
}

/// Ignore a saved position on a monitor that is no longer connected.
fn on_screen(window: [i32; 5]) -> Option<[i32; 5]> {
    let [x, y, w, h, _] = window;
    let title = RECT {
        left: x + 60,
        top: y,
        right: x + w - 60,
        bottom: y + 40,
    };
    let visible = unsafe { !MonitorFromRect(&title, MONITOR_DEFAULTTONULL).is_invalid() };
    (visible && w >= 400 && h >= 300).then_some(window)
}

impl App {
    /// Only addresses that could have been typed are accepted from outside.
    fn handed_over(&self, data: &COPYDATASTRUCT) -> bool {
        if self.closing.get() || self.floating.get().is_some() {
            return false;
        }
        if let Some(private) = crate::routing::frame_request(data) {
            self.post(Command::NewFrame(private));
            return true;
        }
        let len = data.cbData as usize / 2;
        if data.dwData != OPEN_URL || data.lpData.is_null() || len == 0 || len > 16_384 {
            return false;
        }
        let text = unsafe { std::slice::from_raw_parts(data.lpData.cast::<u16>(), len) };
        let Ok(text) = String::from_utf16(text) else {
            return false;
        };
        let url = navigation::web_url(&text)
            .map(String::from)
            .or_else(|| navigation::local_file(&text));
        let Some(url) = url else { return false };
        self.post(Command::Open(url, TabFocus::Foreground, false));
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        true
    }

    // Only the trusted menu can open the system picker. A failed video cast
    // must never start sharing the user's desktop.
    pub(super) fn cast_screen(&self) {
        let result = unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(
                Some(self.hwnd),
                w!("open"),
                w!("ms-settings-connectabledevices:devicediscovery"),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            self.post(Command::Notice(
                "Det gick inte att öppna Windows enhetslista. Prova Win + K.",
            ));
        }
    }

    pub(super) fn px(&self, n: f32) -> i32 {
        (n * self.scale.get()).round() as i32
    }
    pub(super) fn client(&self) -> RECT {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd, &mut r) };
        r
    }
    pub(super) fn bounds(&self) -> RECT {
        let mut r = self.client();
        r.left = self.px(self.rail_width());
        r.right = self
            .inspector_rect()
            .map_or_else(|| r.right - self.dock_width(), |i| i.left);
        r.top = self.px(self.top());
        r.bottom = r.bottom.max(r.top);
        r
    }
    fn update_font(&self) {
        unsafe {
            let font = CreateFontW(
                -self.px(14.),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            SendMessageW(
                self.edit,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            let old = self.font.replace(font);
            if !old.is_invalid() {
                let _ = DeleteObject(old.into());
            }
        }
    }
    fn cue(&self) {
        let cue = HSTRING::from(
            i18n::tr("Sök med {} eller ange en webbadress")
                .replace("{}", &self.settings.borrow().engine_name()),
        );
        unsafe {
            SendMessageW(
                self.edit,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(cue.as_ptr() as isize)),
            );
        }
    }

    pub(super) fn update_chrome(&self) {
        let dark = i32::from(!i18n::light());
        self.hide_popup();
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                4,
            );
            let brush = CreateSolidBrush(bgr(chrome::FIELD));
            if !brush.is_invalid() {
                let _ = DeleteObject(self.brush.replace(brush).into());
            }
            let _ = InvalidateRect(Some(self.edit), None, true);
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
        self.cue();
        self.tooltips(Controls::TTM_UPDATETIPTEXTW);
        self.layout_bar();
        self.title();
        self.redraw();
    }

    fn tooltips(&self, message: u32) {
        if self.tips.is_invalid() {
            return;
        }
        let w = self.client().right as f32 / self.scale.get();
        let tips = [
            (25., 17., "Bakåt  (Alt + ←)"),
            (60., 17., "Framåt  (Alt + →)"),
            (95., 17., "Läs in igen eller avbryt  (Ctrl + R)"),
            (130., 17., "Startsida  (Alt + Home)"),
            (w - 211., 17., "Spara eller redigera bokmärke  (Ctrl + D)"),
            (
                w - 152.,
                29.,
                "Annons- och spårningsskydd  (Ctrl + Skift + S)",
            ),
            (w - 97., 17., "Bokmärken  (Ctrl + Skift + B)"),
            (w - 61., 17., "Hämtade filer  (Ctrl + J)"),
            (w - 25., 17., "Meny  (Alt + F)"),
            (0., 0., "Sidofält"),
            (0., 0., "Ny inkognitoflik"),
            (0., 0., "Historik"),
            (0., 0., "Inställningar"),
            (0., 0., "Flikar"),
            (0., 0., "Ny flik"),
        ];
        // Win32 keeps these text pointers after SendMessage returns.
        static LABELS: [std::sync::OnceLock<[HSTRING; 15]>; 5] =
            [const { std::sync::OnceLock::new() }; 5];
        let actions = [
            Action::Back,
            Action::Forward,
            Action::Reload,
            Action::Home,
            Action::Star,
            Action::Shield,
            Action::Bookmarks,
            Action::Downloads,
            Action::Menu,
            Action::ToggleSidebar,
            Action::AddPrivate,
            Action::History,
            Action::Page("installningar"),
            Action::Tabs,
            Action::Add,
        ];
        let side = self.rail();
        let top = self.toolbar();
        let labels = LABELS[i18n::language()]
            .get_or_init(|| tips.map(|(_, _, key)| HSTRING::from(i18n::tr(key))));
        for (i, (x, r, _)) in tips.into_iter().enumerate() {
            let text = &labels[i];
            let rect = if let (Some(side), Some(top)) = (side, top) {
                let action = actions[i];
                let button = top
                    .all()
                    .map(|mut button| {
                        button.x += side.width;
                        button
                    })
                    .chain(side.buttons())
                    .find(|b| b.action == action);
                if let Some(b) = button {
                    RECT {
                        left: self.px(b.x),
                        top: self.px(b.y),
                        right: self.px(b.x + b.width),
                        bottom: self.px(b.y + 34.),
                    }
                } else if action == Action::Add {
                    RECT {
                        left: self.px(10.),
                        top: self.px(59.),
                        right: self.px(if side.compact() { 46. } else { 180. }),
                        bottom: self.px(95.),
                    }
                } else {
                    RECT::default()
                }
            } else {
                RECT {
                    left: self.px(x - r),
                    right: self.px(x + r),
                    top: self.px(51.),
                    bottom: self.px(85.),
                }
            };
            let tool = Controls::TTTOOLINFOW {
                cbSize: size_of::<Controls::TTTOOLINFOW>() as u32,
                hwnd: self.hwnd,
                uId: i + 1,
                uFlags: Controls::TTF_SUBCLASS,
                rect,
                lpszText: PWSTR(text.as_ptr().cast_mut()),
                ..Default::default()
            };
            unsafe {
                SendMessageW(
                    self.tips,
                    message,
                    None,
                    Some(LPARAM((&tool as *const Controls::TTTOOLINFOW) as isize)),
                );
            }
        }
    }
    pub(super) fn resize(&self) {
        if self.minimized.get() {
            return;
        }
        self.hide_popup();
        self.tooltips(Controls::TTM_NEWTOOLRECTW);
        self.place_address();
        if let Some(tab) = self.current() {
            tab.resized(self.bounds());
        }
        self.redraw();
    }
    pub(super) fn place_address(&self) {
        let (x, y, w, h) = self.address_rect();
        let _ = unsafe {
            MoveWindow(
                self.edit,
                self.px(x),
                self.px(y),
                self.px(w),
                self.px(h),
                true,
            )
        };
    }
    fn edit_key(&self, key: VIRTUAL_KEY) -> bool {
        match key {
            VK_A if down(VK_CONTROL) => self.focus_address(),
            VK_RETURN => {
                let text = self.address();
                let known = self
                    .completed
                    .take()
                    .filter(|(typed, _)| *typed == text)
                    .map(|(_, url)| url);
                self.hide_popup();
                if let Some(url) = known {
                    if down(VK_MENU) {
                        self.open(url)
                    } else {
                        self.navigate(url)
                    }
                } else if web::source::valid(text.trim()) {
                    self.open(text.trim().to_owned());
                } else if let Some(url) =
                    navigation::local_file(&text).or_else(|| self.settings.borrow().resolve(&text))
                {
                    if down(VK_MENU) {
                        self.open(url);
                    } else {
                        self.navigate(url);
                    }
                } else {
                    self.focus_address();
                }
            }
            VK_DOWN => self.suggest(false),
            VK_ESCAPE | VK_TAB => {
                self.sync(true);
                if let Some(t) = self.current() {
                    t.focus();
                }
            }
            _ => return false,
        }
        true
    }
    fn hit(&self, p: POINT) -> Action {
        if let Some(r) = self.inspector_rect()
            && p.y >= r.top
            && p.x >= r.left
            && p.x < r.right
        {
            if p.x < r.left + self.px(chrome::DIVIDER) {
                return Action::ResizeInspector;
            }
            if p.y < r.top + self.px(chrome::INSPECTOR_BAR) {
                if p.x >= r.right - self.px(34.) {
                    return Action::Inspect;
                }
                if p.x >= r.right - self.px(66.) {
                    return Action::UndockInspector;
                }
            }
        }
        let s = self.scale.get();
        let (x, y) = (p.x as f32 / s, p.y as f32 / s);
        if self.fullscreen.get() {
            return Action::None;
        }
        self.chrome_hit(x, y)
    }
    fn frame(&self, mut p: POINT) -> u32 {
        let _ = unsafe { ScreenToClient(self.hwnd, &mut p) };
        if !self.fullscreen.get() && !unsafe { IsZoomed(self.hwnd) }.as_bool() {
            let r = self.client();
            let b = self.px(5.);
            let left = p.x < b;
            let right = p.x >= r.right - b;
            if p.y < b {
                return if left {
                    HTTOPLEFT
                } else if right {
                    HTTOPRIGHT
                } else {
                    HTTOP
                };
            }
            if p.y >= r.bottom - b {
                return if left {
                    HTBOTTOMLEFT
                } else if right {
                    HTBOTTOMRIGHT
                } else {
                    HTBOTTOM
                };
            }
            if left {
                return HTLEFT;
            }
            if right {
                return HTRIGHT;
            }
        }
        if self.hit(p) == Action::Caption {
            HTCAPTION
        } else {
            HTCLIENT
        }
    }
    fn paint(&self, painter: &Painter) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let mut area = self.client();
            area.bottom = self.px(self.top());
            if ps.rcPaint.bottom > area.bottom {
                let mut page = self.client();
                page.left = self.px(self.rail_width());
                page.top = area.bottom;
                FillRect(hdc, &page, self.brush.get());
                if let Some(mut bar) = self.inspector_rect() {
                    bar.left += self.px(chrome::DIVIDER);
                    bar.bottom = bar.top + self.px(chrome::INSPECTOR_BAR);
                    let _ = painter.inspector_bar(hdc, bar, self.scale.get(), self.hover.get());
                }
            }
            if area.right > 0
                && !self.fullscreen.get()
                && (ps.rcPaint.top < area.bottom || ps.rcPaint.left < self.px(self.rail_width()))
            {
                self.paint_interface(painter, hdc);
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
    }
    fn hover(&self, action: Action) {
        if self.hover.replace(action) != action {
            self.redraw();
        }
    }
}

fn point(l: LPARAM) -> POINT {
    POINT {
        x: l.0 as i16 as i32,
        y: (l.0 >> 16) as i16 as i32,
    }
}

pub(super) unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    unsafe {
        let owner = app_for(hwnd);
        if msg == WM_NCCALCSIZE && wp.0 != 0 {
            // Keep the system resize frame outside the work area while maximized.
            if IsZoomed(hwnd).as_bool() && !owner.as_ref().is_some_and(|a| a.fullscreen.get()) {
                let params = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info)
                    .as_bool()
                {
                    params.rgrc[0] = info.rcWork;
                }
            }
            return LRESULT(0);
        }
        let Some(a) = owner else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        let _scope = enter_app(&a);
        match msg {
            WM_GETMINMAXINFO => {
                let sizes = &mut *(lp.0 as *mut MINMAXINFO);
                sizes.ptMinTrackSize = POINT {
                    x: a.px(620.),
                    y: a.px(440.),
                };
            }
            WM_NCHITTEST => return LRESULT(a.frame(point(lp)) as isize),
            WM_NCACTIVATE => return DefWindowProcW(hwnd, msg, wp, LPARAM(-1)),
            WM_DPICHANGED => {
                a.motion.stop_arrival(hwnd);
                a.scale.set((wp.0 as u16) as f32 / 96.);
                a.update_font();
                a.hide_popup();
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                a.resize();
            }
            WM_SIZE => {
                let minimized = wp.0 as u32 == SIZE_MINIMIZED;
                if minimized && !a.panel.docked() {
                    a.hide_panel();
                } else if !minimized {
                    a.place_panel();
                }
                if a.minimized.replace(minimized) != minimized
                    && let Some(t) = a.current()
                {
                    t.show(!minimized, a.bounds());
                }
                if !minimized {
                    a.interface.follow_active.set(true);
                    a.layout_bar();
                }
                a.resize();
            }
            WM_COPYDATA => {
                let data = lp.0 as *const COPYDATASTRUCT;
                return LRESULT((!data.is_null() && a.handed_over(&*data)).into());
            }
            WM_ACTIVATE if wp.0 & 0xffff != WA_INACTIVE as usize => {
                a.refresh_settings();
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_ACTIVATE if wp.0 & 0xffff == WA_INACTIVE as usize => {
                a.hide_popup();
                a.inspector.deactivated(HWND(lp.0 as _));
                if !a.panel.docked() && !a.panel.verifying() {
                    a.hide_panel();
                }
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_MOVE => {
                a.hide_popup();
                a.panel.moved();
                if let Some(t) = a.current() {
                    t.moved();
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => match a.painter.get() {
                Some(painter) => a.paint(painter),
                None => return DefWindowProcW(hwnd, msg, wp, lp),
            },
            WM_CTLCOLOREDIT => {
                let dc = HDC(wp.0 as *mut _);
                SetTextColor(dc, bgr(0xe5e4f2));
                SetBkColor(dc, bgr(chrome::FIELD));
                return LRESULT(a.brush.get().0 as isize);
            }
            WM_COMMAND if lp.0 == a.edit.0 as isize => match (wp.0 >> 16) as u32 {
                EN_SETFOCUS => {
                    if !a.panel.docked() {
                        a.hide_panel();
                    }
                    let _ = PostMessageW(Some(a.edit), EM_SETSEL, WPARAM(0), LPARAM(-1));
                    a.redraw()
                }
                EN_KILLFOCUS => {
                    if a.popup.kind() == popup::Kind::Suggestions {
                        a.hide_popup();
                    }
                    a.sync(true)
                }
                EN_CHANGE => a.typed(),
                _ => {}
            },
            WM_SETCURSOR if wp.0 == hwnd.0 as usize => {
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok()
                    && ScreenToClient(hwnd, &mut p).as_bool()
                    && a.hit(p) == Action::ResizeInspector
                {
                    SetCursor(LoadCursorW(None, IDC_SIZEWE).ok());
                    return LRESULT(1);
                }
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_MOUSEMOVE if a.pressed.get() == Some((WM_LBUTTONUP, Action::ResizeInspector)) => {
                if let Some(r) = a.inspector_rect() {
                    let width = (r.right - point(lp).x) as f32 / a.scale.get();
                    a.inspector.width.set(Some(width));
                    a.reflow_inspector();
                }
            }
            WM_MOUSEMOVE if a.drag_move(point(lp)) => {}
            WM_MOUSEMOVE => {
                let mut evt = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut evt);
                a.hover(a.hit(point(lp)));
            }
            WM_MOUSELEAVE if a.drag.borrow().is_none() => a.hover(Action::None),
            WM_MOUSEWHEEL => {
                let mut p = point(lp);
                if !ScreenToClient(hwnd, &mut p).as_bool() || !a.scroll_rail(p, (wp.0 >> 16) as i16)
                {
                    return DefWindowProcW(hwnd, msg, wp, lp);
                }
            }
            WM_CANCELMODE => {
                a.cancel_drag();
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONDBLCLK if a.drag.borrow().is_some() => {}
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                a.motion.stop_arrival(hwnd);
                let action = a.hit(point(lp));
                let open = a.popup.anchor();
                a.popup
                    .closed_by
                    .set(if open == action { open } else { Action::None });
                a.hide_popup();
                a.press_at.set(point(lp));
                if !a.panel.docked()
                    && !matches!(
                        a.hit(point(lp)),
                        Action::Star
                            | Action::Shield
                            | Action::Bookmarks
                            | Action::Tabs
                            | Action::Menu
                    )
                {
                    a.hide_panel();
                }
                a.pressed.set(Some((WM_LBUTTONUP, a.hit(point(lp)))));
                SetCapture(hwnd);
            }
            WM_RBUTTONUP => {
                let p = point(lp);
                let x = p.x as f32 / a.scale.get();
                a.hide_popup();
                match a.hit(p) {
                    Action::Tab(i) | Action::CloseTab(i) => a.tab_menu(i, x),
                    Action::Bar(i) => a.bar_menu(Some(i), x),
                    _ if a.bar_hit(x, p.y as f32 / a.scale.get()).is_some() => a.bar_menu(None, x),
                    _ => {}
                }
            }
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => {
                a.hide_popup();
                let action = a.hit(point(lp));
                if matches!(
                    action,
                    Action::Back | Action::Forward | Action::Reload | Action::Home
                ) && !a.panel.docked()
                {
                    a.hide_panel();
                }
                a.pressed.set(Some((WM_MBUTTONUP, action)));
                SetCapture(hwnd);
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let Some((_, action)) = a.pressed.get().filter(|(release, _)| *release == msg)
                else {
                    return LRESULT(0);
                };
                if msg == WM_LBUTTONUP
                    && matches!(action, Action::Tab(_))
                    && a.drag.borrow().is_none()
                {
                    // A very fast gesture can end without an intermediate
                    // move. Do not start a live frame during mouse-up.
                    a.lifting.set(true);
                    a.drag_move(point(lp));
                    a.lifting.set(false);
                }
                a.pressed.set(None);
                let dragged = a.drag_end(Some(point(lp)));
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                if dragged || a.hit(point(lp)) != action {
                    return LRESULT(0);
                }
                // A second click on an open menu's button only closes it.
                if a.popup.closed_by.replace(Action::None) == action && action != Action::None {
                    return LRESULT(0);
                }
                if msg == WM_LBUTTONUP {
                    a.act(action);
                } else if wp.0 & MK_SHIFT.0 as usize != 0 {
                    a.middle_click(action, TabFocus::Foreground);
                } else {
                    a.middle_click(action, TabFocus::Background);
                }
            }
            WM_CAPTURECHANGED => {
                a.pressed.set(None);
                a.drag_end(None);
            }
            WM_XBUTTONUP => {
                a.act(if (wp.0 >> 16) as u16 == XBUTTON1 {
                    Action::Back
                } else {
                    Action::Forward
                });
                return LRESULT(1);
            }
            WM_TIMER if wp.0 == motion::TIMER => a.motion_tick(),
            WM_TIMER if wp.0 == interface::TIMER => {
                let _ = KillTimer(Some(hwnd), interface::TIMER);
                if a.rail_width() == 0. && !a.fullscreen.get() && !a.interface.about.get() {
                    // Only the navigation row animates in the horizontal layout.
                    let mut row = a.client();
                    row.top = a.px(chrome::TAB_ROW_HEIGHT);
                    row.bottom = a.px(chrome::HEIGHT);
                    let _ = InvalidateRect(Some(hwnd), Some(&row), false);
                } else {
                    a.redraw();
                }
            }
            WM_ENTERSIZEMOVE => {
                a.motion.stop_arrival(hwnd);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_TIMER if wp.0 == 1 => a.tick(),
            resources::PRESSURE_CHANGED => a.memory_changed(),
            WM_TIMER if wp.0 == PAGE_PAINT_TIMER && a.page_paint_pending.get() => a.redraw(),
            DISPATCH => a.dispatch(),
            HELLO_RESULT => a.hello_result(wp.0, lp.0 == 1),
            AI_RESULT => a.ai_result(),
            CAST_RESULT => a.cast_result(),
            FILTER_RESULT => a.filter_result(),
            database::READY => a.mailbox.drain(&a),
            PROFILE_CHANGED => {
                a.icons.read(&a.profile, &a.settings.borrow().bookmarks);
                a.reflow_chrome();
            }
            CLOSE_EMPTY => {
                if a.tabs.borrow().is_empty() && !a.closing.get() {
                    SendMessageW(hwnd, WM_CLOSE, None, None);
                }
            }
            WM_CLOSE if a.closing.get() => {}
            WM_CLOSE => {
                // A close or Alt+F4 mid-gesture must resolve tab ownership first.
                if let Some(owner) = a.floating.get().and_then(app_for) {
                    owner.cancel_drag();
                }
                a.cancel_drag();
                if windows_open()
                    .iter()
                    .filter(|w| !w.tabs.borrow().is_empty())
                    .count()
                    == 1
                    && !a.tabs.borrow().is_empty()
                    && a.downloads.borrow().active()
                    && !cfg!(test)
                {
                    let answer = MessageBoxW(
                        Some(hwnd),
                        &HSTRING::from(i18n::tr(
                            "En fil hämtas fortfarande. Vill du avsluta Norr och avbryta hämtningen?",
                        )),
                        w!("Norr"),
                        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                    );
                    if answer != IDYES {
                        return LRESULT(0);
                    }
                }
                a.hide_popup();
                a.hide_panel();
                a.closing.set(true);
                a.clear_tab_drag();
                a.motion.stop_arrival(hwnd);
                if a.tabs.borrow().iter().any(|tab| !tab.private) {
                    a.remember_window();
                }
                a.save_session();
                a.history.borrow_mut().flush_later(&a.profile);
                drop::revoke(hwnd);
                let _ = RemovePropW(hwnd, PROFILE_PROP);
                let _ = KillTimer(Some(hwnd), 1);
                if a.dirty.get() {
                    a.save();
                }
                a.icons.flush(&a.profile);
                let tabs = std::mem::take(&mut *a.tabs.borrow_mut());
                for t in tabs {
                    t.close();
                }
                taskbar::clear(hwnd);
                let _ = DestroyWindow(hwnd);
            }
            WM_DESTROY => {
                a.closing.set(true);
                let last = WINDOWS.with(|list| {
                    let mut list = list.borrow_mut();
                    list.retain(|w| w.hwnd != hwnd);
                    list.is_empty()
                });
                if last {
                    PostQuitMessage(0);
                }
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
