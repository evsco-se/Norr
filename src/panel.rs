//! Trusted Norr controls live in a short-lived, local-only WebView. A normal
//! tab never gets its command handler, even when it loads about:blank.
use super::*;
use serde_json::{Value, json};
use std::result::Result;
use std::time::{Duration, Instant};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    core::{Interface, PCWSTR, Result as WinResult},
};
use zeroize::Zeroizing;

mod assistant;
mod browsing;
mod code;
mod fill;
use fill::Fill;

const BAD: &str = "Ogiltig åtgärd.";
const NOT_READY: &str = "Vänta tills webbplatsen har laddats.";
const FAIL: &str = "Det gick inte att öppna menyn. Försök igen.";
const MESSAGE_LIMIT: usize = 1024 * 1024;
const AI_SAVE_LIMIT: usize = 5 * MESSAGE_LIMIT;
const TOO_LARGE: &str = "Meddelandet från panelen är för stort.";

pub(super) fn panel_data(message: &str) -> Result<Value, &'static str> {
    if message.len() > AI_SAVE_LIMIT {
        return Err(TOO_LARGE);
    }
    let data: Value = serde_json::from_str(message).map_err(|_| BAD)?;
    // Test the decoded command, regardless of property order, whitespace or
    // JSON escaping. Only a workspace save can exceed the normal IPC limit.
    if message.len() > MESSAGE_LIMIT && data["cmd"] != "aiSave" {
        return Err(TOO_LARGE);
    }
    Ok(data)
}

enum ScriptAction<'a> {
    Pick(&'a str),
    Run(scripts::Recipe),
}

enum Verification {
    Password(String),
    Domains,
}

struct Job {
    tab: Weak<Tab>,
    document: u64,
    origin: String,
    token: Zeroizing<String>,
    pick: bool,
    started: Instant,
}

#[derive(Default)]
pub struct Panel {
    epoch: Cell<u64>,
    hwnd: Cell<HWND>,
    action: Cell<Action>,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    size: Cell<(u32, u32)>,
    dock: Cell<bool>,
    code: RefCell<Option<code::Session>>,
    ai: RefCell<Option<code::Request>>,
    capture: RefCell<Option<Rc<assistant::Capture>>>,
    model_download: RefCell<Option<code::local::Download>>,
    ai_private: Cell<bool>,
    ai_revision: Cell<Option<u64>>,
    ai_keys: RefCell<std::collections::BTreeMap<String, Zeroizing<String>>>,
    shown: Cell<bool>,
    job: RefCell<Option<Job>>,
    request: Cell<usize>,
    verification: RefCell<Option<(Verification, Instant)>>,
    domains_unlocked: Cell<Option<Instant>>,
    /// Set while a command from one of Norr's own pages is handled. Replies
    /// then go to that tab instead of the small panel.
    page: RefCell<Option<Weak<Tab>>>,
    /// The page that asked for Windows Hello or unlocked the domain list.
    trusted: RefCell<Option<Weak<Tab>>>,
}

/// Shared by the panels and Norr's own pages, so they always look the same.
pub static BASE_CSS: std::sync::LazyLock<&'static str> = std::sync::LazyLock::new(|| {
    let html = include_str!("../assets/panel.html");
    let start = html.find("<style>").map_or(0, |i| i + 7);
    let end = html.find("/*CODE-CSS*/").unwrap_or(html.len());
    &html[start..end]
});

impl Panel {
    pub(super) fn update_appearance(&self, data: &HSTRING) {
        let c = self.controller.borrow().clone();
        if let Some(c) = c
            && let Ok(web) = unsafe { c.CoreWebView2() }
        {
            unsafe {
                let _ = web.PostWebMessageAsJson(data);
            }
        }
    }
    pub(super) fn verifying(&self) -> bool {
        self.verification.borrow().is_some()
    }

    pub fn docked(&self) -> bool {
        self.dock.get()
    }

