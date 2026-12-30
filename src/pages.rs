//! Norr's own pages: settings, bookmarks, history and more, as ordinary tabs.
//! They are local files on a reserved address. Only a tab whose top document
//! is such a page can reach this handler, and web content can never be one.
use super::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::result::Result;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::*,
    },
    core::Interface,
};

const BAD: &str = "Ogiltig åtgärd.";

/// The same screens as the small panels, in a full-width layout.
pub static HTML: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    include_str!("../assets/pages.html")
        .replace("/*BASE-CSS*/", &panel::BASE_CSS)
        .replace("<!--MENUS-->", include_str!("../assets/menus.js"))
        .replace("<!--VAULT-->", include_str!("../assets/vault.js"))
        .replace("<!--PAGES-->", include_str!("../assets/pages.js"))
});

fn chosen(dialog: &IFileDialog, owner: HWND) -> Option<PathBuf> {
    unsafe {
        dialog.Show(Some(owner)).ok()?;
        let raw = dialog
            .GetResult()
            .ok()?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        path.map(PathBuf::from)
    }
}

pub fn save_dialog(owner: HWND, suggested: &std::path::Path) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Some(name) = suggested.file_name() {
            let _ = dialog.SetFileName(&HSTRING::from(name));
        }
        if let Some(folder) = suggested.parent()
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(folder.as_os_str()),
                None,
            )
        {
            let _ = dialog.SetDefaultFolder(&item);
        }
        chosen(&dialog.cast().ok()?, owner)
    }
}

fn folder_dialog(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        chosen(&dialog.cast().ok()?, owner)
    }
}

