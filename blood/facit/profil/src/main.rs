//! norr-facit-profil IN UT
//!
//! Varje rad i IN är ett JSON-objekt med `op` och indata. Varje rad i UT är svaret från Norrs
//! egen Rust-kod. `blood/norr/tools/facit_profil.blood` läser samma fil och skriver sina svar i
//! samma form.
#![allow(dead_code, unused_imports)]
use serde_json::{Value, json};
use std::path::Path;

#[path = "../../../../src/history.rs"]
mod history;
#[path = "../../../../src/navigation.rs"]
mod navigation;
#[path = "../../../../src/privacy.rs"]
mod privacy;
#[path = "../../../../src/suggest.rs"]
mod suggest;

mod routing {
    use url::Url;
    include!(concat!(env!("OUT_DIR"), "/routing.rs"));
}
mod interface {
    include!(concat!(env!("OUT_DIR"), "/interface.rs"));
}
mod i18n {
    include!(concat!(env!("OUT_DIR"), "/i18n.rs"));
    pub fn tr(text: &str) -> &str {
        text
    }
}
mod start {
    use crate::{navigation, navigation::Settings};
    include!(concat!(env!("OUT_DIR"), "/start.rs"));
}
mod web {
    pub const HOME: &str = "https://norr.invalid/";
    include!(concat!(env!("OUT_DIR"), "/web.rs"));
    pub mod source {
        use super::is_web;
        use crate::navigation;
        const PREFIX: &str = "view-source:";
        include!(concat!(env!("OUT_DIR"), "/source.rs"));
    }
}
mod session {
    use crate::{navigation, navigation::Settings, web, web::HOME};
    use serde::{Deserialize, Serialize};
    include!(concat!(env!("OUT_DIR"), "/session.rs"));

    pub fn start_tabs(settings: &Settings, mut pinned: Vec<Saved>) -> Vec<String> {
        startup_tabs(settings, &mut pinned, |_| false)
            .into_iter()
            .map(|tab| match tab {
                StartupTab::Pin(i) => format!("pin {i}"),
                StartupTab::Open(url) => url,
            })
            .collect()
    }
}
mod scripts {
    use serde_json::Value;
    const INVALID_REPLY: &str = "Sidan gav inget giltigt svar.";
    include!(concat!(env!("OUT_DIR"), "/scripts.rs"));

    pub fn target(by: &str, text: &str) -> (bool, bool) {
        (locator(by, text), valid_pick(by, text))
    }
    pub fn answer(raw: &str) -> Result<Value, String> {
        page_result(raw)
    }
    /// Skriptet som Norr sparar det, och koden för att köra det.
    pub fn recipe(raw: &str, site: &str, token: &str) -> Option<(Recipe, Result<(), String>, Result<String, String>)> {
        let recipe: Recipe = serde_json::from_str(raw).ok()?;
        let checked = validate(&recipe);
        let code = run(site, &recipe, token);
        Some((recipe, checked, code))
    }
    pub fn all(raw: &str) -> Result<(), String> {
        validate_all(&serde_json::from_str::<Vec<Recipe>>(raw).map_err(|_| "fel format")?)
    }
}
mod lists {
    include!(concat!(env!("OUT_DIR"), "/lists.rs"));

    pub fn answer(text: &str) -> (bool, String) {
        (plausible(text), compatible(text))
    }
}

/// Lagringen ingår inte här. Den jämförs för sig, mot riktiga profiler.
mod database {
    pub mod preferences {
        pub fn save(_: &std::path::Path, _: crate::navigation::Settings) {}
    }
    pub mod activity {
        use crate::history::Entry;
        use std::path::Path;
        pub fn edit_history(_: &Path, _: bool, _: impl FnOnce(&mut Vec<Entry>)) {}
        pub fn forget_since(_: &Path, _: u64) {}
        pub fn clear_history(_: &Path) {}
    }
}
mod vault {
    use serde::{Serialize, de::DeserializeOwned};
    use std::{fs, io, path::Path};
    pub fn read_json<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> io::Result<T> {
        match fs::read(dir.join(name)) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(e),
        }
    }
    pub fn write_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> io::Result<()> {
        fs::write(dir.join(name), serde_json::to_vec(value)?)
    }
    pub fn writer_lock(_: &Path, _: &str) -> Result<(), &'static str> {
        Ok(())
    }
}

fn text<'a>(q: &'a Value, name: &str) -> &'a str {
    q[name].as_str().unwrap_or_default()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn settings(q: &Value) -> Value {
    let Ok(mut s) = serde_json::from_value::<navigation::Settings>(q["start"].clone()) else {
        return json!("ogiltig");
    };
    s.normalize();
    let loaded = serde_json::to_value(&s).unwrap();
    let mut errors = Vec::new();
    for step in list(&q["set"]) {
        let name = step[0].as_str().unwrap();
        match name {
            "!reset" => s.reset(),
            "!protect" => s.toggle_protection(step[1].as_str().unwrap()),
            _ => errors.push(s.set(name, &step[1]).err()),
        }
    }
    json!({
        "loaded": loaded,
        "errors": errors,
        "final": s,
        "engine": s.engine(),
        "name": s.engine_name(),
        "protects": list(&q["pages"]).iter().map(|p| s.protected(p.as_str().unwrap())).collect::<Vec<_>>(),
    })
}