    pub fn anchor(&self) -> Action {
        if !self.shown.get() {
            return Action::None;
        }
        match self.action.get() {
            Action::Vault | Action::Scripts | Action::Assistant | Action::Cast => Action::Menu,
            action => action,
        }
    }
    #[cfg(test)]
    pub fn visible(&self) -> bool {
        self.shown.get()
    }
    pub fn current(&self, epoch: u64) -> bool {
        self.epoch.get() == epoch && !self.hwnd.get().is_invalid()
    }
    pub fn running(&self) -> bool {
        self.job.borrow().is_some()
    }
    fn picking(&self) -> bool {
        self.job.borrow().as_ref().is_some_and(|job| job.pick)
    }
    pub fn moved(&self) {
        if let Some(c) = self.controller.borrow().clone() {
            let _ = unsafe { c.NotifyParentWindowPositionChanged() };
        }
    }
    pub(super) fn answer_to(&self, tab: Option<&Rc<Tab>>) {
        self.page.replace(tab.map(Rc::downgrade));
    }
    pub(super) fn answering(&self) -> Option<Weak<Tab>> {
        self.page.borrow().clone()
    }
    fn asked_by_page(&self) -> bool {
        self.page.borrow().is_some()
    }
    pub(super) fn web(&self) -> Option<ICoreWebView2> {
        if let Some(page) = &*self.page.borrow() {
            return page.upgrade().filter(|t| t.own_page())?.page().cloned();
        }
        unsafe { self.controller.borrow().as_ref()?.CoreWebView2().ok() }
    }
    pub(super) fn send(&self, data: Value) {
        self.send_raw(&data.to_string());
    }
    fn send_raw(&self, data: &str) {
        if let Some(web) = self.web() {
            let payload = Zeroizing::new(data.encode_utf16().chain([0]).collect::<Vec<_>>());
            let _ = unsafe { web.PostWebMessageAsJson(PCWSTR(payload.as_ptr())) };
        }
    }
    fn error(&self, text: &str) {
        self.send(json!({"event":"error", "text":i18n::tr(text)}));
    }

    fn attach(&self, c: ICoreWebView2Controller, epoch: u64, owner: Weak<App>) -> WinResult<()> {
        self.controller.replace(Some(c.clone()));
        unsafe {
            c.SetIsVisible(false)?;
            let web = c.CoreWebView2()?;
            c.SetBounds(RECT {
                right: 400,
                bottom: 450,
                ..Default::default()
            })?;
            if let Ok(bg) = c.cast::<ICoreWebView2Controller2>() {
                bg.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: if i18n::light() { 252 } else { 23 },
                    G: if i18n::light() { 251 } else { 24 },
                    B: if i18n::light() { 255 } else { 33 },
                })?;
            }
            let s = web.Settings()?;
            s.SetAreHostObjectsAllowed(false)?;
            s.SetAreDefaultContextMenusEnabled(false)?;
            s.SetAreDefaultScriptDialogsEnabled(false)?;
            s.SetAreDevToolsEnabled(false)?;
            s.SetIsZoomControlEnabled(false)?;
            s.SetIsStatusBarEnabled(false)?;
            let s4 = s.cast::<ICoreWebView2Settings4>()?;
            s4.SetIsPasswordAutosaveEnabled(false)?;
            s4.SetIsGeneralAutofillEnabled(false)?;
            if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
                s3.SetAreBrowserAcceleratorKeysEnabled(false)?;
            }
            if let Ok(c4) = c.cast::<ICoreWebView2Controller4>() {
                c4.SetAllowExternalDrop(false)?;
            }
            let mut token = 0;
            let initial = Cell::new(true);
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        // NavigateToString reports an internal base64 data URL
                        // here, then exposes about:blank as its committed source.
                        let allowed = initial.replace(false)
                            && web::string(|p| args.Uri(p)).is_ok_and(|uri| {
                                uri == "about:blank"
                                    || uri.starts_with("data:text/html;charset=utf-8;base64,")
                            });
                        args.SetCancel(!allowed)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            web.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            web.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
                    if let (Some(a), Some(sender), Some(args)) = (owner.upgrade(), sender, args)
                        && a.panel.current(epoch)
                        && web::string(|p| args.Source(p))? == "about:blank"
                        && web::string(|p| sender.Source(p))? == "about:blank"
                    {
                        let data = Zeroizing::new(web::string(|p| args.WebMessageAsJson(p))?);
                        if data.len() <= AI_SAVE_LIMIT {
                            a.post(Command::Panel(epoch, data));
                        } else {
                            a.panel.error(TOO_LARGE);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let html = include_str!("../assets/panel.html")
                .replace("<!--MENUS-->", include_str!("../assets/menus.js"))
                .replace("<!--VAULT-->", include_str!("../assets/vault.js"))
                .replace("<!--CODE-HELP-->", include_str!("../assets/code-help.js"))
                .replace(
                    "<!--CODE-FUNCTIONS-->",
                    include_str!("../assets/code-functions.js"),
                )
                .replace(
                    "<!--CODE-INSPECT-->",
                    include_str!("../assets/code-inspect.js"),
                )
                .replace(
                    "<!--CODE-BLOCKS-->",
                    include_str!("../assets/code-blocks.js"),
                )
                .replace(
                    "<!--CODE-COMPLETE-->",
                    include_str!("../assets/code-complete.js"),
                )
                .replace("<!--ASSISTANT-->", include_str!("../assets/assistant.js"))
                .replace("<!--CODE-AI-->", include_str!("../assets/code-ai.js"))
                .replace("/*SCRIPT_SKILL*/", &assistant::instructions())
                .replace(
                    "<!--CHAT-MESSAGE-->",
                    include_str!("../assets/chat-message.js"),
                )
                .replace(
                    "<!--CHAT-PROVIDERS-->",
                    include_str!("../assets/chat-providers.js"),
                )
                .replace("/*CHAT-CSS*/", include_str!("../assets/chat.css"))
                .replace(
                    "<!--LOCAL-MODELS-->",
                    include_str!("../assets/local-models.js"),
                )
                .replace("/*LOCAL-CSS*/", include_str!("../assets/local-models.css"))
                .replace(
                    "<!--CODE-WORKER-->",
                    include_str!("../assets/code-worker.js"),
                )
                .replace("<!--CODE-->", include_str!("../assets/code.js"))
                .replace("/*CODE-CSS*/", include_str!("../assets/code.css"))
                .replace("<!--SCRIPTS-->", include_str!("../assets/scripts.js"));
            let html = i18n::document(&html, i18n::Screen::Panel);
            web.NavigateToString(&HSTRING::from(html))?;
            c.SetIsVisible(true)
        }
    }
}

