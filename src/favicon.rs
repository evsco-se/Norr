//! Use WebView2's own favicon. Never fetch a site or contact an icon service
//! just to draw a bookmark. Only fixed-size raw pixels reach the menu.
mod decode;

use crate::{
    App, Settings, Tab,
    navigation::{Bookmark, web_url},
    web::{self, HOME},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    cell::{Cell, Ref, RefCell},
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::Path,
    rc::Rc,
};
use webview2_com::{
    FaviconChangedEventHandler, GetFaviconCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, ICoreWebView2, ICoreWebView2_15,
    },
};
use windows::{Win32::Graphics::Direct2D::ID2D1Bitmap, core::Interface};

const FILE: &str = "favicons.json";
const MAX_ICONS: usize = 256;
const MAX_FILE: u64 = 2 * 1024 * 1024;

fn origin(url: &str) -> Option<String> {
    let url = web_url(url)?;
    let site = url.origin().ascii_serialization();
    (site != HOME.trim_end_matches('/') && site.len() <= 512).then_some(site)
}

struct Icon {
    site: String,
    encoded: String,
    bitmap: ID2D1Bitmap,
    image: std::cell::OnceCell<slint::Image>,
}

#[derive(Default)]
pub struct TabIcon {
    icon: RefCell<Option<Icon>>,
    generation: Cell<u64>,
}

impl TabIcon {
    // Populate only for icons that reach the visible part of the sidebar.
    pub fn image(&self) -> slint::Image {
        let icon = self.icon.borrow();
        let Some(icon) = icon.as_ref() else {
            return slint::Image::default();
        };
        icon.image
            .get_or_init(|| {
                let Ok(bytes) = STANDARD.decode(&icon.encoded) else {
                    return slint::Image::default();
                };
                if bytes.len() != 32 * 32 * 4 {
                    return slint::Image::default();
                }
                let pixels =
                    slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&bytes, 32, 32);
                slint::Image::from_rgba8(pixels)
            })
            .clone()
    }

    pub fn missing(&self) -> bool {
        self.icon.borrow().is_none()
    }

    pub fn bitmap(&self) -> Option<ID2D1Bitmap> {
        self.icon.borrow().as_ref().map(|i| i.bitmap.clone())
    }

    pub fn encoded(&self) -> Option<String> {
        self.icon.borrow().as_ref().map(|i| i.encoded.clone())
    }

    fn invalidate(&self) -> u64 {
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        generation
    }

    pub fn clear(&self) {
        self.invalidate();
        self.icon.take();
    }

    // Direct2D bitmaps are tied to the old render target. Reuse the
    // decoded icon data without making another request to the website.
    pub(super) fn recreate(&self, painter: &crate::chrome::Painter) {
        if let Some(mut icon) = self.icon.take()
            && let Some(bitmap) = STANDARD
                .decode(&icon.encoded)
                .ok()
                .and_then(|pixels| painter.favicon(&pixels))
        {
            icon.bitmap = bitmap;
            self.icon.replace(Some(icon));
        }
    }

    pub fn adopt(&self, other: &Self) {
        self.icon.replace(other.icon.take());
    }
}

impl Tab {
    fn remove_favicon(self: &Rc<Self>, site: &str) {
        if self.favicon.icon.take().is_some()
            && let Some(a) = self.owner()
        {
            a.panel_favicon(self, site, "");
            a.redraw_page();
        }
    }

    pub(super) fn watch_favicon(self: &Rc<Self>, web: &ICoreWebView2) {
        let Ok(view) = web.cast::<ICoreWebView2_15>() else {
            return;
        };
        let weak = Rc::downgrade(self);
        let handler = FaviconChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(tab) = weak.upgrade() {
                tab.request_favicon();
            }
            Ok(())
        }));
        let mut token = 0;
        // Older runtimes can continue using the built-in fallback.
        let _ = unsafe { view.add_FaviconChanged(&handler, &mut token) };
    }

    pub(super) fn request_favicon(self: &Rc<Self>) {
        let Some(site) = origin(&self.url.borrow()) else {
            return;
        };
        let Some(view) = self.page().and_then(|w| w.cast::<ICoreWebView2_15>().ok()) else {
            return;
        };
        if self.actual_url().as_deref().and_then(origin).as_ref() != Some(&site) {
            return;
        }
        let generation = self.favicon.invalidate();
        // GetFavicon can return WebView2's stock globe for a page with no
        // icon. Never let it replace a real icon from another page on the site.
        if web::string(|p| unsafe { view.FaviconUri(p) })
            .unwrap_or_default()
            .is_empty()
        {
            self.remove_favicon(&site);
            return;
        }
        let weak = Rc::downgrade(self);
        let handler = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
            let Some((a, tab)) = weak.upgrade().and_then(|t| t.owner().map(|a| (a, t))) else {
                return Ok(());
            };
            // A redirect, a new document or another icon can overtake GetFavicon.
            if result.is_err()
                || tab.favicon.generation.get() != generation
                || origin(&tab.url.borrow()).as_ref() != Some(&site)
                || tab.actual_url().as_deref().and_then(origin).as_ref() != Some(&site)
            {
                return Ok(());
            }
            if let Some(pixels) = stream.as_ref().and_then(decode::rgba) {
                let encoded = STANDARD.encode(&pixels);
                if tab
                    .favicon
                    .icon
                    .borrow()
                    .as_ref()
                    .is_some_and(|i| i.encoded == encoded)
                {
                    return Ok(());
                }
                if let Some(bitmap) = a.painter.get().and_then(|p| p.favicon(&pixels)) {
                    let bar_changed = !tab.private && a.icons.remember(&site, &encoded);
                    a.panel_favicon(&tab, &site, &encoded);
                    tab.favicon.icon.replace(Some(Icon {
                        site,
                        encoded,
                        bitmap,
                        image: Default::default(),
                    }));
                    if bar_changed && a.bar_visible() {
                        a.layout_bar();
                    } else {
                        a.redraw_page();
                    }
                }
            } else {
                tab.remove_favicon(&site);
            }
            Ok(())
        }));
        let _ = unsafe { view.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler) };
    }
}

