use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn profile() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "norr-db-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn legacy_profile_imports_once_and_activity_survives_reopen() {
    let dir = profile();
    let settings = br#"{"startup":"restore","bookmarks":[{"title":"Local","url":"https://one.test/","folder":"Work"},{"title":"Next","url":"https://two.test/","folder":"Work"}]}"#;
    fs::write(dir.join("settings.json"), settings).unwrap();
    let url = "https://visits.test/full-path";
    let mut history = history::History::default();
    history.record(url, "Sensitive visit");
    vault::write_json(&dir, "history.dpapi", &history).unwrap();
    let session = session::Session {
        tabs: vec![session::Saved {
            url: url.into(),
            title: "Session tab".into(),
            pinned: true,
        }],
        active: 0,
    };
    vault::write_json(&dir, "session.dpapi", &session).unwrap();
    let download = downloads::Entry {
        id: 8,
        started: 100,
        path: "personal-file.txt".into(),
        state: "done".into(),
        ..Default::default()
    };
    vault::write_json(&dir, "downloads.dpapi", &[download]).unwrap();
    let mut loaded = Settings::load(&dir);
    assert_eq!(loaded.startup, "restore");
    assert_eq!(loaded.bookmarks.len(), 2);
    assert_eq!(loaded.bookmarks[1].folder, "Work");
    assert_eq!(fs::read(dir.join("settings.json")).unwrap(), settings);
    let version = read(&dir, |store| {
        let version: u32 = store
            .db
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let journal: String = store
            .db
            .pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        assert_eq!(journal, "wal");
        let count: i64 = store
            .db
            .query_row("SELECT COUNT(*) FROM folders", [], |r| r.get(0))?;
        assert_eq!(count, 1);
        let count: i64 = store
            .db
            .query_row("SELECT COUNT(*) FROM downloads", [], |r| r.get(0))?;
        assert_eq!(count, 1);
        Ok(version)
    })
    .unwrap();
    assert_eq!(version as usize, MIGRATIONS.len());
    assert_eq!(history::History::load(&dir).entries()[0].url, url);
    let closed = VecDeque::from([url.to_owned()]);
    activity::save_closed(&dir, &closed);
    loaded.bookmarks.remove(0);
    loaded.save(&dir);
    release(&dir);

    let (restored, undo) = activity::session(&dir).unwrap();
    assert!(session == restored);
    assert_eq!(undo, closed);
    assert_eq!(Settings::load(&dir).bookmarks.len(), 1);
    activity::remove_downloads(&dir, vec![8]);
    activity::update_session(&dir, session::Session::default());
    activity::clear_history(&dir);
    release(&dir);
    let bytes = fs::read(dir.join(FILE)).unwrap();
    for secret in [url, "Session tab", "Sensitive visit", "personal-file.txt"] {
        assert!(
            !bytes
                .windows(secret.len())
                .any(|part| part == secret.as_bytes())
        );
    }
    let (saved, undo) = activity::session(&dir).unwrap();
    assert!(saved.tabs.is_empty() && undo.is_empty());
    assert!(history::History::load(&dir).entries().is_empty());
    release(&dir);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn damaged_legacy_file_rolls_back_migration_and_keeps_source() {
    let dir = profile();
    fs::write(dir.join("history.dpapi"), b"broken").unwrap();
    assert!(Store::open(&dir).is_err());
    let db = Connection::open(dir.join(FILE)).unwrap();
    let version: u32 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 0);
    let count: u32 = db
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='bookmarks'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(fs::read(dir.join("history.dpapi")).unwrap(), b"broken");
    drop(db);
    vault::write_json(&dir, "history.dpapi", &history::History::default()).unwrap();
    drop(Store::open(&dir).unwrap());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_bookmark_edit_cannot_replace_a_newer_list() {
    let dir = profile();
    let mut store = Store::open(&dir).unwrap();
    let old = store.preferences(false).unwrap().unwrap();
    let mut newer = old.clone();
    newer.bookmarks.push(crate::navigation::Bookmark {
        title: "Another window".into(),
        url: "https://new.test/".into(),
        folder: "Work".into(),
    });
    let mut other = Store::open(&dir).unwrap();
    let tx = other.db.transaction().unwrap();
    preferences::write(&tx, &newer, Some(&old)).unwrap();
    tx.commit().unwrap();
    drop(other);
    let mut stale = newer.clone();
    stale.bookmarks.last_mut().unwrap().title = "Stale edit".into();
    let tx = store.db.transaction().unwrap();
    assert!(preferences::write(&tx, &stale, Some(&old)).is_err());
    tx.rollback().unwrap();
    assert_eq!(
        store.preferences(false).unwrap().unwrap().bookmarks,
        newer.bookmarks
    );
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unreadable_session_does_not_become_a_blank_snapshot() {
    let dir = profile();
    let store = Store::open(&dir).unwrap();
    store
        .db
        .execute("INSERT INTO session VALUES(1,x'01')", [])
        .unwrap();
    drop(store);
    assert!(activity::session(&dir).is_err());
    release(&dir);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn browser_ai_requires_opt_in_and_resets_to_off() {
    let dir = profile();
    let mut settings = Settings::load(&dir);
    assert!(!settings.browser_ai);
    assert!(settings.set("browser_ai", &"true".into()).is_err());
    assert!(!settings.browser_ai);
    settings.set("browser_ai", &true.into()).unwrap();
    settings.save(&dir);
    release(&dir);

    let mut reopened = Settings::load(&dir);
    assert!(reopened.browser_ai);
    reopened.reset();
    reopened.save(&dir);
    release(&dir);
    assert!(!Settings::load(&dir).browser_ai);
    release(&dir);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn upgrades_to_top_tabs_once_and_remembers_later_layout_changes() {
    let dir = profile();
    assert!(!Settings::default().vertical_tabs);
    let db = Connection::open(dir.join(FILE)).unwrap();
    for sql in &MIGRATIONS[..2] {
        db.execute_batch(sql).unwrap();
    }
    db.execute_batch("PRAGMA user_version=2;
        INSERT INTO preferences VALUES('vertical_tabs','true'),('sidebar','false'),('blocked','17');").unwrap();
    drop(db);
    let mut store = Store::open(&dir).unwrap();
    let top = store.preferences(false).unwrap().unwrap();
    let schema: u32 = store
        .db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(schema, 2);
    assert!(!top.vertical_tabs && !top.sidebar);
    assert_eq!(top.blocked, 17);
    let mut side = top.clone();
    side.vertical_tabs = true;
    let tx = store.db.transaction().unwrap();
    preferences::write(&tx, &side, Some(&top)).unwrap();
    tx.commit().unwrap();
    drop(store);
    let mut reopened = Store::open(&dir).unwrap();
    assert!(reopened.preferences(false).unwrap().unwrap().vertical_tabs);
    drop(reopened);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn upgrades_one_version_and_refuses_newer_schema() {
    let dir = profile();
    let db = Connection::open(dir.join(FILE)).unwrap();
    db.execute_batch(MIGRATIONS[0]).unwrap();
    db.execute_batch("PRAGMA user_version=1; INSERT INTO preferences VALUES('blocked','17');")
        .unwrap();
    drop(db);
    let mut store = Store::open(&dir).unwrap();
    assert_eq!(store.preferences(false).unwrap().unwrap().blocked, 17);
    store.db.pragma_update(None, "user_version", 100).unwrap();
    drop(store);
    assert!(Store::open(&dir).is_err());
    fs::remove_dir_all(dir).unwrap();
}
