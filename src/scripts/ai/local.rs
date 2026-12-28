//! Explicit model management on the two local runtimes. Only the server
//! downloads weights. Norr sends a catalog ID and receives status updates.
use super::{check_cancel, destination, receive, request_bytes};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};
use url::Url;

const PATH: &str = "/v1/chat/completions";
const INVALID: &str = "Ogiltigt modellnamn för den valda tjänsten.";
const BAD_STATUS: &str =
    "Ogiltig status från modelltjänsten. Kontrollera dina installerade modeller.";
const FAILED: &str =
    "Hämtningen misslyckades. Kontrollera modellnamn, internetanslutning och ledigt diskutrymme.";
const LIMIT: Duration = Duration::from_secs(24 * 60 * 60);

fn local_url(provider: &str, endpoint: &str) -> Result<Url, String> {
    if !matches!(provider, "ollama" | "lmstudio") {
        return Err("Välj Ollama eller LM Studio för att installera modeller.".into());
    }
    let url = destination(provider, endpoint)?;
    // Reject dot segments and encoded paths even when URL parsing normalizes
    // them to PATH. Credentials are scoped to one exact local connection.
    if url.path() != PATH
        || endpoint
            .split_once("://")
            .and_then(|(_, rest)| rest.split_once('/'))
            .map(|(_, p)| p)
            != Some(&PATH[1..])
    {
        return Err("Ange en lokal server med sökvägen /v1/chat/completions.".into());
    }
    Ok(url)
}

fn component(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && !value.contains("..")
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

fn cloud(id: &str) -> bool {
    id.split(':').any(|part| {
        let part = part.to_ascii_lowercase();
        part == "cloud" || part.ends_with("-cloud")
    })
}

/// No arbitrary registries, URLs, paths or model options from the panel.
pub fn valid_model(provider: &str, model: &str) -> bool {
    if model.len() > 128 {
        return false;
    }
    match provider {
        "ollama" => {
            let (name, tag) = model.split_once(':').unwrap_or((model, "latest"));
            component(name) && component(tag) && !cloud(model)
        }
        "lmstudio" => model.split_once('/').is_some_and(|(publisher, name)| {
            component(publisher) && !publisher.contains('.') && component(name)
        }),
        _ => false,
    }
}

pub fn list(provider: &str, endpoint: &str, key: &str) -> Result<Vec<String>, String> {
    let mut url = local_url(provider, endpoint)?;
    let ollama = provider == "ollama";
    url.set_path(if ollama { "/api/tags" } else { "/v1/models" });
    let bytes = request_bytes(provider, &url, key, None, None)?;
    let error = "Tjänsten gav ingen giltig lista över installerade modeller.";
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| error)?;
    let items = data[if ollama { "models" } else { "data" }]
        .as_array()
        .ok_or(error)?;
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for entry in items {
        if entry["type"] == "embedding" || entry["type"] == "embeddings" {
            continue;
        }
        let name = if ollama {
            if ["remote_host", "remote_model"]
                .iter()
                .any(|field| entry[field].as_str().is_some_and(|s| !s.is_empty()))
                || ["name", "model"]
                    .iter()
                    .any(|field| entry[field].as_str().is_some_and(cloud))
            {
                continue;
            }
            entry["name"].as_str().or_else(|| entry["model"].as_str())
        } else {
            entry["id"].as_str()
        };
        if let Some(name) = name.filter(|id| super::valid_model(id) && seen.insert(*id)) {
            names.push(name.to_owned());
            if names.len() == 1024 {
                break;
            }
        }
    }
    Ok(names)
}

