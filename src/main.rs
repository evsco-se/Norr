mod blocker;
mod chrome;
mod chromecast;
mod disk;
mod downloads;
mod drop;
mod favicon;
mod filters;
mod hello;
mod history;
mod i18n;
mod inspector;
mod motion;
mod navigation;
mod pages;
mod panel;
#[cfg(test)]
mod performance;
mod popup;
mod privacy;
mod routing;
mod scripts;
mod session;
mod shell;
#[cfg(test)]
mod smoke;
mod start;
mod suggest;
mod ui;
mod vault;
mod web;

use chrome::{Action, Layout, Painter, TabLabel, View};
use navigation::Settings;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    path::PathBuf,
    rc::{Rc, Weak},
};
use web::{Environment, HOME, Tab};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::{HBRUSH, HFONT, InvalidateRect},
        UI::{Controls::EM_SETSEL, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, w},
};

const DISPATCH: u32 = WM_APP + 10;
const HELLO_RESULT: u32 = WM_APP + 11;
const AI_RESULT: u32 = WM_APP + 12;
const CAST_RESULT: u32 = WM_APP + 13;
const FILTER_RESULT: u32 = WM_APP + 14;
const PROFILE_CHANGED: u32 = WM_APP + 15;
const PAGE_PAINT_TIMER: usize = 2;

// WebView2 objects never leave the UI apartment. A window owns its tabs,
// each tab holds only a weak reference back to its current owner.
thread_local! {
    static WINDOWS: RefCell<Vec<Rc<App>>> = const { RefCell::new(Vec::new()) };
    static CONTEXT: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}
