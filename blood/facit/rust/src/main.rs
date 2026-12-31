//! Facit för filtermotorn: samma bibliotek och samma anrop som i src/blocker.rs.
//!
//! norr-facit adresser UT ANTAL LISTA...     skriv en blandad adresslista
//! norr-facit sidor UT LISTA...              skriv en lista med sidor för element-reglerna
//! norr-facit svar IN UT LISTA...            1 = stoppas, 0 = släpps igenom, en rad per adress
//! norr-facit sidsvar IN UT LISTA...         kontrollsumma för varje sidas CSS
//! norr-facit sidcss SIDA LISTA...           visa CSS för en sida
//! norr-facit tolka IN UT                    hur biblioteket delar upp varje adress
//! norr-facit matning ADRESSER VARV LISTA... tid
//! norr-facit bygg UT LISTA...               skriv en färdig motor till en fil
//! norr-facit vila MOTOR ADRESSER            läs in den, pröva 2 000 adresser och vänta, så att minnet kan mätas
mod corpus;
mod measure;

use adblock::{
    Engine, FilterSet,
    request::Request,
    url_parser::{self, RequestUrl},
};
use std::{collections::HashSet, env, fs, process::ExitCode};

/// Kopierad från src/blocker.rs (AD_NAMES), som inte går att använda utanför appen.
const AD_NAMES: &str = "ad-banner ad-box ad-container ad-slot ad-unit ad-wrapper ad_banner \
     ad_container ad_slot ad_unit ad_wrapper adBox adContainer adSlot \
     adWrapper adbox ads-banner ads-block ads-container ads-slot \
     ads-wrapper ads_banner ads_container ads_wrapper adsbygoogle \
     advert advertisement banner-ad banner-ads banner_ad banner_ads \
     display-ad footer-ad google-ads google_ads inline-ad leaderboard-ad \
     native-ad sidebar-ad sponsored-ad sponsored-links top-ad";

pub fn engine(lists: &[String]) -> Engine {
    let mut set = FilterSet::new(false);
    for path in lists {
        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        set.add_filter_list(text, Default::default());
    }
    Engine::new_with_filter_set(set)
}

/// Som Blocker::blocks_resource i src/blocker.rs.
pub fn blocks(engine: &Engine, url: &str, source: Option<&RequestUrl>, kind: &str) -> bool {
    let Some(target) = url_parser::parse_url(url) else {
        return false;
    };
    let kind = if kind == "fetch" { "xmlhttprequest" } else { kind };
    let request = Request::new_preparsed(
        &target.url,
        target.hostname(),
        source.map_or("", RequestUrl::hostname),
        kind,
        source.is_none_or(|s| s.domain() != target.domain()),
        "",
    );
    engine.check_network_request(&request).should_block()
}

/// Som Blocker::build_cosmetics och declarations i src/blocker.rs, men sorterat
/// eftersom biblioteket lämnar reglerna i slumpvis ordning.
fn cosmetics(engine: &Engine, page: &str) -> (Vec<String>, HashSet<String>, bool) {
    if !page.starts_with("https://") && !page.starts_with("http://") {
        return Default::default();
    }
    let mut rules = engine.url_cosmetic_resources(page);
    if !rules.generichide {
        let names = AD_NAMES;
        rules.hide_selectors.extend(engine.hidden_class_id_selectors(
            names.split_whitespace(),
            names.split_whitespace(),
            &rules.exceptions,
        ));
    }
    let mut selectors: Vec<String> = rules.hide_selectors.into_iter().filter(|s| usable(s)).collect();
    selectors.sort_unstable();
    (selectors, rules.exceptions, rules.generichide)
}

fn usable(selector: &str) -> bool {
    !selector.contains(['{', '}', '@', '<', ';']) && !selector.contains("/*")
}

pub fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}

/// url TAB källa TAB typ. En tom källa betyder att sidan saknar adress.
pub fn cases(text: &str) -> Vec<(&str, &str, &str)> {
    text.lines()
        .map(|line| {
            let mut f = line.split('\t');
            (f.next().unwrap(), f.next().unwrap_or(""), f.next().unwrap_or("other"))
        })
        .collect()
}

