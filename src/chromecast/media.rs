//! Only the winning player supplies media. Never forward a page's cookies,
//! request headers or player-local blob URLs to a receiver.
use crate::navigation::web_url;
use serde::Deserialize;

#[derive(Clone, Debug)]
pub struct Media {
    pub url: String,
    pub mime: String,
    pub position: f64,
    pub youtube: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Candidate {
    pub page: String,
    pub source: String,
    pub mime: String,
    pub position: f64,
    pub protected: bool,
}

pub(crate) fn youtube_id(page: &str) -> Option<String> {
    let url = web_url(page)?;
    let mut parts = url.path_segments()?;
    let first = parts.next()?;
    let id = match url.host_str()?.trim_end_matches('.') {
        "youtu.be" => first.to_owned(),
        "youtube.com"
        | "www.youtube.com"
        | "m.youtube.com"
        | "music.youtube.com"
        | "youtube-nocookie.com"
        | "www.youtube-nocookie.com" => match first {
            "watch" => url.query_pairs().find(|(k, _)| k == "v")?.1.into_owned(),
            "shorts" | "embed" | "live" | "v" => parts.next()?.to_owned(),
            _ => return None,
        },
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    .then_some(id)
}

impl Candidate {
    pub(crate) fn media(&self) -> Result<Media, &'static str> {
        let position = if self.position.is_finite() && self.position >= 0. {
            self.position
        } else {
            0.
        };
        if let Some(id) = youtube_id(&self.page) {
            return Ok(Media {
                url: String::new(),
                mime: String::new(),
                position,
                youtube: Some(id),
            });
        }
        if self.protected {
            return Err("Spelaren tillåter inte fjärruppspelning av den här videon.");
        }
        if self.source.is_empty() {
            return Err("Öppna en YouTube-video eller starta en video på sidan och försök igen.");
        }
        let Some(mut url) = web_url(&self.source) else {
            return Err(
                "Den här spelaren ger ingen direkt videolänk som Chromecast kan öppna. Prova spelarens egen enhetslista.",
            );
        };
        if self.source.len() > 16384
            || url.host_str().is_none_or(|h| {
                h == "localhost"
                    || h.ends_with(".localhost")
                    || h == "norr.invalid"
                    || h.trim_matches(['[', ']'])
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
            })
        {
            return Err("Videoadressen går inte att öppna från en Chromecast.");
        }
        url.set_fragment(None);
        let mime = self
            .mime
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let kind = match mime.as_str() {
            "video/mp4" | "video/webm" | "application/dash+xml" => &mime,
            "application/x-mpegurl" | "application/vnd.apple.mpegurl" => "application/x-mpegURL",
            _ => match url
                .path()
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "webm" => "video/webm",
                "m3u8" => "application/x-mpegURL",
                "mpd" => "application/dash+xml",
                _ => "video/mp4",
            },
        };
        Ok(Media {
            url: url.into(),
            mime: kind.to_owned(),
            position,
            youtube: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn candidate(page: &str, src: &str) -> Candidate {
        Candidate {
            page: page.into(),
            source: src.into(),
            mime: String::new(),
            position: 93.5,
            protected: false,
        }
    }
    #[test]
    fn supported_youtube_links_send_only_id_and_position() {
        for page in [
            "https://www.youtube.com/watch?x=3&v=abcDEF_9-12&list=private",
            "https://m.youtube.com/shorts/abcDEF_9-12?si=example",
            "https://youtube.com/live/abcDEF_9-12",
            "https://www.youtube-nocookie.com/embed/abcDEF_9-12",
            "https://youtu.be/abcDEF_9-12?t=50",
        ] {
            let m = candidate(page, "blob:https://www.youtube.com/123")
                .media()
                .unwrap();
            assert_eq!(m.youtube.as_deref(), Some("abcDEF_9-12"));
            assert!(m.url.is_empty());
            assert_eq!(m.position, 93.5);
        }
    }
    #[test]
    fn rejects_bad_ids_and_lookalikes() {
        for page in [
            "https://www.youtube.com.invalid/watch?v=abcDEF_9-12",
            "https://youtube.com/watch?v=abcDEF_9%2612",
            "https://youtube.com/watch?v=short",
            "https://youtube.com/channel/abcDEF_9-12",
            "https://youtu.be/abcDEF_9-123",
        ] {
            assert!(youtube_id(page).is_none());
        }
    }
    #[test]
    fn accepts_direct_video_but_not_local_objects_or_credentials() {
        let media = |src| candidate("https://example.org/", src).media();
        for src in [
            "blob:https://example.org/1",
            "file:///D:/video.mp4",
            "https://user@domain.test/movie",
            "http://127.0.0.1/a",
            "http://[::1]/x",
        ] {
            assert!(media(src).is_err());
        }
        let m = media("https://media.test/live.M3U8?q=2#t=50").unwrap();
        assert_eq!(m.url, "https://media.test/live.M3U8?q=2");
        assert_eq!(m.mime, "application/x-mpegURL");
        assert!(m.youtube.is_none());
    }
}
