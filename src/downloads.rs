//! Follow downloads for Norr's own download page. WebView2 does the work.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::UI::Shell::ShellExecuteW,
    core::{Interface, PCWSTR, Result},
};

const FILE: &str = "downloads.dpapi";
const MAX: usize = 200;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: u64,
    pub path: String,
    pub url: String,
    pub size: i64,
    pub started: u64,
    /// "active", "done" or "stopped".
    pub state: String,
}

#[derive(Default)]
pub struct List {
    entries: Vec<Entry>,
    live: Vec<(u64, ICoreWebView2DownloadOperation)>,
    private: Vec<u64>,
    loaded: bool,
    next: u64,
}

pub struct Pending {
    id: u64,
    profile: Weak<Shared>,
    args: ICoreWebView2DownloadStartingEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        // A window can close with a Save As dialog still in its command queue.
        // The shared profile may outlive that window. Never silently accept.
        if let Some(deferral) = self.deferral.take() {
            if let Some(profile) = self.profile.upgrade() {
                profile.downloads.borrow_mut().remove(self.id);
            }
            unsafe {
                let _ = self.args.SetCancel(true);
                let _ = deferral.Complete();
            }
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl List {
    fn load(&mut self, dir: &Path) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let mut old: Vec<Entry> = vault::read_json(dir, FILE).unwrap_or_default();
        for entry in &mut old {
            if entry.state == "active" {
                entry.state = "stopped".into();
            }
        }
        self.next = old.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.entries.extend(old);
    }
    fn save(&self, dir: &Path) {
        let entries: Vec<Entry> = self
            .entries
            .iter()
            .filter(|e| !self.private.contains(&e.id))
            .take(MAX)
            .cloned()
            .collect();
        let dir = dir.to_owned();
        disk::queue(move || {
            let _ = vault::write_json(&dir, FILE, &entries);
        });
    }
    pub fn active(&self) -> bool {
        self.entries.iter().any(|e| e.state == "active")
    }
    fn remove(&mut self, id: u64) {
        self.entries.retain(|entry| entry.id != id);
        self.live.retain(|(n, _)| *n != id);
        self.private.retain(|n| *n != id);
    }
    fn operation(&self, id: u64) -> Option<ICoreWebView2DownloadOperation> {
        self.live
            .iter()
            .find(|(n, _)| *n == id)
            .map(|(_, op)| op.clone())
    }
    fn view(&self) -> Value {
        self.entries
            .iter()
            .map(|e| {
                let mut received = e.size;
                let mut total = e.size;
                if let Some(op) = self.operation(e.id) {
                    unsafe {
                        let _ = op.BytesReceived(&mut received);
                        let _ = op.TotalBytesToReceive(&mut total);
                    }
                }
                let exists = e.state != "done" || Path::new(&e.path).exists();
                json!({"id":e.id,"path":e.path,"url":e.url,"started":e.started,"state":e.state,
                    "received":received,"total":total,"exists":exists})
            })
            .collect()
    }
}

#[test]
fn cancelling_one_save_keeps_same_named_download_in_another_window() {
    let download = |id| Entry {
        id,
        path: "rapport.pdf".to_string(),
        state: "active".to_string(),
        ..Default::default()
    };
    let mut list = List {
        entries: vec![download(10), download(11)],
        private: vec![10, 11],
        ..Default::default()
    };
    list.remove(10);
    assert_eq!(list.entries.len(), 1);
    assert_eq!(list.entries[0].id, 11);
    assert_eq!(list.private, vec![11]);
    assert!(list.active());
}

impl App {
    pub(super) fn download_starting(
        &self,
        args: &ICoreWebView2DownloadStartingEventArgs,
        private: bool,
    ) -> Result<()> {
        let op = unsafe { args.DownloadOperation()? };
        let id = {
            let mut list = self.downloads.borrow_mut();
            list.load(&self.profile);
            let id = list.next.max(1);
            list.next = id + 1;
            list.entries.insert(
                0,
                Entry {
                    id,
                    path: web::string(|p| unsafe { args.ResultFilePath(p) }).unwrap_or_default(),
                    url: web::string(|p| unsafe { op.Uri(p) })
                        .unwrap_or_default()
                        .chars()
                        .take(2048)
                        .collect(),
                    started: now(),
                    state: "active".into(),
                    size: 0,
                },
            );
            if private {
                list.private.push(id);
            }
            list.live.push((id, op.clone()));
            id
        };
        let mut token = 0;
        // This is a profile operation. The original tab can move and its
        // first window can close while the operation continues.
        let profile = Rc::downgrade(&self.shared);
        let changed = StateChangedEventHandler::create(Box::new(move |op, _| {
            if let (Some(shared), Some(op)) = (profile.upgrade(), op) {
                Self::download_changed(&shared, id, &op);
            }
            Ok(())
        }));
        unsafe { op.add_StateChanged(&changed, &mut token)? };
        if self.settings.borrow().download_ask {
            let deferral = unsafe { args.GetDeferral()? };
            self.post(Command::SaveAs(Pending {
                id,
                profile: Rc::downgrade(&self.shared),
                args: args.clone(),
                deferral: Some(deferral),
            }));
        }
        Ok(())
    }

