use super::*;
use crate::navigation::Bookmark;
use rusqlite::params;
use serde_json::{Map, Value};

/// 0.8.0 saved its vertical default with the first settings snapshot. Apply
/// the new default once without changing the schema shared with 0.8.0.
pub(super) fn initialize_tab_layout(db: &mut Connection) -> Result<()> {
    if db
        .prepare("SELECT 1 FROM preferences WHERE key='tab_layout_initialized'")?
        .exists([])?
    {
        return Ok(());
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another window may have initialized the profile before we got the lock.
    if tx.execute(
        "INSERT OR IGNORE INTO preferences(key,value) VALUES ('tab_layout_initialized','true')",
        [],
    )? == 1
    {
        tx.execute(
            "INSERT INTO preferences(key,value) VALUES ('vertical_tabs','false')
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn read(db: &Connection) -> Result<Settings> {
    let mut values = Map::new();
    let mut query = db.prepare_cached("SELECT key,value FROM preferences")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let value: String = row.get(1)?;
        values.insert(row.get(0)?, serde_json::from_str(&value)?);
    }
    let mut settings: Settings = serde_json::from_value(Value::Object(values))?;
    settings.bookmarks = bookmarks(db)?;
    settings.normalize();
    Ok(settings)
}

fn bookmarks(db: &Connection) -> Result<Vec<Bookmark>> {
    let mut query = db.prepare_cached(
        "SELECT b.title,b.url,COALESCE(f.name,'')
         FROM bookmarks b LEFT JOIN folders f ON f.id=b.folder_id ORDER BY b.position",
    )?;
    Ok(query
        .query_map([], |row| {
            Ok(Bookmark {
                title: row.get(0)?,
                url: row.get(1)?,
                folder: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Keep typed preference values independent. A window geometry update must
/// not overwrite a search engine selection made by another process.
pub(super) fn write(db: &Connection, next: &Settings, previous: Option<&Settings>) -> Result<()> {
    let before = previous
        .map(serde_json::to_value)
        .transpose()?
        .unwrap_or_default();
    let after = serde_json::to_value(next)?;
    let mut save = db.prepare_cached(
        "INSERT INTO preferences(key,value) VALUES (?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
    )?;
    for (name, value) in after.as_object().ok_or("invalid settings")? {
        if name != "bookmarks" && before.get(name) != Some(value) {
            save.execute(params![name, value.to_string()])?;
        }
    }
    if previous.is_some_and(|s| s.bookmarks == next.bookmarks) {
        return Ok(());
    }
    // Another process may have committed between editing a snapshot and
    // obtaining the write lock. Roll back instead of erasing its bookmarks.
    if let Some(old) = previous
        && old.bookmarks != bookmarks(db)?
    {
        return Err("bookmark list changed in another process".into());
    }

    db.execute_batch("DELETE FROM bookmarks; DELETE FROM folders;")?;
    let mut folder = db.prepare_cached("INSERT INTO folders(name) VALUES (?1)")?;
    let mut bookmark = db.prepare_cached(
        "INSERT INTO bookmarks(position,url,title,folder_id) VALUES (?1,?2,?3,?4)",
    )?;
    let mut ids = HashMap::new();
    for (position, b) in next.bookmarks.iter().enumerate() {
        let id = if b.folder.is_empty() {
            None
        } else if let Some(id) = ids.get(&b.folder) {
            Some(*id)
        } else {
            folder.execute([&b.folder])?;
            let id = db.last_insert_rowid();
            ids.insert(&b.folder, id);
            Some(id)
        };
        bookmark.execute(params![position as i64, b.url, b.title, id])?;
    }
    Ok(())
}

impl Store {
    pub(super) fn preferences(&mut self, changed_only: bool) -> Result<Option<Settings>> {
        let version = self
            .db
            .pragma_query_value(None, "data_version", |r| r.get(0))?;
        if changed_only && version == self.version {
            return Ok(None);
        }
        let tx = self.db.transaction()?;
        let settings = read(&tx)?;
        tx.commit()?;
        if changed_only {
            if self.preferences.as_ref() == Some(&settings) {
                self.version = version;
                return Ok(None);
            }
            // Until the window accepts this refresh, it is still editing
            // the previous snapshot. Keep that baseline for queued writes.
            return Ok(Some(settings));
        }
        self.version = version;
        self.preferences = Some(settings.clone());
        Ok(Some(settings))
    }
}

impl App {
    pub(crate) fn refresh_settings(&self) {
        let rev = self.settings_revision.get();
        self.db_request(
            |db| db.preferences(true),
            move |app, mut fresh| {
                if rev != app.settings_revision.get() {
                    return;
                }
                let accepted = fresh.clone();
                super::write(&app.profile, move |store| {
                    store.preferences = Some(accepted);
                    Ok(())
                });
                fresh.blocked = fresh.blocked.max(app.settings.borrow().blocked);
                let previous = app.settings.replace(fresh);
                if previous.browser_ai != app.settings.borrow().browser_ai {
                    app.refresh_browser_ai();
                }
                if previous.start_page != app.settings.borrow().start_page {
                    app.update_start_tabs();
                }
                app.refresh_appearance();
                app.reflow_chrome();
                app.bookmarks_changed();
            },
        );
    }
}

pub(crate) fn load(dir: &Path) -> windows::core::Result<Settings> {
    begin(dir)()
}

pub(crate) fn begin(dir: &Path) -> impl FnOnce() -> windows::core::Result<Settings> + use<> {
    let finish = super::pending_read(dir, |db| {
        db.preferences(false)?
            .ok_or_else(|| "missing preferences".into())
    });
    move || finish().map_err(super::profile_error)
}

pub(crate) fn save(dir: &Path, mut settings: Settings) {
    super::write(dir, move |store| {
        if store
            .preferences
            .as_ref()
            .is_some_and(|old| old.bookmarks == settings.bookmarks)
        {
            settings.normalize_preferences();
        } else {
            settings.normalize();
        }
        let tx = store
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        write(&tx, &settings, store.preferences.as_ref())?;
        tx.commit()?;
        store.preferences = Some(settings);
        Ok(())
    });
}
