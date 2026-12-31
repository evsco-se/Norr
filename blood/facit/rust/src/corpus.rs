//! Påhittade men realistiska adresser. Ungefär hälften byggs av reglerna i listorna,
//! resten är nästan-träffar, vanliga adresser och avsiktligt konstiga adresser.
//! Samma frö ger alltid samma lista. Inget kommer från någon verklig surfhistorik.
use std::{collections::HashSet, fs};

pub struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len())]
    }
    fn word(&mut self, chars: &str, min: usize, max: usize) -> String {
        let n = min + self.below(max - min + 1);
        (0..n).map(|_| chars.as_bytes()[self.below(chars.len())] as char).collect()
    }
}

const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
const MIXED: &str = "abcdefghijklmnopqrstuvwxyz0123456789";
const KINDS: &[&str] = &[
    "script", "image", "stylesheet", "font", "media", "xmlhttprequest", "fetch", "subdocument",
    "document", "websocket", "ping", "beacon", "object", "other", "csp_report", "popup", "",
];
const WORDS: &[&str] = &[
    "nyheter", "sport", "shop", "blogg", "static", "media", "assets", "images", "content", "api",
    "adserver", "banner", "tracker", "analytics", "pixel", "stats", "video", "forum", "recept",
    "bank", "skola", "news", "weather", "maps", "cloud", "cdn", "login", "account", "search", "ads",
];
const SUFFIXES: &[&str] = &[
    "com", "se", "net", "org", "co.uk", "com.au", "io", "github.io", "de", "fr", "example", "nu",
    "xn--p1ai", "k12.ca.us", "ck", "www.ck", "blogspot.com", "s3.amazonaws.com", "xyz", "local",
];
const FILES: &[&str] = &[
    "main.js", "app.min.js", "style.css", "logo.png", "foto.jpg", "index.html", "data.json",
    "font.woff2", "film.mp4", "track.gif", "ads.js", "banner.png", "collect", "favicon.ico",
];

fn site(r: &mut Rng) -> String {
    let mut host = String::new();
    for _ in 0..r.below(3) {
        host.push_str(r.pick(&["www", "m", "cdn", "static", "img2", "a", "eu-west-1", "shop"]));
        host.push('.');
    }
    host.push_str(r.pick(WORDS));
    if r.chance(60) {
        let sep = if r.chance(40) { "-" } else { "" };
        host.push_str(sep);
        host.push_str(&r.word(MIXED, 1, 8));
    }
    host.push('.');
    host.push_str(r.pick(SUFFIXES));
    host
}

fn path(r: &mut Rng) -> String {
    let mut p = String::from("/");
    for _ in 0..r.below(4) {
        if r.chance(50) {
            p.push_str(r.pick(WORDS));
        } else {
            p.push_str(&r.word(MIXED, 1, 12));
        }
        p.push('/');
    }
    if r.chance(80) {
        p.push_str(r.pick(FILES));
    }
    if r.chance(45) {
        p.push('?');
        for i in 0..1 + r.below(5) {
            if i > 0 {
                p.push('&');
            }
            p.push_str(r.pick(&["id", "utm_source", "q", "v", "ref", "ad_id", "cb", "uid", "sida"]));
            p.push('=');
            p.push_str(&r.word("ABCDEFabcdef0123456789%-_.", 0, 14));
        }
    }
    p
}

/// En nätverksregel uppdelad i mönster och tillval.
struct Rule<'a> {
    pattern: &'a str,
    hostname: bool,
    start: bool,
    end: bool,
    options: Vec<&'a str>,
}

fn rule(line: &str) -> Option<Rule<'_>> {
    let line = line.trim();
    if line.len() < 3 || line.starts_with(['!', '[', '#']) || line.contains("##") || line.contains("#@#") || line.contains("#?#") {
        return None;
    }
    let line = line.strip_prefix("@@").unwrap_or(line);
    let (pattern, options) = match line.rfind('$') {
        Some(at) => (&line[..at], line[at + 1..].split(',').collect()),
        None => (line, vec![]),
    };
    let (pattern, hostname, start) = if let Some(p) = pattern.strip_prefix("||") {
        (p, true, false)
    } else if let Some(p) = pattern.strip_prefix('|') {
        (p, false, true)
    } else {
        (pattern, false, false)
    };
    let (pattern, end) = match pattern.strip_suffix('|') {
        Some(p) => (p, true),
        None => (pattern, false),
    };
    (!(pattern.starts_with('/') && pattern.ends_with('/') && pattern.len() > 1))
        .then_some(Rule { pattern, hostname, start, end, options })
}

