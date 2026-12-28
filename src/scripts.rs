//! Manual, origin-bound automations. JavaScript runs in a panel worker.
//! Page messages (including picker output) remain untrusted UI data.
pub mod ai;
pub mod store;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};
use url::Url;

const MAX_FILE: usize = 2 * 1024 * 1024;
const FILE: &str = "scripts.json";
const TOOLS: &str = include_str!("../assets/script-tools.js");
const ELEMENTS: &str = include_str!("../assets/script-elements.js");
const PAGE: &str = include_str!("../assets/code-page.js");
const OVERLAY_STATE: &str = include_str!("../assets/code-overlay-state.js");
const RUN: &str = include_str!("../assets/run-steps.js");
const PICK: &str = include_str!("../assets/picker.js");
pub const CANCEL: &str = "window.dispatchEvent(new Event('norr:cancel-steps'))";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: String,
    pub name: String,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub kind: String,
    #[serde(default = "legacy_locator")]
    pub by: String,
    #[serde(default)]
    pub selector: String,
    #[serde(default)]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u32>,
    #[serde(default)]
    pub optional: bool,
}

fn legacy_locator() -> String {
    "css".into()
}

pub fn origin(site: &str) -> Option<String> {
    if site.contains(char::is_control) {
        return None;
    }
    let url = Url::parse(site).ok()?;
    let host = url.host_str()?.trim_end_matches('.');
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || host.is_empty()
        || matches!(host, "invalid" | "internal")
        || host.ends_with(".invalid")
        || host.ends_with(".internal")
    {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

// Limit CSS to common locator patterns. In particular, no lists, escapes,
// value matching, state/relational pseudo-classes or unbounded nesting.
fn ident(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-'))
        .unwrap_or(text.len());
    &text[..end]
}

fn attribute(text: &str) -> Option<&str> {
    if let Some(tail) = text.strip_prefix("href]") {
        return Some(tail);
    }
    let name = ident(text);
    if !matches!(
        name,
        "id" | "class" | "name" | "type" | "role" | "aria-label" | "title" | "placeholder"
    ) && !(name.starts_with("data-") && name.len() > 5)
    {
        return None;
    }
    let mut rest = text[name.len()..].trim_start();
    if let Some(value) = rest.strip_prefix('=') {
        rest = value.trim_start();
        if let Some(q @ ('"' | '\'')) = rest.chars().next() {
            let (literal, tail) = rest[1..].split_once(q)?;
            if literal.contains(['\\', '<', '>']) {
                return None;
            }
            rest = tail;
        } else {
            let value = ident(rest);
            if value.is_empty() || value.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            rest = &rest[value.len()..];
        }
    }
    rest.trim_start().strip_prefix(']')
}

fn selector_ok(text: &str) -> bool {
    if text.chars().count() > 512 || text.contains(char::is_control) {
        return false;
    }
    let mut rest = text.trim();
    for _ in 0..32 {
        let start = rest;
        if rest.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            rest = &rest[ident(rest).len()..];
        }
        loop {
            if let Some(tail) = rest.strip_prefix(['#', '.']) {
                let name = ident(tail);
                if name.trim_start_matches('-').is_empty()
                    || name
                        .trim_start_matches('-')
                        .starts_with(|c: char| c.is_ascii_digit())
                {
                    return false;
                }
                rest = &tail[name.len()..];
            } else if let Some(tail) = rest.strip_prefix('[') {
                let Some(tail) = attribute(tail) else {
                    return false;
                };
                rest = tail;
            } else if let Some(tail) = rest
                .strip_prefix(":nth-of-type(")
                .or_else(|| rest.strip_prefix(":nth-child("))
            {
                let Some((index, tail)) = tail.split_once(')') else {
                    return false;
                };
                if !matches!(index.parse::<u32>(), Ok(1..=1_000_000)) {
                    return false;
                }
                rest = tail;
            } else {
                break;
            }
        }
        if rest == start {
            return false;
        }
        if rest.is_empty() {
            return true;
        }
        if let Some(tail) = rest.trim_start().strip_prefix('>') {
            rest = tail.trim_start();
        } else if rest.starts_with(' ') {
            rest = rest.trim_start();
        } else {
            return false;
        }
    }
    false
}

fn literal(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text == text.trim()
        && !text.contains(char::is_control)
        && text.chars().count() <= max
}

fn locator(by: &str, text: &str) -> bool {
    match by {
        "css" => selector_ok(text),
        "id" => {
            let id = text.strip_prefix('#').unwrap_or(text);
            literal(text, 160) && !id.is_empty() && !id.starts_with(char::is_whitespace)
        }
        "button" | "label" | "name" | "placeholder" | "testid" => literal(text, 160),
        _ => false,
    }
}

// Pickers may only return a structural locator. Descriptive text is a
// user-supplied target, never a result to be copied out of a page.
pub fn valid_pick(by: &str, text: &str) -> bool {
    matches!(by, "css" | "id" | "name" | "testid") && locator(by, text)
}

fn action(kind: &str) -> bool {
    matches!(
        kind,
        "wait" | "click" | "hide" | "highlight" | "scroll" | "focus" | "fill" | "select"
    )
}

fn valid_step(step: &Step) -> bool {
    if step.kind == "wait" && step.selector.is_empty() {
        return step.by == "css"
            && !step.optional
            && step.timeout.unwrap_or_default() == 0
            && matches!(step.value.parse::<u32>(), Ok(50..=5000));
    }
    if !action(&step.kind)
        || step.timeout.is_some_and(|ms| ms > 10_000)
        || !locator(&step.by, &step.selector)
    {
        return false;
    }
    match step.kind.as_str() {
        "fill" => step.value.chars().count() <= 2000 && !step.value.contains('\0'),
        "select" => literal(&step.value, 256),
        _ => step.value.is_empty(),
    }
}

pub(super) fn validate(recipe: &Recipe) -> Result<(), String> {
    if !(1..=64).contains(&recipe.id.len())
        || !recipe
            .id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        || recipe.name.trim().is_empty()
        || recipe.name.chars().count() > 80
        || recipe.name.contains(char::is_control)
    {
        return Err("Ange ett skriptnamn på högst 80 tecken och ett giltigt id.".into());
    }
    if origin(&recipe.origin).as_ref() != Some(&recipe.origin) {
        return Err("Välj en vanlig webbplats för skriptet.".into());
    }
    if let Some(code) = &recipe.code {
        if !recipe.steps.is_empty()
            || code.trim().is_empty()
            || code.contains('\0')
            || code.len() > 128 * 1024
        {
            return Err("Ange JavaScript utan visuella steg, högst 128 kB.".into());
        }
        return Ok(());
    }
    if !(1..=30).contains(&recipe.steps.len()) {
        return Err("Ett skript behöver 1–30 steg.".into());
    }
    for (i, step) in recipe.steps.iter().enumerate() {
        if !valid_step(step) {
            return Err(format!(
                "Kontrollera åtgärd, mål, värde och väntetid i steg {}.",
                i + 1
            ));
        }
    }
    Ok(())
}

fn validate_all(recipes: &[Recipe]) -> Result<(), String> {
    if recipes.len() > 100 {
        return Err("Du kan spara högst 100 skript.".into());
    }
    let mut ids = HashSet::new();
    for recipe in recipes {
        validate(recipe)?;
        if !ids.insert(&recipe.id) {
            return Err("Flera skript har samma id.".into());
        }
    }
    Ok(())
}

pub fn load(dir: &Path) -> Result<Vec<Recipe>, String> {
    let file = match File::open(dir.join(FILE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => result.map_err(|e| e.to_string())?,
    };
    let mut data = Vec::new();
    file.take(MAX_FILE as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > MAX_FILE {
        return Err("Skriptfilen är för stor.".into());
    }
    let scripts: Vec<Recipe> =
        serde_json::from_slice(&data).map_err(|_| "Skriptfilen har fel format.")?;
    validate_all(&scripts)?;
    Ok(scripts)
}

pub fn save(dir: &Path, recipes: &[Recipe]) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    validate_all(recipes)?;
    let data = serde_json::to_vec(recipes).map_err(|e| e.to_string())?;
    if data.len() > MAX_FILE {
        return Err("Skripten får tillsammans vara högst 2 MB.".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = dir.join(format!(
        ".scripts-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = File::create_new(&temp).map_err(|e| e.to_string())?;
    let written = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|_| fs::rename(&temp, dir.join(FILE))) {
        let _ = fs::remove_file(temp);
        return Err(e.to_string());
    }
    Ok(())
}

// The operation is one of two compile-time functions. All variable data,
// including fill text, enters as JSON literals in an ExecuteScript call.
fn inject(
    operation: &str,
    site: &str,
    token: &str,
    steps: &[impl Serialize],
) -> Result<String, String> {
    let args = serde_json::to_string(&(site, token, steps)).map_err(|e| e.to_string())?;
    let tools = TOOLS.replace("/*ELEMENTS*/", ELEMENTS);
    Ok(format!("({tools})(({operation}), ...{args})"))
}

pub fn run(site: &str, recipe: &Recipe, token: &str) -> Result<String, String> {
    validate(recipe)?;
    if recipe.code.is_some() || origin(site).as_ref() != Some(&recipe.origin) {
        return Err("Öppna webbplatsen som skriptet tillhör.".into());
    }
    inject(RUN, &recipe.origin, token, &recipe.steps)
}

// The worker can't provide executable page source. Parameters cross as JSON,
// including any text read from a file, an AI answer or a previous DOM call.
pub fn page_call(
    site: &str,
    token: &str,
    op: &str,
    args: &serde_json::Value,
) -> Result<String, String> {
    let list = args.as_array().ok_or("Ogiltiga argument.")?;
    let valid = match op {
        "title" | "remove" | "poll" => list.is_empty(),
        "overlay" => list.len() == 1 && list[0].is_object(),
        "one" | "all" | "table" | "click" | "highlight" | "scroll" | "fill" | "select" => {
            let has_value = matches!(op, "fill" | "select");
            list.len() == 1 + usize::from(has_value)
                && list[0].as_str().is_some_and(|s| {
                    s.chars().count() <= 512
                        && (selector_ok(s) || s.split(',').map(str::trim).all(selector_ok))
                })
                && (!has_value || list[1].as_str().is_some_and(|s| s.len() <= 8192))
        }
        _ => false,
    };
    if !valid {
        return Err("Okänd metod, ogiltig CSS-väljare eller fel argument.".into());
    }
    let data = serde_json::to_string(&(site, token, op, args)).map_err(|e| e.to_string())?;
    if data.len() > 96 * 1024 {
        return Err("För mycket data i ett sidanrop.".into());
    }
    if matches!(op, "poll" | "remove") {
        return Ok(format!("({OVERLAY_STATE})(...{data})"));
    }
    let page = PAGE.replace("/*ELEMENTS*/", ELEMENTS);
    Ok(format!("({page})(...{data})"))
}

/// A plain name for a data file. Scripts can never create programs.
pub fn file_name(name: &str) -> String {
    let mut clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c))
        .take(120)
        .collect();
    clean = clean.trim_matches([' ', '.']).to_owned();
    let known = [".csv", ".tsv", ".json", ".txt", ".md"];
    if !known
        .iter()
        .any(|end| clean.to_ascii_lowercase().ends_with(end))
    {
        clean.push_str(".txt");
    }
    clean
}

pub fn pick(site: &str, token: &str, kind: &str) -> Result<String, String> {
    let site = origin(site).ok_or("Öppna en webbplats först.")?;
    if kind != "inspect" && !action(kind) {
        return Err("Välj en giltig åtgärd först.".into());
    }
    // Only the requested control label crosses into the page. The picker
    // receives it as a JSON string, separate from the step and selector.
    let prompt = match kind {
        "click" => "Välj en knapp",
        "fill" => "Välj ett textfält",
        "select" => "Välj en rullista",
        "focus" => "Välj ett fält eller en knapp",
        _ => "Klicka för att välja",
    };
    let label = serde_json::json!(format!(
        "{}  ·  {}",
        crate::i18n::tr(prompt),
        crate::i18n::tr("Esc avbryter")
    ));
    let picker = format!("({PICK})({label})");
    inject(&picker, &site, token, &[serde_json::json!({"kind":kind})])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_only_save_data_files() {
        assert_eq!(file_name("rader.csv"), "rader.csv");
        assert_eq!(file_name("..\\..\\start.bat"), "start.bat.txt");
        assert_eq!(file_name("a.csv.exe"), "a.csv.exe.txt");
        assert_eq!(file_name(""), ".txt");
        assert_eq!(file_name("Åre: 2026?.JSON"), "Åre 2026.JSON");
    }

    #[test]
    fn tables_are_read_with_a_single_valid_selector() {
        let args = serde_json::json!(["#priser"]);
        assert!(page_call("https://example.org", "t", "table", &args).is_ok());
        let args = serde_json::json!(["a{}", 1]);
        assert!(page_call("https://example.org", "t", "table", &args).is_err());
    }

    fn example() -> Recipe {
        serde_json::from_str(
            r##"{
            "id": "test-1", "name": "Visa rubrik", "origin": "https://example.test",
            "steps": [{"kind":"highlight","selector":"#header > h1"}]
        }"##,
        )
        .unwrap()
    }

    #[test]
    fn javascript_and_visual_steps_have_separate_runners() {
        let mut recipe = example();
        recipe.code = Some("for (let i=0; i<10; i++) log(i);".into());
        assert!(validate(&recipe).is_err());
        recipe.steps.clear();
        assert!(validate(&recipe).is_ok());
        assert!(run(&recipe.origin, &recipe, "token").is_err());
        for code in [" ".into(), "x".repeat(131073), "x\0".into()] {
            recipe.code = Some(code);
            assert!(validate(&recipe).is_err());
        }
    }

    #[test]
    fn worker_requests_are_limited_to_known_operations_and_css() {
        use serde_json::json;
        let call = |op, args| page_call("https://example.test", "token", op, &args);
        for css in ["h1, h2", "a[href]", r#"[id="7:menu.more"]"#, "#city"] {
            assert!(call("all", json!([css])).is_ok());
        }
        for css in [
            "input[value=secret]",
            "h1, :has(input)",
            "a:visited",
            "#one,,#two",
        ] {
            assert!(call("one", json!([css])).is_err());
        }
        for op in ["vaultList", "aiAsk", "eval", "scriptRun", "readFile"] {
            assert!(call(op, json!([])).is_err());
        }
        assert!(call("poll", json!([])).unwrap().len() < 1024);
        let data = json!(["#search", "x\");window.alert('test');//"]);
        let js = call("fill", data.clone()).unwrap();
        assert!(js.contains(&data.to_string()));
        assert!(!js.contains("/*ELEMENTS*/"));
    }

    #[test]
    fn scripts_stay_on_the_exact_web_origin() {
        assert_eq!(
            origin("https://Example.TEST:443/a?q=1").as_deref(),
            Some("https://example.test")
        );
        assert_eq!(
            origin("http://[::1]:8000/home").as_deref(),
            Some("http://[::1]:8000")
        );
        for site in [
            "file:///test",
            "about:blank",
            "https://norr.invalid/",
            "https://panel.invalid./",
            "https://norr.internal/",
            "https://user:pass@example.test",
            "https://example.\ntest",
        ] {
            assert!(pick(site, "id", "click").is_err(), "{site}");
        }
        let recipe = example();
        for site in [
            "https://sub.example.test",
            "https://example.test:444",
            "http://example.test",
        ] {
            assert!(run(site, &recipe, "id").is_err());
        }
        assert!(run("https://example.test/page", &recipe, "id").is_ok());
    }

    #[test]
    fn accepts_common_locators_and_rejects_sensitive_or_malformed_queries() {
        for selector in [
            "#header",
            "main > article.feature p:nth-child(2)",
            "input[name=q]",
            r#"[aria-label="Sök på sidan"]"#,
            "button[data-next]",
            "#app > div:nth-of-type(3) > h1:nth-of-type(1)",
        ] {
            assert!(selector_ok(selector), "{selector}");
        }
        for selector in [
            "",
            "#",
            "#1",
            "#a > ",
            "#a,,#b",
            "#a>>p",
            "[name=",
            "a:not(",
            "a:visited",
            "[value=secret]",
            "*:has(input)",
            "div:nth-child(-1)",
            "script;alert(1)",
            r"\76 alue",
            "#a:checked",
        ] {
            assert!(!selector_ok(selector), "{selector}");
        }
    }

    #[test]
    fn picker_is_limited_to_known_actions_and_structural_results() {
        for (by, target) in [
            ("id", "123:a.b"),
            ("id", "#open"),
            ("name", "search[]"),
            ("testid", "more-options"),
            ("css", "section > button:nth-of-type(2)"),
        ] {
            assert!(valid_pick(by, target));
        }
        for (by, target) in [
            ("css", "[value=secret]"),
            ("id", "#"),
            ("id", "# button"),
            ("name", "hidden\nfield"),
            ("testid", " padded "),
            ("label", "Sök"),
            ("button", "Mer"),
            ("placeholder", "Sök"),
            ("text", "Hello"),
        ] {
            assert!(!valid_pick(by, target));
        }
        assert!(!valid_pick("id", &"x".repeat(161)));
        let site = "https://example.test";
        assert!(pick(site, "id", "eval").is_err());
        let code = pick(site, "token", "select").unwrap();
        let (_, arguments) = code.rsplit_once("), ...").unwrap();
        let (_, _, steps): (String, String, Vec<Step>) =
            serde_json::from_str(arguments.strip_suffix(')').unwrap()).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].kind, "select");
    }

    #[test]
    fn validates_literal_targets_values_and_wait_limits() {
        let mut step = example().steps.remove(0);
        assert_eq!(step.by, "css");
        assert_eq!(step.timeout, None);
        assert!(!step.optional);
        assert!(
            !serde_json::to_value(&step)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("timeout")
        );
        for (by, selector) in [
            ("id", "123:show"),
            ("button", "Visa fler"),
            ("label", "Sök på sidan"),
            ("name", "sort"),
            ("placeholder", "Skriv här…"),
            ("testid", "results"),
        ] {
            step.by = by.into();
            step.selector = selector.into();
            assert!(valid_step(&step));
            for bad in ["", " ", " padded", "padded ", "one\ttwo"] {
                assert!(!locator(by, bad));
            }
        }
        step.kind = "focus".into();
        step.timeout = Some(0);
        step.optional = true;
        assert!(valid_step(&step));
        step.timeout = Some(10_001);
        assert!(!valid_step(&step));
        step.timeout = Some(10_000);
        step.kind = "select".into();
        assert!(!valid_step(&step));
        step.value = "Senaste först".into();
        assert!(valid_step(&step));
        step.value = "x".repeat(257);
        assert!(!valid_step(&step));
        for invalid in [
            r#"{"kind":"wait","value":"500","by":"id"}"#,
            r#"{"kind":"wait","value":"500","optional":true}"#,
            r#"{"kind":"wait","value":"500","timeout":50}"#,
            r#"{"kind":"click","selector":"go","by":"xpath"}"#,
            r#"{"kind":"click","selector":"go","timeout":-1}"#,
            r#"{"kind":"click","selector":"go","onClick":"alert(1)"}"#,
        ] {
            assert!(!serde_json::from_str::<Step>(invalid).is_ok_and(|s| valid_step(&s)));
        }
    }

    #[test]
    fn step_code_is_fixed_and_values_are_json_data() {
        let mut recipe = example();
        recipe.steps[0].kind = "eval".into();
        assert!(run(&recipe.origin, &recipe, "id").is_err());
        recipe.steps[0].kind = "fill".into();
        recipe.steps[0].by = "label".into();
        recipe.steps[0].selector = r#"A \"quoted\" name'); alert(2) //"#.into();
        recipe.steps[0].timeout = Some(4200);
        recipe.steps[0].optional = true;
        recipe.steps[0].value = "\"); alert('text') //\n".into();
        let code = run(&recipe.origin, &recipe, "a\"b").unwrap();
        let (_, arguments) = code.rsplit_once("), ...").unwrap();
        let (_, token, steps): (String, String, Vec<Step>) =
            serde_json::from_str(arguments.strip_suffix(')').unwrap()).unwrap();
        assert_eq!(token, "a\"b");
        assert_eq!(steps[0].by, "label");
        assert_eq!(steps[0].selector, recipe.steps[0].selector);
        assert_eq!(steps[0].timeout, Some(4200));
        assert!(steps[0].optional);
        assert_eq!(steps[0].value, recipe.steps[0].value);
        recipe.steps[0].value = "x".repeat(2001);
        assert!(validate(&recipe).is_err());
        recipe.steps[0] = serde_json::from_str(r#"{"kind":"wait","value":"5000"}"#).unwrap();
        assert!(validate(&recipe).is_ok());
        recipe.steps[0].value = "5001".into();
        assert!(validate(&recipe).is_err());
        recipe.steps = vec![example().steps[0].clone(); 31];
        assert!(validate(&recipe).is_err());
    }

    #[test]
    fn invalid_edits_do_not_overwrite_existing_recipes() {
        let dir = std::env::temp_dir().join(format!(
            "norr-scripts-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(load(&dir).unwrap().is_empty());
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(FILE),
            br##"[{
            "id":"old","name":"Old","origin":"https://example.test",
            "steps":[{"kind":"wait","value":"500"},{"kind":"click","selector":"#go"}]
        }]"##,
        )
        .unwrap();
        let mut recipes = load(&dir).unwrap();
        assert_eq!(recipes[0].steps[1].by, "css");
        recipes[0].steps.push(serde_json::from_str(
            r#"{"kind":"select","by":"name","selector":"sort","value":"Nyast","timeout":1000,"optional":true}"#,
        ).unwrap());
        save(&dir, &recipes).unwrap();
        assert_eq!(
            serde_json::to_value(load(&dir).unwrap()).unwrap(),
            serde_json::to_value(recipes).unwrap()
        );
        save(&dir, &[example()]).unwrap();
        assert!(save(&dir, &[example(), example()]).is_err());
        assert_eq!(load(&dir).unwrap()[0].name, example().name);
        save(&dir, &[]).unwrap();
        assert!(load(&dir).unwrap().is_empty());
        fs::remove_file(dir.join(FILE)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
