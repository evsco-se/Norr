//! Explicit chat, model-list and installation requests on native worker threads.
pub mod local;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use url::{Host, Url};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HRESULT, HSTRING, PCWSTR, w},
};
use zeroize::Zeroizing;

const TEXT_LIMIT: usize = 64 * 1024;
const RESPONSE_LIMIT: usize = 1024 * 1024;
const BAD_URL: &str = "Ange en fullständig HTTPS-adress utan inloggning, frågesträng eller fragment. HTTP fungerar bara lokalt.";
const TIMEOUT: &str = "AI-tjänsten svarade inte i tid.";
const NETWORK: &str =
    "Det gick inte att nå AI-tjänsten. Kontrollera adressen och att tjänsten körs.";
const BAD_REPLY: &str =
    "AI-tjänsten gav inget giltigt textsvar. Kontrollera modellen och adressen.";
const NO_MODELS: &str = "AI-tjänsten gav ingen modellista. Ange modellnamnet manuellt.";
const OPENAI: &str = "https://api.openai.com/v1/chat/completions";
const OPENROUTER: &str = "https://openrouter.ai/api/v1/chat/completions";
const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";
const ANTHROPIC: &str = "https://api.anthropic.com/v1/messages";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub role: String,
    pub content: String,
}

pub fn validate_endpoint(provider: &str, endpoint: &str) -> Result<(), String> {
    destination(provider, endpoint)
        .map(drop)
        .map_err(str::to_owned)
}

fn destination(provider: &str, text: &str) -> Result<Url, &'static str> {
    if text.len() > 2048
        || text.contains(['\\', '?', '#'])
        || text.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(BAD_URL);
    }
    let (scheme, rest) = text.split_once("://").ok_or(BAD_URL)?;
    let authority = rest.split('/').next().unwrap_or_default();
    let mut url = Url::parse(text).map_err(|_| BAD_URL)?;
    if !scheme.eq_ignore_ascii_case(url.scheme())
        || authority.is_empty()
        || authority.contains('@')
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port_or_known_default().is_none_or(|p| p == 0)
        || url.path().starts_with("//")
    {
        return Err(BAD_URL);
    }
    match provider {
        "openai" if text == OPENAI => {}
        "openrouter" if text == OPENROUTER => {}
        "gemini" if text == GEMINI => {}
        "anthropic" if text == ANTHROPIC => {}
        "custom" if url.scheme() == "https" => {}
        "ollama" | "lmstudio" if matches!(url.scheme(), "http" | "https") => {
            // Reject non-literal aliases like 127.1, a decimal integer or a
            // percent-encoded name, even if the URL parser normalized them.
            let canonical = url.host_str().ok_or(BAD_URL)?;
            let name = if authority.ends_with(']') {
                authority
            } else {
                authority.rsplit_once(':').map_or(authority, |(h, _)| h)
            };
            if !name.eq_ignore_ascii_case(canonical) {
                return Err(BAD_URL);
            }
            match url.host().ok_or(BAD_URL)? {
                Host::Ipv4(ip) if ip.is_loopback() => {}
                Host::Ipv6(ip) if ip.is_loopback() => {}
                Host::Domain("localhost") => {
                    // Keep plaintext local, independent of DNS and proxy settings.
                    url.set_host(Some("127.0.0.1")).map_err(|_| BAD_URL)?;
                }
                _ => return Err(BAD_URL),
            }
        }
        _ => return Err("Adressen stämmer inte med den valda AI-tjänsten."),
    }
    Ok(url)
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, &'static str> {
        if raw.is_null() {
            Err(NETWORK)
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn network_error(error: windows::core::Error) -> &'static str {
    if error.code() == HRESULT::from_win32(ERROR_WINHTTP_TIMEOUT) {
        TIMEOUT
    } else {
        NETWORK
    }
}

fn valid_model(model: &str) -> bool {
    !model.trim().is_empty() && model.len() <= 256 && !model.contains(char::is_control)
}

