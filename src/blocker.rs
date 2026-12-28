//! A single adblock-rust engine shared by all tabs on the UI thread.
use adblock::{
    Engine,
    request::Request,
    url_parser::{self, RequestUrl},
};
use std::{
    cell::{Cell, OnceCell},
    collections::HashSet,
    rc::Rc,
};

/// The fallback lists travel with the executable, but a profile with a usable
/// downloaded cache never needs to allocate or decompress them.
fn embedded_rules() -> windows::core::Result<Vec<u8>> {
    use windows::Win32::Storage::Compression::{
        COMPRESS_ALGORITHM_XPRESS_HUFF, CloseDecompressor, CreateDecompressor, DECOMPRESSOR_HANDLE,
        Decompress,
    };
    const PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/filters.xpress"));
    const SIZE: usize = include!(concat!(env!("OUT_DIR"), "/filters.len"));
    let mut data = vec![0u8; SIZE];
    let mut handle = DECOMPRESSOR_HANDLE::default();
    let mut size = 0;
    // SAFETY: only build-time constants determine the buffer sizes. Both
    // buffers are live and disjoint, and the handle is closed on either path.
    unsafe {
        CreateDecompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, None, &mut handle)?;
        let result = Decompress(
            handle,
            Some(PACKED.as_ptr().cast()),
            PACKED.len(),
            Some(data.as_mut_ptr().cast()),
            SIZE,
            Some(&mut size),
        );
        CloseDecompressor(handle)?;
        result?;
    }
    assert_eq!(size, SIZE, "embedded filter size");
    Ok(data)
}

const AD_NAMES: &str = "ad-banner ad-box ad-container ad-slot ad-unit ad-wrapper ad_banner \
     ad_container ad_slot ad_unit ad_wrapper adBox adContainer adSlot \
     adWrapper adbox ads-banner ads-block ads-container ads-slot \
     ads-wrapper ads_banner ads_container ads_wrapper adsbygoogle \
     advert advertisement banner-ad banner-ads banner_ad banner_ads \
     display-ad footer-ad google-ads google_ads inline-ad leaderboard-ad \
     native-ad sidebar-ad sponsored-ad sponsored-links top-ad";

#[derive(Default)]
pub struct Blocker {
    engine: OnceCell<Engine>,
    generation: u64,
}

/// One entry per tab. Exceptions can depend on the complete URL, including
/// its path, and must be refreshed when downloaded rules replace the engine.
pub struct Cosmetics {
    page: String,
    generation: u64,
    pub css: String,
    /// Only an acknowledged install for this URL and ruleset can skip the
    /// second CSS transfer. Old callbacks retain their own, discarded marker.
    pub installed: Rc<Cell<Option<u64>>>,
    exceptions: Option<HashSet<String>>,
}

impl Cosmetics {
    pub fn scan_names(&self) -> bool {
        self.exceptions.is_some()
    }
}

impl Blocker {
    // Normally the downloaded cache is ready before the first request.
    // If it is late, absent or invalid, use the built-in rules immediately.
    pub fn engine(&self) -> &Engine {
        self.engine.get_or_init(|| {
            let mut engine = Engine::default();
            let rules = embedded_rules().expect("unpack embedded filters");
            // SAFETY: the engine takes sole ownership of the immutable bytes.
            unsafe { engine.deserialize_from_owner(rules) }.expect("embedded filters");
            engine
        })
    }

    /// Switch to downloaded rules. The data is validated, and the current
    /// rules stay in place if it came from another version of the engine.
    pub fn replace(&mut self, data: impl Into<crate::filters::EngineData>) -> bool {
        let mut engine = Engine::default();
        // SAFETY: EngineData owns either a Vec or a read-only view with a
        // no-write file handle. Its bytes stay fixed for the engine's lifetime.
        // Both go through the same deserialization and checksum validation.
        if unsafe { engine.deserialize_from_owner(data.into()) }.is_err() {
            return false;
        }
        self.engine = OnceCell::from(engine);
        self.generation = self.generation.wrapping_add(1);
        true
    }