fn app_for(hwnd: HWND) -> Option<Rc<App>> {
    WINDOWS
        .try_with(|w| w.borrow().iter().find(|a| a.hwnd == hwnd).cloned())
        .ok()
        .flatten()
}
fn windows_open() -> Vec<Rc<App>> {
    WINDOWS.with(|w| w.borrow().clone())
}
fn app_for_tab(t: &Rc<Tab>) -> Option<Rc<App>> {
    t.owner()
}
fn app() -> Option<Rc<App>> {
    CONTEXT.try_with(|c| c.borrow().clone()).ok().flatten()
}
// Win32 and COM can re-enter us (including for a different window).
// Never hold a RefCell borrow while calling either.
struct Context(Option<Rc<App>>);
impl Drop for Context {
    fn drop(&mut self) {
        CONTEXT.with(|c| c.replace(self.0.take()));
    }
}
fn enter_app(a: &Rc<App>) -> Context {
    Context(CONTEXT.with(|c| c.replace(Some(a.clone()))))
}
fn with_app<R>(a: &Rc<App>, run: impl FnOnce() -> R) -> R {
    let _scope = enter_app(a);
    run()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabFocus {
    Foreground,
    Background,
}

enum Command {
    Notice(&'static str),
    NewFrame(bool),
    Panel(u64, zeroize::Zeroizing<String>),
    /// A message from one of Norr's own pages, valid for that document only.
    Page(Weak<Tab>, u64, zeroize::Zeroizing<String>),
    /// A page opened a window. Keep the connection that logins rely on.
    Window(web::Opener, TabFocus, bool),
    CloseTab(Weak<Tab>),
    Fullscreen(bool),
    SaveAs(downloads::Pending),
    ClosePanel(u64),
    InspectorWindow(HWND, u32),
    Act(Action),
    Navigate(Weak<Tab>, String),
    Open(String, TabFocus, bool),
    PrivateFailed(Weak<Tab>),
    Error(&'static str),
}

// Detached windows share the profile, engine data and persistence. Paint
// resources, private exceptions and transient UI belong to each window.
struct Shared {
    profile: PathBuf,
    settings: RefCell<Settings>,
    domains: RefCell<privacy::Domains>,
    history: RefCell<history::History>,
    history_error: Cell<bool>,
    dirty: Cell<bool>,
    blocker: RefCell<blocker::Blocker>,
    filter_status: RefCell<filters::Status>,
    downloads: RefCell<downloads::List>,
    previous: RefCell<Option<session::Session>>,
    session: session::Saver,
    settings_time: Cell<Option<std::time::SystemTime>>,
}

impl std::ops::Deref for App {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.shared
    }
}

struct App {
    shared: Rc<Shared>,
    closing: Cell<bool>,
    first_controller: Cell<Option<BootstrapBind>>,
    hwnd: HWND,
    edit: HWND,
    tips: HWND,
    brush: Cell<HBRUSH>,
    font: Cell<HFONT>,
    painter: OnceCell<Painter>,
    scale: Cell<f32>,
    hover: Cell<Action>,
    pressed: Cell<Option<(u32, Action)>>,
    minimized: Cell<bool>,
    page_paint_pending: Cell<bool>,
    caption: RefCell<String>,
    private_shield: RefCell<Settings>,
    icons: favicon::Cache,
    environment: OnceCell<Environment>,
    panel: panel::Panel,
    cast: RefCell<chromecast::Controller>,
    inspector: inspector::Watch,
    popup: popup::Popup,
    bar: RefCell<Vec<chrome::BarSlot>>,
    drag: RefCell<Option<ui::Drag>>,
    drop_window: Cell<Option<HWND>>,
    motion: motion::Motion,
    // Source owns mouse capture. The floating frame can be the source
    // itself when the user drags its only tab.
    flight: RefCell<Option<shell::Flight>>,
    lifting: Cell<bool>,
    floating: Cell<Option<HWND>>,
    drop_mark: Cell<Option<(f32, bool)>>,
    press_at: Cell<windows::Win32::Foundation::POINT>,
    fullscreen: Cell<bool>,
    windowed: Cell<Option<WINDOWPLACEMENT>>,
    /// False while Norr itself changes the address text.
    typing: Cell<bool>,
    last_key: Cell<VIRTUAL_KEY>,
    /// A site name filled in while typing, and the address it stands for.
    completed: RefCell<Option<(String, String)>>,
    ticks: Cell<u32>,
    tabs: RefCell<Vec<Rc<Tab>>>,
    active: Cell<usize>,
    closed: RefCell<VecDeque<String>>,
    tasks: RefCell<VecDeque<Command>>,
}

impl App {
    fn post(&self, c: Command) {
        self.tasks.borrow_mut().push_back(c);
        let _ = unsafe { PostMessageW(Some(self.hwnd), DISPATCH, WPARAM(0), LPARAM(0)) };
    }
    fn dispatch(&self) {
        let command = self.tasks.borrow_mut().pop_front();
        // During a drag, a queued tab-specific operation can outlive its
        // original window binding. Deliver only to that same tab's owner.
        if let Some(
            Command::Page(tab, ..)
            | Command::CloseTab(tab)
            | Command::PrivateFailed(tab)
            | Command::Navigate(tab, ..),
        ) = command.as_ref()
            && let Some(owner) = tab.upgrade().and_then(|t| t.owner())
            && owner.hwnd != self.hwnd
        {
            if let Some(cmd) = command {
                owner.post(cmd);
            }
            return;
        }
        match command {
            #[cfg(test)]
            Some(Command::Notice(text)) => crate::smoke::unexpected_notice(text),
            #[cfg(not(test))]
            Some(Command::Notice(text)) => unsafe {
                MessageBoxW(
                    Some(self.hwnd),
                    &HSTRING::from(i18n::tr(text)),
                    w!("Norr"),
                    MB_OK | MB_ICONWARNING,
                );
            },
            Some(Command::NewFrame(private)) => self.new_window(private),
            Some(Command::Panel(epoch, message)) => self.panel_message(epoch, &message),
            Some(Command::Page(tab, document, message)) => {
                self.page_message(&tab, document, &message)
            }
            Some(Command::Window(opener, focus, private)) => {
                self.open_window(opener, focus, private)
            }
            Some(Command::CloseTab(weak)) => {
                let index = weak
                    .upgrade()
                    .and_then(|tab| self.tabs.borrow().iter().position(|t| Rc::ptr_eq(t, &tab)));
                if let Some(index) = index {
                    self.close_tab(index);
                }
            }
            Some(Command::Fullscreen(on)) => self.set_fullscreen(on),
            Some(Command::SaveAs(pending)) => self.save_as(pending),
            Some(Command::ClosePanel(epoch)) if self.panel.current(epoch) => self.hide_panel(),
            Some(Command::ClosePanel(_)) => {}
            Some(Command::InspectorWindow(hwnd, event)) => self.inspector_window(hwnd, event),
            Some(Command::Act(a)) => self.act(a),
            Some(Command::Open(url, focus, private)) => self.open_mode(url, focus, private),
            Some(Command::PrivateFailed(weak)) => {
                if let Some(tab) = weak.upgrade() {
                    let index = self.tabs.borrow().iter().position(|t| Rc::ptr_eq(t, &tab));
                    if let Some(index) = index {
                        if self.tabs.borrow().len() == 1 {
                            self.open_mode(HOME.into(), TabFocus::Foreground, false);
                        }
                        self.close_tab(index);
                        self.post(Command::Notice(
                            "Kunde inte starta inkognito. Sidan öppnades inte. Uppdatera Microsoft Edge WebView2 Runtime och försök igen.",
                        ));
                    }
                }
            }
            Some(Command::Navigate(t, url)) => {
                if let Some(tab) = t.upgrade()
                    && self.is_current(&tab)
                {
                    self.navigate(url);
                }
            }
            Some(Command::Error(message)) => {
                unsafe {
                    MessageBoxW(
                        Some(self.hwnd),
                        &HSTRING::from(i18n::tr(message)),
                        w!("Norr"),
                        MB_OK | MB_ICONERROR,
                    );
                }
                self.act(Action::Quit);
            }
            None => {}
        }
    }
    fn tab_list(&self) -> Vec<Rc<Tab>> {
        self.tabs.borrow().clone()
    }
    fn current(&self) -> Option<Rc<Tab>> {
        self.tabs.borrow().get(self.active.get()).cloned()
    }
    fn is_current(&self, t: &Rc<Tab>) -> bool {
        self.current().is_some_and(|v| Rc::ptr_eq(&v, t))
    }
    fn open(&self, url: String) {
        self.open_tab(url, TabFocus::Foreground);
    }
    fn open_tab(&self, url: String, focus: TabFocus) {
        self.open_mode(url, focus, self.current().is_some_and(|t| t.private));
    }
    fn shield(&self, private: bool) -> &RefCell<Settings> {
        if private {
            &self.private_shield
        } else {
            &self.settings
        }
    }
    fn refresh_domains(&self) {
        let mut domains = self.domains.borrow_mut();
        if domains.refresh(&self.profile) {
            self.retain_closed(|url| !domains.matches(url));
        }
    }
    fn requires_private(&self, url: &str) -> bool {
        // Norr's own pages never leave the computer.
        if url.starts_with(HOME) {
            return false;
        }
        self.refresh_domains();
        self.domains.borrow().matches(url)
    }
    fn record_visit(&self, tab: &Tab) {
        if tab.private {
            return;
        }
        let Some(url) = tab.actual_url() else { return };
        if url == HOME || self.requires_private(&url) {
            return;
        }
        self.history.borrow_mut().record(&url, &tab.title.borrow());
    }
    fn open_mode(&self, url: String, focus: TabFocus, private: bool) {
        // Norr's own pages use the regular profile, also from a private tab.
        let own = navigation::page_name(&url).is_some();
        let private = !own && (private || self.requires_private(&url));
        if private && !self.tabs.borrow().iter().any(|t| t.private) {
            self.private_shield.borrow_mut().exceptions = self.settings.borrow().exceptions.clone();
        }
        self.add_tab(Tab::new(url, private), focus);
    }
    fn add_tab(&self, t: Rc<Tab>, focus: TabFocus) {
        let count = self.tabs.borrow().len();
        if focus == TabFocus::Background && count > 0 {
            let pins = self.pins();
            let at = (self.active.get() + 1).max(pins);
            self.tabs.borrow_mut().insert(at, t.clone());
            t.connect();
            self.redraw();
        } else {
            self.tabs.borrow_mut().push(t.clone());
            // Start the asynchronous controller before focusing or painting the bar.
            t.connect();
            self.select(count);
            if *t.url.borrow() == HOME {
                self.focus_address();
            }
        }
    }
    fn open_window(&self, opener: web::Opener, focus: TabFocus, private: bool) {
        let t = Tab::new(opener.url.clone(), private);
        t.opener.replace(Some(opener));
        self.add_tab(t, focus);
    }
    fn pins(&self) -> usize {
        self.tabs.borrow().iter().filter(|t| t.pinned.get()).count()
    }
    fn middle_click(&self, action: Action, focus: TabFocus) {
        use Action::*;
        match action {
            Tab(i) | CloseTab(i) => self.close_tab(i),
            Back | Forward => {
                if let Some(t) = self.current() {
                    t.open_history_tab(action, focus);
                }
            }
            Reload => {
                if let Some(url) = self.current().map(|t| t.url.borrow().clone())
                    && (navigation::web_url(&url).is_some() || web::source::valid(&url))
                {
                    self.open_tab(url, focus);
                }
            }
            Home => self.open_tab(self.home(), focus),
            Bar(i) => self.bar_click(i, TabFocus::Background),
            _ => {}
        }
    }
    fn select(&self, index: usize) {
        self.display_tab(index, true);
    }
    fn display_tab(&self, index: usize, focus: bool) {
        self.inspector.cancel();
        self.hide_popup();
        self.hide_panel();
        self.set_fullscreen(false);
        let Some(t) = self.tabs.borrow().get(index).cloned() else {
            return;
        };
        if let Some(old) = self.current()
            && !Rc::ptr_eq(&old, &t)
        {
            old.show(false, self.bounds());
        }
        self.active.set(index);
        t.awaken();
        self.place_address();
        t.show(!self.minimized.get(), self.bounds());
        if focus {
            unsafe {
                let _ = SetFocus(Some(self.hwnd));
            }
        }
        self.sync(true);
        if focus {
            t.focus();
        }
    }
    fn close_tab(&self, i: usize) {
        self.hide_popup();
        self.hide_panel();
        let n = self.tabs.borrow().len();
        if i >= n {
            return;
        }
        if n == 1 {
            self.act(Action::Quit);
            return;
        }
        let active = self.active.get();
        let t = self.tabs.borrow_mut().remove(i);
        if !t.private && *t.url.borrow() != HOME && !self.requires_private(&t.url.borrow()) {
            let mut closed = self.closed.borrow_mut();
            closed.push_front(t.url.borrow().clone());
            closed.truncate(15);
        }
        self.active.set(if i < active {
            active - 1
        } else {
            active.min(n - 2)
        });
        t.close();
        if t.private && !self.tabs.borrow().iter().any(|tab| tab.private) {
            self.private_shield.borrow_mut().exceptions.clear();
        }
        if active == i {
            self.select(self.active.get());
        } else {
            self.redraw();
        }
    }
    fn navigate(&self, url: String) {
        if !self.panel.docked() {
            self.hide_panel();
        }
        self.hide_popup();
        if let Some(t) = self.current() {
            if !t.private && self.requires_private(&url) {
                self.open_mode(url, TabFocus::Foreground, true);
                return;
            }
            if t.private && navigation::page_name(&url).is_some() {
                self.open_mode(url, TabFocus::Foreground, false);
                return;
            }
            unsafe {
                let _ = SetFocus(Some(self.hwnd));
            }
            t.go(url);
            self.sync(true);
            t.focus();
        }
    }
    fn title(&self) {
        if let Some(t) = self.current() {
            let caption = if t.private {
                i18n::tr("Inkognito – Norr").to_owned()
            } else {
                format!("{} – Norr", t.title.borrow())
            };
            // A navigation can publish the same caption several times. Avoid
            // sending WM_SETTEXT to Windows and taskbar observers each time.
            if *self.caption.borrow() != caption
                && unsafe { SetWindowTextW(self.hwnd, &HSTRING::from(&caption)) }.is_ok()
            {
                self.caption.replace(caption);
            }
        }
    }
    fn focused(&self) -> bool {
        unsafe { GetFocus() == self.edit }
    }
    fn focus_address(&self) {
        unsafe {
            let _ = SetFocus(Some(self.edit));
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
        self.redraw();
    }
    fn sync(&self, force: bool) {
        if (force || !self.focused())
            && let Some(t) = self.current()
        {
            let url = t.url.borrow().clone();
            let text = if url == HOME {
                String::new()
            } else {
                navigation::display(&url)
            };
            if self.popup.kind() == popup::Kind::Suggestions {
                self.hide_popup();
            }
            if force || self.address() != text {
                self.set_address(&text);
            }
        }
        self.title();
        if force {
            self.redraw();
        } else {
            self.redraw_page();
        }
    }

    // WebView2 waits on this same thread for each resource. Coalesce bursts
    // of navigation, title, icon and shield updates without delaying input.
    fn redraw_page(&self) {
        if !self.page_paint_pending.get() {
            if unsafe { SetTimer(Some(self.hwnd), PAGE_PAINT_TIMER, 16, None) } != 0 {
                self.page_paint_pending.set(true);
            } else {
                self.redraw();
            }
        }
    }
    fn redraw(&self) {
        if self.page_paint_pending.replace(false) {
            let _ = unsafe { KillTimer(Some(self.hwnd), PAGE_PAINT_TIMER) };
        }
        let mut area = self.client();
        area.bottom = self.px(self.top());
        if self.inspector_rect().is_some() {
            area.bottom += self.px(chrome::INSPECTOR_BAR);
        }
        let _ = unsafe { InvalidateRect(Some(self.hwnd), Some(&area), false) };
    }
    fn layout(&self) -> Layout {
        Layout::new(
            self.client().right as f32 / self.scale.get(),
            self.pins(),
            self.tabs.borrow().len(),
            self.active.get(),
        )
    }
    fn view(&self, layout: &Layout) -> View {
        let t = self.current();
        let url = t
            .as_ref()
            .map(|t| t.url.borrow().clone())
            .unwrap_or_default();
        let settings = self.settings.borrow();
        let private = t.as_ref().is_some_and(|t| t.private);
        View {
            bar: self.bar_visible().then(|| self.bar.borrow().clone()),
            drop: self.drop_mark.get(),
            animation: self.motion.animation(),
            floating: self.floating.get().map(|_| self.motion.dock.get()),
            own_page: t.as_ref().is_some_and(|t| t.own_page() || t.is_source()),
            labels: layout
                .visible(self.tabs.borrow().as_slice())
                .map(|t| TabLabel {
                    title: t.title.borrow().clone(),
                    home: *t.url.borrow() == HOME,
                    private: t.private,
                    favicon: t.favicon.bitmap(),
                    audio: t.audio.get(),
                    muted: t.muted.get(),
                    sleeping: t.sleeping.get(),
                })
                .collect(),
            active: self.active.get(),
            active_home: t.is_none() || url == HOME,
            active_private: private,
            hover: self.hover.get(),
            panel: match self.panel.anchor() {
                Action::None => self.popup.anchor(),
                action => action,
            },
            maximized: unsafe { IsZoomed(self.hwnd).as_bool() },
            focused: self.focused(),
            bookmarked: settings.is_bookmarked(&url),
            protected: self.shield(private).borrow().protected(&url),
            blocked: t.as_ref().map_or(0, |t| t.blocked.get()),
            loading: t.as_ref().is_some_and(|t| t.loading.get()),
            back: t.as_ref().is_some_and(|t| t.back.get()),
            forward: t.as_ref().is_some_and(|t| t.forward.get()),
            http: url.starts_with("http://"),
        }
    }
    fn save(&self) {
        self.dirty
            .set(self.settings.borrow().save(&self.profile).is_err());
        self.settings_time.set(Settings::modified(&self.profile));
        WINDOWS.with(|list| {
            for other in list.borrow().iter().filter(|w| w.hwnd != self.hwnd) {
                let _ = unsafe {
                    PostMessageW(Some(other.hwnd), PROFILE_CHANGED, WPARAM(0), LPARAM(0))
                };
            }
        });
    }
    /// Explicit new windows can run in a separate process. Pick up changes
    /// before changing anything, so that neither overwrites the other.
    fn refresh_settings(&self) {
        let time = Settings::modified(&self.profile);
        if time.is_none() || time == self.settings_time.get() {
            return;
        }
        let mut fresh = Settings::load(&self.profile);
        fresh.blocked = fresh.blocked.max(self.settings.borrow().blocked);
        self.settings_time.set(time);
        let previous = self.settings.replace(fresh);
        if previous.start_page != self.settings.borrow().start_page {
            self.update_start_tabs();
        }
        self.refresh_appearance();
        self.bookmarks_changed();
    }
    fn edit_settings(&self, change: impl FnOnce(&mut Settings)) {
        self.refresh_settings();
        change(&mut self.settings.borrow_mut());
        self.save();
    }
    fn home(&self) -> String {
        let home = self.settings.borrow().home_url.clone();
        if home.is_empty() {
            HOME.to_owned()
        } else {
            home
        }
    }
    /// Every five seconds. Work that touches the disk is spread out.
    fn tick(&self) {
        let n = self.ticks.get().wrapping_add(1);
        self.ticks.set(n);
        self.cast_tick();
        self.panel_tick();
        self.history.borrow_mut().flush_later(&self.profile);
        if !self.history_error.get()
            && let Some(error) = history::take_error()
        {
            self.history_error.set(true);
            self.post(Command::Notice(error));
        }
        self.save_session();
        if n.is_multiple_of(2) {
            self.icons.flush(&self.profile);
        }
        let (sleep, discard) = {
            let s = self.settings.borrow();
            (s.sleep_tabs, s.discard_after)
        };
        if sleep {
            for t in self.tab_list() {
                t.maybe_sleep();
            }
            if discard > 0 {
                self.discard_tabs(std::time::Duration::from_secs(u64::from(discard) * 60));
            }
        }
        // Only the counter of blocked requests waits here.
        if self.dirty.get() && n.is_multiple_of(12) {
            self.save();
        }
        if n == 3 || n.is_multiple_of(720) {
            self.update_filters(false);
        }
    }
    fn discard_tabs(&self, after: std::time::Duration) {
        for (i, t) in self.tab_list().into_iter().enumerate() {
            if i == self.active.get() || !t.can_discard(after) {
                continue;
            }
            let fresh = Tab::new(t.url.borrow().clone(), false);
            fresh.title.replace(t.title.borrow().clone());
            fresh.favicon.adopt(&t.favicon);
            fresh.pinned.set(t.pinned.get());
            fresh.muted.set(t.muted.get());
            fresh.lazy.set(true);
            fresh.sleeping.set(true);
            fresh.loading.set(false);
            self.tabs.borrow_mut()[i] = fresh;
            t.close();
            self.redraw();
        }
    }
    fn act(&self, a: Action) {
        use Action::*;
        let i = self.active.get();
        let n = self.tabs.borrow().len();
        match a {
            Tab(i) => self.select(i),
            CloseTab(i) => self.close_tab(i),
            Add | AddPrivate => self.open_mode(HOME.into(), TabFocus::Foreground, a == AddPrivate),
            Restore => {
                self.refresh_domains();
                let url = self.closed.borrow_mut().pop_front();
                if let Some(url) = url {
                    self.open_mode(url, TabFocus::Foreground, false);
                }
            }
            Next if n > 0 => self.select((i + 1) % n),
            Prev if n > 0 => self.select((i + n - 1) % n),
            Min => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            Max => unsafe {
                let _ = ShowWindow(
                    self.hwnd,
                    if IsZoomed(self.hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            },
            Quit => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            Home => self.navigate(self.home()),
            Page(name) => self.open_page(name),
            Bar(i) => self.bar_click(i, TabFocus::Foreground),
            SiteIcon => self.act_site(),
            NewWindow => self.new_window(false),
            Fullscreen => self.set_fullscreen(!self.fullscreen.get()),
            ToggleBar => {
                self.edit_settings(|s| s.bookmark_bar = !s.bookmark_bar);
                self.layout_bar();
                self.resize();
            }
            Find | Print => {
                if let Some(t) = self.current() {
                    t.focus();
                    t.action(a);
                }
            }
            Address => self.focus_address(),
            ViewSource => {
                if let Some(t) = self.current() {
                    t.view_source();
                }
            }
            PictureInPicture | CastVideo => {
                if let Some(t) = self.current() {
                    t.focus();
                    t.media_action(a);
                }
            }
            CastScreen => self.cast_screen(),
            Inspect => self.toggle_inspector(),
            UndockInspector => self.undock_inspector(),
            Star => {
                if let Some(t) = self.current()
                    && navigation::web_url(&t.url.borrow()).is_some()
                    && *t.url.borrow() != HOME
                    && !t.own_page()
                    && !t.is_source()
                {
                    if !self.settings.borrow().is_bookmarked(&t.url.borrow()) {
                        self.edit_settings(|s| {
                            s.toggle_bookmark(&t.url.borrow(), &t.title.borrow())
                        });
                        self.bookmarks_changed();
                    }
                    self.show_panel(a);
                } else {
                    self.open_page("bokmarken");
                }
            }
            ToggleShield => {
                if let Some(t) = self.current()
                    && *t.url.borrow() != HOME
                    && !t.own_page()
                    && !t.is_source()
                {
                    if !t.private {
                        self.refresh_settings();
                    }
                    self.shield(t.private)
                        .borrow_mut()
                        .toggle_protection(&t.url.borrow());
                    if !t.private {
                        self.save();
                    }
                    if web::youtube::supported(&t.url.borrow()) {
                        // Keep other tabs ready for future YouTube navigations.
                        // Only the tab where the user clicked should reload.
                        for tab in self
                            .tab_list()
                            .into_iter()
                            .filter(|tab| tab.private == t.private)
                        {
                            tab.install_video_filter(Rc::ptr_eq(&tab, &t));
                        }
                    } else {
                        t.action(Refresh);
                    }
                    self.redraw();
                }
            }
            AutoAcceptCookies => {
                self.edit_settings(|s| s.auto_accept_cookies = !s.auto_accept_cookies);
                let enabled = self.settings.borrow().auto_accept_cookies;
                if let Some(tab) = self.current() {
                    tab.cookie_consent(enabled);
                }
            }
            SaveMemory => {
                self.edit_settings(|s| s.sleep_tabs = !s.sleep_tabs);
                if !self.settings.borrow().sleep_tabs {
                    for t in self.tab_list() {
                        t.wake();
                    }
                }
                self.redraw();
            }
            Menu => self.main_menu(),
            Bookmarks => self.open_page("bokmarken"),
            History => self.open_page("historik"),
            Downloads => self.open_page("hamtat"),
            Vault
                if !self
                    .current()
                    .is_some_and(|t| vault::origin(&t.url.borrow()).is_some() && !t.own_page()) =>
            {
                self.open_page("losenord");
            }
            Tabs | Shield | Vault | Scripts | Cast => {
                self.show_panel(a);
            }
            action @ (Back | Forward | Reload | Refresh | ZoomIn | ZoomOut | ZoomReset) => {
                if let Some(t) = self.current() {
                    if self.focused() {
                        self.sync(true);
                    }
                    if !matches!(action, ZoomIn | ZoomOut | ZoomReset) {
                        if !self.panel.docked() {
                            self.hide_panel();
                        }
                        t.focus();
                    }
                    t.action(action);
                }
            }
            _ => {}
        }
    }
}

/// Find and print are built into the page view. These are for when the focus
/// is in the toolbar.
fn window_shortcut(key: VIRTUAL_KEY) -> Option<Action> {
    if !down(VK_CONTROL) || down(VK_SHIFT) || down(VK_MENU) {
        return None;
    }
    match key {
        VK_F => Some(Action::Find),
        VK_P => Some(Action::Print),
        _ => None,
    }
}
fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}
fn shortcut(key: u16, i: usize) -> Option<Action> {
    use Action::*;
    let ctrl = down(VK_CONTROL);
    let shift = down(VK_SHIFT);
    let alt = down(VK_MENU);
    let key = VIRTUAL_KEY(key);
    Some(match (ctrl, alt, shift, key) {
        (true, false, false, VK_L | VK_K | VK_E) | (false, true, _, VK_D) | (_, _, _, VK_F6) => {
            Address
        }
        (true, false, false, VK_N) => NewWindow,
        (true, false, false, VK_OEM_COMMA) => Page("installningar"),
        (true, false, true, VK_O) => Page("bokmarken"),
        (true, false, true, VK_DELETE) => Page("installningar#rensa"),
        (true, false, true, VK_W) => Quit,
        (false, false, false, VK_F11) => Fullscreen,
        (true, false, false, VK_T) => Add,
        (true, false, true, VK_N) => AddPrivate,
        (true, false, false, VK_H) => History,
        (true, false, true, VK_T) => Restore,
        (true, false, false, VK_W) | (true, false, false, VK_F4) => CloseTab(i),
        (true, false, false, VK_D) => Star,
        (true, false, false, VK_J) => Downloads,
        (true, false, false, VK_U) => ViewSource,
        (false, true, false, VK_P) => PictureInPicture,
        (true, false, true, VK_B) => ToggleBar,
        (true, false, true, VK_P) => Vault,
        (true, false, true, VK_K) => Scripts,
        (false, false, false, VK_F12) | (true, false, true, VK_I) => Inspect,
        (true, false, true, VK_S) => Shield,
        (true, false, _, VK_R) | (false, false, _, VK_F5) => Refresh,
        (true, false, false, VK_TAB) | (true, false, _, VK_NEXT) => Next,
        (true, false, true, VK_TAB) | (true, false, _, VK_PRIOR) => Prev,
        (false, true, _, VK_LEFT) => Back,
        (false, true, _, VK_RIGHT) => Forward,
        (false, true, _, VK_HOME) => Home,
        (false, true, _, VK_F) => Menu,
        (true, false, false, VK_9) => Tab(app()?.tabs.borrow().len().saturating_sub(1)),
        (true, false, false, k) if (VK_1.0..=VK_8.0).contains(&k.0) => Tab((k.0 - VK_1.0) as usize),
        (true, false, _, VK_ADD | VK_OEM_PLUS) => ZoomIn,
        (true, false, _, VK_SUBTRACT | VK_OEM_MINUS) => ZoomOut,
        (true, false, false, VK_0) => ZoomReset,
        _ => return Option::None,
    })
}

type BootstrapBind = unsafe extern "system" fn(*mut std::ffi::c_void) -> bool;

/// Entry point from the launcher. Keep the module loaded until process exit.
///
/// # Safety
/// Caller must own the window and transfer any environment as a live
/// ICoreWebView2Environment on the current apartment. If env is non-null
/// pending must consume a controller handler, otherwise it must consume
/// an environment handler. The installer targets only this frame on this STA.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn norr_entry(
    attempted: bool,
    frame: *mut std::ffi::c_void,
    env: *mut std::ffi::c_void,
    pending: Option<BootstrapBind>,
    install: unsafe extern "system" fn(HWND, WNDPROC),
) {
    use windows::core::Interface;
    let frame = (!frame.is_null()).then_some(HWND(frame));
    if let Some(window) = frame {
        unsafe {
            install(window, Some(shell::wnd_proc));
        }
    }
    // SAFETY: launcher passes ownership via into_raw on this same STA.
    let env = (!env.is_null()).then(|| unsafe { Environment::from_raw(env) });
    if let Err(e) = shell::run(attempted, frame, env, pending) {
        if routing::register_only() {
            eprintln!("Windows-meny: {e}");
            std::process::exit(1);
        }
        let message = format!(
            "Norr kunde inte starta. Kontrollera att Microsoft Edge WebView2 Runtime är installerat.\n\n{e}"
        );
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(message),
                w!("Norr"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}
