//! The trusted editor owns the worker. A web page can supply data to a
//! particular operation, but cannot select a command, recipient or AI service.
use super::*;
pub(super) mod local;
use std::path::Path;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};

const CHANGED: &str = "Sidan eller skriptet har ändrats. Kör skriptet igen.";
const INVALID_REPLY: &str = "Sidan gav inget giltigt svar.";
const AI_BUSY: &str = "Vänta tills det pågående AI-anropet är klart.";
const AI_FAILED: &str = "Det gick inte att slutföra AI-anropet.";

pub(super) struct Session {
    run: u64,
    tab: Weak<Tab>,
    document: u64,
    origin: String,
    token: Zeroizing<String>,
}

impl Session {
    pub(super) fn is_run(&self, run: u64) -> bool {
        self.run == run
    }

    fn valid(&self, a: &App, run: u64) -> bool {
        self.run == run
            && a.target().is_ok_and(|(tab, url)| {
                self.tab.ptr_eq(&Rc::downgrade(&tab))
                    && tab.document() == self.document
                    && scripts::origin(&url).as_ref() == Some(&self.origin)
            })
    }
}

pub(super) struct Request {
    id: u64,
    run: Option<u64>,
    reply: Receiver<Result<Value, String>>,
}

// Canceling an HTTP request drops its receiver, but the synchronous WinHTTP
// call can still be in progress. Count workers until they actually exit.
static WORKERS: AtomicUsize = AtomicUsize::new(0);
struct Slot;

impl Slot {
    fn acquire() -> Result<Self, &'static str> {
        WORKERS
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 2).then_some(n + 1)
            })
            .map_err(|_| AI_BUSY)?;
        Ok(Self)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        WORKERS.fetch_sub(1, Ordering::Relaxed);
    }
}