fn fill(r: &mut Rng, pattern: &str) -> String {
    let mut out = String::new();
    let last = pattern.chars().count().saturating_sub(1);
    for (i, c) in pattern.chars().enumerate() {
        match c {
            '*' => out.push_str(&r.word("abcxyz019/._-?=&", 0, 9)),
            '^' if i == last && r.chance(30) => {}
            '^' => out.push_str(r.pick(&["/", "?", "&", "=", ":", "/"])),
            c => out.push(c),
        }
    }
    out
}

fn domains<'a>(rule: &Rule<'a>, name: &str) -> Vec<&'a str> {
    rule.options
        .iter()
        .filter_map(|o| o.strip_prefix(name)?.strip_prefix('='))
        .flat_map(|v| v.split('|'))
        .collect()
}

fn from_rule(r: &mut Rng, rule: &Rule) -> (String, String, String) {
    let body = fill(r, rule.pattern);
    let scheme = if r.chance(85) { "https://" } else { "http://" };
    let mut url = if rule.hostname {
        let sub = if r.chance(40) { format!("{}.", r.word(MIXED, 1, 6)) } else { String::new() };
        format!("{scheme}{sub}{body}")
    } else if rule.start {
        body
    } else {
        let to = domains(rule, "to");
        let host = if to.is_empty() { site(r) } else { r.pick(&to).trim_start_matches('~').to_owned() };
        let lead = if body.starts_with(['/', '.', '?', '&', '-', '_', ':']) && r.chance(70) { "" } else { "/" };
        let before = if r.chance(40) { r.word(MIXED, 1, 7) } else { String::new() };
        format!("{scheme}{host}{lead}{before}{body}")
    };
    if !rule.end && r.chance(50) {
        if !url[8.min(url.len())..].contains('/') {
            url.push('/');
        }
        url.push_str(&r.word("abcdef0123456789/._-?=&", 1, 20));
    }
    let from = [domains(rule, "domain"), domains(rule, "from")].concat();
    let source = if !from.is_empty() && r.chance(75) {
        let host = r.pick(&from).trim_start_matches('~');
        let sub = if r.chance(30) { "www." } else { "" };
        format!("https://{sub}{host}/")
    } else if r.chance(15) {
        // samma webbplats som adressen
        let host = url.split("//").nth(1).unwrap_or("").split(['/', '?', ':']).next().unwrap_or("");
        format!("https://{host}/sida")
    } else {
        format!("https://{}/", site(r))
    };
    let kinds: Vec<&str> = rule
        .options
        .iter()
        .map(|o| match *o {
            "xhr" => "xmlhttprequest",
            "css" => "stylesheet",
            "frame" => "subdocument",
            "doc" => "document",
            o => o,
        })
        .filter(|o| KINDS.contains(o))
        .collect();
    let kind = if !kinds.is_empty() && r.chance(80) { r.pick(&kinds) } else { r.pick(KINDS) };
    (url, source, kind.to_owned())
}

fn mutate(r: &mut Rng, url: &str) -> String {
    let mut chars: Vec<char> = url.chars().collect();
    let host_end = url.find("//").map_or(0, |i| i + 2);
    let slash = url[host_end..].find('/').map_or(url.len(), |i| i + host_end);
    match r.below(6) {
        0 => format!("{}.example{}", &url[..slash], &url[slash..]),
        1 => format!("{}x{}", &url[..host_end], &url[host_end..]),
        2 => url.to_uppercase().replacen("HTTPS", "https", 1).replacen("HTTP:", "http:", 1),
        3 if chars.len() > 12 => {
            let at = 9 + r.below(chars.len() - 9);
            chars[at] = r.pick(&["a", "-", "1", "/", "."]).chars().next().unwrap();
            chars.into_iter().collect()
        }
        4 if chars.len() > 12 => {
            chars.remove(9 + r.below(chars.len() - 9));
            chars.into_iter().collect()
        }
        _ => format!("https://{}/hamta?u={url}", site(r)),
    }
}