// One image per bookmarked origin, independent of paths, queries and fragments.
// Keep this separate from settings so animated icons never trigger a settings save.
#[derive(Default)]
pub struct Cache {
    bookmarked: RefCell<HashSet<String>>,
    entries: RefCell<HashMap<String, String>>,
    bitmaps: RefCell<HashMap<String, ID2D1Bitmap>>,
    dirty: Cell<bool>,
}

impl Cache {
    #[cfg(test)]
    pub fn load(dir: &Path, bookmarks: &[Bookmark]) -> Self {
        let cache = Self::default();
        cache.read(dir, bookmarks);
        cache
    }

    pub fn read(&self, dir: &Path, bookmarks: &[Bookmark]) {
        self.set_bookmarks(bookmarks);
        let mut bytes = Vec::new();
        if let Ok(file) = fs::File::open(dir.join(FILE))
            && let Ok(size) = file.take(MAX_FILE + 1).read_to_end(&mut bytes)
            && size <= MAX_FILE as usize
            && let Ok(mut entries) = serde_json::from_slice::<HashMap<String, String>>(&bytes)
        {
            let before = entries.len();
            let sites = self.bookmarked.borrow();
            let mut kept = 0;
            entries.retain(|site, text| {
                let valid = kept < MAX_ICONS
                    && sites.contains(site)
                    && text.len() == 5464
                    && STANDARD
                        .decode(text)
                        .is_ok_and(|bytes| bytes.len() == 32 * 32 * 4);
                kept += usize::from(valid);
                valid
            });
            self.dirty.set(entries.len() != before);
            self.entries.replace(entries);
        }
    }

    pub fn entries(&self) -> Ref<'_, HashMap<String, String>> {
        self.entries.borrow()
    }

    /// The icon for the bookmarks bar and menus, decoded once per site.
    pub fn bitmap(&self, url: &str, painter: &crate::chrome::Painter) -> Option<ID2D1Bitmap> {
        let site = origin(url)?;
        if let Some(bitmap) = self.bitmaps.borrow().get(&site) {
            return Some(bitmap.clone());
        }
        let pixels = STANDARD.decode(self.entries.borrow().get(&site)?).ok()?;
        let bitmap = painter.favicon(&pixels)?;
        self.bitmaps.borrow_mut().insert(site, bitmap.clone());
        Some(bitmap)
    }

    fn set_bookmarks(&self, bookmarks: &[Bookmark]) {
        let mut sites = HashSet::new();
        for b in bookmarks {
            // A canonical http(s) URL starts with its origin and a slash.
            // Only skip duplicates here. A new origin must always pass the
            // regular parser, scheme, credential, length and HOME checks.
            if let Some((end, _)) = b.url.match_indices('/').nth(2)
                && sites.contains(&b.url[..end])
            {
                continue;
            }
            if let Some(site) = origin(&b.url) {
                sites.insert(site);
            }
        }
        let mut entries = self.entries.borrow_mut();
        let before = entries.len();
        entries.retain(|k, _| sites.contains(k));
        if entries.len() != before {
            self.dirty.set(true);
        }
        self.bookmarked.replace(sites);
    }

    fn remember(&self, site: &str, encoded: &str) -> bool {
        if !self.bookmarked.borrow().contains(site) {
            return false;
        }
        let mut entries = self.entries.borrow_mut();
        if let Some(existing) = entries.get_mut(site) {
            if existing == encoded {
                return false;
            }
            encoded.clone_into(existing);
        } else if entries.len() < MAX_ICONS {
            entries.insert(site.to_owned(), encoded.to_owned());
        } else {
            return false;
        }
        self.bitmaps.borrow_mut().remove(site);
        self.dirty.set(true);
        true
    }

    pub fn flush(&self, dir: &Path) {
        if self.dirty.get()
            && let Ok(bytes) = serde_json::to_vec(&*self.entries())
            && Settings::write_profile_file(dir, FILE, &bytes).is_ok()
        {
            self.dirty.set(false);
        }
    }
}