fn page_result(raw: &str) -> Result<Value, String> {
    if raw.len() > 256 * 1024 {
        return Err("Svaret från sidan är större än 256 KiB.".into());
    }
    let mut data: Value = serde_json::from_str(raw).map_err(|_| INVALID_REPLY)?;
    match data["ok"].as_bool() {
        Some(true) if data.get("value").is_some() => Ok(data["value"].take()),
        Some(false) => Err(data["error"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(INVALID_REPLY)
            .chars()
            .take(512)
            .collect()),
        _ => Err(INVALID_REPLY.into()),
    }
}

fn connection_id(data: &Value) -> Result<String, String> {
    let provider = data["provider"].as_str().ok_or(BAD)?;
    let endpoint = data["endpoint"].as_str().ok_or(BAD)?;
    scripts::ai::validate_endpoint(provider, endpoint)?;
    Ok(format!("{provider}|{endpoint}"))
}

impl Panel {
    pub(super) fn set_ai_private(&self, private: bool) {
        if self.ai_private.replace(private) != private {
            self.ai.take();
            self.ai_revision.take();
            self.ai_keys.borrow_mut().clear();
        }
    }

    // Only the local editor sees the connection identifiers. Never send the
    // credentials to the WebView, or regular chat content to a private tab.
    fn ai_data(
        &self,
        dir: &Path,
        private: bool,
        data: &mut Value,
    ) -> Result<Option<Value>, String> {
        let key = if data["cmd"] == "aiKey" {
            let Value::String(key) = data["key"].take() else {
                return Err(BAD.into());
            };
            Some(Zeroizing::new(key))
        } else {
            None
        };
        if !self.docked() {
            return Err(CHANGED.into());
        }
        self.set_ai_private(private);
        let save = data["cmd"] == "aiSave";
        let remember = data["remember"] == true;
        if private && (save || (key.is_some() && remember)) {
            return Err(
                "Historik, inställningar och nya API-nycklar kan inte sparas i inkognitoläge."
                    .into(),
            );
        }
        if save {
            if !data["workspace"].is_object() {
                return Err(BAD.into());
            }
            let expected = self.ai_revision.get().ok_or("Öppna AI-chatten på nytt.")?;
            let revision = scripts::store::save_workspace(dir, expected, data["workspace"].take())?;
            self.ai_revision.set(Some(revision));
            return Ok(None);
        }
        let mut state = if let Some(key) = key {
            let connection = connection_id(data)?;
            if key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
                return Err("Nyckeln innehåller ogiltiga tecken eller är för lång.".into());
            }
            let state = if private {
                let state = scripts::store::load(dir)?;
                if state.keys.contains_key(&connection) {
                    return Err("Sparade API-nycklar kan inte ändras i inkognitoläge.".into());
                }
                state
            } else {
                let persist = (remember && !key.is_empty()).then_some(key.as_str());
                scripts::store::save_key(dir, &connection, persist)?
            };
            let mut keys = self.ai_keys.borrow_mut();
            if !remember && !key.is_empty() {
                keys.insert(connection, key);
            } else {
                keys.remove(&connection);
            }
            state
        } else {
            scripts::store::load(dir)?
        };
        if private {
            self.ai_keys
                .borrow_mut()
                .retain(|id, _| !state.keys.contains_key(id));
        }
        let mut reply = json!({"event":"aiState", "id":data["id"], "private":private,
            "saved":state.keys.keys().collect::<Vec<_>>(),
            "session":self.ai_keys.borrow().keys().collect::<Vec<_>>()});
        if data["cmd"] == "aiLoad" {
            // A key update never refreshes the editor's chat snapshot.
            self.ai_revision.set((!private).then_some(state.revision));
            reply["workspace"] = if private {
                json!({})
            } else {
                state.workspace.take()
            };
        }
        Ok(Some(reply))
    }

    fn ai_key(&self, dir: &Path, connection: &str) -> Result<Zeroizing<String>, String> {
        if !self.ai_private.get()
            && let Some(key) = self.ai_keys.borrow().get(connection)
        {
            return Ok(key.clone());
        }
        // A different window may have saved a key since this private panel
        // was opened. A private session key must never override a stored one.
        let mut state = scripts::store::load(dir)?;
        if let Some(key) = state.keys.remove(connection) {
            self.ai_keys.borrow_mut().remove(connection);
            return Ok(Zeroizing::new(key));
        }
        Ok(self
            .ai_keys
            .borrow()
            .get(connection)
            .cloned()
            .unwrap_or_default())
    }

    fn code_reply(&self, run: u64, id: u64, result: Result<Value, String>) {
        let (value, error) = match result {
            Ok(value) => (value, None),
            Err(error) => (Value::Null, Some(error)),
        };
        self.send(json!({"event":"codeReply","run":run,"id":id,
            "ok":error.is_none(),"value":value,"error":error}));
    }

    fn ai_reply(&self, id: u64, result: Result<Value, String>) {
        let payload = match result {
            Ok(value) => json!({"event":"aiReply","id":id,"ok":true,"value":value}),
            Err(error) => json!({"event":"aiReply","id":id,"ok":false,"error":error}),
        };
        self.send(payload);
    }
}

impl App {
    pub(super) fn end_code(&self, clear: bool) {
        let Some(session) = self.panel.code.take() else {
            return;
        };
        if self
            .panel
            .ai
            .borrow()
            .as_ref()
            .is_some_and(|q| q.run == Some(session.run))
        {
            self.panel.ai.take();
        }
        if clear
            && session.valid(self, session.run)
            && let Some(tab) = session.tab.upgrade()
            && let Some(web) = tab.page()
            && let Ok(js) =
                scripts::page_call(&session.origin, &session.token, "remove", &json!([]))
        {
            let _ = unsafe { web.ExecuteScript(&HSTRING::from(js), None) };
        }
    }

