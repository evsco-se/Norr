//! One user-interface locale per running profile. Website languages and
//! website color preferences are independent. Only browser-owned resources
//! participate in translation, never a URL, page title, password or user input.
use super::*;
use std::collections::HashMap;
use std::sync::{
    LazyLock, OnceLock,
    atomic::{AtomicU8, AtomicU32, Ordering::Relaxed},
};

pub const LANGUAGES: [&str; 5] = ["sv", "en", "de", "es", "fr"];
static STYLE: AtomicU8 = AtomicU8::new(0);
static TINT: AtomicU32 = AtomicU32::new(0xad9aff);
const LIGHT: u8 = 8;
type Dictionary = HashMap<String, [String; 4]>;
static NATIVE: LazyLock<Dictionary> = LazyLock::new(|| {
    let mut map: Dictionary =
        serde_json::from_str(include_str!("../assets/native.json")).expect("native translations");
    let errors: Dictionary = serde_json::from_str(include_str!("../assets/errors-i18n.json"))
        .expect("error translations");
    map.extend(errors);
    map
});

pub fn set(s: &Settings) -> bool {
    let n = LANGUAGES.iter().position(|v| *v == s.language).unwrap_or(0) as u8;
    let new = n | if s.ui_theme == "light" { LIGHT } else { 0 };
    let accent = interface::accent(&s.accent, new & LIGHT != 0);
    let changed = TINT.swap(accent, Relaxed) != accent;
    STYLE.swap(new, Relaxed) != new || changed
}
pub fn light() -> bool {
    STYLE.load(Relaxed) & LIGHT != 0
}
pub fn language() -> usize {
    (STYLE.load(Relaxed) & !LIGHT) as usize
}
pub fn tr(s: &str) -> &str {
    let lang = language();
    if lang == 0 {
        return s;
    }
    NATIVE.get(s).map_or(s, |words| words[lang - 1].as_str())
}
pub fn palette(rgb: u32) -> u32 {
    if rgb == chrome::ACCENT {
        return TINT.load(Relaxed);
    }
    if !light() {
        return rgb;
    }
    match rgb {
        0x171821 => 0xf1eff9,
        0x252733 | 0x20222d => 0xfcfbff,
        0x171923 => 0xeeedf5,
        0x8fe6d7 => 0x07675f,
        0xf2f1fc | 0xe5e4f2 => 0x202235,
        0xbfbfce => 0x515368,
        0x77798d => 0x696b7e,
        0x383a49 | 0x20222e => 0xe3dff1,
        0x383a46 | 0x3b3d4c => 0xccc8d9,
        0x49405e => 0xd5c8f6,
        0x39324f => 0xe9e0fc,
        0x204342 => 0xd3f2ec,
        0xf7bb8d => 0x99401a,
        _ => rgb,
    }
}

pub enum Screen {
    Start,
    Page,
    Panel,
}
const MENUS: &str = include_str!("../assets/menus-i18n.json");
const PAGES: &str = include_str!("../assets/pages-i18n.json");
const START: &str = include_str!("../assets/start-i18n.json");
const STUDIO: &str = include_str!("../assets/studio-i18n.json");
const BLOCKS: &str = include_str!("../assets/blocks-i18n.json");
const FUNCTIONS: &str = include_str!("../assets/functions-i18n.json");
const HELP: &str = include_str!("../assets/help-i18n.json");
const CHAT: &str = include_str!("../assets/chat-i18n.json");