impl App {
    pub(super) fn sync_bookmark_icons(&self) {
        self.icons.set_bookmarks(&self.settings.borrow().bookmarks);
        // The icon may already have arrived before the user clicked the star.
        for tab in self.tabs.borrow().iter() {
            if !tab.private
                && let Some(icon) = tab.favicon.icon.borrow().as_ref()
            {
                self.icons.remember(&icon.site, &icon.encoded);
            }
        }
        self.icons.flush(&self.profile);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_keys_are_exact_web_origins() {
        assert_eq!(
            origin("https://EXAMPLE.com:443/a?private=1#b").as_deref(),
            Some("https://example.com")
        );
        assert_ne!(origin("https://example.com"), origin("http://example.com"));
        assert_ne!(
            origin("https://example.com:444"),
            origin("https://example.com")
        );
        assert_eq!(origin(HOME), None);
        assert_eq!(origin("file:///C:/icon.png"), None);
        assert_eq!(origin("https://user:pw@example.com"), None);
    }

    #[test]
    #[ignore = "Release profile measurement"]
    fn icon_origin_cost() {
        let data: Vec<_> = (0..5000)
            .map(|i| Bookmark {
                url: format!("https://example-{}.org/article/{i}", i % 48),
                title: format!("Artikel {i}"),
                folder: "Läslista".to_owned(),
            })
            .collect();
        crate::performance::compare(
            "icons.origins",
            || &data,
            |items| {
                items
                    .iter()
                    .filter_map(|b| origin(&b.url))
                    .collect::<HashSet<_>>()
            },
            |items| {
                let cache = Cache::default();
                cache.set_bookmarks(items);
                cache.bookmarked.into_inner()
            },
        );
    }
    #[test]
    fn many_bookmarks_keep_exactly_the_origins_from_full_validation() {
        let mut bookmarks: Vec<_> = (0..5_000)
            .map(|n| Bookmark {
                url: format!("https://host-{}.example.org/path/{n}", n % 48),
                title: String::new(),
                folder: String::new(),
            })
            .collect();
        for url in [
            "https://host-0.example.org:444/path",
            "https://host-0.example.org.attacker.invalid/a",
            "http://host-0.example.org/a",
            "https://a@host-0.example.org/a",
            "https://[::1]:8080/",
            "https://[::1]:8080/b",
            "https://räksmörgås.se/",
            "https://EXAMPLE.org:443/",
            "https://norr.invalid/",
            "file:///C:/icon.png",
        ] {
            bookmarks.push(Bookmark {
                url: url.into(),
                title: String::new(),
                folder: String::new(),
            });
        }
        let expected: HashSet<_> = bookmarks.iter().filter_map(|b| origin(&b.url)).collect();
        let cache = Cache::default();
        cache.set_bookmarks(&bookmarks);
        assert_eq!(*cache.bookmarked.borrow(), expected);
        cache.set_bookmarks(&bookmarks[..2]);
        assert_eq!(cache.bookmarked.borrow().len(), 2);
    }

    #[test]
    fn cache_tracks_only_bookmarked_sites_and_drops_bad_pixels() {
        let dir = std::env::temp_dir().join(format!(
            "norr-icons-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let site = "https://example.com";
        let pixels = STANDARD.encode([123; 4096]);
        let mut settings = Settings::default();
        settings.toggle_bookmark("https://example.com/a?private=1", "A");
        settings.toggle_bookmark("https://example.com/b", "B");
        let cache = Cache::load(&dir, &settings.bookmarks);
        assert!(!cache.remember("https://other.example.com", &pixels));
        assert!(cache.remember(site, &pixels));
        assert!(!cache.remember(site, &pixels));
        cache.flush(&dir);
        let path = dir.join(FILE);
        let json = fs::read_to_string(&path).unwrap();
        assert!(!json.contains("private") && !json.contains("other"));
        settings.bookmarks.pop();
        let cache = Cache::load(&dir, &settings.bookmarks);
        assert_eq!(cache.entries().get(site), Some(&pixels));
        cache.set_bookmarks(&[]);
        cache.flush(&dir);
        assert!(Cache::load(&dir, &settings.bookmarks).entries().is_empty());
        for bad in [
            String::from("invalid"),
            STANDARD.encode([0; 4097]),
            "!".repeat(5464),
        ] {
            fs::write(&path, json.replace(&pixels, &bad)).unwrap();
            assert!(Cache::load(&dir, &settings.bookmarks).entries().is_empty());
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
