//! Profile storage lives on the existing serial disk worker. The UI owns
//! snapshots and receives data by message, never a connection or statement.
//! Only initial preferences and session routing need an answer before show.
pub(crate) mod activity;
pub(crate) mod preferences;

use crate::{App, Settings, disk, downloads, history, session, vault};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::Duration,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

const FILE: &str = "norr.sqlite3";
const MIGRATIONS: &[&str] = &[
    include_str!("database/001_profile.sql"),
    include_str!("database/002_closed.sql"),
];
const FAILED: &str = "Det gick inte att läsa eller spara Norrs lokala profil.";
static ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) const READY: u32 = WM_APP + 21;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub(crate) fn profile_error(message: &'static str) -> windows::core::Error {
    windows::core::Error::new(windows::Win32::Foundation::E_FAIL, message)
}
struct Store {
    db: Connection,
    visits: HashMap<i64, history::Entry>,
    preferences: Option<Settings>,
    version: i64,
}

impl Store {
    fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let mut db = Connection::open(dir.join(FILE))?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.pragma_update(None, "trusted_schema", false)?;
        db.pragma_update(None, "secure_delete", true)?;
        // Keep a small page cache. Let SQLite select its supported journal
        // mode on filesystems where WAL isn't available.
        db.pragma_update(None, "cache_size", -1024)?;
        let _: String = db.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        let mut visits = HashMap::new();
        if db.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize
            != MIGRATIONS.len()
        {
            // A second process can race first launch. Recheck under the lock.
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version =
                tx.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize;
            if version > MIGRATIONS.len() {
                return Err("unsupported profile version".into());
            }
            for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
                tx.execute_batch(sql)?;
                if index == 0 {
                    Self::import(&tx, dir, &mut visits)?;
                }
                tx.pragma_update(None, "user_version", (index + 1) as u32)?;
            }
            tx.commit()?;
        }
        preferences::initialize_tab_layout(&mut db)?;
        Ok(Self {
            db,
            visits,
            preferences: None,
            version: -1,
        })
    }

    /// The schema, all legacy imports and user_version commit together. Do
    /// not overwrite or rename an old file if Windows can't decrypt it.
    fn import(db: &Connection, dir: &Path, cache: &mut HashMap<i64, history::Entry>) -> Result<()> {
        match fs::read(dir.join("settings.json")) {
            Ok(raw) => {
                let mut settings: Settings = serde_json::from_slice(&raw)?;
                settings.normalize();
                preferences::write(db, &settings, None)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let visits: history::History = vault::read_json(dir, "history.dpapi")?;
        let mut insert = db.prepare("INSERT INTO history(visited,payload) VALUES (?1,?2)")?;
        for entry in visits.entries().iter().rev() {
            insert.execute(rusqlite::params![
                i64::try_from(entry.visited)?,
                vault::encode(entry)?
            ])?;
            // First history hydration can reuse the already decrypted legacy records.
            let mut visit = entry.clone();
            visit.id = db.last_insert_rowid();
            cache.insert(visit.id, visit);
        }
        let session: session::Session = vault::read_json(dir, "session.dpapi")?;
        if !session.tabs.is_empty() {
            activity::save_session(db, &session)?;
        }
        for item in vault::read_json::<Vec<downloads::Entry>>(dir, "downloads.dpapi")? {
            activity::save_download(db, &item)?;
        }
        Ok(())
    }
}

thread_local! {
    static STORE: RefCell<Option<(PathBuf, Store)>> = const { RefCell::new(None) };
}

/// Only called from disk::queue. Drop the connection on worker shutdown (or
/// when a test changes profile) so no WAL handles outlive the browser.
fn run<T>(dir: &Path, job: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
    STORE.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|(path, _)| path != dir) {
            *slot = Some((dir.to_owned(), Store::open(dir)?));
        }
        let (_, store) = slot.as_mut().expect("opened profile");
        job(store)
    })
}

pub(crate) fn take_error() -> Option<&'static str> {
    ERROR.swap(false, Ordering::Relaxed).then_some(FAILED)
}

fn report(error: &(dyn std::error::Error + Send + Sync + 'static)) {
    ERROR.store(true, Ordering::Relaxed);
    // Never log SQL parameters, a URL, a profile path or decrypted data.
    if let Some(rusqlite::Error::SqliteFailure(code, _)) = error.downcast_ref::<rusqlite::Error>() {
        eprintln!("Norr profile SQLite error {}", code.extended_code);
    }
}

fn read<T: Send + 'static>(
    dir: &Path,
    job: impl FnOnce(&mut Store) -> Result<T> + Send + 'static,
) -> std::result::Result<T, &'static str> {
    pending_read(dir, job)()
}

fn pending_read<T: Send + 'static, F>(
    dir: &Path,
    job: F,
) -> impl FnOnce() -> std::result::Result<T, &'static str> + use<T, F>
where
    F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
{
    let dir = dir.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    disk::queue(move || {
        let result = run(&dir, job).map_err(|error| {
            report(error.as_ref());
            FAILED
        });
        let _ = tx.send(result);
    });
    move || rx.recv().map_err(|_| FAILED)?
}

fn write(dir: &Path, job: impl FnOnce(&mut Store) -> Result<()> + Send + 'static) {
    let dir = dir.to_owned();
    let target = crate::app().map(|app| app.hwnd.0 as usize);
    disk::queue(move || {
        if let Err(error) = run(&dir, job) {
            report(error.as_ref());
            if let Some(window) = target {
                let _ =
                    unsafe { PostMessageW(Some(HWND(window as _)), READY, WPARAM(0), LPARAM(0)) };
            }
        }
    });
}

type Reply = Box<dyn FnOnce(&App) + Send>;

/// Keep ownership in a channel. Neither shutdown nor a forged window message
/// can leak or dereference a raw pointer received from another process.
pub(crate) struct Mailbox {
    sender: Sender<Reply>,
    receiver: Receiver<Reply>,
}

impl Default for Mailbox {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { sender, receiver }
    }
}

impl Mailbox {
    pub(crate) fn drain(&self, app: &App) {
        while let Ok(reply) = self.receiver.try_recv() {
            reply(app);
        }
        if !app.profile_error.get()
            && let Some(message) = take_error()
        {
            app.profile_error.set(true);
            app.refresh_settings();
            app.post(crate::Command::Notice(message));
        }
    }
}

impl App {
    fn db_request<T: Send + 'static>(
        &self,
        load: impl FnOnce(&mut Store) -> Result<Option<T>> + Send + 'static,
        apply: impl FnOnce(&App, T) + Send + 'static,
    ) {
        let window = self.hwnd.0 as usize;
        let sender = self.mailbox.sender.clone();
        write(&self.profile, move |store| {
            if let Some(value) = load(store)?
                && sender.send(Box::new(move |app| apply(app, value))).is_ok()
            {
                let _ =
                    unsafe { PostMessageW(Some(HWND(window as _)), READY, WPARAM(0), LPARAM(0)) };
            }
            Ok(())
        });
    }
}

#[cfg(test)]
pub(crate) fn release(dir: &Path) {
    let dir = dir.to_owned();
    let (tx, rx) = mpsc::channel();
    disk::queue(move || {
        STORE.with_borrow_mut(|slot| {
            if slot.as_ref().is_some_and(|(path, _)| *path == dir) {
                slot.take();
            }
        });
        tx.send(()).unwrap();
    });
    rx.recv().unwrap();
}

#[cfg(test)]
mod tests;