fn payload(
    provider: &str,
    model: &str,
    system: &str,
    messages: &[Message],
) -> Result<Value, String> {
    if !valid_model(model) {
        return Err("Ange en modell på högst 256 byte.".into());
    }
    if system.len() > 8192 || system.contains('\0') {
        return Err("Systeminstruktionen får vara högst 8 KiB.".into());
    }
    if !(1..=60).contains(&messages.len()) {
        return Err("Välj mellan 1 och 60 meddelanden.".into());
    }
    let mut total = system.len();
    for msg in messages {
        if !matches!(msg.role.as_str(), "user" | "assistant") {
            return Err("Okänd roll i chatten.".into());
        }
        if msg.content.len() > TEXT_LIMIT
            || msg.content.trim().is_empty()
            || msg.content.contains('\0')
        {
            return Err("Varje meddelande måste innehålla text och får vara högst 64 KiB.".into());
        }
        total += msg.content.len();
    }
    if total > 128 * 1024 {
        return Err("Chatten är större än 128 KiB. Börja en ny chatt.".into());
    }
    let mut body = json!({"model":model, "messages":messages, "stream":false});
    if provider == "anthropic" {
        body["max_tokens"] = json!(4096);
        if !system.is_empty() {
            body["system"] = json!(system);
        }
    } else if !system.is_empty() {
        body["messages"]
            .as_array_mut()
            .expect("message list")
            .insert(0, json!({"role":"system","content":system}));
    }
    Ok(body)
}

fn answer(provider: &str, data: &Value) -> Result<String, String> {
    let text = if provider == "anthropic" {
        data["content"]
            .as_array()
            .ok_or(BAD_REPLY)?
            .iter()
            .filter(|block| block["type"] == "text")
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        data["choices"][0]["message"]["content"]
            .as_str()
            .ok_or(BAD_REPLY)?
            .to_owned()
    };
    if text.trim().is_empty() {
        return Err(BAD_REPLY.into());
    }
    if text.len() > TEXT_LIMIT {
        return Err("AI-texten är längre än 64 KiB.".into());
    }
    Ok(text)
}

pub fn chat(
    provider: &str,
    endpoint: &str,
    model: &str,
    key: &str,
    system: &str,
    messages: &[Message],
) -> Result<String, String> {
    let url = destination(provider, endpoint)?;
    let body = Zeroizing::new(payload(provider, model, system, messages)?.to_string());
    answer(provider, &request(provider, &url, key, Some(&body))?)
}

fn model_url(provider: &str, endpoint: &str) -> Result<Url, String> {
    let mut url = destination(provider, endpoint)?;
    let suffix = if provider == "anthropic" {
        "/messages"
    } else {
        "/chat/completions"
    };
    let base = url
        .path()
        .strip_suffix(suffix)
        .ok_or("Modellistan kräver en adress som slutar med /chat/completions.")?;
    let path = format!("{base}/models");
    url.set_path(&path);
    Ok(url)
}

pub fn models(provider: &str, endpoint: &str, key: &str) -> Result<Vec<String>, String> {
    let url = model_url(provider, endpoint)?;
    let result = request(provider, &url, key, None)?;
    let mut seen = HashSet::new();
    let names: Vec<_> = result["data"]
        .as_array()
        .ok_or(NO_MODELS)?
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .filter(|id| valid_model(id) && seen.insert(*id))
        .take(1024)
        .map(str::to_owned)
        .collect();
    if names.is_empty() {
        return Err(NO_MODELS.into());
    }
    Ok(names)
}

fn auth_headers(provider: &str, key: &str) -> Result<Zeroizing<Vec<u16>>, String> {
    if key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(
            "API-nyckeln får innehålla högst 4 096 synliga ASCII-tecken utan blanksteg.".into(),
        );
    }
    let mut headers = Zeroizing::new(Vec::with_capacity(key.len() + 160));
    if provider.is_empty() {
        headers.extend("Accept: */*\r\n".encode_utf16());
        return Ok(headers);
    }
    headers.extend("Content-Type: application/json\r\nAccept: application/json\r\n".encode_utf16());
    if provider == "anthropic" {
        headers.extend("anthropic-version: 2023-06-01\r\n".encode_utf16());
    }
    if !key.is_empty() {
        let name = if provider == "anthropic" {
            "x-api-key: "
        } else {
            "Authorization: Bearer "
        };
        headers.extend(name.encode_utf16());
        headers.extend(key.encode_utf16());
        headers.extend("\r\n".encode_utf16());
    }
    Ok(headers)
}

