//! The YouTube TV app supplies its screen ID over Cast MDX. Only a selected
//! receiver reaches this worker. No WebView profile or cookies are involved.
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};
use url::form_urlencoded::Serializer;
use windows::{
    Win32::Networking::WinHttp::*,
    core::{GUID, HRESULT, HSTRING, PCWSTR, w},
};
use zeroize::Zeroizing;

const NETWORK: &str = "Kunde inte nå YouTube. Kontrollera internetanslutningen.";
const TIMEOUT: &str = "YouTube svarade inte i tid. Försök igen.";
const PAIRING: &str =
    "Kunde inte ansluta till YouTube på tv:n. Öppna YouTube på tv:n och försök igen.";
const NO_ACK: &str = "YouTube bekräftade inte att videon skickades till tv:n.";
const MAX_REPLY: usize = 256 * 1024;
const PAIR: &str = "/api/lounge/pairing/get_lounge_token_batch";
const BIND: &str = "/api/lounge/bc/bind?CVER=1&VER=8&RID=1";

pub(super) fn play(screen_id: &str, video_id: &str, position: f64) -> Result<(), String> {
    if screen_id.is_empty()
        || screen_id.len() > 256
        || !screen_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.+/=".contains(&b))
    {
        return Err(PAIRING.into());
    }
    if video_id.len() != 11
        || !video_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        || !(0.0..=u32::MAX as f64).contains(&position)
    {
        return Err("Ogiltigt video-id eller starttid för YouTube.".into());
    }
    let client = Lounge::open(w!("www.youtube.com"), 443, WINHTTP_FLAG_SECURE)?;
    client.start(screen_id, video_id, position as u32)
}

fn form(pairs: &[(&str, &str)]) -> String {
    Serializer::new(String::new()).extend_pairs(pairs).finish()
}

fn token(reply: &[u8], screen_id: &str) -> Option<Zeroizing<String>> {
    let mut json: Value = serde_json::from_slice(reply).ok()?;
    let [screen] = json.get_mut("screens")?.as_array_mut()?.as_mut_slice() else {
        return None;
    };
    if screen.get("screenId").is_some_and(|id| id != screen_id) {
        return None;
    }
    let Value::String(value) = screen.get_mut("loungeToken")?.take() else {
        return None;
    };
    let token = Zeroizing::new(value);
    (!token.is_empty() && token.len() <= 4096 && token.bytes().all(|b| b.is_ascii_graphic()))
        .then_some(token)
}

// BrowserChannel frames are JSON arrays prefixed by a decimal length.
// Consume one frame at a time in case the server splits the handshake.
fn next_frame(reply: &mut &str) -> Option<Value> {
    let (length, rest) = reply.trim_start().split_once('\n')?;
    let length = length.trim_end_matches('\r').parse::<usize>().ok()?;
    let mut frames = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
    let first = frames.next()?.ok()?;
    let (data, tail) = rest.split_at(frames.byte_offset());
    *reply = tail;
    // A frame may count its trailing line break. Never treat the next
    // frame's length or a non-whitespace suffix as part of this frame.
    let trailing = tail.bytes().take_while(|b| b.is_ascii_whitespace()).count();
    [
        data.len(),
        data.encode_utf16().count(),
        data.chars().count(),
    ]
    .into_iter()
    .any(|len| (len..=len + trailing).contains(&length))
    .then_some(first)
}

fn session_query(reply: &[u8]) -> Option<Zeroizing<String>> {
    let mut frames = std::str::from_utf8(reply).ok()?;
    let mut sid = None;
    let mut gsession = None;
    while sid.is_none() || gsession.is_none() {
        let frame = next_frame(&mut frames)?;
        for event in frame.as_array()? {
            let field = match event[1][0].as_str() {
                Some("c") => &mut sid,
                Some("S") => &mut gsession,
                Some("stop" | "error") => return None,
                _ => continue,
            };
            let id = event[1][1].as_str()?;
            if field.is_some()
                || id.is_empty()
                || id.len() > 1024
                || !id.bytes().all(|b| b.is_ascii_graphic())
            {
                return None;
            }
            *field = Some(Zeroizing::new(id.to_owned()));
        }
    }
    Some(Zeroizing::new(form(&[
        ("SID", &sid?),
        ("gsessionid", &gsession?),
    ])))
}