pub fn install(
    provider: &str,
    endpoint: &str,
    key: &str,
    model: &str,
    cancel: &AtomicBool,
    mut report: impl FnMut(&str, u64, u64),
) -> Result<(), String> {
    let mut url = local_url(provider, endpoint)?;
    if !valid_model(provider, model) {
        return Err(INVALID.into());
    }
    check_cancel(Some(cancel))?;
    if provider == "lmstudio" {
        return lmstudio(url, key, model, cancel, &mut report);
    }

    url.set_path("/api/pull");
    let body = json!({"model":model, "stream":true}).to_string();
    let mut pull = Pull::default();
    receive(
        provider,
        &url,
        key,
        Some(&body),
        LIMIT,
        Some(cancel),
        |chunk| pull.feed(chunk, cancel, &mut report),
    )?;
    // Accept a last line without the final newline, but never treat an EOF,
    // a layer reaching 100%, or HTTP 200 on its own as success.
    pull.feed(b"\n", cancel, &mut report)?;
    if !pull.success {
        return Err("Hämtningen avslutades utan bekräftelse från Ollama. Försök igen.".into());
    }
    Ok(())
}

#[derive(Default)]
struct Pull {
    line: Vec<u8>,
    success: bool,
}

impl Pull {
    // Network reads can split JSON, UTF-8 characters and line separators.
    fn feed(
        &mut self,
        chunk: &[u8],
        cancel: &AtomicBool,
        report: &mut impl FnMut(&str, u64, u64),
    ) -> Result<(), String> {
        for part in chunk.split_inclusive(|&byte| byte == b'\n') {
            check_cancel(Some(cancel))?;
            if self.line.len() + part.len() > 65536 {
                return Err(BAD_STATUS.into());
            }
            self.line.extend_from_slice(part);
            if part.last() != Some(&b'\n') {
                continue;
            }
            if self.line.iter().any(|b| !b.is_ascii_whitespace()) {
                let item: Value = serde_json::from_slice(&self.line).map_err(|_| BAD_STATUS)?;
                if !item["error"].is_null() {
                    return Err(FAILED.into());
                }
                if self.success {
                    return Err(BAD_STATUS.into());
                }
                let status = item["status"].as_str().ok_or(BAD_STATUS)?;
                // Byte counts apply to the current layer. Do not label them
                // as total model size or reflect untrusted status strings.
                let label = match status {
                    "success" => {
                        self.success = true;
                        self.line.clear();
                        continue;
                    }
                    "pulling manifest" => "Läser modellinformation…",
                    "verifying sha256 digest" => "Kontrollerar filerna…",
                    "writing manifest" | "removing any unused layers" => "Sparar modellen…",
                    _ => "Hämtar modelldel…",
                };
                report(
                    label,
                    item["completed"].as_u64().unwrap_or(0),
                    item["total"].as_u64().unwrap_or(0),
                );
            }
            self.line.clear();
        }
        Ok(())
    }
}