fn bookmarks(q: &Value) -> Value {
    let mut s = navigation::Settings {
        bookmarks: serde_json::from_value(q["start"].clone()).unwrap(),
        ..Default::default()
    };
    s.normalize();
    let loaded = s.bookmarks.clone();
    let mut results = Vec::new();
    for step in list(&q["do"]) {
        results.push(match text(step, "do") {
            "toggle" => {
                s.toggle_bookmark(text(step, "url"), text(step, "title"));
                Value::Null
            }
            "put" => {
                let at = step["at"].as_u64().map(|i| i as usize);
                json!(s.set_bookmark(at, text(step, "url"), text(step, "title"), text(step, "folder")).err())
            }
            "import" => json!(s.import(serde_json::from_value(step["items"].clone()).unwrap())),
            _ => json!(s.is_bookmarked(text(step, "url"))),
        });
    }
    let bar: Vec<Value> = s
        .bar_entries()
        .map(|entry| match entry {
            Ok(i) => json!(i),
            Err(folder) => json!(folder),
        })
        .collect();
    json!({"loaded": loaded, "results": results, "final": s.bookmarks, "bar": bar})
}

fn private(q: &Value) -> Value {
    let dir = std::env::temp_dir().join(format!("norr-facit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("private-domains.dpapi");
    let _ = std::fs::remove_file(&file);
    if let Some(raw) = q["file"].as_str() {
        std::fs::write(&file, raw).unwrap();
    }
    let mut domains = privacy::Domains::load(&dir);
    let results: Vec<Value> = list(&q["do"])
        .iter()
        .map(|step| {
            let value = step[1].as_str().unwrap();
            match step[0].as_str().unwrap() {
                "add" => json!(domains.add(&dir, value).err()),
                "remove" => json!(domains.remove(&dir, value).err()),
                _ => json!(domains.matches(value)),
            }
        })
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    json!({"results": results, "names": domains.available().then(|| domains.entries())})
}

fn history(q: &Value) -> Value {
    let mut h = history::History::default();
    for visit in list(&q["do"]) {
        h.record(visit[0].as_str().unwrap(), visit[1].as_str().unwrap());
    }
    json!(h.entries().iter().map(|e| json!([e.url, e.title, e.count])).collect::<Vec<_>>())
}

fn suggestions(q: &Value) -> Value {
    let bookmarks: Vec<navigation::Bookmark> = serde_json::from_value(q["bookmarks"].clone()).unwrap();
    let visits = list(&q["visits"]).iter().map(|v| suggest::Visit {
        url: text(v, "url"),
        title: text(v, "title"),
        visited: v["visited"].as_u64().unwrap(),
        count: v["count"].as_u64().unwrap() as u32,
    });
    let hits = suggest::rank(text(q, "text"), visits, &bookmarks, q["now"].as_u64().unwrap());
    let rest = hits.first().and_then(|best| suggest::complete(text(q, "text"), best));
    json!({
        "hits": hits.iter().map(|h| json!([h.title, h.url, h.bookmark])).collect::<Vec<_>>(),
        "complete": rest,
    })
}

/// Koden för sidan är lång och alltid densamma. Därför jämförs summan och slutet.
fn outcome<T: Into<Value>>(result: Result<T, String>) -> Value {
    match result.map(Into::into) {
        Ok(Value::String(code)) => {
            let sum = code.bytes().fold(0u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619));
            let tail: String = code.rsplit_once("...").map_or(code.as_str(), |(_, tail)| tail).to_owned();
            json!({"ok": [code.len(), sum, tail]})
        }
        Ok(value) => json!({"ok": value}),
        Err(error) => json!({"error": error}),
    }
}

fn answer(q: &Value) -> Value {
    let t = text(q, "text");
    match text(q, "op") {
        "resolve" => json!(navigation::resolve_with(t, text(q, "engine"))),
        "web_url" => json!(navigation::web_url(t).map(String::from)),
        "host" => json!(navigation::host(t)),
        "display" => json!([navigation::display(t), navigation::page_name(t)]),
        "template" => json!(navigation::search_template(t)),
        "restorable" => json!(session::restorable(t)),
        "settings" => settings(q),
        "bookmarks" => bookmarks(q),
        "chromium" => json!(navigation::chromium_bookmarks(t)),
        "history" => history(q),
        "suggest" => suggestions(q),
        "private" => private(q),
        "start_tabs" => {
            let mut s: navigation::Settings = serde_json::from_value(q["settings"].clone()).unwrap();
            s.normalize();
            json!(session::start_tabs(&s, serde_json::from_value(q["pinned"].clone()).unwrap()))
        }
        "list" => json!(lists::answer(t)),
        "origin" => json!(scripts::origin(t)),
        "target" => json!(scripts::target(text(q, "by"), t)),
        "file_name" => json!(scripts::file_name(t)),
        "recipe" => match scripts::recipe(t, text(q, "site"), text(q, "token")) {
            Some((recipe, checked, code)) => json!({"recipe": recipe, "error": checked.err(), "run": outcome(code)}),
            None => json!("ogiltig"),
        },
        "recipes" => json!(scripts::all(t).err()),
        "call" => outcome(scripts::page_call(text(q, "site"), text(q, "token"), text(q, "name"), &q["args"])),
        "pick" => outcome(scripts::pick(text(q, "site"), text(q, "token"), text(q, "name"))),
        "reply" => outcome(scripts::answer(t)),
        op => panic!("okänd op {op}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let input = std::fs::read_to_string(Path::new(&args[0])).unwrap();
    let mut out = String::new();
    for line in input.lines() {
        out += &answer(&serde_json::from_str(line).unwrap()).to_string();
        out.push('\n');
    }
    std::fs::write(&args[1], out).unwrap();
}
