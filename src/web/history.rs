//! Read WebView2's own history without moving the original tab.
use super::{Action, Command, Tab, TabFocus, navigation, source, string};
use serde::Deserialize;
use std::rc::Rc;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::core::w;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    current_index: usize,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    url: String,
}

fn adjacent_url(
    reply: &str,
    current: &str,
    action: Action,
    source: &source::State,
) -> Option<String> {
    let history: History = serde_json::from_str(reply).ok()?;
    let i = history.current_index;
    if history.entries.get(i)?.url != current {
        return None;
    }
    let target = match action {
        Action::Back => i.checked_sub(1)?,
        Action::Forward => i.checked_add(1)?,
        _ => return None,
    };
    let url = navigation::web_url(&history.entries.get(target)?.url)?;
    Some(source.history_url(target, url.into()))
}

impl Tab {
    // History records WebView2's original URL even in the source viewer.
    fn history_location(&self) -> Option<String> {
        let web = self.page()?;
        string(|p| unsafe { web.Source(p) }).ok()
    }

    pub(crate) fn open_history_tab(self: &Rc<Self>, action: Action, focus: TabFocus) {
        const FAILED: &str = "Det gick inte att läsa flikens historik.";
        let enabled = match action {
            Action::Back => self.back.get(),
            Action::Forward => self.forward.get(),
            _ => false,
        };
        if !enabled {
            return;
        }
        let (Some(web), Some(current)) = (self.page(), self.history_location()) else {
            return;
        };
        let document = self.document();
        let weak = Rc::downgrade(self);
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, text| {
            let Some((a, tab)) = weak.upgrade().and_then(|t| t.owner().map(|a| (a, t))) else {
                return Ok(());
            };
            if !a.is_current(&tab)
                || tab.document() != document
                || tab.history_location().as_deref() != Some(current.as_str())
            {
                return Ok(());
            }
            if hr.is_err() {
                a.post(Command::Notice(FAILED));
            } else if let Some(url) = adjacent_url(&text, &current, action, &tab.source) {
                a.post(Command::Open(url, focus, tab.private));
            }
            Ok(())
        }));
        let result = unsafe {
            web.CallDevToolsProtocolMethod(w!("Page.getNavigationHistory"), w!("{}"), &done)
        };
        if result.is_err()
            && let Some(a) = self.owner()
        {
            a.post(Command::Notice(FAILED));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::HOME;

    #[test]
    fn uses_the_current_index_even_for_repeated_urls() {
        let source = source::State::new(HOME);
        let history = r#"{"currentIndex":2,"entries":[
            {"url":"https://norr.invalid/"},{"url":"https://example.com/previous"},
            {"url":"https://norr.invalid/"},{"url":"http://localhost:9000/?q=1#next"}
        ]}"#;
        assert_eq!(
            adjacent_url(history, HOME, Action::Back, &source).as_deref(),
            Some("https://example.com/previous")
        );
        assert_eq!(
            adjacent_url(history, HOME, Action::Forward, &source).as_deref(),
            Some("http://localhost:9000/?q=1#next")
        );
        assert_eq!(
            adjacent_url(history, "https://other.test/", Action::Back, &source),
            None
        );
    }

    #[test]
    fn source_mode_only_follows_the_original_history_entry() {
        let source = source::State::new("view-source:https://example.org/");
        let history = r#"{"currentIndex":1,"entries":[
            {"url":"https://example.org/"},{"url":"https://norr.invalid/"},
            {"url":"https://example.org/"}]}"#;
        assert_eq!(
            adjacent_url(history, HOME, Action::Back, &source).as_deref(),
            Some("view-source:https://example.org/")
        );
        assert_eq!(
            adjacent_url(history, HOME, Action::Forward, &source).as_deref(),
            Some("https://example.org/")
        );
    }

    #[test]
    fn ignores_missing_or_unsafe_history_entries() {
        let source = source::State::new(HOME);
        let one = r#"{"currentIndex":0,"entries":[{"url":"https://norr.invalid/"}]}"#;
        assert_eq!(adjacent_url(one, HOME, Action::Back, &source), None);
        assert_eq!(adjacent_url(one, HOME, Action::Forward, &source), None);
        assert_eq!(adjacent_url("{}", HOME, Action::Forward, &source), None);
        for url in [
            "about:blank",
            "file:///test",
            "https://user:pass@example.org/",
        ] {
            let reply = serde_json::json!({"currentIndex":1, "entries":[{"url":url},{"url":HOME}]});
            assert_eq!(
                adjacent_url(&reply.to_string(), HOME, Action::Back, &source),
                None
            );
        }
    }
}
