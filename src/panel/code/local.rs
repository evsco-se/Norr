//! Model files belong to Ollama or LM Studio, outside the browser profile.
//! Keep one progress snapshot per window. The trusted editor polls it only
//! while visible, so a busy server cannot flood the window's message queue.
use super::*;
use crate::scripts::ai::local as service;
use std::sync::{Arc, Mutex, atomic::AtomicBool};

static GENERATION: AtomicUsize = AtomicUsize::new(1);

pub(in crate::panel) struct Download {
    id: usize,
    private: bool,
    provider: String,
    endpoint: String,
    model: String,
    progress: Arc<Mutex<Progress>>,
    stop: Arc<AtomicBool>,
    worker: std::thread::JoinHandle<()>,
}

#[derive(Default)]
struct Progress {
    message: String,
    done: u64,
    total: u64,
    result: Option<Result<(), String>>,
}

impl Download {
    pub(in crate::panel) fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn snapshot(&self) -> Result<Value, String> {
        let p = self.progress.lock().map_err(|_| AI_FAILED)?;
        let stopping = self.stop.load(Ordering::Relaxed);
        let (phase, message) = match &p.result {
            Some(Ok(())) => ("complete", "Modellen är hämtad."),
            Some(Err(_)) if stopping => ("stopped", ""),
            Some(Err(error)) => ("error", error.as_str()),
            None if self.worker.is_finished() => ("error", AI_FAILED),
            None if stopping => ("stopping", "Avslutar…"),
            None => ("running", p.message.as_str()),
        };
        Ok(
            json!({"id": self.id, "provider": self.provider, "endpoint": self.endpoint,
            "model": self.model, "phase":phase, "message":message, "done":p.done, "total":p.total}),
        )
    }
}

fn setup_url(provider: &str) -> Result<&'static str, &'static str> {
    match provider {
        "ollama" => Ok("https://ollama.com/download/windows"),
        "lmstudio" => Ok("https://lmstudio.ai/download"),
        _ => Err(BAD),
    }
}

impl App {
    pub(in crate::panel) fn local_models(&self, data: &Value) -> Result<(), String> {
        if data.get("run").is_some() || !self.ai_allowed(None) {
            return Err(CHANGED.into());
        }
        let p = &self.panel;
        let private = p.ai_private.get();
        let operation = data["op"].as_str().ok_or(BAD)?;
        let provider = data["provider"].as_str().unwrap_or_default();
        match operation {
            "setup" => {
                // A fixed web page only. Never launch an installer or a command
                // supplied by the editor and never discard unsaved code here.
                self.open_tab(setup_url(provider)?.to_owned(), TabFocus::Background);
                return Ok(());
            }
            "install" => {
                let model = data["model"].as_str().ok_or(BAD)?;
                if data["confirmed"] != true || !service::valid_model(provider, model) {
                    return Err("Kontrollera modell-ID och bekräfta hämtningen.".into());
                }
                if p.model_download
                    .borrow()
                    .as_ref()
                    .is_some_and(|job| !job.worker.is_finished())
                {
                    return Err("Det pågår redan en hämtning i det här fönstret.".into());
                }
                let key = p.ai_key(&self.profile, &connection_id(data)?)?;
                let endpoint = data["endpoint"].as_str().ok_or(BAD)?.to_owned();
                let progress = Arc::new(Mutex::new(Progress::default()));
                let stop = Arc::new(AtomicBool::new(false));
                let worker = {
                    let progress = progress.clone();
                    let stop = stop.clone();
                    let provider = provider.to_owned();
                    let endpoint = endpoint.clone();
                    let model = model.to_owned();
                    std::thread::Builder::new()
                        .name("norr-model".into())
                        .spawn(move || {
                            let outcome = service::install(
                                &provider,
                                &endpoint,
                                &key,
                                &model,
                                &stop,
                                |message, done, total| {
                                    if let Ok(mut p) = progress.lock() {
                                        p.message = message.chars().take(180).collect();
                                        p.done = done;
                                        p.total = total;
                                    }
                                },
                            );
                            if let Ok(mut p) = progress.lock() {
                                p.result = Some(outcome);
                            }
                        })
                        .map_err(|_| AI_FAILED)?
                };
                p.model_download.replace(Some(Download {
                    id: GENERATION.fetch_add(1, Ordering::Relaxed),
                    private,
                    provider: provider.to_owned(),
                    endpoint,
                    model: model.to_owned(),
                    progress,
                    stop,
                    worker,
                }));
            }
            "status" | "stop" | "dismiss" => {}
            _ => return Err(BAD.into()),
        }
        let mut current = p.model_download.borrow_mut();
        let mut snapshot = Value::Null;
        if let Some(job) = current.as_ref().filter(|job| job.private == private) {
            let targeted = data["id"].as_u64() == Some(job.id as u64);
            if targeted && operation == "stop" {
                job.cancel();
            }
            if targeted && operation == "dismiss" && job.worker.is_finished() {
                current.take();
            } else {
                snapshot = job.snapshot()?;
            }
        }
        drop(current);
        p.send(json!({"event":"aiDownload","job":snapshot, "private":private}));
        Ok(())
    }
}

#[test]
fn setup_only_opens_the_official_download_pages() {
    assert_eq!(
        setup_url("ollama"),
        Ok("https://ollama.com/download/windows")
    );
    assert_eq!(setup_url("lmstudio"), Ok("https://lmstudio.ai/download"));
    for other in [
        "custom",
        "openai",
        "https://example.org",
        "file:///tmp/setup.exe",
    ] {
        assert!(setup_url(other).is_err());
    }
}
