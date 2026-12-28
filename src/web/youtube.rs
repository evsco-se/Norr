//! Install the built-in player filter before the first page script. No downloaded
//! code, user-provided domains or browsing history are sent to the renderer.
use super::Tab;
use crate::navigation::{Settings, host};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Deferral, ICoreWebView2WebResourceRequestedEventArgs,
    },
};
use windows::core::HSTRING;

const HOSTS: &[&str] = &[
    "www.youtube.com",
    "youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "www.youtube-nocookie.com",
    "youtube-nocookie.com",
    #[cfg(test)]
    "norr-video.invalid",
];

pub fn supported(url: &str) -> bool {
    url.starts_with("https://") && host(url).is_some_and(|h| HOSTS.contains(&h.as_str()))
}

fn script(settings: &Settings) -> String {
    let domains: Vec<_> = HOSTS
        .iter()
        .copied()
        .filter(|name| !settings.exceptions.iter().any(|e| e == name))
        .collect();
    let allowed = serde_json::to_string(&domains).unwrap();
    let data = include_str!("../../assets/youtube-data.js");
    let player = include_str!("../../assets/youtube-player.js");
    // WebView2 also evaluates registered code in child frames. Apply the shield
    // of the top-level site only, never inject these hooks in third-party frames.
    format!(
        r#"(() => {{
        if (window !== window.top || location.protocol !== 'https:' ||
            !{allowed}.includes(location.hostname)) return;
        try {{ ({data})(); }} catch {{}}
        try {{ ({player})(); }} catch {{}}
    }})();"#
    )
}

#[derive(Default)]
pub(super) struct Registration {
    id: RefCell<Option<String>>,
    busy: Cell<bool>,
    queued: Cell<bool>,
    refresh: Cell<bool>,
    pub(super) started: Cell<bool>,
    pub(super) early_navigation: Cell<bool>,
    pending: RefCell<Vec<ICoreWebView2Deferral>>,
}

impl Registration {
    // A redirect can reach a video site before its document-start code is
    // registered. Hold the original request, preserving its method and body.
    pub(super) fn wait_if_needed(
        &self,
        url: &str,
        args: &ICoreWebView2WebResourceRequestedEventArgs,
    ) -> windows::core::Result<()> {
        if self.busy.get() && supported(url) {
            let request = unsafe { args.GetDeferral()? };
            self.pending.borrow_mut().push(request);
        }
        Ok(())
    }

    pub(super) fn release_requests(&self) {
        for request in self.pending.take() {
            let _ = unsafe { request.Complete() };
        }
    }
}

impl Tab {
    pub(super) fn start_navigation(self: &Rc<Self>) {
        self.install_video_filter(false);
        // Wait for registration for video, popups and special URLs. Normal
        // web pages can start their network round trip while the renderer boots.
        if !self.video.started.get() && self.opener.borrow().is_none() {
            let url = self.url.borrow().clone();
            if super::is_web(&url) && !supported(&url) {
                self.video.early_navigation.set(true);
                self.video.started.set(true);
                self.go(url);
            }
        }
    }

    // Registration is asynchronous. Serialize replacements and coalesce shield
    // changes so that a late callback cannot restore a previous preference.
    pub fn install_video_filter(self: &Rc<Self>, refresh: bool) {
        let (Some(a), Some(web)) = (self.owner(), self.web.get()) else {
            return;
        };
        let state = &self.video;
        if refresh {
            state.refresh.set(true);
        }
        if state.busy.replace(true) {
            state.queued.set(true);
            return;
        }
        let js = HSTRING::from(script(&a.shield(self.private).borrow()));
        let weak = Rc::downgrade(self);
        let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
            move |result, id| {
                if let Some(tab) = weak.upgrade() {
                    tab.video_ready(result.is_ok().then_some(id));
                }
                Ok(())
            },
        ));
        unsafe {
            if let Some(id) = state.id.take() {
                let _ = web.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
            }
            if web.AddScriptToExecuteOnDocumentCreated(&js, &done).is_err() {
                // A failed optional filter must not strand the tab on a blank page.
                self.video_ready(None);
            }
        }
    }

    fn video_ready(self: &Rc<Self>, id: Option<String>) {
        let state = &self.video;
        state.id.replace(id);
        state.busy.set(false);
        if state.queued.replace(false) {
            self.install_video_filter(false);
            return;
        }
        let refresh = state.refresh.replace(false);
        state.release_requests();
        if !state.started.replace(true) {
            let opener = self.opener.take();
            if let (Some(opener), Some(web)) = (opener, self.web.get()) {
                // The page that asked for this window decides what it loads.
                if opener.accept(web) {
                    return;
                }
            }
            let url = self.url.borrow().clone();
            self.go(url);
        } else if refresh {
            self.action(crate::chrome::Action::Refresh);
        }
    }

    pub fn video_filter_available(&self) -> bool {
        self.video.id.borrow().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_is_limited_to_known_https_sites_and_honors_exceptions() {
        for url in [
            "https://www.youtube.com/watch?v=example",
            "https://m.youtube.com/",
            "https://music.youtube.com/",
        ] {
            assert!(supported(url));
        }
        for url in [
            "https://www.youtube.com.example.org/",
            "https://other.example/?www.youtube.com",
            "http://www.youtube.com/",
        ] {
            assert!(!supported(url));
        }
        let mut settings = Settings::default();
        settings.toggle_protection("https://www.youtube.com/watch?v=a");
        settings.toggle_protection("https://private.example/");
        let js = script(&settings);
        assert!(!js.contains("\"www.youtube.com\""));
        assert!(js.contains("\"m.youtube.com\""));
        assert!(!js.contains("private.example"));
    }
}
