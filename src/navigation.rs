use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use url::{Host, Url};

#[cfg(test)]
const SETTINGS_FILE: &str = "settings.json";

pub(super) use crate::routing::web_url;
fn is_local(host: Host<&str>) -> bool {
    match host {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
        Host::Ipv4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Host::Ipv6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

pub const SEARCH_ENGINES: [(&str, &str, &str); 7] = [
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
    (
        "brave",
        "Brave Search",
        "https://search.brave.com/search?q=%s",
    ),
    ("google", "Google", "https://www.google.com/search?q=%s"),
    ("bing", "Bing", "https://www.bing.com/search?q=%s"),
    (
        "startpage",
        "Startpage",
        "https://www.startpage.com/sp/search?query=%s",
    ),
    ("ecosia", "Ecosia", "https://www.ecosia.org/search?q=%s"),
    ("qwant", "Qwant", "https://www.qwant.com/?q=%s"),
];

/// A custom engine must be a web address with one %s in its path or query.
pub fn search_template(text: &str) -> Option<String> {
    let text = text.trim();
    let url = web_url(&text.replace("%s", "norr"))?;
    let host = text.split("://").nth(1)?.split(['/', '?', '#']).next()?;
    (text.len() <= 2048 && text.matches("%s").count() == 1 && !host.contains("%s"))
        .then(|| url.scheme().to_owned())?;
    Some(text.to_owned())
}

/// Norr's own pages are shown as norr://namn and served from HOME's origin.
pub const PAGES: [&str; 9] = [
    "installningar",
    "bokmarken",
    "historik",
    "hamtat",
    "losenord",
    "skydd",
    "inkognito",
    "skript",
    "om",
];
const PAGE_ORIGIN: &str = "https://norr.invalid/";

pub fn page_name(url: &str) -> Option<&'static str> {
    let name = url.strip_prefix(PAGE_ORIGIN)?.split(['#', '?']).next()?;
    PAGES.iter().copied().find(|page| *page == name)
}

pub fn page_url(name: &str) -> String {
    format!("{PAGE_ORIGIN}{name}")
}

/// The address shown to the user.
pub fn display(url: &str) -> String {
    match page_name(url) {
        Some(name) => {
            let hash = url.split_once('#').map_or("", |(_, h)| h);
            let mark = if hash.is_empty() { "" } else { "#" };
            format!("norr://{name}{mark}{hash}")
        }
        None => url.to_owned(),
    }
}

/// Only the user can open a local file: by typing a full path or dropping it.
pub fn local_file(text: &str) -> Option<String> {
    let text = text.trim().trim_matches('"');
    let bytes = text.as_bytes();
    let path = if text.to_ascii_lowercase().starts_with("file:///") {
        Url::parse(text).ok()?.to_file_path().ok()?
    } else if bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
    {
        text.into()
    } else {
        return None;
    };
    path.is_file()
        .then(|| Url::from_file_path(path).ok().map(String::from))?
}

/// Resolve an address-bar entry without handing unknown schemes to Windows.
#[cfg(test)]
pub fn resolve(text: &str) -> Option<String> {
    resolve_with(text, SEARCH_ENGINES[0].2)
}

pub fn resolve_with(text: &str, engine: &str) -> Option<String> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("norr://") {
        let name = rest.split(['#', '/']).next()?;
        let hash = rest.split_once('#').map(|(_, h)| format!("#{h}"));
        return PAGES
            .contains(&name)
            .then(|| page_url(name) + &hash.unwrap_or_default());
    }
    if text.is_empty() || text.chars().any(char::is_control) {
        return None;
    }
    if let Some((prefix, rest)) = text.split_once(':') {
        if prefix.eq_ignore_ascii_case("https") || prefix.eq_ignore_ascii_case("http") {
            return web_url(text).map(String::from);
        }
        // A domain or localhost followed by a numeric port also looks like a
        // URI scheme. Only allow that case to continue to the address parser.
        let is_scheme = prefix.starts_with(|c: char| c.is_ascii_alphabetic())
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        if is_scheme {
            let port = rest.split(['/', '?', '#']).next()?;
            if !(prefix.contains('.') || prefix.eq_ignore_ascii_case("localhost"))
                || port.is_empty()
                || !port.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
        }
    }

    // Test the authority alone so spaces, dots and @ in a path or query
    // don't change the decision.
    let address = text.strip_prefix("//").unwrap_or(text);
    let authority = address.split(['/', '?', '#']).next()?;
    let name = authority.split(':').next()?;
    if !authority.chars().any(char::is_whitespace)
        && !authority.contains('@')
        && (name.contains('.')
            || name.eq_ignore_ascii_case("localhost")
            || (authority.starts_with('[') && authority.contains(']')))
    {
        let candidate = web_url(&format!("https://{address}"))?;
        // Parse again with HTTP to preserve an explicit :443 on a local URL.
        if is_local(candidate.host()?) {
            return web_url(&format!("http://{address}")).map(String::from);
        }
        return Some(candidate.into());
    }

    Some(search_url(text, engine))
}