fn odd(r: &mut Rng) -> String {
    let s = site(r);
    let p = path(r);
    match r.below(26) {
        0 => format!("wss://{s}{p}"),
        1 => format!("ws://{s}:8080{p}"),
        2 => format!("https://user:pass@{s}{p}"),
        3 => format!("https://{s}:8443{p}"),
        4 => format!("https://{}.{}.{}.{}{p}", r.below(256), r.below(256), r.below(256), r.below(256)),
        5 => format!("http://[2001:db8::{:x}]{p}", r.below(65536)),
        6 => format!("https://{s}./{}", r.word(MIXED, 1, 9)),
        7 => format!("HTTPS://{}{p}", s.to_uppercase()),
        8 => format!("https://annonsör-{}.se{p}", r.word(LETTERS, 1, 5)),
        9 => format!("https://例え.テスト{p}"),
        10 => format!("https://{s}/åäö/{}?x=ß{}", r.word(MIXED, 1, 9), r.word(MIXED, 1, 9)),
        11 => format!("data:text/javascript,{}", r.word(MIXED, 1, 30)),
        12 => format!("blob:https://{s}/{}", r.word(MIXED, 8, 8)),
        13 => format!("about:{}", r.word(LETTERS, 0, 6)),
        14 => format!("file:///C:/{}", r.word(MIXED, 1, 9)),
        15 => format!("https://{s}/lång?{}", (0..150 + r.below(200)).map(|i| format!("p{i}={}&", r.word(MIXED, 1, 4))).collect::<String>()),
        16 => format!("https://{s}/{}", "ads/banner*".repeat(1 + r.below(4))),
        17 => format!("https://{s}\\ads\\{}", r.word(MIXED, 1, 9)),
        18 => format!("//{s}{p}"),
        19 => String::new(),
        20 => format!("{}{p}", r.word(LETTERS, 1, 9)),
        21 => format!("https:{s}{p}"),
        22 => format!("  https://{s}{p} "),
        23 => format!("https://{}{p}", r.word(LETTERS, 1, 9)),
        24 => format!("https://{s}/{}", "a".repeat(2000 + r.below(4000))),
        _ => format!("chrome-extension://{}/{}", r.word(LETTERS, 32, 32), r.pick(FILES)),
    }
}

/// Adresser som passar några av listornas fullständiga reguljära uttryck.
fn regex_like(r: &mut Rng) -> String {
    match r.below(10) {
        0 => format!("https://{}.me/{}.js", r.word(MIXED, 25, 40), r.word(MIXED, 25, 40)),
        1 => format!("https://{}.{}/{}/{}/{}", r.word(LETTERS, 8, 16), r.pick(&["site", "xyz", "shop", "se"]), r.word("0123456789", 5, 8), r.word("0123456789", 5, 8), r.word(LETTERS, 1, 2)),
        2 => format!("http://104.{}.{}.{}/{}", r.pick(&["154", "197", "198", "1"]), r.below(256), r.below(256), r.word(MIXED, 80, 130)),
        3 => format!("https://{}.com/{}/invoke.js", r.word(LETTERS, 5, 12), r.word("0123456789abcdef", 31, 33)),
        4 => format!("https://www.{}.com/{}.js", r.word(MIXED, 6, 12), r.word(MIXED, 1, 6)),
        5 => format!("https://{}.{}/", site(r), r.pick(&["club", "xyz", "top", "casa", "se"])),
        6 => format!("https://s3.{}amazonaws.com/{}/{}", r.pick(&["", "."]), r.word("0123456789abcdef", 43, 48), r.word("0123456789abcdef", 7, 11)),
        7 => format!("https://cdn.jsdelivr.net/npm/{}@latest/dist/script.min.js", r.word("abcdef-_", 3, 24)),
        8 => format!("https://{}/{}.{}", site(r), r.word("abcXYZ019_", 1, 17), r.pick(&["php", "jsx", "js", "jz", "j"])),
        _ => format!("https://{}.live/{}sw{}", site(r), r.word(LETTERS, 0, 4), r.word("0123456789._", 1, 5)),
    }
}

