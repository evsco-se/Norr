use super::*;
use crate::{navigation, session::Session, vault};
use rusqlite::{OptionalExtension, params};

pub(super) fn save_session(db: &Connection, session: &Session) -> Result<()> {
    if session.tabs.is_empty() {
        db.execute("DELETE FROM session", [])?;
    } else {
        db.prepare_cached("REPLACE INTO session(id,payload) VALUES(1,?1)")?
            .execute([vault::encode(session)?])?;
    }
    Ok(())
}

pub(crate) fn session(dir: &Path) -> windows::core::Result<(Session, VecDeque<String>)> {
    read(dir, |store| {
        let tx = store.db.transaction()?;
        let tabs: Option<Vec<u8>> = tx
            .query_row("SELECT payload FROM session WHERE id=1", [], |r| r.get(0))
            .optional()?;
        let closed: Option<Vec<u8>> = tx
            .query_row("SELECT payload FROM recently_closed WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()?;
        tx.commit()?;
        Ok((
            tabs.as_deref()
                .map(vault::decode)
                .transpose()?
                .unwrap_or_default(),
            closed
                .as_deref()
                .map(vault::decode)
                .transpose()?
                .unwrap_or_default(),
        ))
    })
    .map_err(super::profile_error)
}

pub(crate) fn update_session(dir: &Path, snapshot: Session) {
    write(dir, move |store| {
        let tx = store.db.transaction()?;
        save_session(&tx, &snapshot)?;
        tx.commit()?;
        Ok(())
    });
}

pub(crate) fn save_closed(dir: &Path, urls: &VecDeque<String>) {
    let urls = urls.clone();
    write(dir, move |store| {
        let tx = store.db.transaction()?;
        if urls.is_empty() {
            tx.execute("DELETE FROM recently_closed", [])?;
        } else {
            tx.prepare_cached("REPLACE INTO recently_closed(id,payload) VALUES(1,?1)")?
                .execute([vault::encode(&urls)?])?;
        }
        tx.commit()?;
        Ok(())
    });
}

pub(super) fn save_download(db: &Connection, item: &downloads::Entry) -> Result<()> {
    db.prepare_cached("REPLACE INTO downloads(id,started,payload) VALUES(?1,?2,?3)")?
        .execute(params![
            i64::try_from(item.id)?,
            i64::try_from(item.started)?,
            vault::encode(item)?
        ])?;
    Ok(())
}

pub(crate) fn update_download(dir: &Path, item: downloads::Entry) {
    write(dir, move |store| {
        let tx = store.db.transaction()?;
        save_download(&tx, &item)?;
        tx.prepare_cached(
            "DELETE FROM downloads WHERE id IN
             (SELECT id FROM downloads ORDER BY started DESC,id DESC LIMIT -1 OFFSET ?1)",
        )?
        .execute([downloads::MAX as i64])?;
        tx.commit()?;
        Ok(())
    });
}

pub(crate) fn remove_downloads(dir: &Path, ids: Vec<u64>) {
    if ids.is_empty() {
        return;
    }
    let old = dir.join("downloads.dpapi");
    write(dir, move |store| {
        let tx = store.db.transaction()?;
        let mut delete = tx.prepare_cached("DELETE FROM downloads WHERE id=?1")?;
        for id in ids {
            delete.execute([i64::try_from(id)?])?;
        }
        drop(delete);
        tx.commit()?;
        retire_legacy(old)
    });
}

fn downloads(db: &Connection) -> Result<Vec<downloads::Entry>> {
    let mut query =
        db.prepare_cached("SELECT payload FROM downloads ORDER BY started DESC,id DESC LIMIT ?1")?;
    let mut rows = query.query([downloads::MAX as i64])?;
    let mut list = Vec::new();
    while let Some(row) = rows.next()? {
        list.push(vault::decode(row.get_ref(0)?.as_blob()?)?);
    }
    Ok(list)
}

impl Store {
    fn history(
        &mut self,
        edit: bool,
        change: impl FnOnce(&mut Vec<history::Entry>),
    ) -> Result<Vec<history::Entry>> {
        let behavior = if edit {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        };
        let tx = self.db.transaction_with_behavior(behavior)?;
        // Load immutable ids in recency order. Only new rows need DPAPI, even
        // if another process has added visits or purged part of the list.
        let mut entries = Vec::new();
        let mut query = tx.prepare_cached("SELECT id,payload FROM history ORDER BY id DESC")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let entry = if let Some(item) = self.visits.remove(&id) {
                item
            } else {
                let mut item: history::Entry = vault::decode(row.get_ref(1)?.as_blob()?)?;
                item.id = id;
                item
            };
            entries.push(entry);
        }
        drop(rows);
        drop(query);
        self.visits.clear();
        if !edit {
            tx.commit()?;
            self.visits
                .extend(entries.iter().map(|item| (item.id, item.clone())));
            return Ok(entries);
        }
        let mut old = entries
            .iter()
            .map(|e| e.id)
            .collect::<std::collections::HashSet<_>>();
        change(&mut entries);
        let mut insert =
            tx.prepare_cached("INSERT INTO history(visited,payload) VALUES (?1,?2)")?;
        for item in entries.iter_mut().rev() {
            if item.id == 0 {
                insert.execute(params![i64::try_from(item.visited)?, vault::encode(item)?])?;
                item.id = tx.last_insert_rowid();
            } else {
                old.remove(&item.id);
            }
        }
        drop(insert);
        for id in old {
            tx.prepare_cached("DELETE FROM history WHERE id=?1")?
                .execute([id])?;
        }
        tx.commit()?;
        self.visits
            .extend(entries.into_iter().map(|item| (item.id, item)));
        Ok(Vec::new())
    }
}