fn lmstudio(
    mut url: Url,
    key: &str,
    model: &str,
    cancel: &AtomicBool,
    report: &mut impl FnMut(&str, u64, u64),
) -> Result<(), String> {
    url.set_path("/api/v1/models/download");
    let body = json!({"model":model}).to_string();
    let mut payload = Some(body.as_str());
    let start = Instant::now();
    let mut total = 0;
    loop {
        let bytes = request_bytes("lmstudio", &url, key, payload, Some(cancel))?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| BAD_STATUS)?;
        if !data["error"].is_null() {
            return Err(FAILED.into());
        }
        match data["status"].as_str() {
            Some("already_downloaded" | "completed") => return Ok(()),
            Some("failed") => return Err(FAILED.into()),
            Some("paused") => return Err("Hämtningen är pausad. Återuppta den i LM Studio.".into()),
            Some("downloading") => {}
            _ => return Err(BAD_STATUS.into()),
        }
        if payload.take().is_some() {
            let job = data["job_id"]
                .as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 128
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                })
                .ok_or(BAD_STATUS)?;
            url.set_path(&format!("/api/v1/models/download/status/{job}"));
        }
        total = data["total_size_bytes"].as_u64().unwrap_or(total);
        report(
            "Hämtar modellen…",
            data["downloaded_bytes"].as_u64().unwrap_or(0),
            total,
        );
        if start.elapsed() >= LIMIT {
            return Err("Tidsgränsen nåddes. Kontrollera hämtningen i LM Studio.".into());
        }
        // The LM Studio API starts its own job. Stopping observation does
        // not cancel that job or remove files already downloaded.
        for _ in 0..10 {
            check_cancel(Some(cancel))?;
            thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{mock, reply};
    use super::*;
    use std::{net::TcpListener, sync::atomic::Ordering};

    #[test]
    fn restricts_downloads_to_local_servers_and_catalog_ids() {
        let local = "http://127.0.0.1:11434/v1/chat/completions";
        assert!(local_url("ollama", local).is_ok());
        assert!(local_url("custom", local).is_err());
        assert!(local_url("custom", "https://127.0.0.1/v1/chat/completions").is_err());
        for path in [
            "https://example.test/v1/chat/completions",
            "http://localhost:1234/a/../v1/chat/completions",
            "http://localhost/%2e/v1/chat/completions",
            "http://localhost/sub/v1/chat/completions",
            "http://localhost:11434/v1/chat/completions?key=oops",
            "http://localhost:1234/a/../v1/chat/completions#x",
        ] {
            assert!(local_url("lmstudio", path).is_err());
        }
        assert!(valid_model("ollama", "qwen2.5-coder:1.5b"));
        assert!(valid_model("ollama", "gemma3"));
        assert!(valid_model("lmstudio", "qwen/qwen3-4b"));
        for bad in [
            "",
            "http://remote.test/path",
            "a::b",
            "..",
            "-x",
            "qwen/../a",
            "evil.test/abc",
            "bob/name/extra",
            "name?flag",
            "abc:cloud",
            "abc:4b-CLOUD",
            "abc-cloud:1",
        ] {
            assert!(!valid_model("ollama", bad));
            assert!(!valid_model("lmstudio", bad));
        }
    }

    #[test]
    fn lists_local_models_once_and_allows_empty_inventory() {
        let (url, task) = mock(
            "200 OK",
            r#"{"models":[{"model":"demo:1"},{"name":"demo:1"},
            {"name":"demo2:cloud"},{"name":"demo3:2b-cloud"},{"name":"else","remote_host":"https://cloud"},
            {"name":"service","remote_model":"demo"},{"name":"opaque","type":"embedding"}]}"#,
        );
        assert_eq!(list("ollama", &url, "").unwrap(), ["demo:1"]);
        let (headers, body) = task.join().unwrap();
        assert!(headers.starts_with("get /api/tags "));
        assert!(body.is_null());
        let (url, task) = mock("200 OK", r#"{"data":[]}"#);
        assert!(list("lmstudio", &url, "").unwrap().is_empty());
        assert!(task.join().unwrap().0.starts_with("get /v1/models "));
    }

    #[test]
    fn parses_split_status_lines_and_limits_pending_data() {
        let mut pull = Pull::default();
        let cancel = AtomicBool::new(false);
        let mut counts = vec![];
        let body =
            "{\"status\":\"hämtar\",\"completed\":1,\"total\":5}\r\n\n{\"status\":\"success\"}\n";
        for byte in body.as_bytes() {
            pull.feed(&[*byte], &cancel, &mut |_, done, total| {
                counts.push((done, total))
            })
            .unwrap();
        }
        assert_eq!(counts, [(1, 5)]);
        assert!(pull.success);
        assert!(
            Pull::default()
                .feed(&vec![b'a'; 65537], &cancel, &mut |_, _, _| {})
                .is_err()
        );
    }

    #[test]
    fn ollama_installs_using_streamed_per_layer_counts_and_requires_success() {
        let cancel = AtomicBool::new(false);
        let body = r#"{"status":"pulling manifest"}
{"status":"pulling secret","total":5000000000,"completed":100}
{"status":"verifying sha256 digest"}
{"status":"success"}"#;
        let (url, task) = mock("200 OK", body);
        let mut counts = vec![];
        install(
            "ollama",
            &url,
            "test-key",
            "demo:4b",
            &cancel,
            |status, done, total| {
                assert!(!status.contains("secret"));
                counts.push((done, total));
            },
        )
        .unwrap();
        let (headers, body) = task.join().unwrap();
        assert!(headers.starts_with("post /api/pull "));
        assert!(headers.contains("authorization: bearer test-key\r\n"));
        assert_eq!(body, json!({"model":"demo:4b","stream":true}));
        assert_eq!(counts, [(0, 0), (100, 5_000_000_000), (0, 0)]);
        for malformed in [
            r#"{"status":"pulling","total":2,"completed":2}"#,
            r#"{"error":"secret"}"#,
            "secret",
        ] {
            let (url, task) = mock("200 OK", malformed);
            let error = install("ollama", &url, "", "demo", &cancel, |_, _, _| {}).unwrap_err();
            assert!(!error.contains("secret"));
            task.join().unwrap();
        }
    }

    #[test]
    fn cancellation_stops_processing_and_rejects_late_success() {
        let cancel = AtomicBool::new(false);
        let (url, task) = mock(
            "200 OK",
            "{\"status\":\"pulling\"}\n{\"status\":\"success\"}\n",
        );
        let err = install("ollama", &url, "", "demo", &cancel, |_, _, _| {
            cancel.store(true, Ordering::Relaxed)
        })
        .unwrap_err();
        assert_eq!(err, "Avbrutet.");
        task.join().unwrap();
        let err = install("lmstudio", &url, "", "org/model", &cancel, |_, _, _| {}).unwrap_err();
        assert_eq!(err, "Avbrutet.");
    }

    #[test]
    fn lmstudio_polls_the_original_job_and_checks_status() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/v1/chat/completions",
            server.local_addr().unwrap()
        );
        let task = thread::spawn(move || {
            for (method, body) in [
                (
                    "post /api/v1/models/download ",
                    r#"{"status":"downloading","job_id":"job_123","total_size_bytes":800}"#,
                ),
                (
                    "get /api/v1/models/download/status/job_123 ",
                    r#"{"status":"downloading","downloaded_bytes":235,"job_id":"job_123"}"#,
                ),
                (
                    "get /api/v1/models/download/status/job_123 ",
                    r#"{"status":"completed","job_id":"job_123"}"#,
                ),
            ] {
                let (headers, data) = reply(
                    &server,
                    &format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    ),
                );
                assert!(headers.starts_with(method));
                assert!(headers.contains("authorization: bearer dummy\r\n"));
                if method.starts_with("post") {
                    assert_eq!(data, json!({"model":"org/model"}));
                } else {
                    assert!(data.is_null());
                }
            }
        });
        let mut counts = Vec::new();
        install(
            "lmstudio",
            &url,
            "dummy",
            "org/model",
            &AtomicBool::new(false),
            |_, d, t| counts.push((d, t)),
        )
        .unwrap();
        assert_eq!(counts, [(0, 800), (235, 800)]);
        task.join().unwrap();
    }

    #[test]
    fn lmstudio_handles_existing_download_and_rejects_invalid_jobs() {
        for (body, ok) in [
            (r#"{"status":"already_downloaded"}"#, true),
            (r#"{"status":"downloading","job_id":"../../other"}"#, false),
            (r#"{"status":"paused"}"#, false),
            (r#"{"status":"failed","error":"secret"}"#, false),
        ] {
            let (url, task) = mock("200 OK", body);
            let result = install(
                "lmstudio",
                &url,
                "",
                "org/model",
                &AtomicBool::new(false),
                |_, _, _| {},
            );
            assert_eq!(result.is_ok(), ok);
            if let Err(error) = result {
                assert!(!error.contains("secret"));
            }
            task.join().unwrap();
        }
    }
}
