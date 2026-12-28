//! One environment for all tabs. Event handlers hold weak references to the tab.
//! WebView2 callbacks run on our STA. Post UI actions to avoid nested message loops.
use crate::{Command, TabFocus, app, chrome::Action, navigation, shortcut};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::RECT,
        System::Com::{STREAM_SEEK_SET, StructuredStorage::CreateStreamOnHGlobal},
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result, w},
};

mod history;
mod media;
pub(crate) mod source;
pub mod youtube;

pub const HOME: &str = "https://norr.invalid/";
static START_PAGE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    include_str!("../assets/start.html")
        .replace("/*START-CSS*/", include_str!("../assets/start.css"))
        .replace("/*START-JS*/", include_str!("../assets/start.js"))
});
static PRIVATE_START: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    START_PAGE
        .replace("<body>", "<body class=\"private\">")
        .replace("<title>Ny flik</title>", "<title>Ny inkognitoflik</title>")
});
const COOKIE_SCRIPT: &str = include_str!("../assets/cookies.js");
// NewWindowRequested doesn't identify the mouse button. This hint can change
// focus only for a matching, user-initiated request that WebView2 allows.
static DOCUMENT_EVENTS: std::sync::LazyLock<HSTRING> = std::sync::LazyLock::new(|| {
    HSTRING::from(concat!(
        r#"
if (window === window.top && !document[Symbol.for("norr.middle")]) {
  document[Symbol.for("norr.middle")] = true;
  addEventListener("auxclick", event => {
    if (!event.isTrusted || event.button !== 1 || event.shiftKey) return;
    const link = event.composedPath().find(node => node.matches?.("a[href],area[href]"));
    if (typeof link?.href === "string")
        window.chrome.webview.postMessage("norr:middle:" + link.href);
  }, {capture: true, passive: true});
}
"#,
        include_str!("../assets/activity.js")
    ))
});
#[cfg(test)]
const IDLE: Duration = Duration::from_secs(30);
const AD_SCAN: &str = include_str!("../assets/ad-scan.js");

/// Hide ads from the first paint. A page may replace its style sheets while
/// loading, so DOMContentLoaded adds a style element if this one is gone.
const EARLY_CSS: &str = r#"((url, css) => {
    if (location.href !== url) return false;
    const key = Symbol.for('norr.css');
    if (document[key]) return false;
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(css);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    Object.defineProperty(document, key, {value: sheet});
    return true;
})"#;
const LATE_CSS: &str = r#"((url, css) => {
    if (location.href !== url) return;
    const sheet = document[Symbol.for('norr.css')];
    if (sheet instanceof CSSStyleSheet) {
        if (!document.adoptedStyleSheets.includes(sheet))
            document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
        return;
    }
    if (!css) return;
    const style = document.createElement('style');
    style.textContent = css;
    (document.head || document.documentElement).appendChild(style);
})"#;

/// A new window requested by a page. The answer is given when the tab exists,
/// so the page and its popup can talk to each other. Many logins need that.
pub struct Opener {
    pub url: String,
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Opener {
    fn accept(&self, web: &ICoreWebView2) -> bool {
        unsafe { self.args.SetNewWindow(web).is_ok() && self.args.SetHandled(true).is_ok() }
    }
}

impl Drop for Opener {
    fn drop(&mut self) {
        let _ = unsafe { self.deferral.Complete() };
    }
}

fn local_resource(uri: &str, private: bool) -> Option<(&'static str, &'static [u8])> {
    if uri == HOME {
        let html = if private {
            PRIVATE_START.as_str()
        } else {
            START_PAGE.as_str()
        };
        return Some(("text/html", crate::i18n::internal(html, private, true)));
    }
    if !private && navigation::page_name(uri).is_some() {
        return Some((
            "text/html",
            crate::i18n::internal(&crate::pages::HTML, false, false),
        ));
    }
    #[cfg(test)]
    if let Some((mime, body)) = crate::smoke::video_fixture(uri) {
        return Some((mime, body.as_bytes()));
    }
    None
}

pub(super) fn string(get: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    let mut raw = PWSTR::null();
    get(&mut raw)?;
    let owned = CoTaskMemPWSTR::from(raw);
    Ok(string_from_pcwstr(owned.as_ref().as_pcwstr()))
}

pub type Environment = ICoreWebView2Environment;

pub fn start(profile: &std::path::Path, pending: Option<crate::BootstrapBind>) -> Result<()> {
    let target = app().map(|a| Rc::downgrade(&a)).unwrap_or_default();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env| {
            let Some(a) = target.upgrade().filter(|a| !a.closing.get()) else {
                return Ok(());
            };
            let _scope = crate::enter_app(&a);
            if let (Ok(()), Some(env)) = (hr, env) {
                let _ = a.environment.set(env);
                for tab in a.tab_list() {
                    tab.connect();
                }
            } else {
                a.post(Command::Error(
                    "Kunde inte starta WebView2. Kontrollera installationen och profilmappen.",
                ));
            }
            Ok(())
        }));
    unsafe {
        // With no environment yet, bind to the existing environment request
        // rather than starting a second one. The receiver consumes one AddRef.
        if let Some(bind) = pending
            && bind(handler.clone().into_raw())
        {
            return Ok(());
        }
        let folder = HSTRING::from(profile.join("WebView2").as_os_str());
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, None, &handler)
    }
}

/// Parsed once for all requests from a page. An exception can change while a
/// page is open, so only cache the host, never the protection decision.
#[derive(Default)]
struct RequestSource {
    parsed: OnceCell<Option<adblock::url_parser::RequestUrl>>,
    host: OnceCell<Option<String>>,
}

impl RequestSource {
    fn parsed(&self, page: &str) -> Option<&adblock::url_parser::RequestUrl> {
        self.parsed
            .get_or_init(|| adblock::url_parser::parse_url(page))
            .as_ref()
    }

    fn protected(&self, page: &str, settings: &navigation::Settings) -> bool {
        settings.exceptions.is_empty()
            || settings.protected_host(self.host.get_or_init(|| navigation::host(page)).as_ref())
    }
}

