//! Keep the filter lists fresh. Lists are downloaded as plain text over HTTPS
//! and compiled on a background thread. The built-in lists remain in use until
//! a complete replacement is ready, and whenever anything fails.
mod cache;
pub use cache::EngineData;

use crate::{navigation::Settings, scripts::ai};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub struct List {
    pub id: &'static str,
    pub name: &'static str,
    url: &'static str,
}

const LISTS: [List; 6] = [
    List {
        id: "easylist",
        name: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
    },
    List {
        id: "easyprivacy",
        name: "EasyPrivacy",
        url: "https://easylist.to/easylist/easyprivacy.txt",
    },
    List {
        id: "ublock-filters",
        name: "uBlock filters",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.txt",
    },
    List {
        id: "ublock-privacy",
        name: "uBlock privacy",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.txt",
    },
    List {
        id: "ublock-unbreak",
        name: "uBlock unbreak",
        url: "https://ublockorigin.github.io/uAssets/filters/unbreak.txt",
    },
    List {
        id: "swedish",
        name: "Frellwits svenska filter",
        url: "https://raw.githubusercontent.com/lassekongo83/Frellwits-filter-lists/master/Frellwits-Swedish-Filter.txt",
    },
];
const FOLDER: &str = "filters";
const ENGINE: &str = "engine.dat";
const META: &str = "status.json";
const MAX_LIST: usize = 12 * 1024 * 1024;
const MAX_ENGINE: u64 = 64 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(4 * 24 * 3600);

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    /// Milliseconds since 1970. 0 while only the built-in lists are in use.
    pub updated: u64,
    pub names: Vec<String>,
    pub ids: Vec<String>,
    pub error: Option<String>,
}

pub enum Ready {
    Engine(EngineData, Status),
    Failed(String),
}

static RESULT: Mutex<Option<Ready>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn busy() -> bool {
    BUSY.load(Ordering::Relaxed)
}

pub fn take() -> Option<Ready> {
    RESULT.lock().ok()?.take()
}

fn selected(settings: &Settings) -> Vec<&'static List> {
    LISTS
        .iter()
        .filter(|list| match list.id {
            "swedish" => settings.filter_swedish,
            id if id.starts_with("ublock") => settings.filter_ublock,
            _ => true,
        })
        .collect()
}

pub fn status(dir: &Path) -> Status {
    fs::read(dir.join(FOLDER).join(META))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Time for a download, or did the user change which lists to use?
pub fn due(status: &Status, settings: &Settings) -> bool {
    let age = SystemTime::now()
        .duration_since(UNIX_EPOCH + Duration::from_millis(status.updated))
        .unwrap_or(MAX_AGE);
    age >= MAX_AGE || status.ids != ids(&selected(settings))
}

fn ids(lists: &[&'static List]) -> Vec<String> {
    lists.iter().map(|l| l.id.to_owned()).collect()
}

fn run(notify: impl FnOnce() + Send + 'static, work: impl FnOnce() -> Ready + Send + 'static) {
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let ready = work();
        if let Ok(mut slot) = RESULT.lock() {
            *slot = Some(ready);
        }
        BUSY.store(false, Ordering::Relaxed);
        notify();
    });
}

/// Load the last compiled download without delaying the first window.
pub fn load(dir: &Path, status: Status, notify: impl FnOnce() + Send + 'static) {
    let file = dir.join(FOLDER).join(ENGINE);
    if status.updated == 0 || !fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_ENGINE) {
        return;
    }
    run(notify, move || match EngineData::load(&file) {
        Ok(bytes) => Ready::Engine(bytes, status),
        Err(_) => Ready::Failed("Det gick inte att läsa de hämtade filterlistorna.".into()),
    });
}

pub fn update(dir: &Path, settings: &Settings, notify: impl FnOnce() + Send + 'static) {
    let lists = selected(settings);
    let dir = dir.join(FOLDER);
    run(notify, move || {
        build(&dir, &lists).unwrap_or_else(Ready::Failed)
    });
}