    pub fn cosmetics<'a>(&self, page: &str, cache: &'a mut Option<Cosmetics>) -> &'a Cosmetics {
        if cache
            .as_ref()
            .is_some_and(|c| c.generation != self.generation || c.page != page)
        {
            *cache = None;
        }
        cache.get_or_insert_with(|| self.build_cosmetics(page))
    }

    /// CSS for the class names and ids that a page really uses. Most generic
    /// rules never apply, so the page asks instead of receiving all of them.
    pub fn css_for(&self, rules: &Cosmetics, names: &[&str]) -> String {
        let Some(exceptions) = &rules.exceptions else {
            return String::new();
        };
        let classes = names.iter().filter_map(|n| n.strip_prefix('.'));
        let ids = names.iter().filter_map(|n| n.strip_prefix('#'));
        declarations(
            self.engine()
                .hidden_class_id_selectors(classes, ids, exceptions),
        )
    }

    #[cfg(test)]
    fn blocks(&self, url: &str, page: &str, kind: &str) -> bool {
        self.blocks_resource(url, url_parser::parse_url(page).as_ref(), kind)
    }

    pub fn blocks_resource(&self, url: &str, source: Option<&RequestUrl>, kind: &str) -> bool {
        let Some(target) = url_parser::parse_url(url) else {
            return false;
        };
        let kind = if kind == "fetch" {
            "xmlhttprequest"
        } else {
            kind
        };
        // Same domain comparison as Request::new, with the source parsed
        // once per tab URL. about:blank still gets unscoped protection.
        let request = Request::new_preparsed(
            &target.url,
            target.hostname(),
            source.map_or("", RequestUrl::hostname),
            kind,
            source.is_none_or(|s| s.domain() != target.domain()),
            "",
        );
        self.engine().check_network_request(&request).should_block()
    }

    /// Return CSS for a style element's textContent. Do not execute scriptlets
    /// or use declarations from the list. Only hide matching elements.
    fn build_cosmetics(&self, page: &str) -> Cosmetics {
        if !page.starts_with("https://") && !page.starts_with("http://") {
            return Cosmetics {
                page: page.to_owned(),
                generation: self.generation,
                css: String::new(),
                installed: Default::default(),
                exceptions: None,
            };
        }
        let mut rules = self.engine().url_cosmetic_resources(page);
        if !rules.generichide {
            // Hide the most common containers before the first paint. The page
            // asks for the rest with css_for() once its elements exist.
            let names = AD_NAMES;
            let selectors = self.engine().hidden_class_id_selectors(
                names.split_whitespace(),
                names.split_whitespace(),
                &rules.exceptions,
            );
            rules.hide_selectors.extend(selectors);
        }

        Cosmetics {
            page: page.to_owned(),
            generation: self.generation,
            css: declarations(rules.hide_selectors),
            installed: Default::default(),
            exceptions: (!rules.generichide).then_some(rules.exceptions),
        }
    }
}

