//! Cast V2 control channel. The receiver fetches the media itself.
//! See openscreen/cast/common/channel/proto/cast_channel.proto and
//! https://developers.google.com/cast/docs/media/messages
use super::{Device, Media};
use native_tls::{TlsConnector, TlsStream};
use prost::Message;
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant, SystemTime},
};

const PLATFORM: &str = "receiver-0";
const SENDER: &str = "sender-0";
const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const MDX: &str = "urn:x-cast:com.google.youtube.mdx";
const DEFAULT_APP: &str = "CC1AD845";
const YOUTUBE_APP: &str = "233637DE";
const MAX_FRAME: usize = 64 * 1024;
const LOST: &str = "Anslutningen till Chromecast bröts.";
const TIMEOUT: &str = "Chromecast svarade inte i tid. Kontrollera anslutningen och försök igen.";
const REJECTED: &str = "Chromecast avvisade kommandot.";
const LOAD_ERROR: &str = "Chromecast kunde inte spela videon. Den kan kräva inloggning eller ha ett format som saknar stöd.";
const NO_YOUTUBE: &str =
    "YouTube svarade inte på din Chromecast. Öppna YouTube på tv:n och försök igen.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Playing,
    Paused,
    Buffering,
    Ended,
}

// Proto2 requires both zero-valued fields on the wire, unlike proto3.
#[derive(Message)]
struct Envelope {
    #[prost(int32, required, tag = "1")]
    version: i32,
    #[prost(string, required, tag = "2")]
    source: String,
    #[prost(string, required, tag = "3")]
    destination: String,
    #[prost(string, required, tag = "4")]
    namespace: String,
    #[prost(int32, required, tag = "5")]
    payload_type: i32,
    #[prost(string, optional, tag = "6")]
    payload: Option<String>,
}

// An absolute deadline also bounds partial TLS records and fragmented frames.
struct Socket {
    tcp: TcpStream,
    deadline: Instant,
}