pub fn search_url(text: &str, engine: &str) -> String {
    let query: String = url::form_urlencoded::byte_serialize(text.trim().as_bytes()).collect();
    engine.replace("%s", &query)
}

/// Hostnames arrive through URL parsing, which handles IDNA and IP literals.
fn host_key(name: &str) -> Option<String> {
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.starts_with('[')
        || (name.len() <= 253
            && name.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
    {
        Some(name.to_owned())
    } else {
        None
    }
}

/// Shield exceptions apply to one exact hostname, independent of port and scheme.
pub fn host(url: &str) -> Option<String> {
    host_key(web_url(url)?.host_str()?)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    #[serde(default)]
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub folder: String,
}

/// The disk worker validates profile entries before publishing a snapshot.
pub(super) struct PendingBookmarks(Vec<Bookmark>);

impl PendingBookmarks {
    pub(super) fn validate(mut self) -> Vec<Bookmark> {
        let mut seen = HashSet::with_capacity(self.0.len());
        self.0.retain_mut(|item| {
            let Some(url) = web_url(&item.url) else {
                return false;
            };
            // Move the parser's serialization into the set. Already normalized
            // records can keep all three strings from the settings file.
            let canonical = String::from(url);
            if item.url != canonical {
                item.url.clone_from(&canonical);
            }
            if !seen.insert(canonical) {
                return false;
            }
            let title = Bookmark::title(&item.url, &item.title);
            if title != item.title.as_str() {
                item.title = title.to_owned();
            }
            let folder = Bookmark::folder(&item.folder);
            if folder.as_ref() != item.folder.as_str() {
                item.folder = folder.into_owned();
            }
            true
        });
        self.0
    }
}

impl Bookmark {
    fn new(url: &str, title: &str, folder: &str) -> Option<Self> {
        let url = String::from(web_url(url)?);
        Some(Self {
            title: Self::title(&url, title).to_owned(),
            folder: Self::folder(folder).into_owned(),
            url,
        })
    }

    fn title<'a>(url: &'a str, title: &'a str) -> &'a str {
        let title = title.trim();
        if title.is_empty() { url } else { title }
    }

    fn folder(folder: &str) -> Cow<'_, str> {
        let folder = folder.trim();
        // A byte length of at most 80 also guarantees at most 80 characters.
        if folder.len() <= 80 && !folder.chars().any(char::is_control) {
            Cow::Borrowed(folder)
        } else {
            Cow::Owned(
                folder
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect(),
            )
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // Legacy settings.json included these. The database and native bookmark
    // editor now read their own rows. Avoid serializing them on every change.
    #[serde(skip_serializing)]
    pub bookmarks: Vec<Bookmark>,
    pub exceptions: Vec<String>,
    pub blocked: u64,
    pub sleep_tabs: bool,
    pub auto_accept_cookies: bool,
    /// An id from SEARCH_ENGINES, or "custom" together with search_custom.
    pub search_engine: String,
    pub search_custom: String,
    /// Empty for Norr's own start page.
    pub home_url: String,
    /// "home" follows the Home button, "start" always opens a new tab.
    /// "restore" and "pages" reopen the session and the user's list respectively.
    pub startup: String,
    pub startup_pages: Vec<String>,
    pub start_page: crate::start::StartPage,
    pub bookmark_bar: bool,
    pub suggestions: bool,
    pub browser_ai: bool,
    /// "auto", "light" or "dark". What websites are told, not Norr's own UI.
    pub color_scheme: String,
    /// The browser's own chrome and internal pages, independent of sites.
    pub ui_theme: String,
    pub vertical_tabs: bool,
    pub sidebar: bool,
    pub accent: String,
    pub translucency: bool,
    pub language: String,
    pub default_zoom: u32,
    pub download_dir: String,
    pub download_ask: bool,
    pub sleep_after: u32,
    /// Minutes before a sleeping tab gives its memory back. 0 is off.
    pub discard_after: u32,
    pub discard_pressure: bool,
    pub filter_updates: bool,
    pub filter_ublock: bool,
    pub filter_swedish: bool,
    /// Permission kinds that every website is denied.
    pub blocked_permissions: Vec<String>,
    /// left, top, width, height and maximized, in screen pixels.
    pub window: Option<[i32; 5]>,
}

pub const PERMISSIONS: [(&str, i32); 6] = [
    ("microphone", 1),
    ("camera", 2),
    ("location", 3),
    ("notifications", 4),
    ("sensors", 5),
    ("clipboard", 6),
];

impl Default for Settings {
    fn default() -> Self {
        Self {
            bookmarks: Vec::new(),
            exceptions: Vec::new(),
            blocked: 0,
            sleep_tabs: true,
            auto_accept_cookies: false,
            search_engine: "duckduckgo".into(),
            search_custom: String::new(),
            home_url: String::new(),
            startup: "home".into(),
            startup_pages: Vec::new(),
            start_page: Default::default(),
            bookmark_bar: true,
            suggestions: true,
            browser_ai: false,
            color_scheme: "auto".into(),
            ui_theme: "dark".into(),
            vertical_tabs: false,
            sidebar: true,
            accent: "#AD9AFF".into(),
            translucency: true,
            language: "sv".into(),
            default_zoom: 100,
            download_dir: String::new(),
            download_ask: false,
            sleep_after: 30,
            discard_after: 0,
            discard_pressure: true,
            filter_updates: true,
            filter_ublock: true,
            filter_swedish: true,
            blocked_permissions: Vec::new(),
            window: None,
        }
    }
}

impl Settings {
    pub fn engine(&self) -> &str {
        if self.search_engine == "custom" && !self.search_custom.is_empty() {
            return &self.search_custom;
        }
        SEARCH_ENGINES
            .iter()
            .find(|(id, _, _)| *id == self.search_engine)
            .unwrap_or(&SEARCH_ENGINES[0])
            .2
    }

    pub fn engine_name(&self) -> String {
        if self.search_engine == "custom" && !self.search_custom.is_empty() {
            return host(&self.search_custom.replace("%s", "")).unwrap_or_else(|| "webben".into());
        }
        SEARCH_ENGINES
            .iter()
            .find(|(id, _, _)| *id == self.search_engine)
            .unwrap_or(&SEARCH_ENGINES[0])
            .1
            .to_owned()
    }

    pub fn resolve(&self, text: &str) -> Option<String> {
        resolve_with(text, self.engine())
    }

    /// Change one preference from the settings page. Unknown keys and values
    /// of the wrong type are refused instead of being coerced.
    pub fn set(&mut self, key: &str, value: &serde_json::Value) -> Result<(), &'static str> {
        const BAD: &str = "Ogiltigt värde.";
        let flag = || value.as_bool().ok_or(BAD);
        let text = || value.as_str().map(str::trim).ok_or(BAD);
        let one_of = |choices: &[&str]| {
            let v = text()?;
            choices.contains(&v).then(|| v.to_owned()).ok_or(BAD)
        };
        let number = |choices: &[u32]| {
            let v = value
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or(BAD)?;
            choices.contains(&v).then_some(v).ok_or(BAD)
        };
        match key {
            "sleep_tabs" => self.sleep_tabs = flag()?,
            "discard_pressure" => self.discard_pressure = flag()?,
            "auto_accept_cookies" => self.auto_accept_cookies = flag()?,
            "bookmark_bar" => self.bookmark_bar = flag()?,
            "suggestions" => self.suggestions = flag()?,
            "browser_ai" => self.browser_ai = flag()?,
            "download_ask" => self.download_ask = flag()?,
            "filter_updates" => self.filter_updates = flag()?,
            "filter_ublock" => self.filter_ublock = flag()?,
            "filter_swedish" => self.filter_swedish = flag()?,
            "startup" => self.startup = one_of(&["home", "start", "restore", "pages"])?,
            "startup_pages" => {
                let pages = value.as_array().ok_or(BAD)?;
                if pages.len() > crate::start::MAX_PAGES {
                    return Err("Du kan öppna högst 20 sidor vid start.");
                }
                let mut urls = Vec::with_capacity(pages.len());
                for entry in pages {
                    let url = crate::start::address(entry.as_str().ok_or(BAD)?)?;
                    if urls.contains(&url) {
                        return Err("Sidan finns redan i listan.");
                    }
                    urls.push(url);
                }
                if !urls.is_empty() {
                    self.startup = "pages".into();
                } else if self.startup == "pages" {
                    self.startup = "start".into();
                }
                self.startup_pages = urls;
            }
            "color_scheme" => self.color_scheme = one_of(&["auto", "light", "dark"])?,
            "ui_theme" => self.ui_theme = one_of(&["dark", "light"])?,
            "vertical_tabs" => self.vertical_tabs = flag()?,
            "sidebar" => self.sidebar = flag()?,
            "translucency" => self.translucency = flag()?,
            "accent" => {
                let value = text()?;
                if crate::interface::parse_accent(value).is_none() {
                    return Err(BAD);
                }
                self.accent = value.to_ascii_uppercase();
            }
            "language" => self.language = one_of(&crate::i18n::LANGUAGES)?,
            "default_zoom" => {
                self.default_zoom = number(&[75, 80, 90, 100, 110, 125, 150, 175, 200])?;
            }
            "sleep_after" => self.sleep_after = number(&[30, 60, 300, 900])?,
            "discard_after" => self.discard_after = number(&[0, 15, 30, 60, 120, 240])?,
            "search_engine" => {
                let id = text()?;
                if id == "custom" && self.search_custom.is_empty() {
                    return Err("Ange sökmotorns adress först.");
                }
                if id != "custom" && !SEARCH_ENGINES.iter().any(|(e, _, _)| *e == id) {
                    return Err(BAD);
                }
                self.search_engine = id.to_owned();
            }
            "search_custom" => {
                self.search_custom = search_template(text()?).ok_or(
                    "Skriv en webbadress där %s står i stället för sökorden, till exempel https://exempel.se/?q=%s",
                )?;
                self.search_engine = "custom".into();
            }
            "home_url" => {
                let v = text()?;
                self.home_url = if v.is_empty() {
                    String::new()
                } else {
                    resolve_with(v, "")
                        .filter(|url| web_url(url).is_some())
                        .ok_or("Ange en webbadress, till exempel svt.se.")?
                };
            }
            "download_dir" => {
                let v = text()?;
                if !v.is_empty() && !Path::new(v).is_dir() {
                    return Err("Mappen finns inte.");
                }
                self.download_dir = v.to_owned();
            }
            name if name.starts_with("permission_") => {
                let kind = &name["permission_".len()..];
                if !PERMISSIONS.iter().any(|(k, _)| *k == kind) {
                    return Err(BAD);
                }
                self.blocked_permissions.retain(|k| k != kind);
                if flag()? {
                    self.blocked_permissions.push(kind.to_owned());
                }
            }
            _ => return Err("Okänd inställning."),
        }
        Ok(())
    }

    /// Reset preferences without touching what the user has collected.
    pub fn reset(&mut self) {
        *self = Self {
            bookmarks: std::mem::take(&mut self.bookmarks),
            exceptions: std::mem::take(&mut self.exceptions),
            blocked: self.blocked,
            window: self.window,
            ..Self::default()
        };
    }

    /// Bookmarks bar order: loose bookmarks and folders, by first appearance.
    pub fn bar_entries(&self) -> impl Iterator<Item = Result<usize, &str>> {
        let mut folders = HashSet::new();
        self.bookmarks.iter().enumerate().filter_map(move |(i, b)| {
            if b.folder.is_empty() {
                Some(Ok(i))
            } else if folders.insert(b.folder.as_str()) {
                Some(Err(b.folder.as_str()))
            } else {
                None
            }
        })
    }

    pub(crate) fn normalize(&mut self) {
        self.bookmarks = PendingBookmarks(std::mem::take(&mut self.bookmarks)).validate();
        self.normalize_preferences();
    }

    pub(crate) fn normalize_preferences(&mut self) {
        if !crate::i18n::LANGUAGES.contains(&self.language.as_str()) {
            self.language = "sv".into();
        }
        if !matches!(self.ui_theme.as_str(), "dark" | "light") {
            self.ui_theme = "dark".into();
        }
        if crate::interface::parse_accent(&self.accent).is_none() {
            self.accent = "#AD9AFF".into();
        }
        let mut seen = HashSet::new();
        self.exceptions.retain_mut(|name| {
            let Ok(parsed) = Host::parse(name) else {
                return false;
            };
            let Some(key) = host_key(&parsed.to_string()) else {
                return false;
            };
            *name = key;
            seen.insert(name.clone())
        });
        self.default_zoom = self.default_zoom.clamp(50, 300);
        self.sleep_after = self.sleep_after.clamp(30, 3600);
        self.discard_after = self.discard_after.min(1440);
        if self.search_engine == "custom" && search_template(&self.search_custom).is_none() {
            self.search_engine = "duckduckgo".into();
        }
        if !self.home_url.is_empty() && web_url(&self.home_url).is_none() {
            self.home_url.clear();
        }
        crate::start::normalize(self);
    }

    #[cfg(test)]
    pub fn load(dir: &Path) -> Self {
        crate::database::preferences::load(dir).expect("open test profile")
    }

    pub fn save(&self, dir: &Path) {
        crate::database::preferences::save(dir, self.clone());
    }

    pub(super) fn write_profile_file(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(dir)?;

        // Close the temporary file before replacing the old one on Windows.
        // Both paths share a directory so the rename stays on one volume.
        let (temp, mut file) = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let temp = dir.join(format!("{name}.{}.{id}.tmp", std::process::id()));
            match File::create_new(&temp) {
                Ok(file) => break (temp, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        let result = written.and_then(|_| fs::rename(&temp, dir.join(name)));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        !self.bookmarks.is_empty()
            && web_url(url).is_some_and(|url| self.bookmarks.iter().any(|b| b.url == url.as_str()))
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) {
        let Some(item) = Bookmark::new(url, title, "") else {
            return;
        };
        if let Some(index) = self.bookmarks.iter().position(|b| b.url == item.url) {
            self.bookmarks.remove(index);
        } else {
            self.bookmarks.push(item);
        }
    }

    pub fn set_bookmark(
        &mut self,
        index: Option<usize>,
        url: &str,
        title: &str,
        folder: &str,
    ) -> Result<(), String> {
        let item = Bookmark::new(url.trim(), title, folder)
            .filter(|b| b.url.len() <= 16384 && b.title.chars().count() <= 2048)
            .ok_or("Kontrollera namnet och ange en webbadress med http eller https.")?;
        if self
            .bookmarks
            .iter()
            .enumerate()
            .any(|(i, b)| Some(i) != index && b.url == item.url)
        {
            return Err("Webbadressen finns redan bland dina bokmärken.".into());
        }
        if let Some(i) = index {
            *self
                .bookmarks
                .get_mut(i)
                .ok_or("Bokmärket finns inte kvar.")? = item;
        } else {
            self.bookmarks.push(item);
        }
        Ok(())
    }

    /// Import without duplicates. Returns the number of new bookmarks.
    pub fn import(&mut self, items: Vec<Bookmark>) -> usize {
        let mut known: HashSet<_> = self.bookmarks.iter().map(|b| b.url.clone()).collect();
        let before = self.bookmarks.len();
        for item in items {
            if let Some(b) = Bookmark::new(&item.url, &item.title, &item.folder)
                && b.url.len() <= 16384
                && known.insert(b.url.clone())
            {
                self.bookmarks.push(b);
            }
        }
        self.bookmarks.len() - before
    }

    pub fn protected(&self, url: &str) -> bool {
        self.exceptions.is_empty() || self.protected_host(host(url).as_ref())
    }

    pub(super) fn protected_host(&self, host: Option<&String>) -> bool {
        host.is_none_or(|h| !self.exceptions.contains(h))
    }

    pub fn toggle_protection(&mut self, url: &str) {
        let Some(name) = host(url) else {
            return;
        };
        if let Some(index) = self.exceptions.iter().position(|h| *h == name) {
            self.exceptions.remove(index);
        } else {
            self.exceptions.push(name);
        }
    }
}

/// Chrome, Brave and Edge share one bookmark format. Nested folders become
/// one flat name because Norr has a single folder level.
pub fn chromium_bookmarks(json: &str) -> Option<Vec<Bookmark>> {
    fn walk(node: &serde_json::Value, folder: &str, depth: u8, out: &mut Vec<Bookmark>) {
        for child in node["children"].as_array().into_iter().flatten() {
            let name = child["name"].as_str().unwrap_or_default().trim();
            if child["type"] == "url" {
                out.push(Bookmark {
                    title: name.to_owned(),
                    url: child["url"].as_str().unwrap_or_default().to_owned(),
                    folder: folder.to_owned(),
                });
            } else if child["type"] == "folder" && depth < 20 {
                let path = if folder.is_empty() {
                    name.to_owned()
                } else {
                    format!("{folder} / {name}")
                };
                walk(child, &path, depth + 1, out);
            }
        }
    }
    let data: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let roots = data.get("roots")?;
    let mut out = Vec::new();
    walk(&roots["bookmark_bar"], "", 0, &mut out);
    walk(&roots["other"], "Andra bokmärken", 0, &mut out);
    walk(&roots["synced"], "Mobilen", 0, &mut out);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_pages_and_other_search_engines_resolve() {
        assert_eq!(
            resolve("norr://installningar#sok").as_deref(),
            Some("https://norr.invalid/installningar#sok")
        );
        assert_eq!(
            display("https://norr.invalid/installningar#sok"),
            "norr://installningar#sok"
        );
        assert_eq!(resolve("norr://annat"), None);
        let about = resolve("norr://om#licenser").unwrap();
        assert_eq!(page_name(&about), Some("om"));
        assert_eq!(display(&about), "norr://om#licenser");
        assert_eq!(page_name("https://norr.invalid.example/om"), None);
        assert_eq!(
            page_name("https://norr.invalid/historik?x"),
            Some("historik")
        );
        assert_eq!(page_name("https://norr.invalid.example/historik"), None);
        let mut s = Settings::default();
        s.set("search_engine", &"brave".into()).unwrap();
        assert_eq!(
            s.resolve("två ord & mer").as_deref(),
            Some("https://search.brave.com/search?q=tv%C3%A5+ord+%26+mer")
        );
        for bad in [
            "https://x.se/",
            "https://%s.se/",
            "javascript:%s",
            "https://x.se/?a=%s&b=%s",
        ] {
            assert!(s.set("search_custom", &bad.into()).is_err(), "{bad}");
        }
        s.set("search_custom", &"https://x.se/?a=%s".into())
            .unwrap();
        assert_eq!(s.resolve("ö").as_deref(), Some("https://x.se/?a=%C3%B6"));
        assert_eq!(s.engine_name(), "x.se");
    }

    #[test]
    fn settings_reject_unknown_values_and_reset_keeps_bookmarks() {
        let mut s = Settings::default();
        assert!(s.set("sleep_tabs", &"yes".into()).is_err());
        assert!(s.set("default_zoom", &93.into()).is_err());
        assert!(s.set("bookmarks", &true.into()).is_err());
        assert!(s.set("home_url", &"javascript:alert(1)".into()).is_err());
        s.set("home_url", &"svt.se".into()).unwrap();
        assert_eq!(s.home_url, "https://svt.se/");
        s.set("permission_camera", &true.into()).unwrap();
        assert_eq!(s.blocked_permissions, ["camera"]);
        s.toggle_bookmark("https://example.org/", "A");
        s.reset();
        assert!(s.home_url.is_empty() && s.blocked_permissions.is_empty());
        assert_eq!(s.bookmarks.len(), 1);
    }

    #[test]
    fn startup_validates_imported_preferences_and_keeps_folder_order() {
        let dir = std::env::temp_dir().join(format!(
            "norr-start-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join(SETTINGS_FILE);
        fs::write(
            &file,
            r#"{"default_zoom":999,"home_url":"javascript:bad","search_engine":"google",
            "bookmarks":[
                {"url":"https://EXAMPLE.org","title":" First ","folder":" A "},
                {"url":"javascript:bad"},
                {"url":"https://example.org/","title":"Duplicate"},
                {"url":"https://other.example/"},
                {"url":"https://example.org/two","folder":"A"},
                {"url":"https://example.org/three","folder":"B"}
            ]}"#,
        )
        .unwrap();
        let settings = Settings::load(&dir);
        assert!(settings.home_url.is_empty());
        assert_eq!(settings.default_zoom, 300);
        assert_eq!(settings.engine(), "https://www.google.com/search?q=%s");
        assert_eq!(settings.bookmarks.len(), 4);
        assert_eq!(settings.bookmarks[0].title, "First");
        assert_eq!(settings.bookmarks[0].url, "https://example.org/");
        assert_eq!(
            settings.bar_entries().collect::<Vec<_>>(),
            [Err("A"), Ok(1), Err("B")]
        );
        assert_eq!(
            settings.bar_entries().skip(1).collect::<Vec<_>>(),
            [Ok(1), Err("B")]
        );
        assert!(file.is_file());
        crate::database::release(&dir);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "Release profile measurement"]
    fn bookmark_load_cost() {
        let data: Vec<_> = (0..5000)
            .map(|i| Bookmark {
                url: format!("https://example-{}.org/article/{i}", i % 48),
                title: format!("Artikel {i}"),
                folder: "Läslista".to_owned(),
            })
            .collect();
        crate::performance::compare(
            "bookmarks.validate",
            || data.clone(),
            |mut items| {
                let mut seen = HashSet::with_capacity(items.len());
                items.retain_mut(|item| {
                    let Some(b) = Bookmark::new(&item.url, &item.title, &item.folder) else {
                        return false;
                    };
                    *item = b;
                    seen.insert(item.url.clone())
                });
                items
            },
            |items| PendingBookmarks(items).validate(),
        );
    }
    #[test]
    fn large_bookmark_set_keeps_first_normalized_record_and_order() {
        let mut items: Vec<_> = (0..5_000)
            .map(|n| Bookmark {
                url: format!("https://example.org/{n}"),
                title: format!("Bokmärke {n}"),
                folder: "Kultur / Malmö".into(),
            })
            .collect();
        items[0].url = "https://EXAMPLE.org:443/0".into();
        items[0].title = "  ".into();
        items[1].title = "  Åäö  ".into();
        items[1].folder = format!("  \nA\0{}  ", "ö".repeat(90));
        items[2].folder = "  Skola\t / Musik  ".into();
        items.push(Bookmark {
            url: "https://example.org/0".into(),
            title: "Duplicate".into(),
            folder: String::new(),
        });
        items.push(Bookmark {
            url: "https://user:pass@example.org/".into(),
            title: String::new(),
            folder: String::new(),
        });
        let entries = PendingBookmarks(items).validate();
        assert_eq!(entries.len(), 5_000);
        assert_eq!(entries[0].title, "https://example.org/0");
        assert_eq!(entries[1].title, "Åäö");
        assert_eq!(entries[1].folder, format!("A{}", "ö".repeat(79)));
        assert_eq!(entries[2].folder, "Skola / Musik");
        for (n, item) in entries.iter().enumerate() {
            assert_eq!(item.url, format!("https://example.org/{n}"));
            if n > 2 {
                assert_eq!(item.title, format!("Bokmärke {n}"));
                assert_eq!(item.folder, "Kultur / Malmö");
            }
        }
    }

    #[test]
    fn imports_chromium_bookmarks_once() {
        let json = r#"{"roots":{"bookmark_bar":{"children":[
            {"type":"url","name":"Ett","url":"https://one.example/"},
            {"type":"folder","name":"Jobb","children":[
                {"type":"url","name":"Två","url":"https://two.example/"},
                {"type":"folder","name":"Kod","children":[{"type":"url","name":"Tre","url":"https://three.example/"}]},
                {"type":"url","name":"Nej","url":"javascript:alert(1)"}]}]},
            "other":{"children":[]}}}"#;
        let items = chromium_bookmarks(json).unwrap();
        let mut s = Settings::default();
        assert_eq!(s.import(items.clone()), 3);
        assert_eq!(s.import(items), 0);
        assert_eq!(s.bookmarks[2].folder, "Jobb / Kod");
        assert_eq!(
            s.bar_entries().collect::<Vec<_>>(),
            [Ok(0), Err("Jobb"), Err("Jobb / Kod")]
        );
        assert!(chromium_bookmarks("{}").is_none());
    }

    #[test]
    fn recognizes_web_and_local_addresses() {
        for (text, expected) in [
            (" WWW.Exempel.SE ", "https://www.exempel.se/"),
            ("example.com:8443/a b", "https://example.com:8443/a%20b"),
            ("HTTP://EXAMPLE.COM:80/path", "http://example.com/path"),
            ("bücher.de", "https://xn--bcher-kva.de/"),
            ("localhost:8080/test", "http://localhost:8080/test"),
            ("127.0.0.1:443", "http://127.0.0.1:443/"),
            ("192.168.1.1", "http://192.168.1.1/"),
            ("[::1]:3000", "http://[::1]:3000/"),
            ("https://localhost/", "https://localhost/"),
        ] {
            assert_eq!(resolve(text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn searches_are_encoded_as_one_parameter() {
        let text = "sök på exempel.se: åäö + & #?";
        let result = Url::parse(&resolve(text).unwrap()).unwrap();
        assert_eq!(result.host_str(), Some("duckduckgo.com"));
        assert_eq!(result.query_pairs().count(), 1);
        assert_eq!(result.query_pairs().next().unwrap().1, text);
    }

    #[test]
    fn rejects_other_schemes_and_unusable_addresses() {
        for text in [
            " ",
            "https://",
            "data:text/html,test",
            "JavaScript:alert(1)",
            "java\nscript:alert(1)",
            "file:///C:/data",
            "about:blank",
            "mailto:user@example.com",
            "custom+scheme://example.com",
            "app.example://open",
            "https://user:pass@example.org",
            "localhost:99999",
        ] {
            assert!(resolve(text).is_none(), "{text}");
        }
    }

    #[test]
    fn exceptions_apply_to_exact_hosts() {
        let mut settings = Settings::default();
        settings.toggle_protection("about:blank");
        settings.toggle_protection("https://BÜCHER.DE.:8080/test");
        assert_eq!(settings.exceptions, ["xn--bcher-kva.de"]);
        assert!(!settings.protected("http://bücher.de"));
        assert!(settings.protected("https://www.bücher.de"));
        assert!(settings.protected("https://bücher.de.example.com"));
        settings.toggle_protection("https://xn--bcher-kva.de");
        assert!(settings.protected("https://bücher.de"));
    }

    #[test]
    fn existing_profiles_do_not_opt_in_to_cookie_consent() {
        let mut settings: Settings = serde_json::from_str(
            r#"{"blocked":17,"sleep_tabs":false,"exceptions":["example.org"]}"#,
        )
        .unwrap();
        assert!(!settings.auto_accept_cookies);
        assert_eq!(settings.blocked, 17);
        assert!(!settings.sleep_tabs);
        settings.auto_accept_cookies = true;
        let json = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert!(restored.auto_accept_cookies);
        assert_eq!(restored.exceptions, ["example.org"]);
    }

    #[test]
    fn bookmark_edits_keep_old_profiles_and_reject_duplicates() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"bookmarks":[{"url":"https://EXAMPLE.org","title":"Old"}]}"#)
                .unwrap();
        settings.normalize();
        assert_eq!(settings.bookmarks[0].folder, "");
        assert!(
            settings
                .set_bookmark(None, "https://example.org/", "Duplicate", "A")
                .is_err()
        );
        assert!(
            settings
                .set_bookmark(Some(0), "javascript:alert(1)", "Bad", "B")
                .is_err()
        );
        assert_eq!(settings.bookmarks[0].title, "Old");
        settings
            .set_bookmark(Some(0), "https://example.org/next", "Nytt", "  Arbete ")
            .unwrap();
        settings.normalize();
        assert_eq!(settings.bookmarks[0].folder, "Arbete");
        assert_eq!(settings.bookmarks[0].title, "Nytt");
        assert!(settings.is_bookmarked("https://example.org/next"));
    }

    #[test]
    fn saves_and_replaces_settings_and_ignores_stale_legacy_json() {
        let dir = std::env::temp_dir().join(format!(
            "norr-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join(SETTINGS_FILE);
        let mut settings = Settings::load(&dir);
        assert!(settings.sleep_tabs);
        settings.toggle_bookmark("https://EXAMPLE.COM", "Min sida");
        settings.toggle_bookmark("file:///C:/test", "Ignored");
        settings.exceptions = vec!["Example.com".into(), "*.org".into(), "a/b".into()];
        settings.save(&dir);
        settings = Settings::load(&dir);
        assert_eq!(settings.bookmarks.len(), 1);
        assert!(settings.is_bookmarked("https://example.com/"));
        assert_eq!(settings.exceptions, ["example.com"]);
        settings.toggle_bookmark("https://example.com/", "");
        settings.sleep_tabs = false;
        settings.blocked = 42;
        settings.save(&dir);
        settings = Settings::load(&dir);
        assert!(settings.bookmarks.is_empty());
        assert!(!settings.sleep_tabs);
        assert_eq!(settings.blocked, 42);
        fs::write(&path, br#"{"unknown":true, "blocked":3}"#).unwrap();
        assert_eq!(Settings::load(&dir).blocked, 42);
        assert!(!Settings::load(&dir).sleep_tabs);
        fs::write(&path, b"{").unwrap();
        assert_eq!(Settings::load(&dir).blocked, 42);
        crate::database::release(&dir);
        fs::remove_dir_all(dir).unwrap();
    }
}