/// Bookmark files of other browsers for this Windows account.
fn browser_bookmarks(name: &str) -> Option<PathBuf> {
    let folder = match name {
        "chrome" => "Google\\Chrome",
        "brave" => "BraveSoftware\\Brave-Browser",
        "edge" => "Microsoft\\Edge",
        _ => return None,
    };
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join(folder)
        .join("User Data");
    let mut found: Vec<_> = std::iter::once(root.join("Default"))
        .chain((1..10).map(|n| root.join(format!("Profile {n}"))))
        .map(|dir| dir.join("Bookmarks"))
        .filter(|file| file.is_file())
        .collect();
    // With several profiles, take the one that was used last.
    found.sort_by_key(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
    found.pop()
}

impl App {
    /// Switch to the page if it is already open, like other browsers do.
    pub(super) fn open_page(&self, target: &str) {
        let url = navigation::page_url(target);
        let name = navigation::page_name(&url);
        let index = self
            .tabs
            .borrow()
            .iter()
            .position(|t| navigation::page_name(&t.url.borrow()) == name);
        if let Some(index) = index {
            self.select(index);
            if target.contains('#') {
                self.navigate(url);
            }
            return;
        }
        // Reuse an empty tab instead of leaving it behind.
        if self
            .current()
            .is_some_and(|t| *t.url.borrow() == HOME && !t.private && !t.back.get())
        {
            self.navigate(url);
        } else {
            self.open_mode(url, TabFocus::Foreground, false);
        }
    }

    pub(super) fn page_message(&self, weak: &Weak<Tab>, document: u64, message: &str) {
        let Some(tab) = weak
            .upgrade()
            .filter(|t| t.document() == document && !t.private)
        else {
            return;
        };
        let actual = tab.actual_url();
        if actual.as_deref() == Some(HOME) {
            return self.start_message(&tab, message);
        }
        let Some(name) = actual.as_deref().and_then(navigation::page_name) else {
            return;
        };
        let ai_enabled = self.settings.borrow().browser_ai;
        self.panel.answer_to(Some(&tab));
        let result = panel::panel_data(message)
            .map_err(String::from)
            .and_then(|data| {
                if data["cmd"] == "ready" {
                    tab.ready_document.set(Some(document));
                }
                self.handle_page(name, data)
            });
        if let Err(error) = result {
            self.panel
                .send(json!({"event":"error", "text":i18n::tr(&error)}));
        }
        self.panel.answer_to(None);
        // Wait until replies once again target the panel, not the settings tab.
        if ai_enabled != self.settings.borrow().browser_ai {
            self.refresh_browser_ai();
        }
    }

    pub(crate) fn refresh_browser_ai(&self) {
        let data = HSTRING::from(
            json!({"event":"browserAiChanged", "browserAi":self.settings.borrow().browser_ai})
                .to_string(),
        );
        for app in windows_open()
            .into_iter()
            .filter(|w| !w.closing.get() && Rc::ptr_eq(&w.shared, &self.shared))
        {
            with_app(&app, || {
                app.browser_ai_changed();
                for tab in app.tab_list() {
                    if tab.own_page()
                        && tab.actual_url().as_deref().and_then(navigation::page_name)
                            == Some("installningar")
                        && let Some(web) = tab.page()
                    {
                        let _ = unsafe { web.PostWebMessageAsJson(&data) };
                    }
                }
            });
        }
    }

    fn handle_page(&self, name: &str, data: Value) -> Result<(), String> {
        let send = |value| self.panel.send(value);
        // About is read-only. It needs no settings, browsing data or profile path.
        // Send the embedded files as text only when this page is opened.
        if name == "om" {
            if data["cmd"] != "ready" {
                return Err(BAD.into());
            }
            send(json!({
                "event": "about",
                "version": env!("CARGO_PKG_VERSION"),
                "engine": self.engine_version(),
                "license": include_str!("../LICENSE"),
                "notices": include_str!("../THIRD-PARTY.txt"),
                "cc": include_str!("../filters/CC-BY-SA-3.0.txt"),
                "mpl": include_str!("../filters/MPL-2.0.txt")
            }));
            return Ok(());
        }
        match data["cmd"].as_str().ok_or(BAD)? {
            "ready" => {
                self.refresh_settings();
                self.panel_state(name);
                self.send_settings();
            }
            "settingsGet" => self.send_settings(),
            "startupUseOpen" => {
                let pages = self.startup_from_tabs()?;
                self.edit_settings(|s| {
                    let _ = s.set("startup_pages", &pages);
                });
                self.send_settings();
            }
            "settingsSet" => {
                let mut next = self.settings.borrow().clone();
                let key = data["key"].as_str().ok_or(BAD)?;
                next.set(key, &data["value"])?;
                self.edit_settings(|s| {
                    let _ = s.set(key, &data["value"]);
                });
                self.settings_applied(key);
                self.send_settings();
            }
            "settingsReset" => {
                self.edit_settings(Settings::reset);
                self.update_start_tabs();
                self.settings_applied("");
                self.send_settings();
            }
            "shieldOff" => {
                // Protection can only be turned back on from here.
                let host = data["host"].as_str().ok_or(BAD)?.to_owned();
                self.edit_settings(|s| s.exceptions.retain(|e| *e != host));
                self.send_settings();
            }
            "pickFolder" => {
                if let Some(path) = folder_dialog(self.hwnd) {
                    let path = json!(path.to_string_lossy());
                    self.edit_settings(|s| {
                        let _ = s.set("download_dir", &path);
                    });
                    self.settings_applied("download_dir");
                    self.send_settings();
                }
            }
            "filtersUpdate" => {
                self.update_filters(true);
                self.send_settings();
            }
            "clearData" => self.clear_data(&data)?,
            "permissions" => self.list_permissions()?,
            "permissionReset" => self.reset_permission(&data)?,
            "downloads" => send(self.downloads_message(&data)?),
            "import" => {
                let from = data["from"].as_str().ok_or(BAD)?;
                let file = browser_bookmarks(from)
                    .ok_or("Hittade inga bokmärken från den webbläsaren.")?;
                let text = std::fs::read_to_string(file)
                    .map_err(|_| "Det gick inte att läsa bokmärkena.")?;
                let items = navigation::chromium_bookmarks(&text)
                    .ok_or("Bokmärksfilen har ett okänt format.")?;
                let mut added = 0;
                self.edit_settings(|s| added = s.import(items));
                self.bookmarks_changed();
                self.panel_state("update");
                send(json!({"event":"imported","count":added}));
            }
            "bookmarkFolder" => {
                let from = data["from"].as_str().ok_or(BAD)?.to_owned();
                let to = data["to"].as_str().ok_or(BAD)?.trim().to_owned();
                if from.is_empty() || to.chars().count() > 80 {
                    return Err("Ange ett mappnamn på högst 80 tecken.".into());
                }
                self.edit_settings(|s| {
                    for b in s.bookmarks.iter_mut().filter(|b| b.folder == from) {
                        b.folder.clone_from(&to);
                    }
                });
                self.bookmarks_changed();
                self.panel_state("update");
            }
            "open" => {
                let url = data["url"].as_str().ok_or(BAD)?;
                let url = navigation::web_url(url).ok_or(BAD)?;
                self.open_tab(url.into(), TabFocus::Foreground);
            }
            "scripts" => self.act(Action::Scripts),
            "bookmarkOpen" | "bookmarkSave" | "bookmarkMove" | "bookmarkDelete"
            | "bookmarkIcons" | "historyList" | "historyRemove" | "historyClear"
            | "historyOpen" | "privacyLock" | "privacyAdd" | "privacyRemove" | "privacyUnlock"
            | "vaultList" | "vaultSave" | "vaultDelete" | "vaultGenerate" | "vaultReveal"
            | "vaultCancel" | "scriptList" | "scriptDelete" => {
                self.handle_panel(data)?;
            }
            _ => return Err(BAD.into()),
        }
        Ok(())
    }

    fn settings_applied(&self, key: &str) {
        let all = key.is_empty();
        if all || matches!(key, "ui_theme" | "language" | "accent") {
            self.refresh_appearance();
        }
        if all || matches!(key, "vertical_tabs" | "sidebar" | "translucency") {
            if all || key == "sidebar" {
                self.interface
                    .expand_narrow
                    .set(!all && self.settings.borrow().sidebar);
            }
            self.reflow_chrome();
        }
        if (all || matches!(key, "color_scheme" | "download_dir"))
            && let Some(web) = self.tab_list().iter().find_map(|t| t.page().cloned())
        {
            self.apply_profile(&web);
        }
        if (all || key == "sleep_tabs") && !self.settings.borrow().sleep_tabs {
            for t in self.tab_list() {
                t.wake();
            }
        }
        if all || key == "bookmark_bar" {
            self.layout_bar();
            self.resize();
        }
        if matches!(key, "filter_ublock" | "filter_swedish" | "filter_updates") {
            self.update_filters(false);
        }
    }

    fn engine_version(&self) -> String {
        self.environment
            .get()
            .and_then(|env| web::string(|p| unsafe { env.BrowserVersionString(p) }).ok())
            .unwrap_or_default()
    }

    fn send_settings(&self) {
        let s = self.settings.borrow();
        let status = self.filter_status.borrow();
        let engine = self.engine_version();
        let engines: Vec<_> = navigation::SEARCH_ENGINES
            .iter()
            .map(|(id, name, _)| json!([id, name]))
            .collect();
        let browsers: Vec<_> = ["chrome", "brave", "edge"]
            .into_iter()
            .filter(|name| browser_bookmarks(name).is_some())
            .collect();
        let mut values = serde_json::to_value(&*s).unwrap_or_default();
        if let Some(values) = values.as_object_mut() {
            values.remove("bookmarks");
            values.remove("start_page");
            values.remove("window");
        }
        self.panel.send(json!({
            "event":"settings", "values":values, "engines":engines, "browsers":browsers,
            "tint": format!("#{:06x}", i18n::palette(chrome::ACCENT)),
            "version":env!("CARGO_PKG_VERSION"), "engine":engine,
            "profile":self.profile.to_string_lossy(),
            "filters":{"updated":status.updated,"names":status.names,"error":status.error,"busy":filters::busy()}
        }));
    }

    // --- Filter lists ---------------------------------------------------

    fn filter_notify(&self) -> impl FnOnce() + Send + 'static {
        let hwnd = self.hwnd.0 as isize;
        move || {
            let _ =
                unsafe { PostMessageW(Some(HWND(hwnd as _)), FILTER_RESULT, WPARAM(0), LPARAM(0)) };
        }
    }
    pub(super) fn load_filters(&self) {
        let status = filters::status(&self.profile);
        self.filter_status.replace(status.clone());
        if status.updated == 0 {
            // No downloaded cache. Prepare the embedded lists during startup.
            self.blocker.borrow().engine();
        } else {
            filters::load(&self.profile, status, self.filter_notify());
        }
    }
    pub(super) fn update_filters(&self, now: bool) {
        // Integration tests must not depend on the network.
        if cfg!(test) {
            return;
        }
        let s = self.settings.borrow();
        if now || s.filter_updates && filters::due(&self.filter_status.borrow(), &s) {
            filters::update(&self.profile, &s, self.filter_notify());
        }
    }
    pub(super) fn filter_result(&self) {
        match filters::take() {
            Some(filters::Ready::Engine(data, status)) => {
                if self.blocker.borrow_mut().replace(data) {
                    self.filter_status.replace(status);
                }
            }
            Some(filters::Ready::Failed(error)) => {
                self.filter_status.borrow_mut().error = Some(error)
            }
            None => return,
        }
        let page = self.tab_list().into_iter().find(|t| {
            t.actual_url()
                .as_deref()
                .and_then(navigation::page_name)
                .is_some()
        });
        if let Some(page) = page {
            self.panel.answer_to(Some(&page));
            self.send_settings();
            self.panel.answer_to(None);
        }
    }

    // --- Browser data ---------------------------------------------------

    fn any_page(&self) -> Result<ICoreWebView2, String> {
        self.panel.web().ok_or_else(|| BAD.to_owned())
    }

    fn clear_data(&self, data: &Value) -> Result<(), String> {
        const FAILED: &str = "Det gick inte att rensa all webbläsardata.";
        let mut kinds = COREWEBVIEW2_BROWSING_DATA_KINDS::default();
        let mut history = false;
        for kind in data["kinds"].as_array().ok_or(BAD)? {
            kinds |= match kind.as_str().ok_or(BAD)? {
                "history" => {
                    history = true;
                    COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY
                }
                "cookies" => COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE,
                "cache" => COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
                _ => return Err(BAD.into()),
            };
        }
        if kinds == COREWEBVIEW2_BROWSING_DATA_KINDS::default() {
            return Err("Välj vad du vill rensa.".into());
        }
        let hours = data["hours"].as_u64().unwrap_or(0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
        let from = if hours == 0 {
            0.
        } else {
            (now - hours as f64 * 3600.).max(0.)
        };
        if history {
            let mut list = self.history.borrow_mut();
            if hours == 0 {
                list.clear(&self.profile)?;
            } else {
                list.remove_since(&self.profile, (from * 1000.) as u64)?;
            }
            drop(list);
            self.retain_closed(|_| false);
            self.forget_session();
        }
        let tab = self.panel.answering();
        let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
            if let Some(tab) = tab.as_ref().and_then(Weak::upgrade)
                && let Some(a) = tab.owner()
            {
                a.panel.answer_to(Some(&tab));
                a.panel.send(json!({"event":"cleared","ok":hr.is_ok()}));
                a.panel.answer_to(None);
            }
            Ok(())
        }));
        self.any_page()?
            .cast::<ICoreWebView2_13>()
            .and_then(|web| unsafe {
                let profile = web.Profile()?.cast::<ICoreWebView2Profile2>()?;
                if hours == 0 {
                    profile.ClearBrowsingData(kinds, &done)
                } else {
                    profile.ClearBrowsingDataInTimeRange(kinds, from, now + 60., &done)
                }
            })
            .map_err(|_| FAILED.into())
    }

    fn profile4(&self) -> Result<ICoreWebView2Profile4, String> {
        self.any_page()?
            .cast::<ICoreWebView2_13>()
            .and_then(|web| unsafe { web.Profile()?.cast() })
            .map_err(|_| {
                "Uppdatera Microsoft Edge WebView2 Runtime för att se behörigheter.".into()
            })
    }

    fn list_permissions(&self) -> Result<(), String> {
        let tab = self.panel.answering();
        let done = GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(
            move |hr, list| {
                let Some((a, tab)) = tab
                    .as_ref()
                    .and_then(Weak::upgrade)
                    .and_then(|t| t.owner().map(|a| (a, t)))
                else {
                    return Ok(());
                };
                let mut out = Vec::new();
                if let (Ok(()), Some(list)) = (hr, list) {
                    let mut count = 0;
                    unsafe { list.Count(&mut count)? };
                    for i in 0..count.min(300) {
                        let (mut kind, mut state) = Default::default();
                        let item = unsafe { list.GetValueAtIndex(i)? };
                        let origin = web::string(|p| unsafe { item.PermissionOrigin(p) })?;
                        unsafe {
                            item.PermissionKind(&mut kind)?;
                            item.PermissionState(&mut state)?;
                        }
                        out.push(json!({"origin":origin,"kind":kind.0,"allowed":state == COREWEBVIEW2_PERMISSION_STATE_ALLOW}));
                    }
                }
                a.panel.answer_to(Some(&tab));
                a.panel.send(json!({"event":"permissions","entries":out}));
                a.panel.answer_to(None);
                Ok(())
            },
        ));
        unsafe { self.profile4()?.GetNonDefaultPermissionSettings(&done) }.map_err(|_| BAD.into())
    }

    fn reset_permission(&self, data: &Value) -> Result<(), String> {
        let kind = data["kind"]
            .as_i64()
            .and_then(|k| i32::try_from(k).ok())
            .ok_or(BAD)?;
        let origin = data["origin"].as_str().ok_or(BAD)?;
        let tab = self.panel.answering();
        let done = SetPermissionStateCompletedHandler::create(Box::new(move |_| {
            if let Some(tab) = tab.as_ref().and_then(Weak::upgrade)
                && let Some(a) = tab.owner()
            {
                a.panel.answer_to(Some(&tab));
                let _ = a.list_permissions();
                a.panel.answer_to(None);
            }
            Ok(())
        }));
        unsafe {
            self.profile4()?.SetPermissionState(
                COREWEBVIEW2_PERMISSION_KIND(kind),
                &HSTRING::from(origin),
                COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                &done,
            )
        }
        .map_err(|_| BAD.into())
    }
}