fn request(provider: &str, url: &Url, key: &str, body: Option<&str>) -> Result<Value, String> {
    let data = request_bytes(provider, url, key, body, None)?;
    serde_json::from_slice(&data).map_err(|_| {
        if body.is_some() {
            BAD_REPLY.to_owned()
        } else {
            NO_MODELS.to_owned()
        }
    })
}

fn request_bytes(
    provider: &str,
    url: &Url,
    key: &str,
    body: Option<&str>,
    cancel: Option<&AtomicBool>,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut reply = Zeroizing::new(Vec::new());
    receive(
        provider,
        url,
        key,
        body,
        Duration::from_secs(120),
        cancel,
        |chunk| {
            if reply.len() + chunk.len() > RESPONSE_LIMIT {
                return Err("AI-svaret är större än 1 MiB.".into());
            }
            reply.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    Ok(reply)
}

/// A plain HTTPS GET for Norr's own data, such as filter lists.
pub fn download(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let url = Url::parse(url).map_err(|_| BAD_URL)?;
    if url.scheme() != "https" {
        return Err(BAD_URL.into());
    }
    let mut data = Vec::new();
    receive(
        "",
        &url,
        "",
        None,
        Duration::from_secs(120),
        None,
        |chunk| {
            if data.len() + chunk.len() > limit {
                return Err("Filen är för stor.".into());
            }
            data.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    Ok(data)
}

fn check_cancel(cancel: Option<&AtomicBool>) -> Result<(), &'static str> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err("Avbrutet.");
    }
    Ok(())
}

// Model binaries never pass through Norr. Ollama can emit many MiB of
// progress records, which must be processed incrementally, not buffered.
fn receive(
    provider: &str,
    url: &Url,
    key: &str,
    body: Option<&str>,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    mut on_data: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    check_cancel(cancel)?;
    let headers = auth_headers(provider, key)?;
    let host = HSTRING::from(url.host_str().ok_or(BAD_URL)?);
    let port = url.port_or_known_default().ok_or(BAD_URL)?;
    let flags = if url.scheme() == "https" {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS::default()
    };
    let deadline = Instant::now() + timeout;
    // Synchronous WinHTTP. Keep the header and body buffers alive until the
    // response is received. Requests drop before their parent handles.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Norr"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5_000, 5_000, 15_000, 90_000).map_err(network_error)?;
        let connection = Handle::new(WinHttpConnect(session.0, &host, port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            if body.is_some() {
                w!("POST")
            } else {
                w!("GET")
            },
            &HSTRING::from(url.path()),
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            flags,
        ))?;
        let disabled =
            WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disabled.to_ne_bytes()),
        )
        .map_err(network_error)?;
        let size = body.map_or(0, str::len) as u32;
        check_cancel(cancel)?;
        WinHttpSendRequest(
            request.0,
            Some(&headers),
            body.map(|text| text.as_ptr().cast()),
            size,
            size,
            0,
        )
        .map_err(network_error)?;
        WinHttpReceiveResponse(request.0, ptr::null_mut()).map_err(network_error)?;
        let mut status = 0u32;
        let mut len = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(ptr::from_mut(&mut status).cast()),
            &mut len,
            ptr::null_mut(),
        )
        .map_err(network_error)?;
        // Never send a provider's error body (which may echo headers) to scripts.
        match status {
            200..=299 => {}
            300..=399 => {
                return Err(format!(
                    "AI-tjänsten svarade med HTTP {status}. Omdirigeringar tillåts inte."
                ));
            }
            _ => return Err(format!("AI-tjänsten svarade med HTTP {status}.")),
        }
        let mut chunk = [0u8; 8192];
        loop {
            check_cancel(cancel)?;
            if Instant::now() >= deadline {
                return Err(TIMEOUT.into());
            }
            let mut read = 0;
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
            .map_err(network_error)?;
            check_cancel(cancel)?;
            if read == 0 {
                break;
            }
            on_data(&chunk[..read as usize])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    fn message(role: &str, content: &str) -> Message {
        Message {
            role: role.to_owned(),
            content: content.to_owned(),
        }
    }

    fn ping(url: &str, key: &str) -> Result<String, String> {
        chat("ollama", url, "local", key, "", &[message("user", "ping")])
    }

    #[test]
    fn limits_local_providers_to_literal_loopback_and_rejects_embedded_secrets() {
        assert_eq!(
            destination("ollama", "http://LOCALHOST:11434/v1/chat/completions")
                .unwrap()
                .host_str(),
            Some("127.0.0.1")
        );
        assert!(validate_endpoint("lmstudio", "http://[::1]:8000/v1/chat/completions").is_ok());
        assert!(validate_endpoint("custom", "https://example.test/v1/chat/completions").is_ok());
        assert!(validate_endpoint("custom", "http://localhost:8000/v1/chat/completions").is_err());
        for local in ["ollama", "lmstudio"] {
            assert!(validate_endpoint(local, OPENAI).is_err());
        }
        for bad in [
            "http://example.test/v1",
            "http://127.1/v1",
            "http://2130706433/v1",
            "http://127.0.0.1.evil.test/",
            "http://localhost@evil.test/",
            "http://[::2]/",
            "https://user:pw@example.test/v1",
            "https://example.test/?api_key=abc",
            "https://example.test/#fragment",
            "https://example.test/abc\r\nInjected: value",
            "https:example.test/https://another.test/",
            "file:///C:/test",
            "https://example.test:0/v1",
        ] {
            assert!(validate_endpoint("ollama", bad).is_err(), "{bad}");
            assert!(validate_endpoint("custom", bad).is_err(), "{bad}");
        }
        assert!(auth_headers("custom", "a\r\nheader: value").is_err());
    }

    #[test]
    fn cloud_provider_addresses_are_fixed_and_models_preserve_the_base_path() {
        for (provider, endpoint, expected) in [
            ("openai", OPENAI, "https://api.openai.com/v1/models"),
            (
                "openrouter",
                OPENROUTER,
                "https://openrouter.ai/api/v1/models",
            ),
            (
                "gemini",
                GEMINI,
                "https://generativelanguage.googleapis.com/v1beta/openai/models",
            ),
            (
                "anthropic",
                ANTHROPIC,
                "https://api.anthropic.com/v1/models",
            ),
        ] {
            assert_eq!(model_url(provider, endpoint).unwrap().as_str(), expected);
            assert!(validate_endpoint(provider, "https://other.test/v1/chat/completions").is_err());
            assert!(validate_endpoint(provider, &format!("{endpoint}/more")).is_err());
        }
        assert!(validate_endpoint("unknown", OPENAI).is_err());
        assert!(model_url("custom", "https://example.test/other").is_err());
    }

    #[test]
    fn validates_history_roles_and_utf8_limits() {
        let valid = message("user", "Hej");
        let max = message("user", &"å".repeat(TEXT_LIMIT / 2));
        assert!(payload("ollama", "test", "", &[max.clone(), max.clone()]).is_ok());
        assert!(payload("ollama", "test", "x", &[max.clone(), max]).is_err());
        assert!(
            payload(
                "ollama",
                "test",
                "",
                &[message("user", &"x".repeat(TEXT_LIMIT + 1))]
            )
            .is_err()
        );
        assert!(payload("ollama", "test", "", &vec![valid.clone(); 61]).is_err());
        assert!(payload("ollama", "test", &"x".repeat(8193), &[valid]).is_err());
        assert!(payload("ollama", "test", "", &[message("system", "extra")]).is_err());
        assert!(payload("ollama", "test", "", &[]).is_err());
        assert!(
            serde_json::from_str::<Message>(r#"{"role":"user","content":"x","extra":true}"#)
                .is_err()
        );
    }

    #[test]
    fn anthropic_uses_native_headers_and_joins_only_text_blocks() {
        let headers =
            String::from_utf16(&auth_headers("anthropic", "test-token").unwrap()).unwrap();
        assert!(headers.contains("x-api-key: test-token\r\n"));
        assert!(headers.contains("anthropic-version: 2023-06-01\r\n"));
        assert!(!headers.contains("Authorization:"));
        let messages = [message("user", "Hej")];
        let body = payload("anthropic", "test", "System", &messages).unwrap();
        assert_eq!(body["system"], "System");
        assert_eq!(body["messages"], json!(messages));
        assert!(body["max_tokens"].as_u64().unwrap() > 0);
        let data = json!({"content":[{"type":"text","text":"Rad 1"},
            {"type":"tool_use","text":"ignored"}, {"type":"text","text":"Rad 2"}]});
        assert_eq!(answer("anthropic", &data).unwrap(), "Rad 1\nRad 2");
    }

    fn mock_on(
        server: TcpListener,
        status: &str,
        body: &str,
    ) -> (String, JoinHandle<(String, Value)>) {
        let url = format!(
            "http://{}/v1/chat/completions",
            server.local_addr().unwrap()
        );
        let response = format!(
            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let task = thread::spawn(move || reply(&server, &response));
        (url, task)
    }

    pub(super) fn reply(server: &TcpListener, response: &str) -> (String, Value) {
        let (mut socket, _) = server.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
        }
        let headers = headers.to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .unwrap_or("0")
            .trim()
            .parse()
            .unwrap();
        let mut payload = vec![0; length];
        reader.read_exact(&mut payload).unwrap();
        socket.write_all(response.as_bytes()).unwrap();
        (
            headers,
            if payload.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&payload).unwrap()
            },
        )
    }

    pub(super) fn mock(status: &str, body: &str) -> (String, JoinHandle<(String, Value)>) {
        mock_on(TcpListener::bind("127.0.0.1:0").unwrap(), status, body)
    }

    #[test]
    fn supports_ipv6_loopback_when_available() {
        let Ok(server) = TcpListener::bind("[::1]:0") else {
            return;
        };
        // Some Windows hosts allow bind on ::1 while blocking IPv6 loopback
        // traffic. Check TCP independently before exercising WinHTTP.
        let addr = server.local_addr().unwrap();
        match std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
            Ok(probe) => {
                drop(server.accept().unwrap());
                drop(probe);
            }
            Err(error) => {
                eprintln!("Skipping IPv6 transport check, TCP loopback unavailable: {error}");
                return;
            }
        }
        let (url, task) = mock_on(
            server,
            "200 OK",
            r#"{"choices":[{"message":{"content":"ok"}}]}"#,
        );
        assert_eq!(ping(&url, "").unwrap(), "ok");
        task.join().unwrap();
    }

    #[test]
    fn sends_full_chat_and_returns_only_text() {
        let (url, task) = mock(
            "200 OK",
            r#"{"choices":[{"message":{"content":"Hej världen"}}]}"#,
        );
        let prompt = "Räkna \"äpplen\".\nRad två";
        let messages = [
            message("user", "Hej"),
            message("assistant", "Hej!"),
            message("user", prompt),
        ];
        assert_eq!(
            chat(
                "lmstudio",
                &url,
                "local",
                "test-token",
                "Svara kort.",
                &messages
            )
            .unwrap(),
            "Hej världen"
        );
        let (headers, data) = task.join().unwrap();
        assert!(headers.starts_with("post /v1/chat/completions "));
        assert!(headers.contains("\r\nauthorization: bearer test-token\r\n"));
        assert_eq!(
            data,
            json!({
                "model":"local", "stream":false, "messages":[
                    {"role":"system","content":"Svara kort."}, messages[0], messages[1], messages[2]
                ]
            })
        );
    }

    #[test]
    fn lists_distinct_models_with_get_and_no_chat_payload() {
        let (url, task) = mock(
            "200 OK",
            r#"{"data":[{"id":"local:7b"},{"id":null},{"id":"local:7b"},{"id":"demo"}]}"#,
        );
        assert_eq!(
            models("ollama", &url, "test-token").unwrap(),
            ["local:7b", "demo"]
        );
        let (headers, body) = task.join().unwrap();
        assert!(headers.starts_with("get /v1/models "));
        assert!(headers.contains("authorization: bearer test-token\r\n"));
        assert!(body.is_null());
    }

    #[test]
    fn rejects_redirects_and_does_not_expose_provider_errors() {
        let (url, task) = mock("307 Temporary Redirect\r\nLocation: /other", "private echo");
        let error = ping(&url, "").unwrap_err();
        assert!(
            error.contains("307") && !error.contains("private echo"),
            "{error}"
        );
        assert!(!task.join().unwrap().0.contains("authorization:"));
        let (url, task) = mock("401 Unauthorized", "Rejected key: test-secret");
        let error = models("lmstudio", &url, "test-secret").unwrap_err();
        assert!(error.contains("401") && !error.contains("test-secret"));
        task.join().unwrap();
    }
}
