//! The AI panel owns the workspace schema. Serialize the entire workspace and
//! its endpoint-scoped keys as one current-user DPAPI record via the vault.
use crate::vault;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::Path,
    time::Duration,
};
use zeroize::Zeroize;

const FILE: &str = "ai.dpapi";
const LOCK: &str = "ai.lock";
const MAX_PLAIN: usize = 4 * 1024 * 1024;
const MAX_ENCRYPTED: u64 = (MAX_PLAIN + 64 * 1024) as u64;
const READ_ERROR: &str =
    "Det gick inte att läsa AI-historiken med det här Windows-kontot. Filen lämnas oförändrad.";
const FULL: &str = "AI-historiken och inställningarna får tillsammans vara högst 4 MiB.";
const CONFLICT: &str = "AI-historiken ändrades i ett annat fönster. Din ändring har inte sparats. Kopiera det du behöver och öppna skriptpanelen igen.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub workspace: Value,
    pub keys: BTreeMap<String, String>,
    // Key changes are independent of the panel's workspace snapshot.
    #[serde(default)]
    pub revision: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            workspace: Value::Object(Default::default()),
            keys: BTreeMap::new(),
            revision: 0,
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        for secret in self.keys.values_mut() {
            secret.zeroize();
        }
    }
}

// Count the actual JSON bytes (including escaping) before encrypting without
// allocating another plaintext buffer. The vault wipes its DPAPI buffers.
struct Budget(usize);

impl Write for Budget {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(data.len())
            .ok_or_else(|| io::Error::other(FULL))?;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn validate(state: &State) -> Result<(), &'static str> {
    if !state.workspace.is_object() {
        return Err("AI-inställningarna har fel format.");
    }
    if state.keys.len() > 24 {
        return Err("Du kan spara högst 24 API-nycklar.");
    }
    if state.keys.iter().any(|(id, secret)| {
        id.trim().is_empty()
            || secret.is_empty()
            || secret.len() > 4096
            || !secret.bytes().all(|b| b.is_ascii_graphic())
    }) {
        return Err("Ange en API-nyckel med 1–4 096 synliga ASCII-tecken utan blanksteg.");
    }
    serde_json::to_writer(Budget(MAX_PLAIN), state).map_err(|_| FULL)
}

pub fn load(dir: &Path) -> Result<State, String> {
    if fs::metadata(dir.join(FILE)).is_ok_and(|m| m.len() > MAX_ENCRYPTED) {
        return Err(READ_ERROR.into());
    }
    let state: State = vault::read_json(dir, FILE).map_err(|_| READ_ERROR)?;
    validate(&state).map_err(|_| READ_ERROR)?;
    Ok(state)
}