fn declarations(selectors: impl IntoIterator<Item = String>) -> String {
    let mut css = String::new();
    for selector in selectors {
        // Keep each selector separate so an unsupported one cannot
        // invalidate the rest of the stylesheet.
        if !selector.contains(['{', '}', '@', '<', ';']) && !selector.contains("/*") {
            css.push_str(&selector);
            css.push_str("{display:none!important}\n");
        }
    }
    css
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://news.example/";

    fn with_rules(text: &str) -> Blocker {
        let mut set = adblock::FilterSet::new(false);
        set.add_filter_list(text.to_owned(), Default::default());
        Blocker {
            engine: OnceCell::from(Engine::new_with_filter_set(set)),
            generation: 0,
        }
    }

    #[test]
    fn embedded_lists_block_ads_and_trackers_but_allow_normal_resources() {
        let blocker = Blocker::default();
        assert!(blocker.blocks(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            PAGE,
            "script"
        ));
        assert!(blocker.blocks(
            "https://www.google-analytics.com/analytics.js",
            PAGE,
            "script"
        ));
        assert!(blocker.blocks("https://ad.doubleclick.net/banner.jpg", PAGE, "image"));
        assert!(blocker.blocks(
            "https://ad.doubleclick.net/banner.jpg",
            "about:blank",
            "image"
        ));
        assert!(!blocker.blocks("https://news.example/main.js", PAGE, "script"));
        assert!(!blocker.blocks(
            "https://ad.doubleclick.net.example/photo.jpg",
            PAGE,
            "image"
        ));
        assert!(
            blocker
                .build_cosmetics(PAGE)
                .css
                .contains(".ad-slot{display:none!important}")
        );
        assert!(blocker.build_cosmetics("about:blank").css.is_empty());
    }

    #[test]
    fn packed_filters_match_the_compiled_snapshot() {
        let expected = include_bytes!(concat!(env!("OUT_DIR"), "/filters.dat"));
        let actual = embedded_rules().unwrap();
        assert_eq!(actual.as_ptr().align_offset(8), 0);
        assert!(actual.as_slice() == expected);
    }

    #[test]
    fn youtube_ad_requests_are_separate_from_the_player_and_video_stream() {
        let b = Blocker::default();
        let page = "https://www.youtube.com/watch?v=fixture";
        assert!(b.blocks(
            "https://www.youtube.com/youtubei/v1/player/ad_break?prettyPrint=false",
            page,
            "xmlhttprequest"
        ));
        assert!(b.blocks(
            "https://www.youtube.com/pagead/conversion/123",
            page,
            "image"
        ));
        assert!(!b.blocks(
            "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
            page,
            "xmlhttprequest"
        ));
        assert!(!b.blocks(
            "https://rr1.example.googlevideo.com/videoplayback?id=fixture",
            page,
            "media"
        ));
    }

    #[test]
    fn names_found_on_the_page_get_generic_rules_with_exceptions() {
        let blocker = with_rules(
            "##.Weird-Ad-42\n###promo_9\nnews.example#@#.Weird-Ad-42\n@@||shop.example^$generichide",
        );
        let names = [".Weird-Ad-42", "#promo_9", ".content"];
        assert_eq!(
            blocker.css_for(&blocker.build_cosmetics(PAGE), &names),
            "#promo_9{display:none!important}\n"
        );
        assert!(
            blocker
                .css_for(&blocker.build_cosmetics("https://other.example/"), &names)
                .contains(".Weird-Ad-42{")
        );
        let shop = blocker.build_cosmetics("https://shop.example/");
        assert!(!shop.scan_names());
        assert!(blocker.css_for(&shop, &names).is_empty());
    }

    #[test]
    fn page_cache_follows_url_and_filter_updates_without_losing_site_rules() {
        let mut b =
            with_rules("##.promo\nnews.example##.specific\n@@||news.example/skip$generichide");
        let mut cache = None;
        let skipped = b.cosmetics("https://news.example/skip", &mut cache);
        let prior = skipped.installed.clone();
        prior.set(Some(4));
        assert!(!skipped.scan_names());
        assert!(skipped.css.contains(".specific{"));
        assert!(b.css_for(skipped, &[".promo"]).is_empty());
        let normal = b.cosmetics(PAGE, &mut cache);
        assert_eq!(normal.installed.get(), None);
        let loaded = normal.installed.clone();
        loaded.set(Some(5));
        assert!(normal.scan_names());
        assert!(b.css_for(normal, &[".promo"]).contains(".promo{"));
        assert!(!b.replace(Vec::new()));
        assert_eq!(b.cosmetics(PAGE, &mut cache).installed.get(), Some(5));
        assert!(b.cosmetics(PAGE, &mut cache).css.contains(".specific{"));
        assert!(b.replace(with_rules("news.example##.new").engine().serialize()));
        let updated = b.cosmetics(PAGE, &mut cache);
        loaded.set(Some(6)); // A late completion belongs to the old rules.
        assert_eq!(updated.installed.get(), None);
        assert!(!updated.css.contains(".specific{"));
        assert!(updated.css.contains(".new{"));
        assert!(b.css_for(updated, &[".promo"]).is_empty());
    }

    #[test]
    fn parsed_page_preserves_request_matching() {
        let b = with_rules("||tracker.co.uk^$third-party\n||cdn.test^$domain=example.org");
        for page in [
            PAGE,
            "https://sub.tracker.co.uk/",
            "http://www.example.org:82/page",
        ] {
            for url in [
                "https://static.tracker.co.uk/file",
                "https://cdn.test/js",
                "wss://cdn.test/socket",
            ] {
                let expected = Request::new(url, page, "script", "").unwrap();
                assert_eq!(
                    b.blocks(url, page, "script"),
                    b.engine().check_network_request(&expected).should_block(),
                    "{url} from {page}"
                );
            }
        }
    }

    #[test]
    fn downloaded_rules_replace_the_built_in_ones_only_when_valid() {
        let data = with_rules("||new.example^").engine().serialize();
        let mut blocker = Blocker::default();
        assert!(!blocker.replace(b"damaged".to_vec()));
        assert!(blocker.blocks("https://ad.doubleclick.net/banner.jpg", PAGE, "image"));
        assert!(blocker.replace(data));
        assert!(blocker.blocks("https://new.example/a.js", PAGE, "script"));
        assert!(!blocker.blocks("https://ad.doubleclick.net/banner.jpg", PAGE, "image"));
    }

    #[test]
    fn respects_request_type_site_and_exception() {
        let blocker = with_rules(
            "||tracker.org^$third-party,xmlhttprequest\n\
             @@||tracker.org/required^$domain=news.example",
        );
        let url = "https://tracker.org/counter";
        assert!(blocker.blocks(url, PAGE, "fetch"));
        assert!(!blocker.blocks(url, PAGE, "image"));
        assert!(!blocker.blocks(url, "https://www.tracker.org/", "xhr"));
        assert!(!blocker.blocks("https://tracker.org/required", PAGE, "xhr"));
        assert!(!blocker.blocks("https://mytracker.org/counter", PAGE, "xhr"));
        assert!(!blocker.blocks("invalid", PAGE, "xhr"));
    }

    #[test]
    fn site_specific_cosmetics_honor_exceptions_and_omit_scriptlets() {
        let blocker = with_rules(
            "##.ad-slot\n\
             news.example#@#.ad-slot\n\
             news.example##.local-banner\n\
             news.example##+js(no-window-open-if, example)\n\
             @@||shop.example^$generichide",
        );
        assert_eq!(
            blocker.build_cosmetics(PAGE).css,
            ".local-banner{display:none!important}\n"
        );
        assert_eq!(
            blocker.build_cosmetics("https://other.example/").css,
            ".ad-slot{display:none!important}\n"
        );
        assert!(
            blocker
                .build_cosmetics("https://shop.example/")
                .css
                .is_empty()
        );
    }
}
