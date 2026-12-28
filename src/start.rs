//! Personalization of the local new-tab page and the list opened on launch.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(super) const MAX_PAGES: usize = 20;
const MAX_SHORTCUTS: usize = 10;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shortcut {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StartPage {
    pub background: String,
    pub show_search: bool,
    pub show_logo: bool,
    pub show_links: bool,
    /// None means the original links embedded with their icons. Some([]) is intentional.
    pub shortcuts: Option<Vec<Shortcut>>,
}

impl Default for StartPage {
    fn default() -> Self {
        Self {
            background: "sunset".into(),
            show_search: true,
            show_logo: true,
            show_links: true,
            shortcuts: None,
        }
    }
}

// Use the address bar's domain and localhost rules, never its search fallback.
// Only external HTTP(S) addresses may become shortcuts or automatic tabs.
pub(super) fn address(text: &str) -> Result<String, &'static str> {
    const BAD: &str = "Ange en webbadress, till exempel svt.se.";
    let text = text.trim();
    if text.len() > 2048 {
        return Err("Adressen är för lång.");
    }
    let url = navigation::resolve_with(text, "").ok_or(BAD)?;
    let parsed = navigation::web_url(&url).ok_or(BAD)?;
    if parsed.as_str().len() > 2048
        || parsed
            .host_str()
            .is_none_or(|h| h.trim_end_matches('.') == "norr.invalid")
    {
        return Err(BAD);
    }
    Ok(parsed.into())
}

impl StartPage {
    fn validate(&mut self) -> Result<(), &'static str> {
        if !(matches!(
            self.background.as_str(),
            "sunset" | "aurora" | "moon" | "ink"
        ) || self
            .background
            .strip_prefix('#')
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit())))
        {
            return Err("Välj en bakgrund.");
        }
        if let Some(links) = &mut self.shortcuts {
            if links.len() > MAX_SHORTCUTS {
                return Err("Du kan ha högst tio snabblänkar.");
            }
            let mut seen = std::collections::HashSet::new();
            for link in links {
                link.title = link.title.trim().to_owned();
                if link.title.is_empty()
                    || link.title.chars().count() > 40
                    || link.title.chars().any(char::is_control)
                {
                    return Err("Ange ett namn på högst 40 tecken.");
                }
                link.url = address(&link.url)?;
                if !seen.insert(link.url.clone()) {
                    return Err("Adressen finns redan bland snabblänkarna.");
                }
            }
        }
        Ok(())
    }
}

pub(super) fn normalize(settings: &mut Settings) {
    if !matches!(
        settings.startup.as_str(),
        "home" | "start" | "restore" | "pages"
    ) {
        settings.startup = "home".into();
    }
    let mut seen = std::collections::HashSet::new();
    settings.startup_pages.retain_mut(|entry| {
        let Ok(url) = address(entry) else {
            return false;
        };
        *entry = url;
        seen.insert(entry.clone())
    });
    settings.startup_pages.truncate(MAX_PAGES);
    if settings.start_page.validate().is_err() {
        settings.start_page = StartPage::default();
    }
}

impl App {
    pub(super) fn startup_from_tabs(&self) -> Result<Value, &'static str> {
        self.refresh_domains();
        let rules = self.domains.borrow();
        let mut pages = Vec::new();
        for tab in self.tab_list() {
            if !tab.private
                && !tab.pinned.get()
                && !tab.is_source()
                && let Ok(url) = address(&tab.url.borrow())
                && !rules.matches(&url)
                && !pages.contains(&url)
            {
                pages.push(url);
                if pages.len() == MAX_PAGES {
                    break;
                }
            }
        }
        if pages.is_empty() {
            return Err("Det finns inga vanliga webbflikar att lägga till i det här fönstret.");
        }
        Ok(json!(pages))
    }

    // Only the normal start document receives these messages. It cannot
    // invoke any of the broader settings or password-manager commands.
    pub(super) fn start_message(&self, tab: &Tab, message: &str) {
        let result = panel::panel_data(message).and_then(|data| {
            match data["cmd"].as_str() {
                Some("startReady") => {
                    let data =
                        json!({"event":"startUpdated", "value": self.settings.borrow().start_page});
                    send(tab, &data);
                }
                Some("startValidate") => {
                    let url = address(data["url"].as_str().unwrap_or_default())?;
                    send(tab, &json!({"event": "startValidated", "url": url}));
                }
                Some("startSave") => {
                    let mut page: StartPage = serde_json::from_value(data["value"].clone())
                        .map_err(|_| "Kontrollera inställningarna.")?;
                    page.validate()?;
                    self.refresh_settings();
                    let previous =
                        std::mem::replace(&mut self.settings.borrow_mut().start_page, page);
                    self.save();
                    if self.dirty.get() {
                        self.settings.borrow_mut().start_page = previous;
                        return Err("Kunde inte spara startsidan på datorn. Försök igen.");
                    }
                    self.update_start_tabs();
                    send(tab, &json!({"event":"startSaved"}));
                }
                _ => return Err("Ogiltig åtgärd."),
            }
            Ok(())
        });
        if let Err(text) = result {
            send(tab, &json!({"event":"startError","text":text}));
        }
    }

    pub(super) fn update_start_tabs(&self) {
        let data = json!({"event":"startUpdated", "value": self.settings.borrow().start_page});
        for window in windows_open()
            .iter()
            .filter(|w| Rc::ptr_eq(&self.shared, &w.shared))
        {
            for tab in window.tab_list() {
                if *tab.url.borrow() == HOME {
                    send(&tab, &data);
                }
            }
        }
    }
}