fn writer_lock(dir: &Path) -> Result<File, &'static str> {
    // Allow brief overlap between windows without blocking the UI indefinitely.
    for _ in 0..2 {
        if let Ok(lock) = vault::writer_lock(dir, LOCK) {
            return Ok(lock);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    vault::writer_lock(dir, LOCK)
}

fn edit(
    dir: &Path,
    change: impl FnOnce(&mut State) -> Result<bool, &'static str>,
) -> Result<State, String> {
    let _lock = writer_lock(dir)?;
    let mut current = load(dir)?;
    if change(&mut current)? {
        validate(&current)?;
        vault::write_json(dir, FILE, &current)?;
    }
    Ok(current)
}

pub fn save_workspace(dir: &Path, expected: u64, workspace: Value) -> Result<u64, String> {
    let state = edit(dir, |current| {
        if current.workspace == workspace {
            return Ok(false);
        }
        if current.revision != expected {
            return Err(CONFLICT);
        }
        current.revision = current.revision.checked_add(1).ok_or(CONFLICT)?;
        current.workspace = workspace;
        Ok(true)
    })?;
    Ok(state.revision)
}

pub fn save_key(dir: &Path, connection: &str, secret: Option<&str>) -> Result<State, String> {
    edit(dir, |current| {
        if current.keys.get(connection).map(String::as_str) == secret {
            return Ok(false);
        }
        let previous = match secret {
            Some(key) => current.keys.insert(connection.to_owned(), key.to_owned()),
            None => current.keys.remove(connection),
        };
        if let Some(mut key) = previous {
            key.zeroize();
        }
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{path::PathBuf, time::SystemTime};

    struct Profile(PathBuf);

    impl Profile {
        fn new() -> Self {
            let time = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("norr-ai-{}-{time}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Profile {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join(FILE));
            let _ = fs::remove_file(self.0.join(LOCK));
            let _ = fs::remove_dir(&self.0);
        }
    }

    #[test]
    fn chat_and_keys_round_trip_encrypted() {
        let profile = Profile::new();
        let dir = &profile.0;
        let state = load(dir).unwrap();
        assert_eq!(state.workspace, json!({}));
        assert!(state.keys.is_empty());
        let provider = "demo|https://example.test/v1/chat/completions";
        let secret = "synthetic-test-secret-123";
        let message = "Förklara den här funktionen";
        let workspace = json!({"chats":[{"text":message}],"providers":[{"model":"demo-model"}]});
        save_workspace(dir, state.revision, workspace.clone()).unwrap();
        save_key(dir, provider, Some(secret)).unwrap();
        let bytes = fs::read(dir.join(FILE)).unwrap();
        for plain in [provider, secret, message, "demo-model"] {
            assert!(!bytes.windows(plain.len()).any(|w| w == plain.as_bytes()));
        }
        let restored = load(dir).unwrap();
        assert_eq!(restored.workspace, workspace);
        assert!(restored.keys[provider] == secret);
        save_key(dir, provider, None).unwrap();
        assert!(load(dir).unwrap().keys.is_empty());
    }

    #[test]
    fn stale_saves_preserve_newer_chats_and_independent_keys() {
        let profile = Profile::new();
        let dir = &profile.0;
        // Profiles written before revisions were introduced start at zero.
        vault::write_json(dir, FILE, &json!({"workspace":{},"keys":{}})).unwrap();
        let first = load(dir).unwrap().revision;
        let second = load(dir).unwrap().revision;
        assert_eq!(first, 0);
        save_key(dir, "a", Some("first-key")).unwrap();
        let chat = json!({"chats":[{"id":"one"}]});
        let updated = save_workspace(dir, first, chat.clone()).unwrap();
        let second_view = save_key(dir, "b", Some("second-key")).unwrap();
        assert_eq!(second_view.workspace, chat);
        assert!(second_view.keys["a"] == "first-key");
        assert_eq!(
            save_workspace(dir, second, json!({"chats":[]})).unwrap_err(),
            CONFLICT
        );
        let latest = load(dir).unwrap();
        assert_eq!(latest.workspace, chat);
        assert_eq!(latest.revision, updated);
        assert!(latest.keys["b"] == "second-key");
        save_key(dir, "a", None).unwrap();
        save_workspace(dir, updated, json!({"chats":[]})).unwrap();
        let latest = load(dir).unwrap();
        assert!(!latest.keys.contains_key("a"));
        assert!(latest.keys["b"] == "second-key");
    }

    #[test]
    fn damaged_or_unrecognized_data_is_never_replaced() {
        let profile = Profile::new();
        let dir = &profile.0;
        let path = dir.join(FILE);
        let lock = vault::writer_lock(dir, LOCK).unwrap();
        assert!(save_workspace(dir, 0, json!({})).is_err());
        drop(lock);
        vault::write_json(
            dir,
            FILE,
            &json!({"workspace":{},"keys":{},"newField":true}),
        )
        .unwrap();
        let bytes = fs::read(&path).unwrap();
        for damaged in [bytes, b"broken".to_vec(), Vec::new()] {
            fs::write(&path, &damaged).unwrap();
            assert!(load(dir).is_err());
            assert!(save_workspace(dir, 0, json!({})).is_err());
            assert!(save_key(dir, "a", Some("synthetic-key")).is_err());
            assert!(fs::read(&path).unwrap() == damaged);
        }
    }

    #[test]
    fn bounds_keys_and_serialized_workspace() {
        let mut state = State {
            workspace: Value::Null,
            keys: BTreeMap::new(),
            revision: 0,
        };
        assert!(validate(&state).is_err());
        state.workspace = json!({});
        for bad in ["", "a b", "a\tb", "nyckelå", "a\u{7f}", &"a".repeat(4097)] {
            state.keys.insert("test".into(), bad.into());
            assert!(validate(&state).is_err());
        }
        state.keys = (0..24).map(|i| (i.to_string(), "a".repeat(4096))).collect();
        validate(&state).unwrap();
        state.keys.insert("extra".into(), "extra".into());
        assert!(validate(&state).is_err());

        let available = MAX_PLAIN - br#"{"workspace":{"chat":""},"keys":{},"revision":0}"#.len();
        let mut state = State {
            workspace: json!({"chat": "a".repeat(available)}),
            keys: BTreeMap::new(),
            revision: 0,
        };
        validate(&state).unwrap();
        state.workspace = json!({"chat": "\n".repeat(available / 2 + 1)});
        assert_eq!(validate(&state), Err(FULL));
    }
}