impl App {
    // Panel epochs are local to a window. An asynchronous reply must match
    // both the original window and its epoch, including after a tab move.
    fn panel_owner(&self) -> Weak<App> {
        crate::app_for(self.hwnd)
            .filter(|a| std::ptr::eq(a.as_ref(), self))
            .map(|a| Rc::downgrade(&a))
            .unwrap_or_default()
    }

    pub(super) fn show_panel(&self, action: Action) {
        let p = &self.panel;
        let toggle = p.action.get() == action && p.shown.get();
        self.hide_panel();
        if toggle {
            return;
        }
        let Some(env) = self.environment.get() else {
            return;
        };
        let epoch = p.epoch.get();
        p.action.set(action);
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                self.px(400.),
                self.px(450.),
                Some(self.hwnd),
                None,
                None,
                None,
            )
        }) else {
            return;
        };
        p.hwnd.set(hwnd);
        p.size.set((400, 450));
        let owner = self.panel_owner();
        let callback =
            CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, c| {
                let Some(a) = owner.upgrade().filter(|a| a.panel.current(epoch)) else {
                    if let Some(c) = c {
                        let _ = unsafe { c.Close() };
                    }
                    return Ok(());
                };
                if hr.is_err() || c.is_none_or(|c| a.panel.attach(c, epoch, owner).is_err()) {
                    a.post(Command::ClosePanel(epoch));
                    a.post(Command::Notice(FAIL));
                }
                Ok(())
            }));
        if unsafe { env.CreateCoreWebView2Controller(hwnd, &callback) }.is_err() {
            self.hide_panel();
            self.post(Command::Notice(FAIL));
        }
    }

    pub(super) fn hide_panel(&self) {
        self.cancel_capture();
        self.cast.borrow_mut().cancel_selection();
        let p = &self.panel;
        p.epoch.set(p.epoch.get().wrapping_add(1));
        p.shown.set(false);
        p.verification.take();
        let page = p.trusted.take().and_then(|t| t.upgrade());
        if p.domains_unlocked.take().is_some() && page.is_some() {
            // The page must not keep showing a list that is locked again.
            let asking = p.answering();
            p.answer_to(page.as_ref());
            p.send(json!({"event":"privacyLocked"}));
            p.page.replace(asking);
        }
        p.ai.take();
        p.ai_private.set(false);
        p.ai_revision.take();
        p.ai_keys.borrow_mut().clear();
        self.end_code(true);
        self.cancel_job();
        if p.dock.replace(false)
            && let Some(t) = self.current()
        {
            t.resized(self.bounds());
        }
        let hwnd = p.hwnd.take();
        if !hwnd.is_invalid() {
            self.redraw();
        }
        let controller = p.controller.take();
        unsafe {
            if let Some(c) = controller {
                let _ = c.Close();
            }
            if !hwnd.is_invalid() {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
    pub(super) fn dock_width(&self) -> i32 {
        if !self.panel.docked() {
            return 0;
        }
        let w = self.client().right - self.px(self.rail_width());
        // Keep both tools usable without closing an unsaved script.
        let reserve = if self.current().is_some_and(|t| t.inspector.docked()) {
            560.
        } else {
            260.
        };
        self.px(self.panel.size.get().0 as f32)
            .min((w - self.px(reserve)).max(self.px(300.)))
            .min(w.max(0))
    }

    pub(super) fn place_panel(&self) {
        let p = &self.panel;
        if !p.shown.get() || (p.picking() && !p.docked()) {
            return;
        }
        let Some(c) = p.controller.borrow().clone() else {
            return;
        };
        let hwnd = p.hwnd.get();
        let rect = self.client();
        let (w, h) = p.size.get();
        let dock = p.docked();
        let margin = if dock { 0 } else { self.px(8.) };
        let y = self.px(if dock {
            self.top()
        } else if self.rail_width() > 0. {
            interface::HEIGHT
        } else if p.action.get() == Action::Tabs {
            41.
        } else {
            90.
        });
        let width = if dock {
            self.dock_width()
        } else {
            self.px(w as f32).min(rect.right - 2 * margin)
        }
        .max(1);
        let height = if dock {
            rect.bottom - y
        } else {
            self.px(h as f32).min(rect.bottom - y - margin)
        }
        .max(1);
        let corner = self.px(26.);
        unsafe {
            if dock {
                let _ = SetWindowRgn(hwnd, None, true);
            } else {
                let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, corner, corner);
                if SetWindowRgn(hwnd, Some(region), true) == 0 {
                    let _ = DeleteObject(region.into());
                }
            }
            let _ = c.SetBounds(RECT {
                right: width,
                bottom: height,
                ..Default::default()
            });
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                rect.right - width - margin,
                y,
                width,
                height,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
        }
    }
    fn reveal_panel(&self) {
        let p = &self.panel;
        let focus = !p.shown.replace(true);
        self.place_panel();
        if focus {
            self.redraw();
        }
        if focus && let Some(c) = p.controller.borrow().clone() {
            let _ = unsafe { c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }
    pub(super) fn panel_focus_lost(&self) {
        let p = &self.panel;
        if p.shown.get() && !p.picking() && !p.docked() {
            self.post(Command::ClosePanel(p.epoch.get()));
        }
    }
    pub(super) fn panel_navigation(&self) {
        self.cancel_capture();
        let p = &self.panel;
        if p.docked() {
            self.end_code(false);
            p.ai.take();
            let private = self.current().is_none_or(|t| t.private);
            p.set_ai_private(private);
            if p.running() {
                let pick = p.picking();
                self.cancel_job();
                self.finish_job(pick, false, "Sidan ändrades.", None);
            }
            p.send(json!({"event":"pageChanged", "private":private}));
        } else if !p.hwnd.get().is_invalid() && p.action.get() != Action::Shield {
            self.post(Command::ClosePanel(p.epoch.get()));
        }
    }
    pub(super) fn panel_loaded(&self) {
        if self.panel.docked() {
            self.panel_state("update");
        }
    }
    pub(super) fn panel_favicon(&self, tab: &Rc<Tab>, origin: &str, icon: &str) {
        if self.panel.controller.borrow().is_none() {
            return;
        }
        let index = self.tabs.borrow().iter().position(|t| Rc::ptr_eq(t, tab));
        if let Some(index) = index {
            self.panel
                .send(json!({"event":"favicon", "index":index, "origin":origin, "icon":icon}));
        }
    }
    pub(super) fn panel_state(&self, screen: &str) {
        self.refresh_domains();
        let Some(t) = self.current() else { return };
        self.panel.set_ai_private(t.private);
        let url = t.url.borrow().clone();
        let actual = t.actual_url().unwrap_or_default();
        let tabs: Vec<_> = self
            .tab_list()
            .iter()
            .map(|tab| {
                json!({
                    "title":*tab.title.borrow(),"url":*tab.url.borrow(),
                    "icon":tab.favicon.encoded(),"private":tab.private,
                    "audio":tab.audio.get(),"sleeping":tab.sleeping.get()
                })
            })
            .collect();
        let s = self.settings.borrow();
        self.panel.send(json!({
            "event":"state","screen":screen,"url":if url==HOME || t.is_source() || t.own_page() {""} else {&url},
            "source":t.is_source(),"pip":t.in_pip(),
            "origin":scripts::origin(&actual),"secure":vault::origin(&actual).filter(|_| !t.own_page()),
            "title":*t.title.borrow(),"tabs":tabs,"active":self.active.get(),
            "bookmarks":s.bookmarks,"blocked":t.blocked.get(),"total":s.blocked,
            "protected":self.shield(t.private).borrow().protected(&url),"video":t.video_filter_available(),
            "private":t.private,"browserAi":s.browser_ai,"document":t.document().to_string(),
            "youtube":web::youtube::supported(&url),"sleep":s.sleep_tabs,
            "cookies":s.auto_accept_cookies,"zoom":t.zoom(),"canRestore":!self.closed.borrow().is_empty()
        }));
    }

    pub(super) fn panel_message(&self, epoch: u64, message: &str) {
        if !self.panel.current(epoch) {
            return;
        }
        if let Err(error) = panel_data(message)
            .map_err(String::from)
            .and_then(|data| self.handle_panel(data))
        {
            self.panel.error(&error);
        }
    }

    pub(super) fn handle_panel(&self, mut data: Value) -> Result<(), String> {
        let p = &self.panel;
        let cmd = data["cmd"].as_str().ok_or(BAD)?;
        let index = || data["index"].as_u64().map(|n| n as usize).ok_or(BAD);
        let id = || data["id"].as_str().ok_or(BAD);
        let dir = &self.profile;
        match cmd {
            "ready" => {
                let name = match p.action.get() {
                    Action::Tabs => "tabs",
                    Action::Shield => "shield",
                    Action::Bookmarks => "bookmarks",
                    Action::History => "history",
                    Action::Star => "star",
                    Action::Vault => "vault",
                    Action::Scripts => "scripts",
                    Action::Assistant if self.settings.borrow().browser_ai => "assistant",
                    Action::Cast => "cast",
                    _ => "menu",
                };
                self.panel_state(name);
            }
            "resize" => {
                let dock = data["dock"] == true;
                let width = data["width"]
                    .as_u64()
                    .unwrap_or(400)
                    .clamp(320, if dock { 860 } else { 540 });
                let height = data["height"].as_u64().unwrap_or(460).clamp(60, 680);
                let previous = self.dock_width();
                p.dock.set(dock);
                p.size.set((width as u32, height as u32));
                if previous != self.dock_width()
                    && let Some(t) = self.current()
                {
                    t.resized(self.bounds());
                }
                if !p.picking() {
                    self.reveal_panel();
                }
            }
            "close" => {
                self.hide_panel();
                if let Some(t) = self.current() {
                    t.focus();
                }
            }
            "action" => {
                use Action::*;
                let action = match data["action"].as_str().ok_or(BAD)? {
                    "new" => Add,
                    "private" => AddPrivate,
                    "restore" => Restore,
                    "downloads" => Downloads,
                    "source" => ViewSource,
                    "pip" => PictureInPicture,
                    "castVideo" => CastVideo,
                    "castScreen" => CastScreen,
                    "quit" => Quit,
                    "tab" => Tab(index()?),
                    "closeTab" => CloseTab(index().unwrap_or(self.active.get())),
                    "zoomIn" => ZoomIn,
                    "zoomOut" => ZoomOut,
                    "zoomReset" => ZoomReset,
                    "sleep" => SaveMemory,
                    "cookies" => AutoAcceptCookies,
                    "shield" => ToggleShield,
                    "assistant" if self.settings.borrow().browser_ai => Assistant,
                    _ => return Err(BAD.into()),
                };
                let keep = matches!(
                    action,
                    ZoomIn | ZoomOut | ZoomReset | SaveMemory | AutoAcceptCookies | ToggleShield
                );
                if !keep {
                    self.hide_panel();
                }
                self.act(action);
                if keep {
                    self.panel_state("update");
                }
            }
            "chromecast" => self.cast_command(&data)?,
            "bookmarkIcons" => {
                // Only send pixels for visible rows. Opening another menu
                // should not serialize the entire bookmark icon cache.
                let sites = data["sites"].as_array().ok_or(BAD)?;
                let cache = self.icons.entries();
                let icons: std::collections::HashMap<_, _> = sites
                    .iter()
                    .take(50)
                    .filter_map(Value::as_str)
                    .filter_map(|s| cache.get_key_value(s))
                    .collect();
                p.send(json!({"event": "bookmarkIcons", "icons": icons}));
            }
            "historyList" | "historyRemove" | "historyClear" => self.history_message(cmd, &data)?,
            "privacyLock" | "privacyAdd" | "privacyRemove" => self.privacy_message(cmd, &data)?,
            "bookmarkOpen" | "historyOpen" => {
                let url = if cmd == "historyOpen" {
                    let url = data["url"].as_str().ok_or(BAD)?;
                    if !self.history.borrow().entries().iter().any(|e| e.url == url) {
                        return Err("Adressen finns inte kvar i historiken.".into());
                    }
                    navigation::web_url(url).ok_or(BAD)?.into()
                } else {
                    self.settings
                        .borrow()
                        .bookmarks
                        .get(index()?)
                        .ok_or(BAD)?
                        .url
                        .clone()
                };
                if data["background"] == true {
                    self.hide_panel();
                    self.open_tab(url, TabFocus::Background);
                } else if data["newTab"] == true {
                    self.open(url);
                } else {
                    self.navigate(url);
                }
            }
            "bookmarkSave" | "bookmarkMove" | "bookmarkDelete" => {
                self.refresh_settings();
                let mut next = self.settings.borrow().clone();
                let n = next.bookmarks.len();
                match cmd {
                    "bookmarkSave" => {
                        let source = self
                            .panel
                            .answering()
                            .and_then(|tab| tab.upgrade())
                            .or_else(|| self.current());
                        if source.is_none_or(|t| t.private) {
                            return Err(BAD.into());
                        }
                        next.set_bookmark(
                            if data["index"] == -1 {
                                None
                            } else {
                                Some(index()?)
                            },
                            data["url"].as_str().ok_or(BAD)?,
                            data["title"].as_str().ok_or(BAD)?,
                            data["folder"].as_str().unwrap_or_default(),
                        )?;
                    }
                    "bookmarkDelete" if index()? < n => {
                        next.bookmarks.remove(index()?);
                    }
                    "bookmarkMove" if index()? < n => {
                        let to = data["to"].as_u64().filter(|v| *v < n as u64).ok_or(BAD)?;
                        let item = next.bookmarks.remove(index()?);
                        next.bookmarks.insert(to as usize, item);
                    }
                    _ => return Err(BAD.into()),
                }
                self.settings.replace(next);
                self.save();
                self.bookmarks_changed();
                self.panel_state("update");
            }
            "vaultList" | "vaultSave" | "vaultDelete" => {
                let message = match cmd {
                    "vaultSave" => {
                        let Value::String(secret) = data["password"].take() else {
                            return Err(BAD.into());
                        };
                        let secret = Zeroizing::new(secret);
                        vault::put(
                            dir,
                            data["id"].as_str(),
                            data["origin"].as_str().ok_or(BAD)?,
                            data["username"].as_str().ok_or(BAD)?,
                            &secret,
                        )?;
                        "Inloggningen har sparats."
                    }
                    "vaultDelete" => {
                        vault::delete(dir, id()?)?;
                        "Inloggningen har tagits bort."
                    }
                    _ => "",
                };
                p.send(json!({"event":"vault","entries":vault::list(dir)?,"message":i18n::tr(message)}));
            }
            "vaultGenerate" => self.send_secret("generated", &vault::generate()?, ""),
            "vaultFill" => self.fill(id()?)?,
            "vaultReveal" | "privacyUnlock" => {
                if p.verifying() {
                    return Err("Verifiering pågår.".into());
                }
                let (purpose, message) = if cmd == "privacyUnlock" {
                    (
                        Verification::Domains,
                        "Bekräfta din identitet för att visa och ändra domänlistan för inkognito i Norr.",
                    )
                } else {
                    (
                        Verification::Password(id()?.to_owned()),
                        "Bekräfta din identitet för att visa ett sparat lösenord i Norr.",
                    )
                };
                let request = hello::request_id().ok_or("Kunde inte starta Windows Hello.")?;
                p.request.set(request);
                p.trusted.replace(p.answering());
                p.verification.replace(Some((purpose, Instant::now())));
                hello::verify(self.hwnd, request, HELLO_RESULT, i18n::tr(message));
            }
            "vaultCancel" => {
                p.verification.take();
            }
            "scriptList" | "scriptSave" | "scriptDelete" => {
                let mut recipes = scripts::load(dir)?;
                let message = match cmd {
                    "scriptSave" => {
                        let recipe: scripts::Recipe =
                            serde_json::from_value(data["recipe"].clone()).map_err(|_| BAD)?;
                        if let Some(old) = recipes.iter_mut().find(|r| r.id == recipe.id) {
                            if old.origin != recipe.origin {
                                return Err("Skriptets webbplats kan inte ändras.".into());
                            }
                            *old = recipe;
                        } else {
                            recipes.push(recipe);
                        }
                        "Skriptet har sparats."
                    }
                    "scriptDelete" => {
                        let id = id()?;
                        recipes.retain(|r| r.id != id);
                        "Skriptet har tagits bort."
                    }
                    _ => "",
                };
                if !message.is_empty() {
                    scripts::save(dir, &recipes)?;
                }
                p.send(json!({"event":"scripts","recipes":recipes,"message":i18n::tr(message)}));
            }
            "aiPage" => self.assistant_page(&data),
            "aiLocal" => {
                if let Err(error) = self.local_models(&data) {
                    p.send(json!({"event":"aiDownload","error":error}));
                }
            }
            "aiLoad" | "aiSave" | "aiKey" => {
                if let Err(error) = self.ai_workspace(&mut data) {
                    p.send(json!({"event":"aiStorageError","id":data["id"],"error":error}));
                }
            }
            "codeStart" | "codePage" | "codeEnd" | "aiAsk" | "aiCancel" => {
                self.code_message(&mut data)?;
            }
            "fileSave" => {
                // The user chooses the place in a Windows dialog every time.
                let id = data["id"].as_u64().ok_or(BAD)?;
                let run = data["run"].as_u64().ok_or(BAD)?;
                let name = data["name"].as_str().ok_or(BAD)?;
                let text = data["text"].as_str().ok_or(BAD)?;
                if !p.docked() || !p.code.borrow().as_ref().is_some_and(|s| s.is_run(run)) {
                    return Err(BAD.into());
                }
                let suggested = std::path::PathBuf::from(scripts::file_name(name));
                let saved = pages::save_dialog(self.hwnd, &suggested).map(|path| {
                    // Data files only, also when another ending was typed.
                    let path = path.with_file_name(scripts::file_name(
                        &path.file_name().unwrap_or_default().to_string_lossy(),
                    ));
                    std::fs::write(&path, text).map(|_| path)
                });
                let (ok, message) = match saved {
                    Some(Ok(path)) => (true, path.to_string_lossy().into_owned()),
                    Some(Err(_)) => (false, "Det gick inte att spara filen.".into()),
                    None => (false, "Filen sparades inte.".into()),
                };
                p.send(json!({"event":"codeReply","run":run,"id":id,"ok":ok,
                    "value":message,"error":if ok { "" } else { &message }}));
            }
            "scriptPick" => {
                self.start_job(ScriptAction::Pick(data["kind"].as_str().ok_or(BAD)?))?
            }
            "scriptRun" => self.start_job(ScriptAction::Run(
                serde_json::from_value(data["recipe"].take()).map_err(|_| BAD)?,
            ))?,
            "scriptCancel" => {
                if p.running() {
                    let pick = p.picking();
                    self.cancel_job();
                    self.finish_job(pick, false, "Avbrutet.", None);
                }
            }
            _ => return Err(BAD.into()),
        }
        Ok(())
    }

    fn send_secret(&self, event: &str, secret: &str, id: &str) {
        let payload =
            Zeroizing::new(serde_json::to_string(&[event, secret, id]).expect("string tuple"));
        self.panel.send_raw(&payload);
    }

    pub(super) fn hello_result(&self, request: usize, success: bool) {
        let p = &self.panel;
        if request != p.request.get() {
            return;
        }
        let Some((purpose, start)) = p.verification.take() else {
            return;
        };
        // The answer belongs to whoever asked: a page in the current tab, or
        // the panel. Leaving either one cancels the request.
        let page = p.trusted.borrow().as_ref().and_then(Weak::upgrade);
        let present = match &page {
            Some(tab) => self.is_current(tab) && tab.own_page(),
            None => p.shown.get(),
        };
        p.answer_to(page.as_ref());
        if !success
            || !hello::verified(request)
            || start.elapsed() > Duration::from_secs(90)
            || !present
            || unsafe { GetForegroundWindow() } != self.hwnd
        {
            p.error("Verifieringen avbröts eller Windows Hello är inte tillgängligt.");
            p.answer_to(None);
            return;
        }
        let Verification::Password(id) = purpose else {
            if let Err(error) = self.unlock_domains() {
                p.error(error);
            }
            p.answer_to(None);
            return;
        };
        let result = vault::list(&self.profile)
            .and_then(|entries| entries.into_iter().find(|e| e.id == id).ok_or(BAD.into()))
            .and_then(|entry| vault::get(&self.profile, &id, &entry.origin));
        match result {
            Ok((_, password)) => self.send_secret("revealed", &password, &id),
            Err(error) => p.error(&error),
        }
        p.answer_to(None);
    }

    fn target(&self) -> Result<(Rc<Tab>, String), String> {
        let t = self
            .current()
            .filter(|t| !t.loading.get())
            .ok_or(NOT_READY)?;
        let site = t
            .actual_url()
            .filter(|url| url == &*t.url.borrow())
            .ok_or(NOT_READY)?;
        Ok((t, site))
    }

    fn fill(&self, id: &str) -> Result<(), String> {
        let (tab, url) = self.target()?;
        let site = vault::origin(&url).ok_or("Öppna en säker HTTPS-sida först.")?;
        let fill = Fill {
            owner: self.panel_owner(),
            epoch: self.panel.epoch.get(),
            document: tab.document(),
            tab: Rc::downgrade(&tab),
            site,
            id: id.to_owned(),
        };
        fill.call(
            tab.page().ok_or(NOT_READY)?,
            w!("Page.getFrameTree"),
            "{}",
            Fill::isolate,
        )
    }

    fn start_job(&self, action: ScriptAction<'_>) -> Result<(), String> {
        if self.panel.running() || self.panel.code.borrow().is_some() {
            return Err("Ett skript körs redan.".into());
        }
        let (t, url) = self.target()?;
        let origin = scripts::origin(&url).ok_or("Öppna en webbplats först.")?;
        let token = vault::generate()?;
        let (js, pick) = match action {
            ScriptAction::Run(recipe) => (scripts::run(&url, &recipe, &token)?, false),
            ScriptAction::Pick(kind) => (scripts::pick(&url, &token, kind)?, true),
        };
        let job = Job {
            tab: Rc::downgrade(&t),
            document: t.document(),
            origin,
            token,
            pick,
            started: Instant::now(),
        };
        unsafe {
            t.page()
                .ok_or(NOT_READY)?
                .ExecuteScript(&HSTRING::from(js), None)
        }
        .map_err(|_| NOT_READY)?;
        self.panel.job.replace(Some(job));
        if pick && !self.panel.docked() {
            self.panel.shown.set(false);
            self.redraw();
            let _ = unsafe { ShowWindow(self.panel.hwnd.get(), SW_HIDE) };
            t.focus();
        }
        Ok(())
    }

    // Only an inert result string can cross from a web page. Never parse
    // script results as commands, markup or executable source.
    pub(super) fn script_reply(&self, t: &Rc<Tab>, source: &str, raw: &str) {
        if raw.len() > 8192 {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        let Some(text) = value["text"].as_str().filter(|s| s.chars().count() <= 512) else {
            return;
        };
        let valid = self.panel.job.borrow().as_ref().is_some_and(|job| {
            job.tab.ptr_eq(&Rc::downgrade(t))
                && self.is_current(t)
                && t.document() == job.document
                && scripts::origin(source).as_ref() == Some(&job.origin)
                && t.actual_url().as_deref().and_then(scripts::origin).as_ref() == Some(&job.origin)
                && value["norr"].as_str() == Some(job.token.as_str())
        });
        if valid && let Some(job) = self.panel.job.take() {
            let by = value["by"]
                .as_str()
                .filter(|by| job.pick && scripts::valid_pick(by, text));
            if job.pick && value["ok"] == true && by.is_none() {
                self.finish_job(
                    true,
                    false,
                    "Väljaren är ogiltig. Prova ett annat element.",
                    None,
                );
            } else {
                self.finish_job(job.pick, value["ok"] == true, text, by);
            }
        }
    }
    fn finish_job(&self, pick: bool, ok: bool, text: &str, by: Option<&str>) {
        if pick {
            self.reveal_panel();
        }
        let text = if ok { text } else { i18n::tr(text) };
        self.panel
            .send(json!({"event":"scriptResult","pick":pick,"ok":ok,"text":text,"by":by}));
    }
    fn cancel_job(&self) {
        if let Some(job) = self.panel.job.take()
            && let Some(t) = job.tab.upgrade()
            && t.document() == job.document
            && let Some(web) = t.page()
        {
            let _ = unsafe { web.ExecuteScript(&HSTRING::from(scripts::CANCEL), None) };
        }
    }
    pub(super) fn panel_tick(&self) {
        self.panel.check_domains_timeout();
        if self
            .panel
            .verification
            .borrow()
            .as_ref()
            .is_some_and(|(_, time)| time.elapsed() > Duration::from_secs(90))
        {
            self.panel.verification.take();
            let page = self.panel.trusted.borrow().as_ref().and_then(Weak::upgrade);
            self.panel.answer_to(page.as_ref());
            self.panel.error("Windows Hello svarade inte i tid.");
            self.panel.answer_to(None);
        }
        let timeout = self
            .panel
            .job
            .borrow()
            .as_ref()
            .is_some_and(|job| job.started.elapsed() > Duration::from_secs(35));
        if timeout {
            let pick = self.panel.picking();
            self.cancel_job();
            self.finish_job(pick, false, "Tiden gick ut.", None);
        }
    }
}