    pub(super) fn code_message(&self, data: &mut Value) -> Result<(), String> {
        let p = &self.panel;
        let run = data["run"].as_u64();
        let id = data["id"].as_u64();
        match data["cmd"].as_str() {
            Some("codeStart") => {
                let run = run.ok_or(BAD)?;
                if !p.docked() || p.running() || p.code.borrow().is_some() {
                    return Err("Öppna kodredigeraren och avsluta pågående skript först.".into());
                }
                let recipe: scripts::Recipe =
                    serde_json::from_value(data["recipe"].take()).map_err(|_| BAD)?;
                scripts::validate(&recipe)?;
                if recipe.code.is_none() {
                    return Err(BAD.into());
                }
                let (tab, url) = self.target()?;
                if scripts::origin(&url).as_ref() != Some(&recipe.origin) {
                    return Err("Öppna webbplatsen som skriptet tillhör.".into());
                }
                p.code.replace(Some(Session {
                    run,
                    tab: Rc::downgrade(&tab),
                    document: tab.document(),
                    origin: recipe.origin,
                    token: vault::generate()?,
                }));
                p.send(json!({"event":"codeReady","run":run}));
            }
            Some("codePage") => {
                let (run, id) = (run.ok_or(BAD)?, id.ok_or(BAD)?);
                if let Err(error) = self.code_page(run, id, data) {
                    p.code_reply(run, id, Err(error));
                }
            }
            Some("codeEnd") => {
                if p.code.borrow().as_ref().is_some_and(|s| Some(s.run) == run) {
                    self.end_code(data["clear"].as_bool().unwrap_or(true));
                }
            }
            Some("aiAsk") => {
                let id = id.ok_or(BAD)?;
                if let Err(error) = self.ai_ask(id, data) {
                    p.ai_reply(id, Err(error));
                }
            }
            Some("aiCancel") => {
                if p.ai.borrow().as_ref().is_some_and(|q| Some(q.id) == id) {
                    p.ai.take();
                }
            }
            _ => return Err(BAD.into()),
        }
        Ok(())
    }