fn build(dir: &Path, lists: &[&'static List]) -> Result<Ready, String> {
    fs::create_dir_all(dir).map_err(|_| "Det gick inte att skapa filtermappen.")?;
    let mut set = adblock::FilterSet::new(false);
    let mut names = Vec::new();
    let mut missing = Vec::new();
    for list in lists {
        match text(dir, list) {
            Some(text) => {
                let ublock = list.id != "easylist" && list.id != "easyprivacy";
                let text = if ublock { compatible(&text) } else { text };
                set.add_filter_list(text, Default::default());
                names.push(list.name.to_owned());
            }
            // Without both main lists the built-in ones give better protection.
            None if list.id.starts_with("easy") => {
                return Err(format!(
                    "Det gick inte att hämta {}. Norr fortsätter med de listor som redan används.",
                    list.name
                ));
            }
            None => missing.push(list.name),
        }
    }
    let bytes = adblock::Engine::new_with_filter_set(set).serialize();
    let status = Status {
        updated: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        names,
        ids: ids(lists),
        error: (!missing.is_empty())
            .then(|| format!("Kunde inte hämta {}.", missing.join(" och "))),
    };
    let meta = serde_json::to_vec(&status).map_err(|e| e.to_string())?;
    Settings::write_profile_file(dir, ENGINE, &bytes)
        .and_then(|_| Settings::write_profile_file(dir, META, &meta))
        .map_err(|_| "Det gick inte att spara filterlistorna.")?;
    Ok(Ready::Engine(bytes.into(), status))
}

fn plausible(text: &str) -> bool {
    let start = text.trim_start_matches('\u{feff}').trim_start();
    (start.starts_with("[Adblock") || start.starts_with('!')) && text.lines().count() > 20
}

/// A fresh copy, or the previous download when the server can't be reached.
fn text(dir: &Path, list: &List) -> Option<String> {
    let file: PathBuf = dir.join(format!("{}.txt", list.id));
    if let Some(text) = ai::download(list.url, MAX_LIST)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|text| plausible(text))
    {
        let _ = fs::write(&file, &text);
        return Some(text);
    }
    fs::read_to_string(file).ok().filter(|text| plausible(text))
}

fn condition(text: &str) -> bool {
    text.split("||").any(|part| {
        part.split("&&").all(|term| {
            let term = term.trim().trim_matches(['(', ')']);
            let (negated, name) = match term.strip_prefix('!') {
                Some(name) => (true, name),
                None => (false, term),
            };
            // Norr is Chromium, but is neither uBlock Origin nor AdGuard.
            matches!(name, "env_chromium" | "cap_user_stylesheet" | "true") != negated
        })
    })
}

/// uBlock's lists have sections for other browsers, and rules that replace a
/// script with a stand-in. Blocking those outright could break a website, so
/// leave both out and keep the ordinary rules.
fn compatible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut stack: Vec<bool> = Vec::new();
    for line in text.lines() {
        if let Some(expr) = line.strip_prefix("!#if ") {
            stack.push(condition(expr));
        } else if line.starts_with("!#else") {
            if let Some(last) = stack.last_mut() {
                *last = !*last;
            }
        } else if line.starts_with("!#endif") {
            stack.pop();
        } else if stack.iter().all(|on| *on)
            && !line.starts_with('!')
            && !line.contains("redirect=")
            && !line.contains("##+js(")
        {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_rules_that_apply_to_norr() {
        let text = "! Title\n||a.example^\n!#if env_firefox\n||b.example^\n!#else\n||c.example^\n!#endif\n\
            !#if env_chromium && !adguard\n||d.example^\n!#if env_mobile\n||e.example^\n!#endif\n!#endif\n\
            ||f.example/x.js$script,redirect=noop.js\nsite.example##+js(aopr, x)\nsite.example##.ad\n";
        assert_eq!(
            compatible(text),
            "||a.example^\n||c.example^\n||d.example^\nsite.example##.ad\n"
        );
    }

    #[test]
    fn list_choice_and_age_decide_when_to_update() {
        let mut settings = Settings::default();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let mut status = Status {
            updated: now,
            ids: ids(&selected(&settings)),
            ..Default::default()
        };
        assert!(!due(&status, &settings));
        settings.filter_swedish = false;
        assert!(due(&status, &settings));
        settings.filter_swedish = true;
        status.updated = now - 5 * 24 * 3600 * 1000;
        assert!(due(&status, &settings));
        assert!(due(&Status::default(), &settings));
    }

    #[test]
    fn rejects_error_pages() {
        assert!(!plausible("<!doctype html><title>404</title>"));
        assert!(!plausible("! Title: short\n||a^\n"));
        assert!(plausible(&format!(
            "! Title\n{}",
            "||a.example^\n".repeat(30)
        )));
    }
}