// Keep the migration source intact until an explicit deletion. Otherwise
// clearing a profile would leave the old copy of the deleted records behind.
fn retire_legacy(file: PathBuf) -> Result<()> {
    match fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn edit_history(
    dir: &Path,
    forget: bool,
    change: impl FnOnce(&mut Vec<history::Entry>) + Send + 'static,
) {
    let old = dir.join("history.dpapi");
    write(dir, move |store| {
        store.history(true, change)?;
        if forget {
            retire_legacy(old)?;
        }
        Ok(())
    });
}

pub(crate) fn forget_since(dir: &Path, from: u64) {
    let old = dir.join("history.dpapi");
    write(dir, move |store| {
        let tx = store.db.transaction()?;
        tx.prepare_cached("DELETE FROM history WHERE visited>=?1")?
            .execute([i64::try_from(from)?])?;
        tx.commit()?;
        store.visits.retain(|_, entry| entry.visited < from);
        retire_legacy(old)
    });
}

pub(crate) fn forget_session(dir: &Path) {
    let old = dir.join("session.dpapi");
    write(dir, move |store| {
        let tx = store.db.transaction()?;
        tx.execute_batch("DELETE FROM session; DELETE FROM recently_closed;")?;
        tx.commit()?;
        retire_legacy(old)
    });
}

pub(crate) fn clear_history(dir: &Path) {
    let old = dir.join("history.dpapi");
    write(dir, move |store| {
        let tx = store.db.transaction()?;
        tx.execute_batch("DELETE FROM history; DELETE FROM recently_closed;")?;
        tx.commit()?;
        store.visits.clear();
        retire_legacy(old)
    });
}

#[cfg(test)]
pub(crate) fn history(dir: &Path) -> std::result::Result<Vec<history::Entry>, &'static str> {
    read(dir, |store| store.history(false, |_| {}))
}

impl App {
    pub(crate) fn refresh_history(&self) {
        let generation = self.history.borrow().generation;
        self.db_request(
            |store| store.history(false, |_| {}).map(Some),
            move |app, entries| {
                let mut list = app.history.borrow_mut();
                if list.generation != generation {
                    return;
                }
                list.merge(entries);
                drop(list);
                app.refresh_data_page("historik");
            },
        );
    }

    pub(crate) fn load_downloads(&self) {
        self.db_request(
            |store| downloads(&store.db).map(Some),
            |app, entries| {
                app.downloads.borrow_mut().hydrate(&app.profile, entries);
                app.refresh_data_page("hamtat");
            },
        );
    }

    // An internal page can become ready before background decryption ends.
    // Always check its current URL, never post a reply to an arbitrary site.
    fn refresh_data_page(&self, page: &str) {
        for window in crate::windows_open() {
            if !std::rc::Rc::ptr_eq(&self.shared, &window.shared) {
                continue;
            }
            for tab in window.tab_list() {
                if tab.private
                    || !tab.own_page()
                    || navigation::page_name(&tab.url.borrow()) != Some(page)
                    || tab.actual_url().as_deref().and_then(navigation::page_name) != Some(page)
                    || tab.ready_document.get() != Some(tab.document())
                {
                    continue;
                }
                let previous = window.panel.answering();
                window.panel.answer_to(Some(&tab));
                if page == "historik" {
                    window.send_history();
                } else if let Ok(value) =
                    window.downloads_message(&serde_json::json!({"op":"list"}))
                {
                    window.panel.send(value);
                }
                window
                    .panel
                    .answer_to(previous.as_ref().and_then(std::rc::Weak::upgrade).as_ref());
            }
        }
    }
}
