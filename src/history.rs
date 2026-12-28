//! Recently visited pages, separate from each tab's back/forward stack.
//! Only successful, non-private top-level loads are passed to record().

use crate::{database::activity, navigation, web::HOME};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_ENTRIES: usize = 1_000;
const MAX_TEXT: usize = 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    #[serde(skip)]
    pub(crate) id: i64,
    pub url: String,
    pub title: String,
    pub visited: u64,
    #[serde(default)]
    pub count: u32,
}

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    entries: Vec<Entry>,
    #[serde(skip)]
    pending: Vec<Entry>,
    #[serde(skip)]
    pub(crate) generation: u64,
}

fn add(entries: &mut Vec<Entry>, mut new: Entry) {
    if let Some(i) = entries.iter().position(|entry| entry.url == new.url) {
        let old = entries.remove(i);
        new.count = new.count.saturating_add(old.count.max(1));
    }
    entries.insert(0, new);
    entries.truncate(MAX_ENTRIES);
    let mut size = 0;
    if let Some(first_old) = entries.iter().position(|entry| {
        size += entry.url.len() + entry.title.len();
        size > MAX_TEXT
    }) {
        entries.truncate(first_old);
    }
}

impl History {
    #[cfg(test)]
    pub fn load(dir: &Path) -> Self {
        Self {
            entries: activity::history(dir).unwrap(),
            ..Self::default()
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn merge(&mut self, mut entries: Vec<Entry>) {
        for entry in self.pending.iter().rev() {
            add(&mut entries, entry.clone());
        }
        self.entries = entries;
    }

    #[cfg(test)]
    pub fn reload(&mut self, dir: &Path) -> Result<(), &'static str> {
        self.flush(dir)
    }

    #[cfg(test)]
    pub fn flush(&mut self, dir: &Path) -> Result<(), &'static str> {
        self.flush_later(dir);
        self.entries = activity::history(dir)?;
        Ok(())
    }

    pub fn flush_later(&mut self, dir: &Path) {
        if self.pending.is_empty() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        let visits = std::mem::take(&mut self.pending);
        activity::edit_history(dir, false, move |entries| {
            for visit in visits.into_iter().rev() {
                add(entries, visit);
            }
        });
    }

    /// Remember a visit in memory. Nothing here waits for the disk.
    pub fn record(&mut self, url: &str, title: &str) {
        let Some(page) = navigation::web_url(url) else {
            return;
        };
        if page.as_str().starts_with(HOME)
            || page.as_str().len() > 16_384
            || page.query_pairs().any(|(key, _)| {
                matches!(
                    key.to_ascii_lowercase().as_str(),
                    "password" | "passwd" | "pwd" | "access_token" | "refresh_token"
                )
            })
        {
            return;
        }
        let url = String::from(page);
        let title: String = title
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let visited = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let visit = |count| Entry {
            id: 0,
            url: url.clone(),
            title: title.clone(),
            visited,
            count,
        };
        add(&mut self.entries, visit(1));
        add(&mut self.pending, visit(1));
    }

    pub fn remove(&mut self, dir: &Path, url: &str) -> Result<(), &'static str> {
        let url = url.to_owned();
        self.remove_matching(dir, move |entry| entry == url)
    }

    pub fn remove_matching(
        &mut self,
        dir: &Path,
        matches: impl Fn(&str) -> bool + Send + 'static,
    ) -> Result<(), &'static str> {
        self.pending.retain(|entry| !matches(&entry.url));
        self.flush_later(dir);
        self.entries.retain(|entry| !matches(&entry.url));
        self.generation = self.generation.wrapping_add(1);
        activity::edit_history(dir, true, move |entries| {
            entries.retain(|entry| !matches(&entry.url))
        });
        Ok(())
    }

    /// Remove visits from this time (in milliseconds) and later.
    pub fn remove_since(&mut self, dir: &Path, from: u64) -> Result<(), &'static str> {
        self.flush_later(dir);
        self.entries.retain(|entry| entry.visited < from);
        self.generation = self.generation.wrapping_add(1);
        activity::forget_since(dir, from);
        Ok(())
    }

    pub fn clear(&mut self, dir: &Path) -> Result<(), &'static str> {
        self.entries.clear();
        self.pending.clear();
        self.generation = self.generation.wrapping_add(1);
        activity::clear_history(dir);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_records_web_pages_and_keeps_recent_unique_visits_across_windows() {
        let dir = std::env::temp_dir().join(format!(
            "norr-history-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut one = History::load(&dir);
        for invalid in [
            HOME,
            "https://norr.invalid/#start",
            "about:blank",
            "view-source:https://example.org/",
            "https://user:pass@example.org/",
            "https://example.org/?Password=test",
        ] {
            one.record(invalid, "Ignored");
            one.flush(&dir).unwrap();
        }
        assert!(one.entries().is_empty());
        assert!(!dir.join("history.dpapi").exists());

        let mut two = History::load(&dir);
        let first = "https://example.org/page";
        let second = "http://localhost:8080/other";
        one.record(first, "Page");
        one.flush(&dir).unwrap();
        two.record(second, "Other");
        two.flush(&dir).unwrap();
        one.record("https://EXAMPLE.ORG:443/page", "Ny titel");
        one.flush(&dir).unwrap();
        two.reload(&dir).unwrap();
        assert_eq!(two.entries().len(), 2);
        assert_eq!(two.entries()[0].url, first);
        assert_eq!(two.entries()[0].title, "Ny titel");
        assert!(two.entries()[0].visited > 0);
        assert_eq!(two.entries()[1].url, second);
        let bytes = fs::read(dir.join("norr.sqlite3")).unwrap();
        assert!(!bytes.windows(first.len()).any(|p| p == first.as_bytes()));

        one.remove(&dir, second).unwrap();
        assert_eq!(one.entries().len(), 1);
        two.remove_matching(&dir, |url| url.starts_with("https://example.org/"))
            .unwrap();
        two.reload(&dir).unwrap();
        assert!(two.entries().is_empty());
        one.record(second, "Other");
        one.flush(&dir).unwrap();
        two.clear(&dir).unwrap();
        one.record(first, "Page");
        one.flush(&dir).unwrap();
        assert_eq!(History::load(&dir).entries().len(), 1);

        // Corrupt leftovers from the old version must not be re-imported.
        fs::write(dir.join("history.dpapi"), b"broken").unwrap();
        one.record(second, "Other");
        one.flush(&dir).unwrap();
        assert_eq!(one.entries().len(), 2);
        one.clear(&dir).unwrap();
        assert!(History::load(&dir).entries().is_empty());
        crate::database::release(&dir);
        fs::remove_dir_all(dir).unwrap();
    }
}