    fn download_changed(shared: &Shared, id: u64, op: &ICoreWebView2DownloadOperation) {
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
        let mut size = 0;
        unsafe {
            let _ = op.State(&mut state);
            let _ = op.BytesReceived(&mut size);
        }
        let path = web::string(|p| unsafe { op.ResultFilePath(p) }).unwrap_or_default();
        let mut list = shared.downloads.borrow_mut();
        if let Some(entry) = list.entries.iter_mut().find(|e| e.id == id) {
            entry.size = size;
            if !path.is_empty() {
                entry.path = path;
            }
            entry.state = match state {
                COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => "done",
                COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => "stopped",
                _ => "active",
            }
            .into();
        }
        if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            list.live.retain(|(n, _)| *n != id);
        }
        list.save(&shared.profile);
    }

    /// Runs from the message loop, because the dialog has a loop of its own.
    pub(super) fn save_as(&self, mut pending: Pending) {
        let suggested =
            web::string(|p| unsafe { pending.args.ResultFilePath(p) }).unwrap_or_default();
        let Some(path) = pages::save_dialog(self.hwnd, Path::new(&suggested)) else {
            return; // Pending::drop cancels this specific request.
        };
        if unsafe {
            pending
                .args
                .SetResultFilePath(&HSTRING::from(path.as_os_str()))
        }
        .is_err()
        {
            return;
        }
        let mut list = self.downloads.borrow_mut();
        if let Some(entry) = list.entries.iter_mut().find(|e| e.id == pending.id) {
            entry.path = path.to_string_lossy().into_owned();
        }
        drop(list);
        if let Some(deferral) = pending.deferral.take() {
            let _ = unsafe { deferral.Complete() };
        }
    }

    pub(super) fn downloads_message(&self, data: &Value) -> std::result::Result<Value, String> {
        let mut list = self.downloads.borrow_mut();
        list.load(&self.profile);
        let op = data["op"].as_str().unwrap_or("list");
        let entry = || {
            let id = data["id"].as_u64()?;
            list.entries.iter().find(|e| e.id == id).cloned()
        };
        match op {
            "list" => {}
            "clear" => {
                list.entries.retain(|e| e.state == "active");
                list.save(&self.profile);
            }
            "remove" | "cancel" => {
                let entry = entry().ok_or("Filen finns inte i listan.")?;
                let live = list.operation(entry.id);
                // Cancelling reports back through download_changed().
                drop(list);
                if let Some(live) = live {
                    let _ = unsafe { live.Cancel() };
                }
                list = self.downloads.borrow_mut();
                if op == "remove" {
                    list.remove(entry.id);
                }
                list.save(&self.profile);
            }
            "open" | "show" => {
                let entry = entry().ok_or("Filen finns inte i listan.")?;
                let path = Path::new(&entry.path);
                if entry.state != "done" || !path.is_file() {
                    return Err("Filen har flyttats eller tagits bort.".into());
                }
                let (file, args) = if op == "open" {
                    (HSTRING::from(path.as_os_str()), HSTRING::new())
                } else {
                    (
                        "explorer.exe".into(),
                        HSTRING::from(format!("/select,\"{}\"", entry.path)),
                    )
                };
                let args = if args.is_empty() {
                    PCWSTR::null()
                } else {
                    PCWSTR(args.as_ptr())
                };
                // Windows shows its own warning for programs from the internet.
                let result = unsafe {
                    ShellExecuteW(Some(self.hwnd), None, &file, args, None, SW_SHOWNORMAL)
                };
                if result.0 as isize <= 32 {
                    return Err("Windows kunde inte öppna filen.".into());
                }
            }
            _ => return Err("Ogiltig åtgärd.".into()),
        }
        Ok(json!({"event":"downloads","entries":list.view(),"active":list.active()}))
    }

    /// Settings that belong to the browser profile, not to a single tab.
    pub(super) fn apply_profile(&self, web: &ICoreWebView2) {
        let Ok(profile) = web
            .cast::<ICoreWebView2_13>()
            .and_then(|w| unsafe { w.Profile() })
        else {
            return;
        };
        let (scheme, folder) = {
            let s = self.settings.borrow();
            (s.color_scheme.clone(), s.download_dir.clone())
        };
        let scheme = match scheme.as_str() {
            "light" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
            "dark" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
            _ => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
        };
        unsafe {
            let _ = profile.SetPreferredColorScheme(scheme);
            if !folder.is_empty() && Path::new(&folder).is_dir() {
                let _ = profile.SetDefaultDownloadFolderPath(&HSTRING::from(&folder));
            }
        }
    }
}