fn answers(args: &[String]) {
    let text = fs::read_to_string(&args[0]).unwrap();
    let engine = engine(&args[2..]);
    let mut out = String::new();
    let mut hits = 0;
    for (url, source, kind) in cases(&text) {
        let source = url_parser::parse_url(source);
        let stop = blocks(&engine, url, source.as_ref(), kind);
        hits += usize::from(stop);
        out.push_str(if stop { "1\n" } else { "0\n" });
    }
    let n = out.len() / 2;
    fs::write(&args[1], out).unwrap();
    println!("{n} adresser, {hits} stoppas");
}

fn page_answers(args: &[String]) {
    let text = fs::read_to_string(&args[0]).unwrap();
    let engine = engine(&args[2..]);
    let mut out = String::new();
    for line in text.lines() {
        // sida TAB namn som finns på sidan, åtskilda av blanksteg
        let (page, names) = line.split_once('\t').unwrap_or((line, ""));
        let (selectors, exceptions, generic) = cosmetics(&engine, page);
        let mut found = Vec::new();
        if !generic && (page.starts_with("https://") || page.starts_with("http://")) {
            let names: Vec<&str> = names.split(' ').filter(|n| !n.is_empty()).collect();
            found = engine.hidden_class_id_selectors(
                names.iter().filter_map(|n| n.strip_prefix('.')),
                names.iter().filter_map(|n| n.strip_prefix('#')),
                &exceptions,
            );
            found.retain(|s| usable(s));
            // Dubbletter och ordning gör ingen skillnad i en stilmall.
            found.sort_unstable();
            found.dedup();
        }
        let mut except: Vec<String> = exceptions.into_iter().collect();
        except.sort_unstable();
        out.push_str(&format!(
            "{} {:016x} {} {:016x} {} {:016x} {}\n",
            selectors.len(),
            fnv(selectors.join("\n").as_bytes()),
            except.len(),
            fnv(except.join("\n").as_bytes()),
            found.len(),
            fnv(found.join("\n").as_bytes()),
            u8::from(generic),
        ));
    }
    println!("{} sidor", out.lines().count());
    fs::write(&args[1], out).unwrap();
}

fn show_page(args: &[String]) {
    let (selectors, exceptions, generic) = cosmetics(&engine(&args[1..]), &args[0]);
    println!("generichide={generic} undantag={exceptions:?}");
    for s in selectors {
        println!("{s}");
    }
}

fn parsed(args: &[String]) {
    let text = fs::read_to_string(&args[0]).unwrap();
    let mut out = String::new();
    for (url, _, _) in cases(&text) {
        match url_parser::parse_url(url) {
            Some(u) => out.push_str(&format!("{}\t{}\t{}\t{}\n", u.url, u.schema(), u.hostname(), u.domain())),
            None => out.push_str("-\n"),
        }
    }
    fs::write(&args[1], out).unwrap();
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or_default();
    match (args.first().map(String::as_str), rest.len()) {
        (Some("adresser"), 3..) => corpus::urls(&rest[0], rest[1].parse().unwrap(), &rest[2..]),
        (Some("sidor"), 2..) => corpus::pages(&rest[0], &rest[1..]),
        (Some("svar"), 3..) => answers(rest),
        (Some("sidsvar"), 3..) => page_answers(rest),
        (Some("sidcss"), 2..) => show_page(rest),
        (Some("tolka"), 2) => parsed(rest),
        (Some("matning"), 3..) => measure::run(&rest[0], rest[1].parse().unwrap(), &rest[2..]),
        (Some("bygg"), 2..) => fs::write(&rest[0], engine(&rest[1..]).serialize()).unwrap(),
        (Some("vila"), 2) => measure::rest(&rest[0], &rest[1]),
        _ => {
            eprintln!("användning: se början av src/main.rs");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