fn send(tab: &Tab, data: &Value) {
    if !tab.private
        && tab.actual_url().as_deref() == Some(HOME)
        && let Some(web) = tab.page()
    {
        let _ = unsafe { web.PostWebMessageAsJson(&HSTRING::from(data.to_string())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_list_is_atomic_and_uses_the_address_bar_rules() {
        let mut settings = Settings::default();
        settings.set("home_url", &json!("home.example")).unwrap();
        settings
            .set(
                "startup_pages",
                &json!([" EXAMPLE.org ", "localhost:8080/a b"]),
            )
            .unwrap();
        assert_eq!(settings.startup, "pages");
        assert_eq!(
            settings.startup_pages,
            ["https://example.org/", "http://localhost:8080/a%20b"]
        );
        let original = settings.startup_pages.clone();
        for bad in [
            json!(["example.org", "https://EXAMPLE.org/"]),
            json!(["example.org", "javascript:alert(1)"]),
            json!(["example.org", 5]),
            json!("example.org"),
            json!(vec!["a.org"; MAX_PAGES + 1]),
        ] {
            assert!(settings.set("startup_pages", &bad).is_err());
            assert_eq!(settings.startup_pages, original);
        }
        settings.set("startup", &json!("restore")).unwrap();
        assert_eq!(settings.startup_pages, original);
        settings.set("startup", &json!("pages")).unwrap();
        settings.set("startup_pages", &json!([])).unwrap();
        assert_eq!(settings.startup, "start");
        assert_eq!(settings.home_url, "https://home.example/");
    }

    #[test]
    fn profile_cannot_supply_non_web_destinations() {
        for invalid in [
            "",
            "a search",
            "https://a:b@example.org",
            "file:///C:/test",
            "data:text/html,hi",
            "norr://installningar",
            "norr.invalid",
            "https://norr.invalid./historik",
            "https://exa\nmple.org",
        ] {
            assert!(address(invalid).is_err(), "{invalid}");
        }
        let mut settings: Settings = serde_json::from_value(json!({
            "startup": "pages",
            "startup_pages": ["example.org", "file:///D:/test", "https://EXAMPLE.org/", "other.example"],
            "start_page": {"shortcuts": [{"title":"Test", "url":"javascript:1"}]}
        })).unwrap();
        normalize(&mut settings);
        assert_eq!(
            settings.startup_pages,
            ["https://example.org/", "https://other.example/"]
        );
        assert_eq!(settings.start_page, StartPage::default());
    }

    #[test]
    fn old_profiles_and_intentionally_empty_shortcuts_are_distinct() {
        let mut settings: Settings = serde_json::from_str(r#"{"startup":"restore"}"#).unwrap();
        assert!(settings.start_page.shortcuts.is_none());
        assert!(settings.startup_pages.is_empty());
        settings.start_page.background = "#1a3BC0".into();
        settings.start_page.shortcuts = Some(Vec::new());
        normalize(&mut settings);
        assert_eq!(settings.startup, "restore");
        assert_eq!(settings.start_page.shortcuts, Some(Vec::new()));
        settings.start_page.background = "url(https://example.org)".into();
        assert!(settings.start_page.validate().is_err());
        settings.reset();
        assert_eq!(settings.start_page, StartPage::default());
    }
}