impl Socket {
    fn remaining(&self) -> io::Result<Duration> {
        let time = self.deadline.saturating_duration_since(Instant::now());
        if time.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(time.max(Duration::from_millis(1)))
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.tcp.set_read_timeout(Some(self.remaining()?))?;
        self.tcp.read(buf)
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tcp
            .set_write_timeout(Some(self.remaining()?.min(Duration::from_secs(3))))?;
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

fn write_message(stream: &mut impl Write, msg: Envelope) -> Result<(), String> {
    let len = msg.encoded_len();
    if len > MAX_FRAME {
        return Err("Videolänken är för lång för Chromecast.".into());
    }
    let mut bytes = Vec::with_capacity(len + 4);
    bytes.extend_from_slice(&(len as u32).to_be_bytes());
    msg.encode(&mut bytes).map_err(|_| LOAD_ERROR)?;
    stream
        .write_all(&bytes)
        .and_then(|_| stream.flush())
        .map_err(|_| LOST.into())
}

fn read_message(stream: &mut impl Read, first: u8) -> Result<Envelope, String> {
    let mut header = [first, 0, 0, 0];
    stream.read_exact(&mut header[1..]).map_err(|_| LOST)?;
    let size = u32::from_be_bytes(header) as usize;
    if !(1..=MAX_FRAME).contains(&size) {
        return Err(LOST.into());
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).map_err(|_| LOST)?;
    Envelope::decode(&*bytes).map_err(|_| LOST.into())
}

pub(super) struct Session {
    stream: TlsStream<Socket>,
    transport: String,
    app_session: String,
    media_session: Option<u64>,
    request: u32,
    last_ping: Instant,
}

fn deadline(seconds: u64) -> Instant {
    Instant::now() + Duration::from_secs(seconds)
}

impl Session {
    pub(super) fn start(device: &Device, media: &Media) -> Result<Self, String> {
        Self::start_with(device, media, super::youtube::play)
    }

    fn start_with(
        device: &Device,
        media: &Media,
        play_youtube: fn(&str, &str, f64) -> Result<(), String>,
    ) -> Result<Self, String> {
        let tcp = TcpStream::connect_timeout(&device.addr, Duration::from_secs(4)).map_err(
            |_| "Kunde inte nå Chromecast. Kontrollera att enheterna är på samma nätverk.",
        )?;
        // Cast receivers use self-signed certificates. This connector is used
        // only for the chosen LAN device, never for websites or YouTube HTTPS.
        let connector = TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .use_sni(false)
            .build()
            .map_err(|_| LOST)?;
        let stream = connector
            .connect(
                &device.addr.ip().to_string(),
                Socket {
                    tcp,
                    deadline: deadline(5),
                },
            )
            .map_err(|_| "Kunde inte upprätta en Cast-anslutning till enheten.")?;
        let mut cast = Self {
            stream,
            transport: PLATFORM.into(),
            app_session: String::new(),
            media_session: None,
            request: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos(),
            last_ping: Instant::now(),
        };
        if let Some(video) = &media.youtube {
            cast.open(YOUTUBE_APP)?;
            let screen = cast.screen_id()?;
            let previous = cast.youtube_status()?;
            // Lounge pairing may take several seconds. Keep the receiver's
            // heartbeat alive and discard queued status for the previous video.
            cast.stream.get_mut().deadline = deadline(22);
            std::thread::scope(|scope| {
                let pairing = scope.spawn(|| play_youtube(&screen, video, media.position));
                while !pairing.is_finished() {
                    cast.receive(MDX)?;
                }
                pairing.join().map_err(|_| NO_YOUTUBE)?
            })?;
            cast.wait_for_playback(media, None, previous)?;
        } else {
            cast.open(DEFAULT_APP)?;
            cast.stream.get_mut().deadline = deadline(22);
            let request = cast.send_request(MEDIA, json!({
                "type":"LOAD", "autoplay": true, "currentTime": media.position,
                "media": {"contentId": media.url, "contentType": media.mime, "streamType":"BUFFERED"}
            }))?;
            cast.wait_for_playback(media, Some(request), None)?;
        }
        Ok(cast)
    }

    fn send(&mut self, to: &str, ns: &str, body: Value) -> Result<(), String> {
        write_message(
            &mut self.stream,
            Envelope {
                version: 0,
                payload_type: 0,
                source: SENDER.into(),
                destination: to.into(),
                namespace: ns.into(),
                payload: Some(body.to_string()),
            },
        )
    }

    fn send_request(&mut self, ns: &str, mut body: Value) -> Result<u32, String> {
        self.request += 1;
        body["requestId"] = self.request.into();
        if ns == MEDIA {
            body["sessionId"] = self.app_session.clone().into();
        }
        self.send(&self.transport.clone(), ns, body)?;
        Ok(self.request)
    }

    // Only interrupt a read *between* frames. This lets a slow launch and
    // YouTube pairing share one socket with PING/PONG and status queries.
    fn receive(&mut self, ns: &str) -> Result<Option<Value>, String> {
        let end = self.stream.get_ref().deadline;
        if Instant::now() >= end {
            return Err(TIMEOUT.into());
        }
        if self.last_ping.elapsed() >= Duration::from_secs(4) {
            self.send(PLATFORM, HEARTBEAT, json!({"type":"PING"}))?;
            self.last_ping = Instant::now();
        }
        let mut first = [0];
        self.stream.get_mut().deadline = end.min(Instant::now() + Duration::from_millis(650));
        let read = self.stream.read_exact(&mut first);
        self.stream.get_mut().deadline = end;
        if let Err(e) = read {
            return match e.kind() {
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Ok(None),
                _ => Err(LOST.into()),
            };
        }
        let msg = read_message(&mut self.stream, first[0])?;
        if !matches!(msg.destination.as_str(), SENDER | "*") || msg.payload_type != 0 {
            return Ok(None);
        }
        let Some(body) = msg
            .payload
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        else {
            return Ok(None);
        };
        if msg.namespace == HEARTBEAT && body["type"] == "PING" {
            self.send(&msg.source, HEARTBEAT, json!({"type":"PONG"}))?;
        }
        if msg.namespace == CONNECTION
            && body["type"] == "CLOSE"
            && (msg.source == self.transport || msg.source == PLATFORM)
        {
            return Err(LOST.into());
        }
        if msg.source != self.transport || msg.namespace != ns {
            return Ok(None);
        }
        match body["type"].as_str() {
            Some("LAUNCH_ERROR") => Err("Chromecast kunde inte starta mottagarappen.".into()),
            Some("LOAD_FAILED" | "ERROR" | "LOAD_CANCELLED") => Err(LOAD_ERROR.into()),
            Some("INVALID_PLAYER_STATE") if ns == MEDIA && self.media_session.is_none() => {
                Ok(Some(body))
            }
            Some("INVALID_PLAYER_STATE" | "INVALID_REQUEST") => Err(REJECTED.into()),
            _ => Ok(Some(body)),
        }
    }

    fn open(&mut self, app: &str) -> Result<(), String> {
        self.stream.get_mut().deadline = deadline(6);
        self.send(PLATFORM, CONNECTION, json!({"type":"CONNECT"}))?;
        self.send_request(RECEIVER, json!({"type":"GET_STATUS"}))?;
        let mut launched = false;
        loop {
            let Some(status) = self.receive(RECEIVER)? else {
                continue;
            };
            if status["type"] != "RECEIVER_STATUS" {
                continue;
            }
            if let Some(app) = status["status"]["applications"]
                .as_array()
                .and_then(|apps| {
                    apps.iter()
                        .find(|item| item["appId"] == app || item["universalAppId"] == app)
                })
                && let (Some(transport), Some(session)) =
                    (app["transportId"].as_str(), app["sessionId"].as_str())
                && !transport.is_empty()
                && !session.is_empty()
            {
                self.transport = transport.into();
                self.app_session = session.into();
                return self.send(transport, CONNECTION, json!({"type":"CONNECT"}));
            }
            if !launched {
                self.stream.get_mut().deadline = deadline(20);
                self.send_request(RECEIVER, json!({"type":"LAUNCH", "appId": app}))?;
                launched = true;
            }
        }
    }

    fn screen_id(&mut self) -> Result<String, String> {
        self.stream.get_mut().deadline = deadline(15);
        let mut next = Instant::now();
        loop {
            if Instant::now() >= next {
                self.send_request(MDX, json!({"type":"getMdxSessionStatus"}))?;
                next = deadline(2);
            }
            if let Some(msg) = self.receive(MDX).map_err(|_| NO_YOUTUBE)?
                && msg["type"] == "mdxSessionStatus"
                && let Some(id) = msg["data"]["screenId"].as_str()
                && !id.is_empty()
                && id.len() <= 512
            {
                return Ok(id.to_owned());
            }
        }
    }

    // On Google TV the YouTube receiver can leave contentId empty. Take a
    // snapshot before Lounge pairing so an old video's PLAYING is insufficient.
    fn youtube_status(&mut self) -> Result<Option<Value>, String> {
        self.stream.get_mut().deadline = deadline(3);
        let request = self.send_request(MEDIA, json!({"type":"GET_STATUS"}))?;
        while Instant::now() < self.stream.get_ref().deadline {
            if let Some(msg) = self.receive(MEDIA)?
                && msg["requestId"] == request
            {
                match msg["type"].as_str() {
                    Some("MEDIA_STATUS") => return Ok(Some(msg)),
                    // A freshly launched YouTube receiver can lack a player
                    // entirely until the first Lounge playback request.
                    Some("INVALID_PLAYER_STATE") => return Ok(Some(json!({"status":[]}))),
                    _ => {}
                }
            }
        }
        Ok(None)
    }

    fn wait_for_playback(
        &mut self,
        media: &Media,
        load: Option<u32>,
        previous: Option<Value>,
    ) -> Result<(), String> {
        self.stream.get_mut().deadline = deadline(if load.is_none() { 35 } else { 22 });
        let mut next = if load.is_none() {
            Instant::now()
        } else {
            deadline(2)
        };
        loop {
            if Instant::now() >= next {
                self.send_request(MEDIA, json!({"type":"GET_STATUS"}))?;
                next = deadline(2);
            }
            let Some(msg) = self.receive(MEDIA)? else {
                continue;
            };
            if msg["type"] == "INVALID_PLAYER_STATE"
                && load.is_some_and(|id| msg["requestId"] == id)
            {
                return Err(REJECTED.into());
            }
            if msg["type"] != "MEDIA_STATUS" {
                continue;
            }
            let Some(statuses) = msg["status"].as_array() else {
                continue;
            };
            for status in statuses {
                let Some(id) = status["mediaSessionId"].as_u64() else {
                    continue;
                };
                let same_session = self.media_session == Some(id);
                let loaded = load.is_some_and(|request| msg["requestId"] == request);
                let matches = match status["media"]["contentId"].as_str() {
                    Some(content) if !content.is_empty() => matches_content(media, content),
                    _ => {
                        loaded
                            || same_session
                            || (msg["requestId"] == self.request
                                && previous.as_ref().is_some_and(|p| fresh_session(p, status)))
                    }
                };
                if !matches {
                    continue;
                }
                self.media_session = Some(id);
                match player_state(status)? {
                    State::Playing => return Ok(()),
                    State::Ended if status["idleReason"].is_string() => {
                        return Err(LOAD_ERROR.into());
                    }
                    _ => {}
                }
            }
        }
    }

    fn command(&mut self, command: &str) -> Result<State, String> {
        self.stream.get_mut().deadline = deadline(7);
        let mut body = json!({"type": command});
        if command != "GET_STATUS" {
            body["mediaSessionId"] = self.media_session.into();
        }
        let request = self.send_request(MEDIA, body)?;
        loop {
            let Some(msg) = self.receive(MEDIA)? else {
                continue;
            };
            if msg["type"] != "MEDIA_STATUS" || msg["requestId"] != request {
                continue;
            }
            let status = msg["status"].as_array().and_then(|items| {
                items
                    .iter()
                    .find(|entry| entry["mediaSessionId"].as_u64() == self.media_session)
            });
            return status.map_or(Ok(State::Ended), player_state);
        }
    }

    pub(super) fn poll(&mut self) -> Result<State, String> {
        self.command("GET_STATUS")
    }
    pub(super) fn pause(&mut self) -> Result<State, String> {
        self.command("PAUSE")
    }
    pub(super) fn play(&mut self) -> Result<State, String> {
        self.command("PLAY")
    }
    pub(super) fn stop(&mut self) -> Result<(), String> {
        match self.command("STOP")? {
            State::Ended => Ok(()),
            _ => Err("Chromecast bekräftade inte att uppspelningen stoppades.".into()),
        }
    }
}

fn fresh_session(before: &Value, status: &Value) -> bool {
    before["status"].as_array().is_some_and(|items| {
        !items.iter().any(|old| {
            let old_title = old["media"]["metadata"]["title"].as_str();
            let new_title = status["media"]["metadata"]["title"].as_str();
            old["mediaSessionId"] == status["mediaSessionId"]
                && !matches!((old_title, new_title), (Some(old), Some(new)) if old != new)
        })
    })
}

fn matches_content(media: &Media, content: &str) -> bool {
    let Some(video) = media.youtube.as_deref() else {
        return media.url == content;
    };
    video == content || super::youtube_id(content).as_deref() == Some(video)
}

fn player_state(status: &Value) -> Result<State, String> {
    match status["playerState"].as_str() {
        Some("PLAYING") => Ok(State::Playing),
        Some("PAUSED") => Ok(State::Paused),
        Some("BUFFERING" | "LOADING") => Ok(State::Buffering),
        Some("IDLE") if status["idleReason"] == "ERROR" => Err(LOAD_ERROR.into()),
        Some("IDLE") => Ok(State::Ended),
        _ => Err("Chromecast skickade en okänd uppspelningsstatus.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_v2_wire_format_and_bounds() {
        let mut bytes = vec![];
        write_message(
            &mut bytes,
            Envelope {
                version: 0,
                payload_type: 0,
                source: "s".into(),
                destination: "r".into(),
                namespace: "n".into(),
                payload: Some("{}".into()),
            },
        )
        .unwrap();
        assert_eq!(
            &bytes,
            b"\0\0\0\x11\x08\0\x12\x01s\x1a\x01r\x22\x01n\x28\0\x32\x02{}"
        );
        let parsed = read_message(&mut &bytes[1..], bytes[0]).unwrap();
        assert_eq!(parsed.payload.as_deref(), Some("{}"));
        assert!(read_message(&mut &[1, 0, 1][..], 0).is_err());
        assert!(read_message(&mut &bytes[1..8], 0).is_err());
    }

    #[test]
    fn youtube_requires_matching_content_or_a_new_anonymous_session() {
        let media = Media {
            url: String::new(),
            mime: String::new(),
            youtube: Some("abcDEF_9-12".into()),
            position: 0.,
        };
        assert!(matches_content(&media, "abcDEF_9-12"));
        assert!(matches_content(
            &media,
            "https://www.youtube.com/watch?v=abcDEF_9-12&t=30"
        ));
        assert!(!matches_content(
            &media,
            "https://www.youtube.com/watch?v=oldDEF_9-12"
        ));
        let before = json!({"status":[{"mediaSessionId":17, "media":{
            "contentId":"", "metadata":{"title":"First"}
        }}]});
        assert!(!fresh_session(&before, &before["status"][0]));
        assert!(!fresh_session(&before, &json!({"mediaSessionId":17})));
        assert!(fresh_session(&before, &json!({"mediaSessionId":18})));
        assert!(fresh_session(
            &before,
            &json!({"mediaSessionId":17,"media":{"metadata":{"title":"Second"}}})
        ));
    }

    #[test]
    fn device_errors_are_distinct_from_normal_playback_end() {
        assert_eq!(
            player_state(&json!({"playerState":"IDLE","idleReason":"FINISHED"})),
            Ok(State::Ended)
        );
        assert!(player_state(&json!({"playerState":"IDLE","idleReason":"ERROR"})).is_err());
        assert!(player_state(&json!({"mediaSessionId":2})).is_err());
        assert_eq!(
            player_state(&json!({"playerState":"BUFFERING"})),
            Ok(State::Buffering)
        );
    }
}
