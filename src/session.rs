//! Remember open tabs between starts. Encrypted like the history, and never
//! includes private tabs. Only the first window of a profile writes it.
use super::*;
use serde::{Deserialize, Serialize};

const FILE: &str = "session.dpapi";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<Saved>,
    pub active: usize,
}

#[derive(Default)]
pub struct Saver {
    /// Keeps other windows of the same profile from writing.
    lock: RefCell<Option<std::fs::File>>,
    last: RefCell<Session>,
}

impl Session {
    fn load(dir: &std::path::Path) -> Self {
        let mut session: Self = vault::read_json(dir, FILE).unwrap_or_default();
        session.tabs.retain(|t| {
            t.url.len() <= 16_384
                && (navigation::web_url(&t.url).is_some() || web::source::valid(&t.url))
        });
        session.tabs.truncate(300);
        session
    }
}

// Put restored pins after the existing pins. Non-pinned tabs keep their
// relative order, including any tabs already open in this window.
fn append_sleeping(current: &mut Vec<Rc<Tab>>, entries: Vec<Saved>) {
    current.reserve(entries.len());
    let mut pinned = Vec::new();
    for saved in entries {
        let t = Tab::new(saved.url, false);
        if !saved.title.is_empty() {
            t.title.replace(saved.title);
        }
        t.pinned.set(saved.pinned);
        t.lazy.set(true);
        t.sleeping.set(true);
        t.loading.set(false);
        if saved.pinned {
            pinned.push(t);
        } else {
            current.push(t);
        }
    }
    if !pinned.is_empty() {
        let at = current.iter().filter(|t| t.pinned.get()).count();
        current.splice(at..at, pinned);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum StartupTab {
    Pin(usize),
    Open(String),
}

// Only an ordinary launch without a target uses the configured list. Keep
// restored pins in their original positions, even when the first URL is a pin.
fn startup_tabs(
    settings: &Settings,
    pinned: &mut Vec<Saved>,
    private: impl Fn(&str) -> bool,
) -> Vec<StartupTab> {
    let pages = &settings.startup_pages;
    match settings.startup.as_str() {
        "pages" if !pages.is_empty() => {}
        "start" | "pages" => return vec![StartupTab::Open(HOME.into())],
        _ => return Vec::new(),
    }
    // A pin saved before a privacy rule changed cannot be reused as a normal tab.
    pinned.retain(|pin| !pages.contains(&pin.url) || !private(&pin.url));
    pages
        .iter()
        .map(|url| match pinned.iter().position(|pin| pin.url == *url) {
            Some(index) => StartupTab::Pin(index),
            None => StartupTab::Open(url.clone()),
        })
        .collect()
}

impl App {
    // A profile may have started with only a private window. Opening its
    // first normal window must never replace a lock already held by us.
    pub(super) fn ensure_session_writer(&self) {
        if self.session.lock.borrow().is_none() {
            *self.session.lock.borrow_mut() =
                vault::writer_lock(&self.profile, "session.lock").ok();
        }
    }

    pub(super) fn start_session(&self, start: Option<String>, alone: bool) {
        self.ensure_session_writer();
        let first = self.session.lock.borrow().is_some();
        let old = if first && !alone {
            Session::load(&self.profile)
        } else {
            Session::default()
        };
        let restore = self.settings.borrow().startup == "restore" && !old.tabs.is_empty();
        if restore {
            if let Some(url) = start {
                // The external link will be selected immediately. Don't boot
                // the previously active tab just to hide it again.
                self.add_sleeping(old.tabs);
                self.open_mode(url, TabFocus::Foreground, false);
            } else {
                self.restore_tabs(old);
            }
            return;
        }
        // Pinned tabs always come back.
        let (mut pinned, rest): (Vec<_>, Vec<_>) = old.tabs.into_iter().partition(|t| t.pinned);
        let pages = if first && !alone && start.is_none() {
            startup_tabs(&self.settings.borrow(), &mut pinned, |url| {
                self.domains.borrow().matches(url)
            })
        } else {
            Vec::new()
        };
        self.add_sleeping(pinned);
        self.previous.replace(Some(Session {
            tabs: rest,
            active: 0,
        }));
        let mut pages = pages.into_iter();
        match pages.next() {
            None => self.open_mode(
                start.unwrap_or_else(|| self.home()),
                TabFocus::Foreground,
                false,
            ),
            Some(StartupTab::Pin(index)) => self.select(index),
            Some(StartupTab::Open(url)) => self.open_mode(url, TabFocus::Foreground, false),
        }
        // add_tab inserts background tabs immediately after the active tab
        // or the last pin. Insert back to front to preserve the user's order.
        for page in pages.rev() {
            match page {
                StartupTab::Pin(index) => {
                    let pin = self.tabs.borrow()[index].clone();
                    pin.awaken();
                }
                StartupTab::Open(url) => self.open_mode(url, TabFocus::Background, false),
            }
        }
    }

    fn add_sleeping(&self, tabs: Vec<Saved>) {
        append_sleeping(&mut self.tabs.borrow_mut(), tabs);
    }

    /// Tabs load when they are first shown, so many tabs start as fast as one.
    pub(super) fn restore_tabs(&self, session: Session) {
        let before = self.tabs.borrow().len();
        let active = session.active;
        self.add_sleeping(session.tabs);
        let n = self.tabs.borrow().len();
        if n > before {
            // Leave a tab that only shows the start page behind.
            let blank = before == 1
                && self
                    .tabs
                    .borrow()
                    .iter()
                    .any(|t| *t.url.borrow() == HOME && !t.pinned.get());
            self.select((before + active).min(n - 1));
            if blank {
                let index = self
                    .tabs
                    .borrow()
                    .iter()
                    .position(|t| *t.url.borrow() == HOME);
                if let Some(index) = index.filter(|i| *i != self.active.get()) {
                    self.close_tab(index);
                }
            }
        }
    }

    pub(super) fn save_session(&self) {
        if self.session.lock.borrow().is_none() {
            return;
        }
        let mut now = Session::default();
        // Check the rules file once per snapshot, only if there are external tabs.
        let mut domains = None;
        // A detached window is part of the same session. Persist one
        // snapshot in registry order, excluding all private content.
        let windows = windows_open();
        // Keep the last complete snapshot until drop or cancellation.
        if windows
            .iter()
            .any(|a| a.floating.get().is_some() || a.lifting.get())
        {
            return;
        }
        let front = unsafe { GetForegroundWindow() };
        let active = windows
            .iter()
            .find(|w| w.hwnd == front)
            .or_else(|| windows.first())
            .map(|w| w.hwnd);
        for window in windows
            .iter()
            .filter(|w| Rc::ptr_eq(&self.shared, &w.shared))
        {
            for (i, t) in window.tabs.borrow().iter().enumerate() {
                let url = t.url.borrow();
                if t.private || *url == HOME || url.len() > 16_384 {
                    continue;
                }
                if !url.starts_with(HOME) {
                    let rules = domains.get_or_insert_with(|| {
                        self.refresh_domains();
                        self.domains.borrow()
                    });
                    if rules.matches(&url) {
                        continue;
                    }
                }
                if active == Some(window.hwnd) && i <= window.active.get() {
                    now.active = now.tabs.len();
                }
                now.tabs.push(Saved {
                    url: url.clone(),
                    title: t.title.borrow().clone(),
                    pinned: t.pinned.get(),
                });
            }
        }
        if *self.session.last.borrow() == now {
            return;
        }
        // Keep what can still be restored until there is something newer.
        if now.tabs.is_empty()
            && self
                .previous
                .borrow()
                .as_ref()
                .is_some_and(|p| !p.tabs.is_empty())
        {
            return;
        }
        self.session.last.replace(now.clone());
        let dir = self.profile.clone();
        disk::queue(move || {
            let _ = vault::write_json(&dir, FILE, &now);
        });
    }

    pub(super) fn forget_session(&self) {
        self.previous.take();
        self.session.last.replace(Session::default());
        let file = self.profile.join(FILE);
        disk::queue(move || {
            let _ = std::fs::remove_file(file);
        });
    }
}

#[test]
fn configured_pages_reuse_pins_but_recheck_privacy() {
    let mut pinned: Vec<_> = ["private", "other", "first", "last"]
        .map(|name| Saved {
            url: format!("https://{name}.example/"),
            title: name.into(),
            pinned: true,
        })
        .into();
    let settings = Settings {
        startup: "pages".into(),
        startup_pages: ["first", "second", "private", "last"]
            .map(|name| format!("https://{name}.example/"))
            .into(),
        ..Settings::default()
    };
    let pages = startup_tabs(&settings, &mut pinned, |url| {
        url == "https://private.example/"
    });
    assert_eq!(
        pages,
        [
            StartupTab::Pin(1),
            StartupTab::Open("https://second.example/".into()),
            StartupTab::Open("https://private.example/".into()),
            StartupTab::Pin(2),
        ]
    );
    assert_eq!(pinned[0].title, "other");
    assert_eq!(pinned.len(), 3);
}

#[test]
fn built_in_start_and_empty_list_are_independent_of_home() {
    let mut settings = Settings {
        home_url: "https://home.example/".into(),
        ..Settings::default()
    };
    for mode in ["home", "restore"] {
        settings.startup = mode.into();
        assert!(startup_tabs(&settings, &mut Vec::new(), |_| false).is_empty());
    }
    settings.startup = "pages".into();
    assert_eq!(
        startup_tabs(&settings, &mut Vec::new(), |_| false),
        [StartupTab::Open(HOME.into())]
    );
    settings.startup_pages.push("https://example.org/".into());
    settings.startup = "start".into();
    assert_eq!(
        startup_tabs(&settings, &mut Vec::new(), |_| false),
        [StartupTab::Open(HOME.into())]
    );
}

#[test]
#[ignore = "Release profile measurement"]
fn restore_cost() {
    let saved: Vec<_> = (0..300)
        .map(|i| Saved {
            url: format!("https://example.org/doc/{i}"),
            title: i.to_string(),
            pinned: i % 3 == 0,
        })
        .collect();
    crate::performance::compare(
        "session.restore",
        || saved.clone(),
        |items| {
            let mut current: Vec<Rc<Tab>> = Vec::new();
            for entry in items {
                let t = Tab::new(entry.url, false);
                if !entry.title.is_empty() {
                    t.title.replace(entry.title);
                }
                t.pinned.set(entry.pinned);
                t.lazy.set(true);
                t.sleeping.set(true);
                t.loading.set(false);
                let at = if entry.pinned {
                    current.iter().filter(|x| x.pinned.get()).count()
                } else {
                    current.len()
                };
                current.insert(at, t);
            }
            current
        },
        |items| {
            let mut current = Vec::new();
            append_sleeping(&mut current, items);
            current
        },
    );
}
#[test]
fn restored_pins_preserve_order_and_tabs_stay_dormant() {
    let pin = Tab::new("https://example.org/pin".into(), false);
    pin.pinned.set(true);
    let existing = Tab::new("https://example.org/active".into(), false);
    let mut tabs = vec![pin.clone(), existing.clone()];
    let saved = (0..300)
        .map(|n| Saved {
            url: format!("https://example.org/{n}"),
            title: n.to_string(),
            pinned: n % 3 == 0,
        })
        .collect();
    append_sleeping(&mut tabs, saved);
    assert_eq!(tabs.len(), 302);
    assert!(Rc::ptr_eq(&tabs[0], &pin));
    assert!(Rc::ptr_eq(&tabs[101], &existing));
    let restored = tabs[1..101].iter().chain(&tabs[102..]);
    let order = (0..300).step_by(3).chain((0..300).filter(|n| n % 3 != 0));
    for (t, n) in restored.zip(order) {
        assert_eq!(*t.title.borrow(), n.to_string());
        assert_eq!(*t.url.borrow(), format!("https://example.org/{n}"));
        assert_eq!(t.pinned.get(), n % 3 == 0);
        assert!(t.lazy.get() && t.sleeping.get() && !t.loading.get());
        assert!(t.page().is_none() && !t.private);
    }
}