    fn code_page(&self, run: u64, id: u64, data: &Value) -> Result<(), String> {
        let epoch = self.panel.epoch.get();
        let (tab, token, js) = {
            let session = self.panel.code.borrow();
            let s = session
                .as_ref()
                .filter(|s| self.panel.docked() && s.valid(self, run))
                .ok_or(CHANGED)?;
            let op = data["op"].as_str().ok_or(BAD)?;
            let js = scripts::page_call(&s.origin, &s.token, op, &data["args"])?;
            (s.tab.upgrade().ok_or(CHANGED)?, s.token.clone(), js)
        };
        let owner = self.panel_owner();
        let callback = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw| {
            let Some(a) = owner.upgrade().filter(|a| a.panel.current(epoch)) else {
                return Ok(());
            };
            // A second editor run may reuse a numeric request identifier.
            if a.panel
                .code
                .borrow()
                .as_ref()
                .is_some_and(|s| s.token == token && s.valid(&a, run))
            {
                let result = if hr.is_ok() {
                    page_result(&raw)
                } else {
                    Err(INVALID_REPLY.into())
                };
                a.panel.code_reply(run, id, result);
            }
            Ok(())
        }));
        unsafe {
            tab.page()
                .ok_or(NOT_READY)?
                .ExecuteScript(&HSTRING::from(js), &callback)
        }
        .map_err(|_| NOT_READY.to_owned())
    }

    pub(super) fn ai_allowed(&self, run: Option<u64>) -> bool {
        self.settings.borrow().browser_ai
            && self.panel.docked()
            && !self.panel.asked_by_page()
            && self
                .current()
                .is_some_and(|tab| tab.private == self.panel.ai_private.get())
            && run.is_none_or(|run| {
                self.panel
                    .code
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.valid(self, run))
            })
    }

    pub(super) fn ai_workspace(&self, data: &mut Value) -> Result<(), String> {
        if !self.ai_allowed(None) {
            return Err(CHANGED.into());
        }
        let private = self.current().ok_or(CHANGED)?.private;
        if let Some(reply) = self.panel.ai_data(&self.profile, private, data)? {
            self.panel.send(reply);
        }
        Ok(())
    }

    fn ai_ask(&self, id: u64, data: &mut Value) -> Result<(), String> {
        let run = match &data["run"] {
            Value::Null => None,
            n => Some(n.as_u64().ok_or(BAD)?),
        };
        if !self.ai_allowed(run) {
            return Err(CHANGED.into());
        }
        if self.panel.ai.borrow().is_some() {
            return Err(AI_BUSY.into());
        }
        let provider = data["provider"].as_str().ok_or(BAD)?.to_owned();
        let endpoint = data["endpoint"].as_str().ok_or(BAD)?.to_owned();
        let key = self.panel.ai_key(&self.profile, &connection_id(data)?)?;
        if key.is_empty()
            && matches!(
                provider.as_str(),
                "openai" | "gemini" | "anthropic" | "openrouter"
            )
        {
            return Err("Lägg till en API-nyckel under Anslutningar.".into());
        }
        let list = data["list"] == true;
        let installed = list && data["installed"] == true;
        let model = data["model"].as_str().unwrap_or_default().to_owned();
        let system = data["system"].as_str().unwrap_or_default().to_owned();
        let messages: Vec<scripts::ai::Message> = if list && run.is_none() {
            vec![]
        } else {
            serde_json::from_value(data["messages"].take()).map_err(|_| BAD)?
        };
        if run.is_some() && (list || messages.len() != 1 || !system.is_empty()) {
            return Err(BAD.into());
        }
        let slot = Slot::acquire()?;
        let (sender, reply) = mpsc::channel();
        let handle = self.hwnd.0 as usize;
        std::thread::Builder::new()
            .name("norr-ai".into())
            .spawn(move || {
                let _slot = slot;
                let result = if installed {
                    scripts::ai::local::list(&provider, &endpoint, &key).map(|ids| json!(ids))
                } else if list {
                    scripts::ai::models(&provider, &endpoint, &key).map(|ids| json!(ids))
                } else {
                    scripts::ai::chat(&provider, &endpoint, &model, &key, &system, &messages)
                        .map(Value::String)
                };
                if sender.send(result).is_ok() {
                    // Only a notification crosses the window queue. The private
                    // channel belongs to this editor and is dropped on cancel.
                    let hwnd = HWND(handle as *mut _);
                    let _ = unsafe { PostMessageW(Some(hwnd), AI_RESULT, WPARAM(0), LPARAM(0)) };
                }
            })
            .map_err(|_| AI_FAILED)?;
        self.panel.ai.replace(Some(Request { id, run, reply }));
        Ok(())
    }

    pub(crate) fn ai_result(&self) {
        let Some(request) = self.panel.ai.take() else {
            return;
        };
        let result = match request.reply.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(AI_FAILED.into()),
            Err(TryRecvError::Empty) => {
                self.panel.ai.replace(Some(request));
                return;
            }
        };
        if self.ai_allowed(request.run) {
            self.panel.ai_reply(request.id, result);
        }
    }
}

