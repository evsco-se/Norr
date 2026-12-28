//! Recently visited pages, separate from each tab's back/forward stack.
//! Only successful, non-private top-level loads are passed to record().

use crate::{navigation, vault, web::HOME};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FILE: &str = "history.dpapi";
const LOCK: &str = "history.lock";
const MAX_ENTRIES: usize = 1_000;
const MAX_TEXT: usize = 1024 * 1024;
const READ_ERROR: &str = "Det gick inte att läsa historiken med det här Windows-kontot.";
const SAVE_ERROR: &str = "Det gick inte att spara historiken.";

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub url: String,
    pub title: String,
    pub visited: u64,
    #[serde(default)]
    pub count: u32,
}

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    entries: Vec<Entry>,
    /// Visits not yet written. The file is encrypted as a whole, so several
    /// page loads share one write on the disk thread.
    #[serde(skip)]
    pending: Vec<Entry>,
}

static SAVE_FAILED: AtomicBool = AtomicBool::new(false);

/// The result of the latest background write, reported once.
pub fn take_error() -> Option<&'static str> {
    SAVE_FAILED
        .swap(false, Ordering::Relaxed)
        .then_some(SAVE_ERROR)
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

fn writer_lock(dir: &Path) -> Result<File, &'static str> {
    // Two windows may finish loading pages at the same time. Allow a short
    // overlap without waiting indefinitely on the browser's UI thread.
    for _ in 0..2 {
        if let Ok(lock) = vault::writer_lock(dir, LOCK) {
            return Ok(lock);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    vault::writer_lock(dir, LOCK).map_err(|_| SAVE_ERROR)
}

impl History {
    pub fn load(dir: &Path) -> Self {
        vault::read_json(dir, FILE).unwrap_or_default()
    }

    pub fn reload(&mut self, dir: &Path) -> Result<(), &'static str> {
        self.flush(dir)?;
        self.entries.clear();
        *self = vault::read_json(dir, FILE).map_err(|_| READ_ERROR)?;
        Ok(())
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn edit(
        &mut self,
        dir: &Path,
        change: impl FnOnce(&mut Vec<Entry>) -> bool,
    ) -> Result<(), &'static str> {
        // Never save a stale snapshot. A different window may have cleared
        // history or added pages since this window last displayed it.
        let _lock = writer_lock(dir)?;
        let mut current: Self = vault::read_json(dir, FILE).map_err(|_| READ_ERROR)?;
        if change(&mut current.entries) {
            vault::write_json(dir, FILE, &current).map_err(|_| SAVE_ERROR)?;
        }
        self.entries = current.entries;
        Ok(())
    }

    fn write(dir: &Path, visits: Vec<Entry>) -> Result<Vec<Entry>, &'static str> {
        let mut disk = Self::default();
        disk.edit(dir, |entries| {
            for visit in visits {
                add(entries, visit);
            }
            true
        })?;
        Ok(disk.entries)
    }

    /// Write pending visits now. Used before showing, changing or closing.
    pub fn flush(&mut self, dir: &Path) -> Result<(), &'static str> {
        if !self.pending.is_empty() {
            let visits = std::mem::take(&mut self.pending);
            self.entries = Self::write(dir, visits)?;
        }
        Ok(())
    }

    pub fn flush_later(&mut self, dir: &Path) {
        if self.pending.is_empty() {
            return;
        }
        let visits = std::mem::take(&mut self.pending);
        let dir = dir.to_owned();
        crate::disk::queue(move || {
            if Self::write(&dir, visits).is_err() {
                SAVE_FAILED.store(true, Ordering::Relaxed);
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
                    "password" | "passwd" | "pwd"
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
            url: url.clone(),
            title: title.clone(),
            visited,
            count,
        };
        add(&mut self.entries, visit(1));
        add(&mut self.pending, visit(1));
    }

    pub fn remove(&mut self, dir: &Path, url: &str) -> Result<(), &'static str> {
        self.remove_matching(dir, |entry| entry == url)
    }

    pub fn remove_matching(
        &mut self,
        dir: &Path,
        matches: impl Fn(&str) -> bool,
    ) -> Result<(), &'static str> {
        self.pending.retain(|entry| !matches(&entry.url));
        self.flush(dir)?;
        self.edit(dir, |entries| {
            let before = entries.len();
            entries.retain(|entry| !matches(&entry.url));
            entries.len() != before
        })
    }

    /// Remove visits from this time (in milliseconds) and later.
    pub fn remove_since(&mut self, dir: &Path, from: u64) -> Result<(), &'static str> {
        self.flush(dir)?;
        self.edit(dir, |entries| {
            entries.retain(|entry| entry.visited < from);
            true
        })
    }

    pub fn clear(&mut self, dir: &Path) -> Result<(), &'static str> {
        // Explicit clearing must work even when the file cannot be decoded.
        let _lock = writer_lock(dir)?;
        if let Err(e) = fs::remove_file(dir.join(FILE))
            && e.kind() != ErrorKind::NotFound
        {
            return Err("Det gick inte att rensa historiken.");
        }
        self.entries.clear();
        self.pending.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(!dir.join(FILE).exists());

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
        let bytes = fs::read(dir.join(FILE)).unwrap();
        assert!(!bytes.windows(first.len()).any(|p| p == first.as_bytes()));

        one.remove(&dir, second).unwrap();
        assert_eq!(one.entries().len(), 1);
        two.remove_matching(&dir, |url| url.starts_with("https://example.org/"))
            .unwrap();
        assert!(two.entries().is_empty());
        one.record(second, "Other");
        one.flush(&dir).unwrap();
        two.clear(&dir).unwrap();
        one.record(first, "Page");
        one.flush(&dir).unwrap();
        assert_eq!(History::load(&dir).entries().len(), 1);

        fs::write(dir.join(FILE), b"broken").unwrap();
        one.record(second, "Other");
        assert!(one.flush(&dir).is_err());
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), b"broken");
        one.clear(&dir).unwrap();
        assert!(one.entries().is_empty());
        fs::remove_file(dir.join(LOCK)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