// Never insert profile or site content into executable HTML. These are
// build-time resources and two validated enum values only.
pub fn document(template: &str, screen: Screen) -> String {
    let language = LANGUAGES[language()];
    let theme = if light() { "light" } else { "dark" };
    let strings = match screen {
        Screen::Start => START.to_owned(),
        Screen::Page => [MENUS, PAGES].join(","),
        Screen::Panel => [MENUS, STUDIO, CHAT, BLOCKS, FUNCTIONS, HELP].join(","),
    };
    let js = include_str!("../assets/interface.js")
        .replace("/*NORR_STRINGS*/", &strings.replace('<', "\\u003c"));
    template
        .replacen(
            "<html lang=\"sv\">",
            &format!("<html lang=\"{language}\" data-theme=\"{theme}\">"),
            1,
        )
        .replacen(
            "name=\"color-scheme\" content=\"dark\"",
            &format!("name=\"color-scheme\" content=\"{theme}\""),
            1,
        )
        .replacen(
            "</style>",
            &format!("{}\n</style>", include_str!("../assets/light.css")),
            1,
        )
        .replacen("<script>", &format!("<script>{js}</script>\n<script>"), 1)
}

// Cache once for each combination actually used. Do not copy or rebuild
// the whole document for every new tab or subresource request.
pub fn internal(template: &'static str, private: bool, start: bool) -> &'static [u8] {
    const COUNT: usize = LANGUAGES.len() * 2 * 3;
    static DOCUMENTS: [OnceLock<String>; COUNT] = [const { OnceLock::new() }; COUNT];
    let index = (language() * 2 + light() as usize) * 3 + if !start { 2 } else { private as usize };
    DOCUMENTS[index]
        .get_or_init(|| document(template, if start { Screen::Start } else { Screen::Page }))
        .as_bytes()
}

impl App {
    pub(super) fn refresh_appearance(&self) {
        if !set(&self.settings.borrow()) {
            return;
        }
        let data = HSTRING::from(
            serde_json::json!({"event":"norrAppearance","language":LANGUAGES[language()],
            "accent": format!("#{:06x}", palette(chrome::ACCENT)),
            "ui_theme": if light() {"light"} else {"dark"}})
            .to_string(),
        );
        for a in windows_open()
            .into_iter()
            .filter(|w| !w.closing.get() && Rc::ptr_eq(&w.shared, &self.shared))
        {
            with_app(&a, || {
                a.update_chrome();
                a.panel.update_appearance(&data);
                for tab in a.tab_list() {
                    if tab
                        .actual_url()
                        .is_some_and(|url| url == HOME || navigation::page_name(&url).is_some())
                        && let Some(web) = tab.page()
                    {
                        unsafe {
                            let _ = web.PostWebMessageAsJson(&data);
                        }
                    }
                }
            });
        }
        crate::shell::refresh_jump_list();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dictionaries_and_local_documents() {
        for json in [
            START,
            PAGES,
            MENUS,
            STUDIO,
            CHAT,
            BLOCKS,
            FUNCTIONS,
            HELP,
            include_str!("../assets/native.json"),
            include_str!("../assets/errors-i18n.json"),
        ] {
            let map: Dictionary = serde_json::from_str(json).unwrap();
            assert!(!map.is_empty());
            for row in map.values() {
                assert!(row.iter().all(|translation| !translation.trim().is_empty()));
            }
        }
        let doc = document(&crate::pages::HTML, Screen::Page);
        assert!(doc.contains("window.tr ="));
        assert!(doc.contains("data-theme=\"dark\""));
        assert!(!doc.contains("/*NORR_STRINGS*/"));
        assert!(doc.find("window.tr =").unwrap() < doc.find("function renderSettings(").unwrap());
    }
    #[test]
    fn preferences_round_trip_and_do_not_change_sites() {
        let mut settings = Settings::default();
        for code in LANGUAGES {
            settings.set("language", &serde_json::json!(code)).unwrap();
            settings
                .set("ui_theme", &serde_json::json!("light"))
                .unwrap();
            let recovered: Settings =
                serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
            assert_eq!(recovered.language, code);
            assert_eq!(recovered.ui_theme, "light");
            assert_eq!(recovered.color_scheme, "auto");
        }
        assert!(
            settings
                .set("language", &serde_json::json!("unknown"))
                .is_err()
        );
        assert!(
            settings
                .set("ui_theme", &serde_json::json!("other"))
                .is_err()
        );
        settings.reset();
        assert_eq!(settings.language, "sv");
        assert_eq!(settings.ui_theme, "dark");
    }
}