impl Lounge {
    fn start(&self, screen_id: &str, video_id: &str, position: u32) -> Result<(), String> {
        let pair = self.post(PAIR, &form(&[("screen_ids", screen_id)]), None)?;
        let token = token(&pair, screen_id).ok_or(PAIRING)?;
        let id = GUID::new().map_err(|_| PAIRING)?;
        let remote = form(&[
            ("device", "REMOTE_CONTROL"),
            ("id", &format!("{id:?}")),
            ("name", "Norr"),
            ("app", "youtube-desktop"),
            ("mdx-version", "3"),
            ("pairing_type", "cast"),
            ("count", "0"),
        ]);
        let bound = self.post(BIND, &remote, Some(&token))?;
        let query = session_query(&bound).ok_or(PAIRING)?;
        let path = Zeroizing::new(format!("/api/lounge/bc/bind?CVER=1&VER=8&RID=2&{}", *query));
        let command = form(&[
            ("count", "1"),
            ("req0__sc", "setPlaylist"),
            ("req0_currentIndex", "0"),
            ("req0_currentTime", &position.to_string()),
            ("req0_videoId", video_id),
            ("req0_videoIds", video_id),
            ("req0_audioOnly", "false"),
        ]);
        let reply = self.post(&path, &command, Some(&token))?;
        // The channel acknowledges delivery. Playback status belongs to the receiver.
        let mut frames = std::str::from_utf8(&reply).map_err(|_| NO_ACK)?;
        let ack = next_frame(&mut frames).ok_or(NO_ACK)?;
        match ack.as_array().map(Vec::as_slice) {
            Some([flag, last, pending])
                if matches!(flag.as_i64(), Some(0 | 1)) && last.is_i64() && pending.is_u64() =>
            {
                Ok(())
            }
            _ => Err(NO_ACK.into()),
        }
    }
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

struct Lounge {
    connection: Handle,
    _session: Handle,
    flags: WINHTTP_OPEN_REQUEST_FLAGS,
    deadline: Instant,
}

impl Lounge {
    fn open(host: PCWSTR, port: u16, flags: WINHTTP_OPEN_REQUEST_FLAGS) -> Result<Self, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("Norr"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))?;
            WinHttpSetOption(
                Some(session.0),
                WINHTTP_OPTION_CONNECT_RETRIES,
                Some(&1u32.to_ne_bytes()),
            )
            .map_err(network_error)?;
            let connection = Handle::new(WinHttpConnect(session.0, host, port, 0))?;
            Ok(Self {
                connection,
                _session: session,
                flags,
                deadline,
            })
        }
    }

    fn post(
        &self,
        path: &str,
        body: &str,
        token: Option<&str>,
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        let ms = remaining.as_millis().min(2500) as i32;
        if ms == 0 {
            return Err(TIMEOUT.into());
        }
        let mut headers = Zeroizing::new(Vec::with_capacity(128 + token.map_or(0, str::len)));
        headers.extend("Content-Type: application/x-www-form-urlencoded\r\n".encode_utf16());
        headers.extend("Origin: https://www.youtube.com\r\n".encode_utf16());
        if let Some(token) = token {
            headers.extend("X-YouTube-LoungeId-Token: ".encode_utf16());
            headers.extend(token.encode_utf16());
            headers.extend("\r\n".encode_utf16());
        }
        let mut reply = Zeroizing::new(Vec::new());
        unsafe {
            let request = Handle::new(WinHttpOpenRequest(
                self.connection.0,
                w!("POST"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                self.flags,
            ))?;
            WinHttpSetTimeouts(request.0, ms, ms, ms, ms).map_err(network_error)?;
            let disabled = WINHTTP_DISABLE_AUTHENTICATION
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_REDIRECTS;
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disabled.to_ne_bytes()),
            )
            .map_err(network_error)?;
            let size = body.len() as u32;
            WinHttpSendRequest(
                request.0,
                Some(&headers),
                Some(body.as_ptr().cast()),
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
            if status != 200 {
                return Err(format!("YouTube nekade anslutningen (HTTP {status})."));
            }
            let mut buf = Zeroizing::new([0u8; 8192]);
            loop {
                if Instant::now() >= self.deadline {
                    return Err(TIMEOUT.into());
                }
                let mut n = 0;
                WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n)
                    .map_err(network_error)?;
                if n == 0 {
                    break;
                }
                if reply.len() + n as usize > MAX_REPLY {
                    return Err(PAIRING.into());
                }
                reply.extend_from_slice(&buf[..n as usize]);
            }
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    const VIDEO: &str = "aBcd-Ef_123";

    fn framed(text: &str) -> String {
        format!("{}\n{text}", text.encode_utf16().count())
    }

    fn mock(responses: Vec<String>) -> (Lounge, JoinHandle<Vec<(String, String)>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let client =
            Lounge::open(w!("127.0.0.1"), port, WINHTTP_OPEN_REQUEST_FLAGS::default()).unwrap();
        let task = thread::spawn(move || {
            let mut messages = vec![];
            for response in responses {
                let (mut socket, _) = server.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
                }
                let n = headers
                    .to_ascii_lowercase()
                    .lines()
                    .find_map(|h| h.strip_prefix("content-length:"))
                    .unwrap()
                    .trim()
                    .parse::<usize>()
                    .unwrap();
                let mut body = vec![0; n];
                reader.read_exact(&mut body).unwrap();
                messages.push((headers, String::from_utf8(body).unwrap()));
                socket.write_all(response.as_bytes()).unwrap();
            }
            messages
        });
        (client, task)
    }

    fn ok(data: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nSet-Cookie: foo=bar\r\nConnection: close\r\n\r\n{data}",
            data.len()
        )
    }

    #[test]
    fn pairs_and_requests_playback_without_cookies() {
        let connected =
            framed(r#"[[0,["c","session+1","",8]],[1,["S","gs="]],[2,["name","Kök"]]]"#);
        let (client, task) = mock(vec![
            ok(r#"{"screens":[{"screenId":"screen=1","loungeToken":"test-token"}]}"#),
            ok(&(connected + &framed(r#"[[3,["noop"]]]"#))),
            ok("8\n[0,-1,0]"),
        ]);
        client.start("screen=1", VIDEO, 42).unwrap();
        let messages = task.join().unwrap();
        let [(pair, screen), (bind, sender), (send, play)] = messages.as_slice() else {
            panic!()
        };
        assert!(pair.starts_with(&format!("POST {PAIR} ")));
        assert_eq!(screen, "screen_ids=screen%3D1");
        assert!(!pair.to_ascii_lowercase().contains("loungeid-token"));
        assert!(bind.starts_with(&format!("POST {BIND} ")));
        assert!(sender.contains("device=REMOTE_CONTROL") && sender.contains("name=Norr"));
        assert!(send.starts_with(
            "POST /api/lounge/bc/bind?CVER=1&VER=8&RID=2&SID=session%2B1&gsessionid=gs%3D "
        ));
        for headers in [bind, send] {
            assert!(!headers.lines().next().unwrap().contains("test-token"));
            let headers = headers.to_ascii_lowercase();
            assert!(headers.contains("\r\nx-youtube-loungeid-token: test-token\r\n"));
            assert!(!headers.contains("\r\ncookie:"));
        }
        assert!(play.contains("req0__sc=setPlaylist"));
        assert!(play.contains("req0_currentTime=42&"));
        assert!(play.contains(&format!("req0_videoId={VIDEO}&")));
    }

    #[test]
    fn accepts_framed_session_with_counted_trailing_newline() {
        let frame = "[[0,[\"c\",\"session\",\"\",8]],[1,[\"S\",\"gs\"]]]\n";
        assert!(session_query(framed(frame).as_bytes()).is_some());
        assert!(next_frame(&mut "9\n[0,-1,0]X").is_none());
    }

    #[test]
    fn rejects_invalid_ids_and_mismatched_or_malformed_replies() {
        assert!(play("one,two", VIDEO, 1.).is_err());
        assert!(play("screen", "bad&videoId", 1.).is_err());
        assert!(play("screen", VIDEO, f64::NAN).is_err());
        for bad in [
            "[]",
            r#"{"screens":[1]}"#,
            r#"{"screens":[]}"#,
            r#"{"screens":[{"screenId":"other","loungeToken":"tok"}]}"#,
            r#"{"screens":[{"loungeToken":"a\r\nheader: value"}]}"#,
        ] {
            assert!(token(bad.as_bytes(), "one").is_none());
        }
        assert!(session_query(framed(r#"[[0,["c","incomplete"]]]"#).as_bytes()).is_none());
        let split = framed(r#"[[0,["c","sid"]]]"#) + &framed(r#"[[1,["S","gs"]]]"#);
        assert_eq!(
            *session_query(split.as_bytes()).unwrap(),
            "SID=sid&gsessionid=gs"
        );
        assert!(next_frame(&mut "9\n[0,-1,0]").is_none());
        assert!(next_frame(&mut "8\n[0,-1").is_none());
        let (client, task) = mock(vec![
            ok(r#"{"screens":[{"loungeToken":"test"}]}"#),
            ok(&framed(r#"[[0,["c","sid"]],[1,["S","gs"]]]"#)),
            ok(&framed(r#"[[2,["error"]]]"#)),
        ]);
        assert_eq!(client.start("one", VIDEO, 0).unwrap_err(), NO_ACK);
        task.join().unwrap();
    }

    #[test]
    fn refuses_redirects_and_never_echoes_the_response() {
        let (client, task) = mock(vec![
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: /other\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret".into(),
        ]);
        let error = client.start("screen", VIDEO, 0).unwrap_err();
        assert!(error.contains("307") && !error.contains("secret"));
        task.join().unwrap();
    }
}