#[test]
fn page_data_cannot_choose_reply_or_commands() {
    let raw = r#"{"ok":true,"id":99,"event":"aiReply","cmd":"vaultList","value":{"n":1}}"#;
    assert_eq!(page_result(raw).unwrap(), json!({"n":1}));
    assert_eq!(
        page_result(r#"{"ok":true,"value":null}"#).unwrap(),
        Value::Null
    );
    for bad in ["null", r#"{"ok":true}"#, r#"{"ok":1,"value":"not a bool"}"#] {
        assert!(page_result(bad).is_err());
    }
    assert!(page_result(&" ".repeat(256 * 1024 + 1)).is_err());
}

#[test]
fn large_messages_only_allow_the_actual_save_command() {
    let text = "a".repeat(MESSAGE_LIMIT);
    let save = format!(r#"{{ "workspace":{{"text":"{text}"}},"cmd" : "aiSave" }}"#);
    assert!(panel_data(&save).is_ok());
    let other = format!(r#"{{"cmd":"aiSave","text":"{text}","cmd":"aiKey"}}"#);
    assert!(panel_data(&other).is_err());
    assert!(panel_data(&" ".repeat(AI_SAVE_LIMIT + 1)).is_err());
}

#[test]
fn private_chat_cannot_view_history_or_change_stored_keys() {
    let dir = std::env::temp_dir().join(format!(
        "norr-chat-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let panel = Panel::default();
    panel.dock.set(true);
    let endpoint = "https://example.test/v1/chat/completions";
    let other = "https://other.test/v1/chat/completions";
    let connection = format!("custom|{endpoint}");
    let key_cmd = |url: &str, secret: &str, remember: bool| {
        json!({
            "cmd":"aiKey", "provider":"custom", "endpoint":url, "key":secret, "remember":remember
        })
    };
    let load = |private| {
        panel
            .ai_data(&dir, private, &mut json!({"cmd":"aiLoad"}))
            .unwrap()
            .unwrap()
    };
    let chat = json!({"chats":[{"title":"Ordinarie chatt"}]});
    assert_eq!(load(false)["workspace"], json!({}));
    let mut save = json!({"cmd":"aiSave","workspace":chat});
    panel.ai_data(&dir, false, &mut save).unwrap();
    panel
        .ai_data(&dir, false, &mut key_cmd(endpoint, "saved-key", true))
        .unwrap();
    panel
        .ai_data(&dir, false, &mut key_cmd(other, "normal-key", false))
        .unwrap();
    let path = dir.join("ai.dpapi");
    let bytes = std::fs::read(&path).unwrap();
    let private = load(true);
    assert_eq!(private["private"], true);
    assert_eq!(private["workspace"], json!({}));
    assert_eq!(private["session"], json!([]));
    assert_eq!(private["saved"], json!([connection]));
    assert!(!private.to_string().contains("saved-key"));
    assert!(panel.ai_key(&dir, &connection).unwrap().as_str() == "saved-key");
    for mut rejected in [
        json!({"cmd":"aiSave","workspace":{"chats":[]}}),
        key_cmd(other, "remember", true),
        key_cmd(endpoint, "replace", false),
        key_cmd(endpoint, "", false),
    ] {
        assert!(panel.ai_data(&dir, true, &mut rejected).is_err());
    }
    panel
        .ai_data(&dir, true, &mut key_cmd(other, "private-key", false))
        .unwrap();
    assert!(
        panel
            .ai_key(&dir, &format!("custom|{other}"))
            .unwrap()
            .as_str()
            == "private-key"
    );
    assert!(std::fs::read(&path).unwrap() == bytes);
    let regular = load(false);
    assert_eq!(regular["private"], false);
    assert_eq!(regular["session"], json!([]));
    assert_eq!(regular["workspace"], chat);

    // Saving a key after another window updates the chat must not grant the
    // older editor permission to overwrite that newer chat.
    let newer = json!({"chats":[{"title":"Nyare chatt"}]});
    let revision = panel.ai_revision.get().unwrap();
    scripts::store::save_workspace(&dir, revision, newer.clone()).unwrap();
    panel
        .ai_data(&dir, false, &mut key_cmd(endpoint, "replacement", true))
        .unwrap();
    let mut stale = json!({"cmd":"aiSave", "workspace":chat});
    assert!(panel.ai_data(&dir, false, &mut stale).is_err());
    assert_eq!(load(false)["workspace"], newer);
    assert!(panel.ai_key(&dir, &connection).unwrap().as_str() == "replacement");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(dir.join("ai.lock")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