pub fn urls(out: &str, count: usize, lists: &[String]) {
    let texts: Vec<String> = lists.iter().map(|p| fs::read_to_string(p).unwrap()).collect();
    let rules: Vec<Rule> = texts.iter().flat_map(|t| t.lines()).filter_map(rule).collect();
    // Sällsynta tillval drunknar annars bland alla vanliga regler.
    let special: Vec<&Rule> = rules.iter().filter(|r| !r.options.is_empty() || !r.hostname || r.pattern.contains('*')).collect();
    let everyone: Vec<&str> = texts.iter().flat_map(|t| t.lines()).filter(|l| l.starts_with("@@")).collect();
    let r = &mut Rng(20261230);
    let mut text = String::new();
    for _ in 0..count {
        let (url, source, kind) = match r.below(100) {
            0..25 => { let i = r.below(rules.len()); from_rule(r, &rules[i]) }
            25..48 => { let i = r.below(special.len()); from_rule(r, special[i]) }
            48..56 => match rule(everyone[r.below(everyone.len())]) {
                Some(rule) => from_rule(r, &rule),
                None => (odd(r), String::new(), "script".into()),
            },
            56..70 => {
                let i = r.below(rules.len());
                let (url, source, kind) = from_rule(r, &rules[i]);
                (mutate(r, &url), source, kind)
            }
            70..73 => {
                let from = r.pick(&["https://www.dood.la/", "https://4tube.com/", "https://voe-unblock.com/", "https://annan.example/", ""]);
                (regex_like(r), from.into(), r.pick(KINDS).into())
            }
            73..95 => {
                let host = site(r);
                let source = if r.chance(50) { host.clone() } else { site(r) };
                (format!("https://{host}{}", path(r)), format!("https://{source}/"), r.pick(KINDS).into())
            }
            _ => {
                let source = if r.chance(40) { r.pick(&["", "about:blank", "https://", "x"]).to_owned() } else { odd(r) };
                (odd(r), source, r.pick(KINDS).into())
            }
        };
        let clean = |s: String| s.replace(['\t', '\r', '\n'], " ");
        text.push_str(&format!("{}\t{}\t{kind}\n", clean(url), clean(source)));
    }
    println!("{} adresser av {} regler", text.lines().count(), rules.len());
    fs::write(out, text).unwrap();
}

pub fn pages(out: &str, lists: &[String]) {
    let texts: Vec<String> = lists.iter().map(|p| fs::read_to_string(p).unwrap()).collect();
    let r = &mut Rng(42);
    let mut names = Vec::new();
    let mut hosts = Vec::new();
    let mut seen = HashSet::new();
    for line in texts.iter().flat_map(|t| t.lines()) {
        if let Some(at) = line.find("##").or_else(|| line.find("#@#")).or_else(|| line.find("#?#")) {
            for host in line[..at].split(',').filter(|h| !h.is_empty()) {
                if seen.insert(host.to_owned()) {
                    hosts.push(host.trim_start_matches('~').to_owned());
                }
            }
            let selector = line[at..].trim_start_matches(['#', '@', '?']);
            if line.starts_with("##") && line[2..].starts_with(['.', '#']) {
                let selector = &line[2..];
                let end = selector[1..].find([' ', '>', '[', ':', ',', '.', '#', '+', '~']).map_or(selector.len(), |i| i + 1);
                names.push(selector[..end].to_owned());
            } else if selector.starts_with(['.', '#']) && r.chance(5) {
                names.push(selector.split(' ').next().unwrap().to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("@@||")
            && line.contains("generichide")
        {
            hosts.push(rest.split(['^', '$', '/']).next().unwrap().to_owned());
        }
    }
    let mut text = String::new();
    let mut page = |r: &mut Rng, url: String| {
        let mut line = url;
        line.push('\t');
        for _ in 0..r.below(40) {
            let name: String = if r.chance(70) { names[r.below(names.len())].clone() } else { format!(".{}", r.word(MIXED, 2, 9)) };
            if !name.contains([' ', '\t']) {
                line.push_str(&name);
                line.push(' ');
            }
        }
        text.push_str(line.trim_end_matches(' '));
        text.push('\n');
    };
    for host in &hosts {
        let host = host.strip_suffix(".*").map_or(host.clone(), |h| format!("{h}.{}", r.pick(SUFFIXES)));
        let sub = if r.chance(35) { r.pick(&["www.", "m.", "a.b."]) } else { "" };
        let u = format!("https://{sub}{host}/{}", r.word(MIXED, 0, 5));
        page(r, u);
    }
    for _ in 0..3000 {
        let host = site(r);
        let u = format!("https://{host}{}", path(r));
        page(r, u);
    }
    for _ in 0..600 {
        let url = odd(r).replace(['\t', '\n'], " ");
        page(r, url);
    }
    println!("{} sidor", text.lines().count());
    fs::write(out, text).unwrap();
}
