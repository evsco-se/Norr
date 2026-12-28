//! The browser must be able to route a URL before the user unlocks the editor.
//! Keep the rules in the native process and encrypt the entire list on disk.
use crate::{navigation, vault};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path, time::SystemTime};
use url::Url;

const FILE: &str = "private-domains.dpapi";
const LOCK: &str = "private-domains.lock";
const UNREADABLE: &str = "Det gick inte att läsa domänlistan med det här Windows-kontot.";

// Accept a pasted URL as well as a hostname. Never persist ports, paths or
// query strings. Reject ambiguous authorities instead of turning them into
// a search or silently choosing the host after an @.
fn domain(input: &str) -> Option<String> {
    let input = input.trim();
    if input.len() > 16_384 || input.contains('\\') || input.chars().any(char::is_control) {
        return None;
    }
    let address = match input.split_once("://") {
        Some((scheme, rest))
            if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") =>
        {
            rest
        }
        _ => input,
    };
    let authority = address.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.ends_with(':') || authority.contains(['@', '%']) {
        return None;
    }
    navigation::host(&format!("https://{authority}/"))
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rules {
    domains: Vec<String>,
}

type Stamp = (SystemTime, u64);

fn stamp(dir: &Path) -> io::Result<Option<Stamp>> {
    match fs::metadata(dir.join(FILE)) {
        Ok(file) => Ok(Some((file.modified()?, file.len()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[derive(Clone)]
pub struct Domains {
    rules: Option<Rules>,
    stamp: Option<Stamp>,
}

impl Domains {
    pub fn load(dir: &Path) -> Self {
        // Read metadata first so a concurrent atomic replacement causes a
        // refresh on the next navigation even if we read the previous file.
        let stamp = stamp(dir).ok().flatten();
        let mut rules = vault::read_json::<Rules>(dir, FILE)
            .ok()
            .filter(|rules| rules.domains.iter().all(|d| domain(d).as_ref() == Some(d)));
        if let Some(rules) = &mut rules {
            rules.domains.sort_unstable();
            rules.domains.dedup();
        }
        Self { rules, stamp }
    }

    /// Check for changes from another window without decrypting on every visit.
    pub fn refresh(&mut self, dir: &Path) -> bool {
        if self.available() && stamp(dir).is_ok_and(|current| current == self.stamp) {
            return false;
        }
        let next = Self::load(dir);
        let changed = self.rules != next.rules;
        *self = next;
        changed
    }

    pub fn available(&self) -> bool {
        self.rules.is_some()
    }

    pub fn entries(&self) -> &[String] {
        self.rules.as_ref().map_or(&[], |r| &r.domains)
    }

    pub fn matches(&self, url: &str) -> bool {
        let Some(rules) = &self.rules else {
            // A damaged or inaccessible list must not allow normal browsing.
            return true;
        };
        if rules.domains.is_empty() {
            return false;
        }
        // WebView2 can navigate to a URL containing userinfo even though
        // the address bar rejects it. Always check the actual destination.
        let Ok(url) = Url::parse(url.strip_prefix("view-source:").unwrap_or(url)) else {
            return false;
        };
        let Some(host) = url
            .host_str()
            .filter(|_| matches!(url.scheme(), "http" | "https"))
        else {
            return false;
        };
        let mut candidate = host.trim_end_matches('.');
        loop {
            if rules
                .domains
                .binary_search_by(|d| d.as_str().cmp(candidate))
                .is_ok()
            {
                return true;
            }
            if url.domain().is_none() {
                return false;
            }
            let Some((_, parent)) = candidate.split_once('.') else {
                return false;
            };
            candidate = parent;
        }
    }

    pub fn add(&mut self, dir: &Path, input: &str) -> Result<(), &'static str> {
        let name = domain(input)
            .ok_or("Ange en giltig domän eller webbadress utan inloggningsuppgifter.")?;
        self.edit(dir, |names| {
            let index = names
                .binary_search(&name)
                .err()
                .ok_or("Domänen finns redan i listan.")?;
            names.insert(index, name);
            Ok(())
        })
    }

    pub fn remove(&mut self, dir: &Path, name: &str) -> Result<(), &'static str> {
        self.edit(dir, |names| {
            let index = names
                .binary_search_by(|d| d.as_str().cmp(name))
                .map_err(|_| "Domänen finns inte kvar i listan.")?;
            names.remove(index);
            Ok(())
        })
    }

    fn edit(
        &mut self,
        dir: &Path,
        update: impl FnOnce(&mut Vec<String>) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let _lock = vault::writer_lock(dir, LOCK)?;
        *self = Self::load(dir);
        let mut next = self.rules.clone().ok_or(UNREADABLE)?;
        update(&mut next.domains)?;
        vault::write_json(dir, FILE, &next).map_err(|_| "Det gick inte att spara domänlistan.")?;
        self.rules = Some(next);
        self.stamp = stamp(dir).ok().flatten();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_domains_and_rejects_ambiguous_input() {
        for (input, expected) in [
            (" HTTPS://BÜCHER.test.:8443/a?x=@ ", "xn--bcher-kva.test"),
            ("example.test:80/private", "example.test"),
            ("localhost:8080", "localhost"),
            ("http://127.0.0.1:8080/", "127.0.0.1"),
            ("[0:0:0:0:0:0:0:1]", "[::1]"),
        ] {
            assert_eq!(domain(input).as_deref(), Some(expected), "{input}");
        }
        for input in [
            "",
            "https://",
            "https:///site.test",
            "ftp://site.test",
            "javascript:alert(1)",
            "user:pass@site.test",
            "https://@other.test",
            "site.test\\other.test",
            "a..test",
            "*.test",
            "-site.test",
            "bad host",
            "site.test:65536",
        ] {
            assert!(domain(input).is_none(), "{input}");
        }
    }

    #[test]
    fn matches_url_host_and_subdomains_only() {
        let domains = Domains {
            rules: Some(Rules {
                domains: ["127.0.0.1", "[::1]", "example.test", "xn--bcher-kva.test"]
                    .map(String::from)
                    .to_vec(),
            }),
            stamp: None,
        };
        for url in [
            "https://example.test/",
            "http://www.EXAMPLE.test.:1234/",
            "view-source:https://x.y.example.test/",
            "https://test@bücher.test/",
            "http://127.0.0.1:1234/",
            "http://[::1]:8080/",
        ] {
            assert!(domains.matches(url), "{url}");
        }
        for url in [
            "https://notexample.test",
            "https://example.test.other/",
            "https://example.test@other.test/",
            "https://other.test/?url=https://example.test",
            "http://127.0.0.2/",
            "http://[::2]/",
            "file://example.test/",
            "about:blank",
        ] {
            assert!(!domains.matches(url), "{url}");
        }
    }

    #[test]
    fn encrypted_rules_survive_concurrent_edits_and_fail_closed_on_damage() {
        let dir = std::env::temp_dir().join(format!(
            "norr-domains-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join(FILE);
        let mut a = Domains::load(&dir);
        let mut b = Domains::load(&dir);
        assert!(a.available() && a.entries().is_empty());
        a.add(&dir, "https://Private.test/path").unwrap();
        assert!(a.add(&dir, "private.test.").is_err());
        let host = b"private.test";
        assert!(
            !fs::read(&path)
                .unwrap()
                .windows(host.len())
                .any(|s| s == host)
        );
        let other = "another-long-domain.test";
        b.add(&dir, other).unwrap();
        assert_eq!(b.entries(), [other, "private.test"]);
        assert!(a.refresh(&dir));
        assert!(!a.refresh(&dir));
        assert!(a.matches("https://sub.another-long-domain.test/"));
        let lock = vault::writer_lock(&dir, LOCK).unwrap();
        assert!(b.remove(&dir, other).is_err());
        drop(lock);
        b.remove(&dir, other).unwrap();
        assert!(a.refresh(&dir));
        assert_eq!(a.entries(), ["private.test"]);
        fs::write(&path, b"broken").unwrap();
        assert!(a.refresh(&dir));
        assert!(!a.available());
        assert!(a.matches("https://unrelated.test/"));
        assert!(b.add(&dir, "new.test").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
        vault::write_json(&dir, FILE, &serde_json::json!({"domains":["not a host"]})).unwrap();
        assert!(!Domains::load(&dir).available());
        fs::remove_file(path).unwrap();
        fs::remove_file(dir.join(LOCK)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
