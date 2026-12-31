//! Plockar ut de delar av Norrs källkod som går att kompilera utan resten av webbläsaren.
use std::{env, fs, path::Path};

const SRC: &str = "../../../src";

fn read(name: &str) -> String {
    println!("cargo:rerun-if-changed={SRC}/{name}");
    fs::read_to_string(Path::new(SRC).join(name))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .replace("\r\n", "\n")
}

/// Texten från `from` fram till `to`.
fn between(text: &str, from: &str, to: &str) -> String {
    let start = text.find(from).unwrap_or_else(|| panic!("saknar {from}"));
    let end = start + text[start..].find(to).unwrap_or_else(|| panic!("saknar {to}"));
    text[start..end].to_owned()
}

fn write(name: &str, text: String) {
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join(name), text).unwrap();
}

fn main() {
    let start = read("start.rs");
    write("start.rs", between(&start, "use serde::", "impl App {"));
    let routing = read("routing.rs");
    write("routing.rs", between(&routing, "pub(crate) fn web_url", "\n}\n") + "\n}\n");
    let interface = read("interface.rs");
    write("interface.rs", between(&interface, "pub(crate) fn parse_accent", "\n}\n") + "\n}\n");
    write("i18n.rs", between(&read("i18n.rs"), "pub const LANGUAGES", ";\n") + ";\n");
    let session = read("session.rs");
    write(
        "session.rs",
        between(&session, "pub(crate) fn restorable", "#[derive(Default)]\npub struct Saver")
            + &between(&session, "#[derive(Debug, PartialEq, Eq)]\nenum StartupTab", "impl App {"),
    );
    let filters = read("filters.rs");
    write("lists.rs", between(&filters, "fn plausible(", "fn text(") + &between(&filters, "fn condition(", "#[cfg(test)]"));
    let source = read("web/source.rs");
    write("source.rs", between(&source, "fn target(", "pub(super) fn title("));
    let scripts = read("scripts.rs");
    let assets = fs::canonicalize("../../../assets").unwrap().display().to_string().replace('\\', "/");
    write(
        "scripts.rs",
        between(&scripts, "use serde::", "#[cfg(test)]\nmod tests").replace("include_str!(\"../assets/", &format!("include_str!(\"{}/", assets.trim_start_matches("//?/")))
            + &between(&read("panel/code.rs"), "fn page_result(", "fn connection_id("),
    );
    write("web.rs", between(&read("web.rs"), "fn is_web(", "\n}\n") + "\n}\n");
}
