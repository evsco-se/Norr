//! Chromium renders view-source: as inert text with line numbers and syntax
//! highlighting. WebView2 omits the prefix from Source and navigation events.
use super::{Command, Tab, TabFocus, is_web, navigation};
use std::cell::{Cell, RefCell};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{BOOL, HSTRING, Interface};

const PREFIX: &str = "view-source:";
// The built-in viewer assumes a white WebView background. Norr uses a dark
// one. Keep the engine's line numbering, links and wrapping control.
const THEME: &str = r#"
(() => {
    if (!document.querySelector('td.line-number')) return;
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(`
      :root { color-scheme: dark; background: #171821; color: #e5e4f2; accent-color: #c3acff }
      body, table { font: 14px/1.5 Consolas, monospace }
      .line-number, .line-gutter-backdrop, form { background: #252733; color: #bfbfce; border-color: #393b4a }
      .line-content { padding-inline-start: 10px; color: #e5e4f2 }
      .html-tag { color: #c3acff }
      .html-attribute-name { color: #f7bb8d }
      .html-attribute-value { color: #8fe1c4 }
      .html-comment, .html-doctype { color: #bfbfce }
      a { color: #87caff }
    `);
    document.adoptedStyleSheets = [sheet];
})();
"#;

fn target(url: &str) -> Option<url::Url> {
    let inner = url.strip_prefix(PREFIX)?;
    if !is_web(inner) {
        return None;
    }
    let mut page = navigation::web_url(inner)?;
    page.set_fragment(None);
    Some(page)
}

pub(crate) fn valid(url: &str) -> bool {
    target(url).is_some()
}

pub(super) fn title(url: &str) -> Option<String> {
    let host = navigation::host(url.strip_prefix(PREFIX)?)?;
    Some(format!("Källkod – {host}"))
}

// Source is only opened as the first entry in a new tab. A normal navigation
// to the same URL is a different document and must lose the source marker.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    Initial,
    Source,
    Away,
    Returning,
}

pub(super) struct State {
    mode: Cell<Mode>,
    first: RefCell<String>,
}

impl State {
    pub(super) fn new(url: &str) -> Self {
        let (mode, first) = match target(url) {
            Some(page) => (Mode::Initial, String::from(page)),
            None => (Mode::Normal, String::new()),
        };
        Self {
            mode: Cell::new(mode),
            first: RefCell::new(first),
        }
    }

    pub(super) fn starting(
        &self,
        url: String,
        args: &ICoreWebView2NavigationStartingEventArgs,
    ) -> String {
        use Mode::*;
        match self.mode.get() {
            Normal => return url,
            // The address bar may have replaced the request while WebView2
            // was still being created.
            Initial if *self.first.borrow() == url => self.mode.set(Source),
            Initial => self.mode.set(Normal),
            _ => unsafe {
                let mut redirect = BOOL::default();
                let mut kind = COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
                let known = args
                    .cast::<ICoreWebView2NavigationStartingEventArgs3>()
                    .and_then(|a| a.NavigationKind(&mut kind))
                    .is_ok();
                if args.IsRedirected(&mut redirect).is_ok()
                    && !redirect.as_bool()
                    && (!known || kind != COREWEBVIEW2_NAVIGATION_KIND_RELOAD)
                {
                    let history = !known || kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD;
                    self.mode.set(if history && *self.first.borrow() == url {
                        Returning
                    } else {
                        Away
                    });
                }
            },
        }
        self.display(url)
    }

    pub(super) fn blocked(&self) -> bool {
        matches!(
            self.mode.get(),
            Mode::Initial | Mode::Source | Mode::Returning
        )
    }

    pub(super) fn display(&self, url: String) -> String {
        if self.mode.get() == Mode::Source {
            format!("{PREFIX}{url}")
        } else {
            url
        }
    }

    pub(super) fn history_url(&self, index: usize, url: String) -> String {
        if index == 0 && self.mode.get() != Mode::Normal && *self.first.borrow() == url {
            format!("{PREFIX}{url}")
        } else {
            url
        }
    }

    // Never let a source document inherit the site's credentials or scripts.
    pub(super) fn actual(&self, url: String) -> Option<String> {
        (!self.blocked()).then_some(url)
    }
}

impl Tab {
    pub(crate) fn is_source(&self) -> bool {
        self.source.blocked()
    }

    pub(crate) fn view_source(&self) {
        let Some(a) = self.owner() else { return };
        if self.source.blocked() {
            return;
        }
        let Some(mut page) = self
            .actual_url()
            .filter(|url| url == &*self.url.borrow())
            .and_then(|url| navigation::web_url(&url))
        else {
            a.post(Command::Notice(
                "Det går inte att visa källkoden för den här sidan.",
            ));
            return;
        };
        page.set_fragment(None);
        a.post(Command::Open(
            format!("{PREFIX}{page}"),
            TabFocus::Foreground,
            self.private,
        ));
    }

    pub(super) fn source_loaded(&self) {
        use Mode::*;
        let state = &self.source;
        match state.mode.get() {
            Normal | Initial => {}
            Source => {
                state.first.replace(self.page.borrow().clone());
            }
            Away | Returning if self.back.get() => state.mode.set(Away),
            Returning if *state.first.borrow() == *self.page.borrow() => {
                state.mode.set(Source);
                let url = state.display(self.page.borrow().clone());
                self.title.replace(super::label(&url));
                self.url.replace(url);
            }
            Away | Returning => {
                // A navigation replaced the first history entry.
                state.mode.set(Normal);
                state.first.take();
            }
        }
        if state.mode.get() == Source
            && let Some(web) = self.page()
        {
            let _ = unsafe { web.ExecuteScript(&HSTRING::from(THEME), None) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_source_prefix_with_a_web_target_is_allowed() {
        assert!(valid("view-source:https://norr.invalid/"));
        assert!(valid("view-source:http://localhost:9000/test?q=1"));
        for input in [
            "https://example.org/",
            "view-source:file:///test",
            "view-source:javascript:alert(1)",
            "view-source:https://user:pass@example.org/",
            "view-source:view-source:https://example.org/",
        ] {
            assert!(!valid(input));
        }
    }

    #[test]
    fn source_cannot_be_a_script_or_password_target() {
        let page = "https://example.org/";
        let source = State::new("view-source:https://example.org/");
        assert_eq!(source.actual(page.into()), None);
        source.mode.set(Mode::Source);
        assert_eq!(source.actual(page.into()), None);
        assert_eq!(
            source.display(page.into()),
            "view-source:https://example.org/"
        );
        assert_eq!(
            title(&source.display(page.into())).unwrap(),
            "Källkod – example.org"
        );
        source.mode.set(Mode::Away);
        assert_eq!(source.actual(page.into()).as_deref(), Some(page));
        assert_eq!(source.display(page.into()), page);
        source.mode.set(Mode::Returning);
        assert_eq!(source.actual(page.into()), None);
    }
}