pub struct Tab {
    owner: RefCell<std::rc::Weak<crate::App>>,
    // A controller's profile cannot change during its lifetime.
    pub private: bool,
    pub title: RefCell<String>,
    pub inspector: crate::inspector::Inspector,
    pub favicon: crate::favicon::TabIcon,
    pub url: RefCell<String>,
    // Track provisional top-level URL from NavigationStarting, including redirects.
    page: RefCell<String>,
    request_source: RefCell<RequestSource>,
    cosmetics: RefCell<Option<crate::blocker::Cosmetics>>,
    source: source::State,
    media: media::Media,
    navigation: Cell<u64>,
    /// The browser-owned document that completed the trusted ready handshake.
    pub(crate) ready_document: Cell<Option<u64>>,
    middle_link: Cell<Option<(Instant, String)>>,
    pub blocked: Cell<u32>,
    pub loading: Cell<bool>,
    pub back: Cell<bool>,
    pub forward: Cell<bool>,
    pub sleeping: Cell<bool>,
    pub audio: Cell<bool>,
    pub muted: Cell<bool>,
    pub pinned: Cell<bool>,
    /// Not loaded yet. Restored and unloaded tabs start when first shown.
    pub lazy: Cell<bool>,
    pub opener: RefCell<Option<Opener>>,
    /// The local file that the user chose to open in this tab.
    file: RefCell<String>,
    hidden: Cell<Option<Instant>>,
    pending_sleep: Cell<bool>,
    checking_sleep: Cell<bool>,
    sleep_veto: Cell<bool>,
    reloadable: Cell<bool>,
    background_memory: Cell<bool>,
    video: youtube::Registration,
    controller: OnceCell<ICoreWebView2Controller>,
    bounds: Cell<Option<RECT>>,
    web: OnceCell<ICoreWebView2>,
}
impl Tab {
    pub(super) fn owner(&self) -> Option<Rc<crate::App>> {
        self.owner.borrow().upgrade().filter(|a| !a.closing.get())
    }
    // Move the existing controller. Lazy tabs have no document to transfer.
    // If initialization is in flight, leave it safely in the original window.
    pub(super) fn reparent(&self, dest: &Rc<crate::App>) -> Result<()> {
        if let Some(controller) = self.controller.get() {
            unsafe {
                controller.SetParentWindow(dest.hwnd)?;
            }
        } else if !self.lazy.get() {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        self.owner.replace(Rc::downgrade(dest));
        self.bounds.set(None);
        Ok(())
    }
    pub fn page(&self) -> Option<&ICoreWebView2> {
        self.web.get()
    }

    pub fn actual_url(&self) -> Option<String> {
        let web = self.page()?;
        self.source
            .actual(string(|p| unsafe { web.Source(p) }).ok()?)
    }

    pub fn document(&self) -> u64 {
        self.navigation.get()
    }

    pub fn zoom(&self) -> i32 {
        let mut factor = 1.;
        if let Some(c) = self.controller.get() {
            let _ = unsafe { c.ZoomFactor(&mut factor) };
        }
        (factor * 100.).round() as i32
    }
    #[cfg(test)]
    pub fn engine(&self) -> &ICoreWebView2 {
        self.web.get().unwrap()
    }

    #[cfg(test)]
    pub fn simulate_idle(&self) {
        self.hidden.set(Some(Instant::now() - IDLE));
    }

    pub fn new(url: String, private: bool) -> Rc<Self> {
        let title = label(&url);
        Self::create(url, title, private, false, false)
    }

    /// Do not parse the request host or duplicate the provisional URL until
    /// selection. Restores also reuse titles instead of generating new labels.
    pub fn dormant(url: String, title: String, private: bool, pinned: bool) -> Rc<Self> {
        let title = if title.is_empty() { label(&url) } else { title };
        Self::create(url, title, private, pinned, true)
    }

    fn create(url: String, title: String, private: bool, pinned: bool, lazy: bool) -> Rc<Self> {
        Rc::new(Self {
            owner: RefCell::default(),
            private,
            title: RefCell::new(title),
            inspector: Default::default(),
            favicon: Default::default(),
            page: RefCell::new(if lazy { String::new() } else { url.clone() }),
            request_source: Default::default(),
            cosmetics: RefCell::default(),
            source: source::State::new(&url),
            media: Default::default(),
            url: RefCell::new(url),
            blocked: Cell::new(0),
            navigation: Cell::new(0),
            ready_document: Cell::default(),
            middle_link: Cell::default(),
            loading: Cell::new(!lazy),
            back: Cell::new(false),
            forward: Cell::new(false),
            sleeping: Cell::new(lazy),
            audio: Cell::new(false),
            muted: Cell::new(false),
            pinned: Cell::new(pinned),
            lazy: Cell::new(lazy),
            opener: RefCell::default(),
            file: RefCell::default(),
            hidden: Cell::new(None),
            pending_sleep: Cell::new(false),
            checking_sleep: Cell::default(),
            sleep_veto: Cell::default(),
            reloadable: Cell::default(),
            background_memory: Cell::new(false),
            video: youtube::Registration::default(),
            controller: OnceCell::new(),
            bounds: Cell::default(),
            web: OnceCell::new(),
        })
    }
    /// One of Norr's own pages, such as the settings.
    pub fn own_page(&self) -> bool {
        navigation::page_name(&self.page.borrow()).is_some()
    }

    pub fn mute(&self, on: bool) {
        self.muted.set(on);
        if let Some(web) = self.page().and_then(|w| w.cast::<ICoreWebView2_8>().ok()) {
            let _ = unsafe { web.SetIsMuted(on) };
        }
    }

    /// Load a restored or unloaded tab when the user switches to it.
    pub fn awaken(self: &Rc<Self>) {
        if self.lazy.replace(false) {
            self.page.replace(self.url.borrow().clone());
            self.sleeping.set(false);
            self.loading.set(true);
            self.connect();
        }
    }

    pub fn ready_for_sleep(&self, after: Duration) -> bool {
        !self.lazy.get()
            && !self.loading.get()
            && !self.pending_sleep.get()
            && !self.checking_sleep.get()
            && !self.sleep_veto.get()
            && self.hidden.get().is_some_and(|t| t.elapsed() >= after)
            && !self.audio.get()
            && !self.media.active()
    }

    /// Unloading is only safe for a suspended GET page that can be reloaded.
    pub fn can_discard(&self, after: Duration) -> bool {
        self.sleeping.get()
            && self.ready_for_sleep(after)
            && !self.private
            && self.reloadable.get()
            && !self.source.blocked()
            && !self.url.borrow().starts_with(HOME)
            && navigation::web_url(&self.url.borrow()).is_some()
    }

    /// Chromium may resume a page independently, e.g. for navigation. Never
    /// retire the controller solely on the strength of an earlier callback.
    pub fn confirmed_suspended(&self) -> bool {
        let mut suspended = BOOL::default();
        self.page()
            .and_then(|w| w.cast::<ICoreWebView2_3>().ok())
            .is_some_and(|s| {
                unsafe { s.IsSuspended(&mut suspended) }.is_ok() && suspended.as_bool()
            })
    }

    fn allowed(&self, url: &str) -> bool {
        is_web(url)
            || url.starts_with("file:///")
                && url.split('#').next() == self.file.borrow().split('#').next()
    }

    pub fn connect(self: &Rc<Self>) {
        if self.lazy.get() || self.controller.get().is_some() {
            return;
        }
        let Some(a) = app() else { return };
        self.owner.replace(Rc::downgrade(&a));
        let Some(env) = a.environment.get() else {
            return;
        };
        let weak = Rc::downgrade(self);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |hr, c| {
                let Some((a, t)) = weak.upgrade().and_then(|t| t.owner().map(|a| (a, t))) else {
                    if let Some(c) = c {
                        let _ = unsafe { c.Close() };
                    }
                    return Ok(());
                };
                let _scope = crate::enter_app(&a);
                let result =
                    hr.and_then(|_| t.attach(c.ok_or(windows::Win32::Foundation::E_POINTER)?));
                if result.is_err() && t.private {
                    a.post(Command::PrivateFailed(weak));
                } else if result.is_err() {
                    a.post(Command::Error("Kunde inte öppna fliken. Uppdatera Microsoft Edge WebView2 Runtime och starta om Norr."));
                }
                Ok(())
            },
        ));
        // Never reuse an ordinary controller to serve a private tab.
        if let Some(bind) = a.first_controller.take()
            && !self.private
            && unsafe { bind(handler.clone().into_raw()) }
        {
            return;
        }
        if self.private {
            let result = env
                .cast::<ICoreWebView2Environment10>()
                .and_then(|env| unsafe {
                    let options = env.CreateCoreWebView2ControllerOptions()?;
                    options.SetProfileName(w!("NorrPrivate"))?;
                    options.SetIsInPrivateModeEnabled(true)?;
                    env.CreateCoreWebView2ControllerWithOptions(a.hwnd, &options, &handler)
                });
            if result.is_err() {
                a.post(Command::PrivateFailed(Rc::downgrade(self)));
            }
        } else if unsafe { env.CreateCoreWebView2Controller(a.hwnd, &handler) }.is_err() {
            a.post(Command::Error(
                "Det gick inte att skapa ett webbläsarfönster.",
            ));
        }
    }

    fn attach(self: &Rc<Self>, controller: ICoreWebView2Controller) -> Result<()> {
        let Some(a) = app() else { return Ok(()) };
        // Releasing the controller (Close) removes all its event handlers.
        let _ = self.controller.set(controller.clone());
        let mut token = 0;
        macro_rules! hook {
            ($obj:expr, $method:ident, $handler:ident, |$app:ident,$tab:ident,$src:ident,$args:ident| $body:block) => {{
                let weak = Rc::downgrade(self);
                $obj.$method(
                    &$handler::create(Box::new(move |source, args| {
                        if let (Some($tab), Some($src), Some($args)) =
                            (weak.upgrade(), source, args)
                            && let Some($app) = $tab.owner()
                        {
                            let _scope = crate::enter_app(&$app);
                            $body
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
            }};
        }
        // Some notification events intentionally pass a null IUnknown as args.
        macro_rules! notify {
            ($obj:expr,$method:ident,$handler:ident,|$app:ident,$tab:ident,$src:ident| $body:block) => {{
                let weak = Rc::downgrade(self);
                $obj.$method(
                    &$handler::create(Box::new(move |source, _| {
                        if let (Some($tab), Some($src)) = (weak.upgrade(), source)
                            && let Some($app) = $tab.owner()
                        {
                            let _scope = crate::enter_app(&$app);
                            $body
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
            }};
        }
        unsafe {
            let web = controller.CoreWebView2()?;
            if self.private {
                // Never send the destination to a controller that failed to start InPrivate.
                let mut enabled = BOOL::default();
                web.cast::<ICoreWebView2_13>()?
                    .Profile()?
                    .IsInPrivateModeEnabled(&mut enabled)?;
                if !enabled.as_bool() {
                    return Err(windows::Win32::Foundation::E_FAIL.into());
                }
            }
            let _ = self.web.set(web.clone());
            self.watch_favicon(&web);
            self.watch_media(&web);
            a.apply_profile(&web);
            let zoom = a.settings.borrow().default_zoom;
            if zoom != 100 {
                let _ = controller.SetZoomFactor(f64::from(zoom) / 100.);
            }
            if self.muted.get() {
                self.mute(true);
            }
            notify!(
                web,
                add_WindowCloseRequested,
                WindowCloseRequestedEventHandler,
                |a, t, _src| {
                    a.post(Command::CloseTab(Rc::downgrade(&t)));
                }
            );
            notify!(
                web,
                add_ContainsFullScreenElementChanged,
                ContainsFullScreenElementChangedEventHandler,
                |a, t, src| {
                    let mut on = BOOL::default();
                    src.ContainsFullScreenElement(&mut on)?;
                    if a.is_current(&t) {
                        a.post(Command::Fullscreen(on.as_bool()));
                    }
                }
            );
            hook!(
                web,
                add_ProcessFailed,
                ProcessFailedEventHandler,
                |a, _t, _src, args| {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    // Chromium recovers from everything except its main process.
                    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                        a.save_session();
                        a.post(Command::Error(
                            "Webbmotorn avslutades oväntat. Starta Norr igen för att fortsätta.",
                        ));
                    }
                }
            );
            hook!(
                web,
                add_PermissionRequested,
                PermissionRequestedEventHandler,
                |a, t, _src, args| {
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    let blocked = navigation::PERMISSIONS.iter().any(|(name, id)| {
                        *id == kind.0
                            && a.settings
                                .borrow()
                                .blocked_permissions
                                .iter()
                                .any(|b| b == name)
                    });
                    if blocked {
                        // Follow the setting. Don't store a refusal per website.
                        if let Ok(args) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()
                        {
                            args.SetSavesInProfile(false)?;
                        }
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    } else if matches!(
                        kind,
                        COREWEBVIEW2_PERMISSION_KIND_CAMERA
                            | COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                    ) {
                        t.main_media_message("retain");
                    }
                }
            );
            if let Ok(web) = web.cast::<ICoreWebView2_4>() {
                hook!(
                    web,
                    add_DownloadStarting,
                    DownloadStartingEventHandler,
                    |a, t, _src, args| {
                        return a.download_starting(&args, t.private);
                    }
                );
            }
            hook!(
                web,
                add_ContentLoading,
                ContentLoadingEventHandler,
                |a, t, src, args| {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if id != t.navigation.get() {
                        return Ok(());
                    }
                    // The initial navigation may overlap script registration.
                    // Install the document observers on the first page too.
                    t.sleep_veto.set(false);
                    if t.video.early_navigation.replace(false) {
                        let _ = src.ExecuteScript(&*DOCUMENT_EVENTS, None);
                    }
                    let page = t.page.borrow().clone();
                    if page.starts_with(HOME)
                        || !is_web(&page)
                        || t.source.blocked()
                        || !a.shield(t.private).borrow().protected(&page)
                    {
                        return Ok(());
                    }
                    let (js, installed) = {
                        let mut cache = t.cosmetics.borrow_mut();
                        let rules = a.blocker.borrow().cosmetics(&page, &mut cache);
                        if rules.css.is_empty() {
                            return Ok(());
                        }
                        let css = serde_json::to_string(&rules.css).unwrap_or_default();
                        let url = serde_json::to_string(&page).unwrap_or_default();
                        (
                            HSTRING::from(format!("{EARLY_CSS}({url}, {css})")),
                            rules.installed.clone(),
                        )
                    };
                    let done = ExecuteScriptCompletedHandler::create(Box::new(move |hr, value| {
                        if hr.is_ok() && value == "true" {
                            installed.set(Some(id));
                        }
                        Ok(())
                    }));
                    src.ExecuteScript(&js, &done)?;
                }
            );
            if let Ok(c) = controller.cast::<ICoreWebView2Controller2>() {
                let _ = c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: if crate::i18n::light() { 241 } else { 23 },
                    G: if crate::i18n::light() { 239 } else { 24 },
                    B: if crate::i18n::light() { 249 } else { 33 },
                });
            }
            let settings = web.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            // Let WebView2 handle Granska so it selects the exact clicked node.
            if let Ok(menu) = web.cast::<ICoreWebView2_11>() {
                hook!(
                    menu,
                    add_ContextMenuRequested,
                    ContextMenuRequestedEventHandler,
                    |a, t, _src, _args| {
                        if a.is_current(&t) {
                            a.inspector.expect(&t);
                        }
                    }
                );
            }
            if let Ok(s) = settings.cast::<ICoreWebView2Settings4>() {
                s.SetIsPasswordAutosaveEnabled(false)?;
                s.SetIsGeneralAutofillEnabled(false)?;
            }
            notify!(
                controller,
                add_GotFocus,
                FocusChangedEventHandler,
                |a, t, _src| {
                    if a.is_current(&t) {
                        a.hide_popup();
                        a.panel_focus_lost();
                    }
                }
            );
            let _ = web.AddScriptToExecuteOnDocumentCreated(&*DOCUMENT_EVENTS, None);
            // Web pages never share the privileged panel message handler.
            hook!(
                web,
                add_WebMessageReceived,
                WebMessageReceivedEventHandler,
                |a, t, src, args| {
                    if t.own_page() {
                        let from = string(|p| args.Source(p))?;
                        let top = string(|p| src.Source(p))?;
                        if navigation::page_name(&from).is_some()
                            && navigation::page_name(&top).is_some()
                        {
                            let data =
                                zeroize::Zeroizing::new(string(|p| args.WebMessageAsJson(p))?);
                            a.post(Command::Page(Rc::downgrade(&t), t.document(), data));
                        }
                        return Ok(());
                    }
                    let Ok(raw) = string(|p| args.TryGetWebMessageAsString(p)) else {
                        // Only accept structured preferences from the actual
                        // built-in document. Search input always remains plain text.
                        if !t.private
                            && !t.source.blocked()
                            && *t.url.borrow() == HOME
                            && string(|p| args.Source(p))? == HOME
                            && string(|p| src.Source(p))? == HOME
                        {
                            let data =
                                zeroize::Zeroizing::new(string(|p| args.WebMessageAsJson(p))?);
                            a.post(Command::Page(Rc::downgrade(&t), t.document(), data));
                        }
                        return Ok(());
                    };
                    if let Some(names) = raw.strip_prefix("norr:names:") {
                        t.hide_ads(&a, &src, names);
                        return Ok(());
                    }
                    if let Some(status) = raw.strip_prefix("norr:media:") {
                        t.main_media_message(status);
                        return Ok(());
                    }
                    if !a.is_current(&t) || t.source.blocked() {
                        return Ok(());
                    }
                    let source = string(|p| args.Source(p))?;
                    if let Some(href) = raw.strip_prefix("norr:middle:") {
                        if href.len() <= 16_384 && is_web(href) {
                            t.middle_link.set(Some((Instant::now(), href.to_owned())));
                        }
                    } else if source == HOME && string(|p| src.Source(p))? == HOME {
                        if raw.len() <= 16_384
                            && let Some(url) = a.settings.borrow().resolve(&raw)
                        {
                            a.post(Command::Navigate(Rc::downgrade(&t), url));
                        }
                    } else if a.panel.running() {
                        a.script_reply(&t, &source, &raw);
                    }
                }
            );
            hook!(
                web,
                add_NavigationStarting,
                NavigationStartingEventHandler,
                |a, t, _src, args| {
                    let Ok(url) = string(|p| args.Uri(p)) else {
                        args.SetCancel(true)?;
                        return Ok(());
                    };
                    if !t.allowed(&url) {
                        args.SetCancel(true)?;
                        return Ok(());
                    }
                    // This also catches in-page links, redirects and back/forward.
                    // Cancel before changing the normal tab's provisional address.
                    if !t.private && a.requires_private(&url) {
                        args.SetCancel(true)?;
                        let focus = if a.is_current(&t) {
                            TabFocus::Foreground
                        } else {
                            TabFocus::Background
                        };
                        let mut redirect = BOOL::default();
                        let source = t.source.blocked()
                            && (t.document() == 0
                                || args.IsRedirected(&mut redirect).is_ok() && redirect.as_bool());
                        let target = if source {
                            format!("view-source:{url}")
                        } else {
                            url
                        };
                        a.post(Command::Open(target, focus, true));
                        return Ok(());
                    }
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if t.navigation.replace(id) != id {
                        if t.sleeping.get() || t.pending_sleep.get() {
                            t.wake();
                        }
                        t.reloadable.set(false);
                        t.middle_link.take();
                        if a.is_current(&t) {
                            a.panel_navigation();
                        }
                        t.blocked.set(0);
                    }
                    t.loading.set(true);
                    t.favicon.clear();
                    t.set_page(&url);
                    let url = t.source.starting(url, &args);
                    if *t.url.borrow() != url {
                        t.title.replace(label(&url));
                    }
                    t.url.replace(url);
                    if a.is_current(&t) {
                        a.sync(false);
                    } else {
                        a.redraw_page();
                    }
                }
            );
            hook!(
                web,
                add_SourceChanged,
                SourceChangedEventHandler,
                |a, t, src, args| {
                    // A client-side route (pushState) can change the address
                    // without starting or completing a new document.
                    let mut new_document = BOOL::default();
                    let previous = (!t.private
                        && !t.loading.get()
                        && args.IsNewDocument(&mut new_document).is_ok()
                        && !new_document.as_bool())
                    .then(|| t.page.borrow().clone());
                    let changed = t.update_source(&src);
                    if previous.is_some_and(|url| {
                        url.split('#').next() != t.page.borrow().split('#').next()
                    }) {
                        a.record_visit(&t);
                    }
                    if changed && a.is_current(&t) {
                        a.sync(false);
                    }
                }
            );
            notify!(
                web,
                add_HistoryChanged,
                HistoryChangedEventHandler,
                |a, t, src| {
                    let (mut back, mut forward) = (BOOL::default(), BOOL::default());
                    src.CanGoBack(&mut back)?;
                    src.CanGoForward(&mut forward)?;
                    let old = (
                        t.back.replace(back.as_bool()),
                        t.forward.replace(forward.as_bool()),
                    );
                    if a.is_current(&t) && old != (back.as_bool(), forward.as_bool()) {
                        a.redraw_page();
                    }
                }
            );
            notify!(
                web,
                add_DocumentTitleChanged,
                DocumentTitleChangedEventHandler,
                |a, t, src| {
                    if t.source.blocked() {
                        return Ok(());
                    }
                    let title = string(|p| src.DocumentTitle(p))?;
                    let clean: String = title
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(200)
                        .collect();
                    let title = if clean.trim().is_empty() {
                        label(&t.url.borrow())
                    } else {
                        clean
                    };
                    if *t.title.borrow() == title {
                        return Ok(());
                    }
                    t.title.replace(title);
                    if a.is_current(&t) {
                        a.title();
                    }
                    a.redraw_page();
                }
            );
            hook!(
                web,
                add_NavigationCompleted,
                NavigationCompletedEventHandler,
                |a, t, src, args| {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if id == t.navigation.get() {
                        t.loading.set(false);
                        t.update_source(&src);
                        t.source_loaded();
                        let mut success = BOOL::default();
                        if args.IsSuccess(&mut success).is_ok() && success.as_bool() {
                            a.record_visit(&t);
                        } else {
                            t.reloadable.set(false);
                        }
                        // WebView2 can reuse a cached icon without a change event.
                        if t.favicon.missing() {
                            t.request_favicon();
                        }
                        if a.is_current(&t) {
                            a.panel_loaded();
                            a.sync(false);
                        } else {
                            // A tab opened in the background was still loading
                            // when first hidden. Trim it once it is ready.
                            t.trim_hidden();
                        }
                    }
                }
            );
            hook!(
                web,
                add_NewWindowRequested,
                NewWindowRequestedEventHandler,
                |a, t, _src, args| {
                    let mut user = BOOL::default();
                    args.IsUserInitiated(&mut user)?;
                    if !user.as_bool() {
                        args.SetHandled(true)?;
                    }
                    let uri = string(|p| args.Uri(p))?;
                    if user.as_bool() && is_web(&uri) {
                        let middle = t.middle_link.take().is_some_and(|(when, href)| {
                            href == uri && when.elapsed() < Duration::from_secs(1)
                        });
                        let focus = if middle {
                            TabFocus::Background
                        } else {
                            TabFocus::Foreground
                        };
                        if !t.private && a.requires_private(&uri)
                            || navigation::page_name(&uri).is_some()
                            || uri.starts_with(HOME)
                        {
                            args.SetHandled(true)?;
                            a.post(Command::Open(uri, focus, t.private));
                        } else {
                            let opener = Opener {
                                url: uri,
                                deferral: args.GetDeferral()?,
                                args: args.clone(),
                            };
                            a.post(Command::Window(opener, focus, t.private));
                        }
                    } else {
                        args.SetHandled(true)?;
                    }
                }
            );
            hook!(
                controller,
                add_AcceleratorKeyPressed,
                AcceleratorKeyPressedEventHandler,
                |a, t, _src, args| {
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    let mut key = 0;
                    args.KeyEventKind(&mut kind)?;
                    args.VirtualKey(&mut key)?;
                    if matches!(
                        kind,
                        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                            | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                    ) && a.is_current(&t)
                        && let Some(action) = shortcut(key as u16, a.active.get())
                    {
                        args.SetHandled(true)?;
                        a.post(Command::Act(action));
                    }
                }
            );
            if let Ok(audio) = web.cast::<ICoreWebView2_8>() {
                notify!(
                    audio,
                    add_IsDocumentPlayingAudioChanged,
                    IsDocumentPlayingAudioChangedEventHandler,
                    |a, t, src| {
                        let mut playing = BOOL::default();
                        src.cast::<ICoreWebView2_8>()?
                            .IsDocumentPlayingAudio(&mut playing)?;
                        t.audio.set(playing.as_bool());
                        if playing.as_bool() {
                            t.wake();
                        } else {
                            t.trim_hidden();
                        }
                        a.redraw();
                    }
                );
            }
            hook!(
                web,
                add_WebResourceRequested,
                WebResourceRequestedEventHandler,
                |a, t, _src, args| {
                    let uri = string(|p| args.Request()?.Uri(p))?;
                    let Some(env) = a.environment.get() else {
                        return Ok(());
                    };
                    let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                    args.ResourceContext(&mut kind)?;
                    // A GET may be issued while NavigationStarting is being handled.
                    // Keep matching document requests out of the regular profile.
                    if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                        && !t.private
                        && a.requires_private(&uri)
                    {
                        let response = env.CreateWebResourceResponse(
                            None,
                            403,
                            w!("Private browsing required"),
                            w!("Cache-Control: no-store\r\nContent-Length: 0"),
                        )?;
                        args.SetResponse(&response)?;
                        return Ok(());
                    }
                    if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                        if uri.split('#').next() == t.page.borrow().split('#').next() {
                            let method = string(|p| args.Request()?.Method(p));
                            t.reloadable.set(method.is_ok_and(|value| value == "GET"));
                        }
                        t.video.wait_if_needed(&uri, &args)?;
                    }
                    if let Some((mime, body)) = local_resource(&uri, t.private) {
                        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
                        stream
                            .Write(body.as_ptr().cast(), body.len() as u32, None)
                            .ok()?;
                        stream.Seek(0, STREAM_SEEK_SET, None)?;
                        let headers = HSTRING::from(format!(
                            "Content-Type: {mime}; charset=utf-8\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nX-Content-Type-Options: nosniff"
                        ));
                        let response =
                            env.CreateWebResourceResponse(&stream, 200, w!("OK"), &headers)?;
                        args.SetResponse(&response)?;
                        return Ok(());
                    }
                    let should_block = {
                        let page = t.page.borrow();
                        // A top-level navigation isn't an iframe, even if its URL matches a filter.
                        if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                            && page.split('#').next() == uri.split('#').next()
                        {
                            false
                        } else {
                            let source = t.request_source.borrow();
                            source.protected(&page, &a.shield(t.private).borrow())
                                && a.blocker.borrow().blocks_resource(
                                    &uri,
                                    source.parsed(&page),
                                    resource_type(kind),
                                )
                        }
                    };
                    if should_block {
                        let response = env.CreateWebResourceResponse(
                            None,
                            403,
                            w!("Blocked by Norr"),
                            w!("Cache-Control: no-store\r\nContent-Length: 0"),
                        )?;
                        args.SetResponse(&response)?;
                        t.blocked.set(t.blocked.get().saturating_add(1));
                        if !t.private {
                            let mut settings = a.settings.borrow_mut();
                            settings.blocked = settings.blocked.saturating_add(1);
                            a.dirty.set(true);
                        }
                        if a.is_current(&t) {
                            a.redraw_page();
                        }
                    }
                }
            );
            if let Ok(ext) = web.cast::<ICoreWebView2_22>() {
                ext.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?;
            } else {
                web.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            }
            let ext = web.cast::<ICoreWebView2_2>()?;
            hook!(
                ext,
                add_DOMContentLoaded,
                DOMContentLoadedEventHandler,
                |a, t, src, args| {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    let page = string(|p| src.Source(p))?;
                    if id != t.navigation.get()
                        || page.starts_with(HOME)
                        || !is_web(&page)
                        || t.source.blocked()
                    {
                        return Ok(());
                    }
                    // Consent is a separate preference, even on sites with filtering paused.
                    if a.settings.borrow().auto_accept_cookies
                        && a.is_current(&t)
                        && !a.minimized.get()
                    {
                        t.cookie_consent(true);
                    }
                    if a.shield(t.private).borrow().protected(&page) {
                        let mut cache = t.cosmetics.borrow_mut();
                        let rules = a.blocker.borrow().cosmetics(&page, &mut cache);
                        if rules.css.is_empty() && !rules.scan_names() {
                            return Ok(());
                        }
                        let url = serde_json::to_string(&page).unwrap_or_default();
                        let mut js = String::new();
                        if rules.installed.get() == Some(id) {
                            js = format!("{LATE_CSS}({url});");
                        } else if !rules.css.is_empty() {
                            let css = serde_json::to_string(&rules.css).unwrap_or_default();
                            js = format!("{LATE_CSS}({url}, {css});");
                        }
                        if rules.scan_names() {
                            js.push_str(&format!("({AD_SCAN})({url})"));
                        }
                        drop(cache);
                        src.ExecuteScript(&HSTRING::from(js), None)?;
                    }
                }
            );
            // Apply the final visibility once, before the first navigation.
            self.set_visible(a.is_current(self) && !a.minimized.get(), a.bounds())?;
            // The parent may have moved to another monitor while this
            // controller was in flight, before WM_MOVE could reach the tab.
            self.moved();
            self.start_navigation();
        }
        Ok(())
    }
    fn set_page(&self, url: &str) {
        if *self.page.borrow() != url {
            self.page.replace(url.to_owned());
            self.request_source.take();
            self.cosmetics.take();
        }
    }

    /// Return whether the address bar needs updating. NavigationStarting
    /// usually already supplied this URL, except for routes such as pushState.
    fn update_source(&self, web: &ICoreWebView2) -> bool {
        if let Ok(url) = string(|p| unsafe { web.Source(p) })
            && self.allowed(&url)
        {
            self.set_page(&url);
            let display = self.source.display(url);
            if *self.url.borrow() != display {
                self.url.replace(display);
                return true;
            }
        }
        false
    }
    pub fn go(&self, url: String) {
        if url.starts_with("file:///") {
            // Only typed and dropped files get here, never links on a page.
            self.file.replace(url.clone());
        } else if !(is_web(&url) || self.document() == 0 && source::valid(&url)) {
            return;
        }
        if self.url.borrow().split('#').next() != url.split('#').next() {
            self.favicon.clear();
        }
        self.url.replace(url.clone());
        if self.video.started.get()
            && let Some(web) = self.web.get()
        {
            let _ = unsafe { web.Navigate(&HSTRING::from(url)) };
        }
    }
    pub fn focus(&self) {
        if let Some(c) = self.controller.get() {
            let _ = unsafe { c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }
    pub fn resized(&self, bounds: RECT) {
        self.inspector.place();
        if self.bounds.get() != Some(bounds)
            && let Some(c) = self.controller.get()
            && unsafe { c.SetBounds(bounds) }.is_ok()
        {
            self.bounds.set(Some(bounds));
        }
    }
    pub fn moved(&self) {
        if let Some(c) = self.controller.get() {
            let _ = unsafe { c.NotifyParentWindowPositionChanged() };
        }
    }
    /// Only the visible tab can start a scan. Stop its pending retries when
    /// leaving the tab or when the user turns the setting off.
    pub fn cookie_consent(&self, enabled: bool) {
        let Some(web) = self.web.get() else { return };
        let Ok(page) = string(|p| unsafe { web.Source(p) }) else {
            return;
        };
        if page == HOME || !is_web(&page) || self.source.blocked() {
            return;
        }
        let script = if enabled {
            let url = serde_json::to_string(&page).unwrap();
            HSTRING::from(format!("({COOKIE_SCRIPT})({url})"))
        } else {
            HSTRING::from("window.dispatchEvent(new Event('norr:stop-cookie-scan'))")
        };
        let _ = unsafe { web.ExecuteScript(&script, None) };
    }

    pub fn show(&self, visible: bool, bounds: RECT) {
        let _ = self.set_visible(visible, bounds);
    }

    fn set_visible(&self, visible: bool, bounds: RECT) -> Result<()> {
        if visible {
            self.hidden.set(None);
            self.sleep_veto.set(false);
            self.wake();
        } else if self.hidden.get().is_none() {
            self.hidden.set(Some(Instant::now()));
            self.inspector.hide();
        }
        if let Some(c) = self.controller.get() {
            if visible {
                self.resized(bounds);
            }
            unsafe { c.SetIsVisible(visible)? };
            if !visible {
                self.trim_hidden();
            }
            if self
                .owner()
                .is_some_and(|a| a.settings.borrow().auto_accept_cookies)
            {
                self.cookie_consent(visible);
            }
        }
        Ok(())
    }

    // The memory hint is reversible, unlike closing a controller. Apply it
    // even before the sleep deadline, but only to quiet, fully loaded tabs.
    fn trim_hidden(&self) {
        if self.hidden.get().is_some()
            && !self.background_memory.get()
            && self.ready_for_sleep(Duration::ZERO)
            && self.owner().is_some_and(|a| a.settings.borrow().sleep_tabs)
            && let Some(w) = self.web.get()
            && let Ok(m) = w.cast::<ICoreWebView2_19>()
            && unsafe { m.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW) }
                .is_ok()
        {
            self.background_memory.set(true);
        }
    }

    #[cfg(test)]
    pub(crate) fn assert_memory_target(&self, expected: COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL) {
        let w = self.web.get().expect("connected tab");
        if let Ok(m) = w.cast::<ICoreWebView2_19>() {
            let mut actual = COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL::default();
            unsafe {
                m.MemoryUsageTargetLevel(&mut actual).unwrap();
            }
            assert_eq!(actual.0, expected.0);
        }
    }

    pub fn wake(&self) {
        if self.lazy.get() {
            return;
        }
        let resume = self.sleeping.get() || self.pending_sleep.get();
        if !resume && !self.background_memory.get() {
            return;
        }
        if let Some(w) = self.web.get() {
            unsafe {
                if let Ok(m) = w.cast::<ICoreWebView2_19>() {
                    // If the runtime is temporarily busy, retry on the next wake.
                    self.background_memory.set(
                        m.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL)
                            .is_err(),
                    );
                }
                if resume && let Ok(s) = w.cast::<ICoreWebView2_3>() {
                    let _ = s.Resume();
                }
            }
        }
        self.sleeping.set(false);
    }
    pub fn maybe_sleep(self: &Rc<Self>, idle: Duration) {
        if self.sleeping.get() || !self.ready_for_sleep(idle) {
            return;
        }
        if self.url.borrow().starts_with(HOME) || self.source.blocked() {
            // These have no external content and are never unloaded.
            self.suspend(idle);
        } else {
            self.check_activity(idle);
        }
    }

    fn suspend(self: &Rc<Self>, idle: Duration) {
        if !self.ready_for_sleep(idle)
            || self.sleeping.get()
            || !self
                .owner()
                .is_some_and(|a| !a.is_current(self) && a.settings.borrow().sleep_tabs)
        {
            return;
        }
        let Some(web) = self.web.get() else { return };
        unsafe {
            if let Ok(s) = web.cast::<ICoreWebView2_3>() {
                let weak = Rc::downgrade(self);
                let document = self.document();
                let hidden = self.hidden.get();
                self.pending_sleep.set(true);
                let result = s.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(
                    move |hr, ok| {
                        if let Some(t) = weak.upgrade()
                            && let Some(a) = t.owner()
                        {
                            t.pending_sleep.set(false);
                            if hr.is_ok() && ok {
                                // The tab may have become visible while TrySuspend was pending.
                                t.sleeping.set(true);
                                if !t.ready_for_sleep(idle)
                                    || t.document() != document
                                    || t.hidden.get() != hidden
                                    || a.is_current(&t)
                                    || !a.settings.borrow().sleep_tabs
                                {
                                    t.wake();
                                } else {
                                    t.trim_hidden();
                                }
                                a.redraw_page();
                            } else if t.document() == document && t.hidden.get() == hidden {
                                // Don't probe a renderer that has declined to
                                // suspend again every maintenance tick.
                                t.sleep_veto.set(true);
                            }
                        }
                        Ok(())
                    },
                )));
                if result.is_err() {
                    self.pending_sleep.set(false);
                    self.sleep_veto.set(true);
                }
            } else {
                self.sleep_veto.set(true);
            }
        }
    }
    pub fn action(&self, action: Action) {
        let (Some(w), Some(c)) = (self.web.get(), self.controller.get()) else {
            return;
        };
        unsafe {
            let _ = match action {
                Action::Back if self.back.get() => w.GoBack(),
                Action::Forward if self.forward.get() => w.GoForward(),
                Action::Reload if self.loading.get() => w.Stop(),

                Action::Refresh | Action::Reload => w.Reload(),
                Action::Print => w
                    .cast::<ICoreWebView2_16>()
                    .and_then(|w| w.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER)),
                Action::Find => w.cast::<ICoreWebView2_28>().and_then(|w| {
                    let options = self
                        .owner()
                        .and_then(|a| a.environment.get().cloned())
                        .ok_or(windows::Win32::Foundation::E_POINTER)?
                        .cast::<ICoreWebView2Environment15>()?
                        .CreateFindOptions()?;
                    let done = FindStartCompletedHandler::create(Box::new(|_| Ok(())));
                    w.Find()?.Start(&options, &done)
                }),
                Action::ZoomIn | Action::ZoomOut | Action::ZoomReset => {
                    let mut z = 1.;
                    let _ = c.ZoomFactor(&mut z);
                    let value = match action {
                        Action::ZoomIn => z + 0.1,
                        Action::ZoomOut => z - 0.1,
                        _ => self
                            .owner()
                            .map_or(1., |a| f64::from(a.settings.borrow().default_zoom) / 100.),
                    };
                    c.SetZoomFactor(value.clamp(0.3, 4.0))
                }
                _ => Ok(()),
            };
        }
    }
    /// The page tells which class names it uses, and gets rules only for those.
    /// The worst a page can do with this is to hide parts of itself.
    fn hide_ads(&self, a: &crate::App, web: &ICoreWebView2, names: &str) {
        let Some(page) = self.actual_url().filter(|url| is_web(url)) else {
            return;
        };
        if names.len() > 200_000 || !a.shield(self.private).borrow().protected(&page) {
            return;
        }
        let names: Vec<&str> = names.split(' ').take(4000).collect();
        let css = {
            let mut cache = self.cosmetics.borrow_mut();
            let blocker = a.blocker.borrow();
            blocker.css_for(blocker.cosmetics(&page, &mut cache), &names)
        };
        if !css.is_empty() {
            let css = serde_json::to_string(&css).unwrap_or_default();
            let js = HSTRING::from(format!("window[Symbol.for('norr.hide')]?.({css})"));
            let _ = unsafe { web.ExecuteScript(&js, None) };
        }
    }

    pub fn close(&self) {
        self.owner.take();
        self.opener.take();
        self.inspector.close();
        if let Some(c) = self.controller.get() {
            let _ = unsafe { c.Close() };
        }
        self.video.release_requests();
    }
}
#[cfg(test)]
#[test]
fn discard_requires_a_safe_suspended_regular_page() {
    let url = "https://example.test/";
    for (url, private) in [
        (HOME, false),
        ("https://norr.invalid/historik", false),
        ("file:///file.html", false),
        ("view-source:https://example.test/", false),
        (url, true),
    ] {
        let tab = Tab::new(url.into(), private);
        tab.simulate_idle();
        tab.loading.set(false);
        tab.reloadable.set(true);
        tab.sleeping.set(true);
        assert!(!tab.can_discard(Duration::ZERO));
    }
    let tab = Tab::new(url.into(), false);
    tab.simulate_idle();
    assert!(!tab.can_discard(Duration::ZERO));
    tab.loading.set(false);
    assert!(!tab.can_discard(Duration::ZERO));
    tab.sleeping.set(true);
    assert!(!tab.can_discard(Duration::ZERO));
    tab.reloadable.set(true);
    assert!(tab.can_discard(Duration::ZERO));
    assert!(!tab.can_discard(Duration::from_secs(60)));
    for flag in [
        &tab.audio,
        &tab.sleep_veto,
        &tab.pending_sleep,
        &tab.checking_sleep,
    ] {
        flag.set(true);
        assert!(!tab.can_discard(Duration::ZERO));
        flag.set(false);
    }
    let lazy = Tab::dormant(url.into(), "Norr".into(), false, true);
    lazy.wake();
    assert!(lazy.lazy.get() && lazy.sleeping.get() && lazy.pinned.get());
    assert!(lazy.request_source.borrow().parsed.get().is_none());
    assert!(lazy.page.borrow().is_empty());
}

#[cfg(test)]
#[test]
fn request_source_keeps_live_exceptions_and_follows_redirects() {
    let first = "https://BÜCHER.DE.:8080/path";
    let next = "https://www.bücher.de/page";
    let tab = Tab::new(first.into(), false);
    let mut settings = navigation::Settings::default();
    let protected =
        |s: &navigation::Settings| tab.request_source.borrow().protected(&tab.page.borrow(), s);
    assert!(protected(&settings));
    settings.toggle_protection("http://xn--bcher-kva.de");
    assert!(!protected(&settings));
    tab.set_page(next);
    assert!(protected(&settings));
    settings.toggle_protection(next);
    assert!(!protected(&settings));
    settings.toggle_protection(next);
    assert!(protected(&settings));
}

fn label(url: &str) -> String {
    if let Some(name) = navigation::page_name(url) {
        let title = match name {
            "installningar" => "Inställningar",
            "bokmarken" => "Bokmärken",
            "historik" => "Historik",
            "hamtat" => "Hämtade filer",
            "losenord" => "Lösenord",
            "skydd" => "Annonsblockering",
            "inkognito" => "Alltid inkognito",
            "om" => "Om Norr",
            _ => "Skript",
        };
        return crate::i18n::tr(title).to_owned();
    }
    if url.starts_with("file:///") {
        return url.rsplit('/').next().unwrap_or(url).to_owned();
    }
    if let Some(title) = source::title(url) {
        return title;
    }
    if url == HOME {
        crate::i18n::tr("Ny flik").to_owned()
    } else {
        navigation::host(url).unwrap_or_else(|| crate::i18n::tr("Läser in …").to_owned())
    }
}
fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}
fn resource_type(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "subdocument",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        _ => "other",
    }
}
