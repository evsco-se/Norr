//! Optional end-to-end test. Uses an isolated profile, the real WebView2 runtime,
//! and a loopback HTTP server. No simulated system input or external test sites.
use super::*;
mod appearance;
mod browsing;
mod media;
mod start;
mod studio;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
    time::{Duration, Instant},
};
use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::*};
use windows::Win32::System::Com::{STREAM_SEEK_SET, StructuredStorage::CreateStreamOnHGlobal};

thread_local! {
    // Surface JavaScript failures in the test loop, outside the COM callback.
    static PANEL_TEST_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

// Do not block an unattended test on a modal warning.
pub fn unexpected_notice(message: &str) {
    PANEL_TEST_ERROR.with(|slot| slot.replace(Some(message.to_owned())));
}

pub fn profile() -> PathBuf {
    // Screenshots are kept after the test. Windows can reuse a previous
    // process ID, so give each test run a fresh, stable directory.
    static RUN: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
    let run = RUN.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    });
    let suite = if start::ENABLED.get() {
        "start"
    } else if appearance::ENABLED.get() {
        "appearance"
    } else if browsing::ENABLED.get() {
        "browsing"
    } else if media::ENABLED.get() {
        "media"
    } else {
        "smoke"
    };
    std::env::current_dir()
        .unwrap()
        .join(format!("target/{suite}-{}-{run}", std::process::id()))
}
const SITE: &str = r#"<!doctype html><meta charset=utf-8><title>Kontroll</title>
<link rel="icon" type="image/png" sizes="16x16" href="/favicon.png">
<script>var ytInitialPlayerResponse = {adPlacements:[1], adSlots:[2], playerAds:[3]};</script>
<div class="ad-slot">Exempelannons</div>
<div id="late-box">Sent tillagd annons</div>
<script src="/ads/cbr.js"></script><script src="/normal.js"></script>
<img src="/ads/banners/banner.png">
<a href="/middle" style="position:fixed;left:40px;top:230px;width:120px;height:40px"><span>Link</span></a>
<script>
window.chrome.webview.postMessage("http://127.0.0.1:1/wrong-origin");
window.addEventListener("load",()=>setTimeout(()=>{
    if (ytInitialPlayerResponse?.playerAds?.[0] !== 3) {
        document.title = "Video error: changed unrelated host";
        return;
    }
    // A name outside the early stylesheet must be detected on an existing node.
    const late = document.getElementById("late-box");
    late.className = "example ADBAR";
    let phase = 0;
    const verify = () => {
        const hidden = getComputedStyle(late).display === "none";
        if (!window.ad && !hidden && performance.now() < 7000) return setTimeout(verify, 50);
        if (!window.ad && hidden && phase === 0) {
            // A burst queues a full scan. Add a new class while observation
            // is paused, then check a second one after observation resumes.
            const rows = document.createElement('div');
            rows.hidden = true;
            document.body.append(rows);
            rows.innerHTML = '<i></i>'.repeat(3500);
            phase = 1;
            return setTimeout(() => { late.className = "ADFooter"; verify(); }, 20);
        }
        if (!window.ad && hidden && phase === 1) {
            phase = 2;
            late.className = "ADLeader";
            return setTimeout(verify, 50);
        }
        document.title = hidden === !!window.ad ? "Generic hiding error" :
            [!!window.normal, !!window.ad,
             getComputedStyle(document.querySelector(".ad-slot")).display].join("/");
    };
    verify();
},150));
</script>"#;

// A 16 px yellow diamond with a red center on blue, with transparent corners.
const SITE_ICON: &str = concat!(
    "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQAgMAAABinRfyAAAADFBMVEUAAAAYR7T/yTzuNyhpYeSj",
    "AAAAAXRSTlMAQObYZgAAAFtJREFUeAEBUACv/wAFVVVQABVVVVQAVVaVVQBVWqVVAFVqqVUAVaqq",
    "VQBWq+qVAFqv+qUAWq/6pQBWq+qVAFWqqlUAVWqpVQBVWqVVAFVWlVUAFVVVVAAFVVVQa+0cZw3J",
    "mSAAAAAASUVORK5CYII=",
);

// This reserved origin is handled entirely by the test's WebResourceRequested
// handler. The formats contain no media URLs, and no video is ever played.
const VIDEO_URL: &str = "https://norr-video.invalid/watch?v=fixture";
macro_rules! player_json {
    () => {
        r#"{"adPlacements":[{"adPlacementRenderer":{}}],"adSlots":[{"slotId":"one"}],
            "playerAds":[{"playerLegacyDesktopWatchAdsRenderer":{}}],
            "videoDetails":{"videoId":"fixture","title":"Sample"},
            "streamingData":{"formats":[{"itag":18}]},
            "playabilityStatus":{"status":"OK"}}"#
    };
}
const VIDEO: &str = concat!(
    r#"<!doctype html><meta charset=utf-8><title>Testing player</title>
<script>
var ytInitialPlayerResponse = "#,
    player_json!(),
    r#";
// Take the snapshot in the first script, before even the player DOM exists.
const initial = structuredClone(ytInitialPlayerResponse);
</script>
<div id="movie_player" class="html5-video-player">
  <button class="ytp-skip-ad-button" type="button">Skip ad</button>
</div>
<script>
const run = Number(sessionStorage.videoRun || 0) + 1;
sessionStorage.videoRun = run;
const enabled = run !== 2;
function check(player, source, clean = enabled) {
    if (player?.videoDetails?.videoId !== "fixture" || player.videoDetails.title !== "Sample" ||
        player.streamingData?.formats?.[0]?.itag !== 18 || player.playabilityStatus?.status !== "OK")
        throw Error(source + " damaged video data");
    for (const field of ["adPlacements", "adSlots", "playerAds"])
        if (clean ? Object.hasOwn(player, field) : player[field]?.length !== 1)
            throw Error(source + " unexpected " + field + " on run " + run);
}
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
(async () => {
    check(initial, "first inline script");
    const player = document.getElementById("movie_player");
    let skips = 0;
    player.querySelector("button").onclick = () => ++skips;
    const post = {method:"POST", body:"{}"};
    check(await (await fetch("/youtubei/v1/player?foo", post)).json(), "fetch.json");
    check(JSON.parse(await (await fetch("/youtubei/v1/player", post)).text()), "fetch.text");
    const bytes = await (await fetch("/youtubei/v1/player", post)).arrayBuffer();
    check(JSON.parse(new TextDecoder().decode(bytes)), "player JSON as bytes");
    // The web player can probe a clone for '[' and read the original body
    // directly, bypassing Response.json(), text() and arrayBuffer().
    const streamed = await fetch("/youtubei/v1/get_watch?stream=1", post);
    if (!streamed.body || streamed.bodyUsed) throw Error("body consumed before read");
    const probe = streamed.clone().body.getReader();
    if ((await probe.read()).value[0] !== 91) throw Error("missing array prefix");
    probe.cancel();
    async function readStream(response) {
        const reader = response.body.getReader();
        const chunks = [];
        for (;;) {
            const {value, done} = await reader.read();
            if (done) break;
            chunks.push(value);
        }
        return JSON.parse(await new Blob(chunks).text());
    }
    const parts = await readStream(streamed);
    check(parts[0].playerResponse, "streamed get_watch");
    if (parts[1].watchNextResponse.title !== 'Nästa } " {') throw Error("damaged watch data");
    // Split every byte, including multi-byte characters and escaped quotes.
    // A real network read has no guarantee of ending on a JSON boundary.
    const raw = await (await fetch("/unrelated")).json();
    const split = new Response(new ReadableStream({
        start(controller) {
            const data = JSON.stringify([{label:parts[1].watchNextResponse.title, playerResponse:raw}]);
            for (const byte of new TextEncoder().encode(data)) controller.enqueue(Uint8Array.of(byte));
            controller.close();
        }
    }), {headers:{"Content-Type":"application/json"}});
    Object.defineProperty(split, "url", {value:location.origin + "/youtubei/v1/player"});
    const [item] = await readStream(split);
    check(item.playerResponse, "fragmented player");
    if (item.label !== parts[1].watchNextResponse.title) throw Error("damaged UTF-8");
    const playlist = await new Promise((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        xhr.open("GET", "/playlist?list=fixture");
        xhr.onload = () => resolve(xhr.responseText);
        xhr.onerror = () => reject(Error("playlist failed"));
        xhr.send();
    });
    if (!playlist.startsWith(")]}'\n")) throw Error("missing JSON prefix");
    check(JSON.parse(playlist.slice(5))[0].playerResponse, "playlist XHR");
    const watch = await new Promise((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        xhr.open("POST", "/youtubei/v1/get_watch");
        xhr.responseType = "json";
        xhr.onload = () => resolve(xhr.response);
        xhr.onerror = () => reject(Error("get_watch failed"));
        xhr.send("{}");
    });
    check(watch?.playerResponse, "get_watch XHR");
    const link = await (await fetch("/youtubei/v1/navigation/resolve_url", post)).json();
    check(link.endpoint?.watchEndpoint?.unserializedPrefetchData?.playerResponse, "prefetch");
    check(await (await fetch("/unrelated")).json(), "unrelated endpoint", false);
    check(await (await fetch("/unrelated?path=/youtubei/v1/player")).json(), "player path in query", false);
    check(await (await fetch("/youtubei/v1/player-extra")).json(), "different path", false);
    await pause(500);
    if (skips) throw Error("clicked skip before ad");
    // A temporary overlay outside the player can cover the skip control.
    // Removing it causes no mutations inside the player.
    const cover = document.createElement('div');
    cover.style = "position:fixed;inset:0;z-index:1000";
    document.body.appendChild(cover);
    const media = player.appendChild(document.createElement('video'));
    player.classList.add("ad-showing");
    await pause(250);
    if (skips) throw Error("clicked covered skip button");
    cover.remove();
    media.dispatchEvent(new Event('timeupdate'));
    await pause(425);
    // Repainting the same control during one ad must not cause another click.
    player.querySelector("button").classList.add("repainted");
    await pause(425);
    if (skips !== Number(enabled)) throw Error("skip count " + skips + " on run " + run);
    // In-page navigation can replace the whole player without reloading.
    // The filter must rediscover it without observing all of the feed.
    const replacement = player.cloneNode(true);
    replacement.querySelector('button').onclick = () => ++skips;
    player.replaceWith(replacement);
    document.dispatchEvent(new Event('yt-navigate-finish', {bubbles:true}));
    await pause(250);
    if (skips !== 2 * Number(enabled)) throw Error("replacement player discovery");
    const next = replacement.cloneNode(true);
    next.removeAttribute('id');
    const video = document.createElement('video');
    next.appendChild(video);
    next.querySelector('button').onclick = () => ++skips;
    replacement.replaceWith(next);
    video.dispatchEvent(new Event('loadstart'));
    await pause(250);
    if (skips !== 3 * Number(enabled)) throw Error("media discovery");
    document.title = "Video pass " + run;
})().catch(error => document.title = "Video error: " + error.message);
</script>"#
);

const LOGIN: &str = "https://norr-login.test/";
const FORM: &str = r#"<!doctype html><meta charset=utf-8><title>Login fixture</title>
<h1>Test</h1>
<form action="/login" method="post" onsubmit="document.title='Unexpected click submit';return false">
<input id="user" autocomplete="username"><input id="pass" type="password" autocomplete="current-password">
</form><script>
window.chrome.webview.postMessage({cmd:'vaultSave',origin:location.origin,password:'invalid',username:'page'});
window.chrome.webview.postMessage(JSON.stringify({cmd:'action',action:'quit'}));
document.querySelector('#pass').addEventListener('change',()=>{
 if(document.querySelector('#user').value==='norr' && document.querySelector('#pass').value.length===24)document.title='Filled';
});
// Filling must use the isolated world's native setter. A page may install
// its own prototype methods, which the privileged helper must not call.
const input = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value');
Object.defineProperty(HTMLInputElement.prototype,'value',{...input,set(){throw Error('wrong world')}});
</script>"#;

const CONTROLS_URL: &str = "https://norr-login.test/controls";
const CONTROLS: &str = r#"<!doctype html><meta charset=utf-8><title>Controls</title>
<style>.test-button{position:fixed;left:45px;top:230px;width:120px;height:40px}.test-button span{display:block}</style>
<label for="city">Din ort</label><input id="city" placeholder="Sök ort" name="place">
<select data-testid="choices"><option>Välj</option><option>Örebro</option></select>
<button onclick="bad()">Open</button> <button onclick="bad()">Open</button>
<button type="button" class="test-button" id="7:menu.more" onclick="document.title='ID clicked'"><span>Visa fler</span></button>
<button onclick="bad()" hidden>Visa nästa</button>
<form id="private"><button type="button" id="private-button" onclick="bad()">Info</button></form>
<input type="password" form="private"><button type="button" id="delete" onclick="bad()">Ta bort</button>
<p>Synlig testartikel</p><p hidden>Hemlig testtext</p>
<script>
const bad=()=>document.title="Unexpected click";
const city=document.querySelector('#city');
document.querySelector('select').onchange=()=>{
  // The host panel owns keyboard focus in a separate WebView. Check
  // the document's focus target even in this non-activating test window.
  if(document.activeElement!==city) return document.title='Unexpected click: wrong focus target';
  if(city.value!=='Västerås') return document.title='Unexpected click: wrong text field value';
  if(document.querySelector('select').selectedIndex!==1) return document.title='Unexpected click: wrong dropdown option';
  const btn=document.createElement('button');
  btn.disabled=true;
  btn.innerHTML='<span>Visa</span>   nästa';
  btn.onclick=()=>document.title='Smart steps passed';
  setTimeout(()=>document.body.appendChild(btn),125);
  setTimeout(()=>btn.disabled=false,325);
};
</script>"#;

pub fn video_fixture(uri: &str) -> Option<(&'static str, &'static str)> {
    if media::ENABLED.get() && uri.starts_with("https://www.youtube.com/") {
        return Some(if uri == media::YOUTUBE {
            ("text/html", media::PAGE)
        } else {
            ("text/plain", "")
        });
    }
    if uri == media::URL {
        return Some(("text/html", media::PAGE));
    }
    if uri == CONTROLS_URL {
        return Some(("text/html", CONTROLS));
    }
    if uri.starts_with(LOGIN) {
        return Some(("text/html", FORM));
    }
    let route = uri.strip_prefix("https://norr-video.invalid/")?;
    let path = route.split('?').next()?;
    let json = "application/json";
    Some(match path {
        "watch" => ("text/html", VIDEO),
        "youtubei/v1/player" | "youtubei/v1/player-extra" | "unrelated" => (json, player_json!()),
        "playlist" => (
            json,
            concat!(")]}'\n[{\"playerResponse\":", player_json!(), "}]"),
        ),
        "youtubei/v1/get_watch" if route.ends_with("?stream=1") => (
            json,
            concat!(
                r#"[{"playerResponse":"#,
                player_json!(),
                r#"},{"watchNextResponse":{"title":"Nästa } \" {"}}]"#
            ),
        ),
        "youtubei/v1/get_watch" => (json, concat!(r#"{"playerResponse":"#, player_json!(), "}")),
        "youtubei/v1/navigation/resolve_url" => (
            json,
            concat!(
                r#"{"endpoint":{"watchEndpoint":{"unserializedPrefetchData":{"playerResponse":"#,
                player_json!(),
                "}}}}"
            ),
        ),
        _ => ("text/plain", ""),
    })
}

// These isolated pages report clicks through their title, including clicks on
// decoys. Only the GitHub fixture writes a test cookie on the loopback origin.
const CONSENT: &str = r#"<!doctype html><meta charset=utf-8><title>Testing</title>
<div role="dialog">Accept all invitations?<button type="button">Accept all</button></div>
<div role="dialog">Pending invitations <button type="button">Accept all</button> <small>Cookie policy</small></div>
<div role="alert">Pending invitation <button type="button">Accept</button> <small>Cookie policy</small></div>
<main></main>
<script>
const stage = location.pathname;
const slot = document.querySelector("main");
let clicks = 0;
document.addEventListener("click", event => {
    const target = event.composedPath()[0].closest("button");
    if (!target) return;
    if (++clicks !== 1 || !target.hasAttribute("data-expected")) {
        document.title = "Unexpected click: " + target.parentElement.outerHTML.slice(0, 144);
    } else if (stage === "/github") {
        document.cookie = "fixtureConsent=all; Path=/github; SameSite=Lax";
        location.reload();
    } else {
        document.title = stage + " accepted";
    }
});
function showBanner() {
    slot.innerHTML = '<div id="cookie-banner" role="dialog">We use cookies.' +
        '<button type="button">Reject all</button>' +
        '<button type="button" data-expected>Accept all</button></div>';
}
function untouched(label) {
    setTimeout(() => { if (!clicks) document.title = label; }, 900);
}
if (stage === "/manual") {
    showBanner();
    untouched("Disabled by default");
} else if (stage === "/late") {
    setTimeout(() => {
        slot.innerHTML = '<div id="onetrust-banner-sdk">Vi använder cookies.' +
            '<button type="button" id="onetrust-accept-btn-handler" data-expected>Godkänn alla</button></div>';
    }, 650);
} else if (stage === "/github") {
    // GitHub's WCP banner is an alert with a short label and no stable button class.
    if (document.cookie.split("; ").includes("fixtureConsent=all")) {
        document.title = "Consent persisted";
    } else {
        slot.innerHTML = '<ghcc-consent id="ghcc"></ghcc-consent>';
        setTimeout(() => history.replaceState(null, "", "/github#ready"), 200);
        setTimeout(() => {
            document.getElementById("ghcc").innerHTML =
                '<div id="wcpConsentBannerCtrl" role="alert"><div><p>We use optional cookies.</p></div>' +
                '<div><button type="button" data-expected>Accept</button>' +
                '<button type="button">Reject</button><button type="button">Manage cookies</button></div></div>';
        }, 650);
    }
} else if (stage === "/shadow") {
    slot.id = "usercentrics-root";
    slot.attachShadow({mode:"open"}).innerHTML =
        '<div role="dialog">Vi använder oss av valfria kakor.' +
        '<button type="button" data-expected>Tillåt alla kakor</button></div>';
} else {
    slot.innerHTML = '<div id="cookie-banner" role="dialog">We use cookies.' +
        '<button type="button" hidden>Accept all</button>' +
        '<button type="button" aria-disabled="true">Accept all</button>' +
        '<button type="button">Accept</button>' +
        '<button type="button" aria-label="Reject all">Accept all</button>' +
        '<button type="button">Accept necessary cookies</button>' +
        '<form onsubmit="return false"><button>Accept all</button></form></div>' +
        '<div id="wcpConsentBannerCtrl" role="alert">Pending invitation ' +
        '<button type="button">Accept</button> <small>Cookie policy</small></div>' +
        '<div role="dialog">Cookies and terms of use<button type="button">Accept all</button></div>';
    untouched("Decoys untouched");
}
</script>"#;

pub struct Scenario {
    stage: usize,
    middle_document: Option<u64>,
    server: String,
    requests: mpsc::Receiver<String>,
    started: Instant,
}
impl Scenario {
    pub fn new(a: &App) -> Self {
        // Never discover or contact actual TVs from a WebView test.
        a.cast.borrow_mut().use_test_receiver();
        // EasyList explicitly disables generic hiding on localhost and 127.0.0.1.
        // Another loopback address lets us verify both CSS and network filtering.
        let listener = TcpListener::bind("127.0.0.2:0").unwrap();
        let server = format!("http://{}/", listener.local_addr().unwrap());
        let (tx, requests) = mpsc::channel();
        std::thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let mut stream = BufReader::new(connection);
                    let mut first = String::new();
                    if stream.read_line(&mut first).unwrap_or_default() == 0 {
                        return;
                    }
                    let Some(path) = first.split_whitespace().nth(1) else {
                        return;
                    };
                    let _ = tx.send(path.to_owned());
                    let (kind, body): (&str, &[u8]) = match path {
                        "/" => ("text/html", SITE.as_bytes()),
                        "/embedded" => ("text/html", media::EMBEDDED.as_bytes()),
                        "/ordinary" | "/private" | "/auto" | "/redirected" => {
                            ("text/html", browsing::PAGE.as_bytes())
                        }
                        "/favicon.png" => ("image/png", &STANDARD.decode(SITE_ICON).unwrap()),
                        "/manual" | "/late" | "/github" | "/shadow" | "/cancel" => {
                            ("text/html", CONSENT.as_bytes())
                        }
                        "/normal.js" => ("text/javascript", b"window.normal=true"),
                        "/ads/cbr.js" => ("text/javascript", b"window.ad=true"),
                        _ => ("text/plain", b""),
                    };
                    let stream = stream.get_mut();
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(body);
                });
            }
        });
        unsafe {
            SetTimer(Some(a.hwnd), 42, 450, None);
        }
        Self {
            stage: 0,
            middle_document: None,
            server,
            requests,
            started: Instant::now(),
        }
    }
    pub fn step(&mut self, a: &App) {
        if let Some(error) = PANEL_TEST_ERROR.with(RefCell::take) {
            panic!(
                "Test error before step {} ({}): {error}",
                self.stage,
                a.current().unwrap().title.borrow()
            );
        }
        let t = a.current().unwrap();
        assert!(
            self.started.elapsed() < Duration::from_secs(140),
            "Timeout at step {}, url={}, title={}, loading={}, blocked={}, received={:?}",
            self.stage,
            t.url.borrow(),
            t.title.borrow(),
            t.loading.get(),
            t.blocked.get(),
            self.requests.try_iter().collect::<Vec<_>>()
        );
        if t.loading.get() {
            return;
        }
        assert!(
            *t.title.borrow() != "Generic hiding error"
                && !t.title.borrow().starts_with("Unexpected click")
                && !t.title.borrow().starts_with("Video error"),
            "{}",
            t.title.borrow()
        );
        if start::ENABLED.get() {
            if start::step(a, self) {
                println!("OK start {}: {}", self.stage, t.title.borrow());
                self.stage += 1;
            }
            return;
        }
        if appearance::ENABLED.get() {
            if appearance::step(a, self.stage) {
                println!("OK appearance {}: {}", self.stage, t.title.borrow());
                self.stage += 1;
            }
            return;
        }
        if browsing::ENABLED.get() {
            if browsing::step(a, self) {
                println!("OK browsing {}: {}", self.stage, t.title.borrow());
                self.stage += 1;
            }
            return;
        }
        if media::ENABLED.get() {
            if media::step(a, self.stage, &self.server) {
                println!("OK media {}: {}", self.stage, t.title.borrow());
                self.stage += 1;
            }
            return;
        }
        match self.stage {
            0 => {
                assert_eq!(*t.url.borrow(), HOME);
                assert_eq!(*t.title.borrow(), "Ny flik");
                preview(t.engine(), "start.png");
                render_toolbar(a, "toolbar.bmp");
            }
            1 => {
                if !profile().join("start.png").is_file() {
                    return;
                }
                let script = format!(
                    "document.querySelector('input').value='{}';document.querySelector('form').requestSubmit()",
                    self.server
                );
                unsafe {
                    t.engine()
                        .ExecuteScript(&HSTRING::from(script), None)
                        .unwrap();
                }
            }
            2 => {
                if *t.title.borrow() != "true/false/none" || t.favicon.bitmap().is_none() {
                    return;
                }
                let seen = self.requests.try_iter().collect::<Vec<_>>();
                assert!(seen.iter().any(|p| p == "/normal.js"));
                assert!(seen.iter().any(|p| p == "/favicon.png"));
                assert!(seen.iter().all(|p| !p.starts_with("/ads/")));
                assert_eq!(t.blocked.get(), 2);
                assert!(t.back.get());
                assert_eq!(*t.url.borrow(), self.server);
                render_toolbar(a, "site-toolbar.bmp");
                a.act(Action::Star);
                assert!(Settings::load(&a.profile).is_bookmarked(&self.server));
                a.hide_panel();
                a.act(Action::ToggleShield);
            }
            3 => {
                if *t.title.borrow() != "true/true/block" {
                    return;
                }
                if self.middle_document.is_none() {
                    self.middle_document = Some(t.document());
                    middle_click(a, 95., 68., false); // Refresh
                    middle_click(a, 25., 68., false); // Back
                    middle_click(a, 60., 68., false); // Disabled Forward
                    return;
                }
                if !self.check_background(a, &[HOME, &self.server]) {
                    return;
                }
                self.middle_document = None;
                assert!(t.back.get() && !t.forward.get());
                let seen = self.requests.try_iter().collect::<Vec<_>>();
                assert!(seen.iter().any(|p| p == "/ads/cbr.js"));
                assert!(seen.iter().any(|p| p == "/ads/banners/banner.png"));
                assert_eq!(t.blocked.get(), 0);
                a.act(Action::Back);
            }
            4 => {
                if *t.url.borrow() != HOME {
                    return;
                }
                assert!(t.favicon.bitmap().is_none());
                assert!(t.forward.get());
                if self.middle_document.is_none() {
                    self.middle_document = Some(t.document());
                    middle_click(a, 60., 68., false); // Forward
                    return;
                }
                if !self.check_background(a, &[&self.server]) {
                    return;
                }
                self.middle_document = None;
                middle_click(a, 130., 68., true); // Shift + Home selects the new tab.
                assert_eq!(a.active.get(), 1);
                assert_eq!(*a.current().unwrap().url.borrow(), HOME);
                t.assert_memory_target(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
                t.check_hidden_media_acks();
                t.simulate_idle();
                a.tick();
            }
            5 => {
                if !a.tabs.borrow()[0].sleeping.get() {
                    return;
                }
                assert_eq!(a.active.get(), 1);
                a.act(Action::Prev);
                assert!(!a.tabs.borrow()[0].sleeping.get());
                a.tabs.borrow()[0]
                    .assert_memory_target(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
                a.act(Action::CloseTab(1));
                a.act(Action::Forward);
            }
            6 => {
                if *t.title.borrow() != "true/true/block" {
                    return;
                }
                if self.middle_document.is_none() {
                    self.middle_document = Some(t.document());
                    click_fixture(&t, "middle");
                    return;
                }
                if !self.check_background(a, &[&format!("{}middle", self.server)]) {
                    return;
                }
                self.middle_document = None;
                assert_eq!(a.tabs.borrow().len(), 1);
                a.act(Action::ToggleShield);
            }
            7 => {
                if *t.title.borrow() != "true/false/none" {
                    return;
                }
                assert_eq!(t.blocked.get(), 2);
                a.save();
                assert!(!Settings::load(&a.profile).auto_accept_cookies);
                a.navigate(format!("{}manual", self.server));
            }
            8 => {
                if *t.title.borrow() != "Disabled by default" {
                    return;
                }
                // Enabling should handle the current page without a reload.
                a.act(Action::AutoAcceptCookies);
                assert!(Settings::load(&a.profile).auto_accept_cookies);
            }
            9 => {
                if *t.title.borrow() != "/manual accepted" {
                    return;
                }
                assert_eq!(
                    self.requests.try_iter().filter(|p| p == "/manual").count(),
                    1
                );
                a.navigate(format!("{}late", self.server));
            }
            10 => {
                if *t.title.borrow() == "/late accepted" {
                    a.navigate(format!("{}github", self.server));
                    return;
                }
                if *t.title.borrow() != "Consent persisted" {
                    return;
                }
                assert_eq!(
                    self.requests.try_iter().filter(|p| p == "/github").count(),
                    2
                );
                a.navigate(format!("{}shadow", self.server));
            }
            11 => {
                if *t.title.borrow() != "/shadow accepted" {
                    return;
                }
                a.navigate(format!("{}cancel", self.server));
            }
            12 => {
                if *t.title.borrow() != "Decoys untouched" {
                    return;
                }
                assert_eq!(*t.url.borrow(), format!("{}cancel", self.server));
                a.act(Action::AutoAcceptCookies);
                assert!(!Settings::load(&a.profile).auto_accept_cookies);
                // An in-flight scan must stop when the user turns the option off.
                unsafe {
                    t.engine()
                        .ExecuteScript(w!("showBanner(); untouched('Cancelled')"), None)
                        .unwrap();
                }
            }
            13 => {
                if *t.title.borrow() != "Cancelled" {
                    return;
                }
                assert!(a.settings.borrow().protected(VIDEO_URL));
                a.navigate(VIDEO_URL.to_owned());
            }
            14..=16 => {
                // Use a fresh run ID after each shield-triggered reload.
                let run = self.stage - 13;
                if *t.title.borrow() != format!("Video pass {run}") {
                    return;
                }
                assert_eq!(*t.url.borrow(), VIDEO_URL);
                assert_eq!(a.settings.borrow().protected(VIDEO_URL), run != 2);
                if run < 3 {
                    a.act(Action::ToggleShield);
                } else {
                    a.navigate(LOGIN.into());
                }
            }
            17 => {
                if *t.title.borrow() != "Login fixture" {
                    return;
                }
                assert!(vault::list(&a.profile).unwrap().is_empty());
                a.show_panel(Action::Menu);
            }
            18 => {
                if !a.panel.visible() {
                    return;
                }
                preview(&a.panel.web().unwrap(), "menu.png");
            }
            19 => panel_js(
                a,
                r#"document.querySelector('[data-screen="vault"]').click()"#,
            ),
            20 => panel_js(a, "document.querySelector('#bar .primary').click()"),
            21 => {
                preview(&a.panel.web().unwrap(), "new-login.png");
                panel_js(
                    a,
                    "document.querySelectorAll('form input')[1].value='norr';document.querySelector('form .row .btn').click()",
                );
            }
            22 => panel_js(a, "document.querySelector('form').requestSubmit()"),
            23 => {
                if vault::list(&a.profile).unwrap().len() != 1 {
                    return;
                }
                preview(&a.panel.web().unwrap(), "vault.png");
                panel_js(
                    a,
                    "setTimeout(()=>document.querySelector('#root .card .btn').click(),180)",
                );
            }
            24 => panel_js(a, "document.querySelector('#root .primary').click()"),
            25 => {
                if *t.title.borrow() != "Filled" {
                    if a.panel.visible() {
                        panel_js(
                            a,
                            "if(document.querySelector('#status span')) throw Error(document.querySelector('#status span').textContent)",
                        );
                    }
                    return;
                }
                a.act(Action::Scripts);
            }
            26 => {
                if !a.panel.visible() {
                    return;
                }
                panel_js(
                    a,
                    "document.querySelector('.open-library').click(); document.querySelector('#root .menu-item').click()",
                );
            }
            27 => {
                preview(&a.panel.web().unwrap(), "script.png");
                panel_js(
                    a,
                    "setTimeout(()=>document.querySelector('#script-steps button[title^=Välj]').click(),180)",
                );
            }
            28 => {
                assert!(a.panel.running() && a.panel.visible());
                unsafe {
                    t.engine().ExecuteScript(w!("window.chrome.webview.postMessage(JSON.stringify({norr:'wrong-token',ok:true,text:'#bad'}))"),None).unwrap();
                }
            }
            29 => {
                assert!(a.panel.running() && a.panel.visible());
                unsafe {
                    t.engine()
                        .ExecuteScript(
                            w!("window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))"),
                            None,
                        )
                        .unwrap();
                }
            }
            30 => {
                if !a.panel.visible() {
                    return;
                }
                assert!(!a.panel.running());
                panel_js(a, "document.querySelector('#bar .primary').click()");
            }
            31 => {
                if scripts::load(&a.profile).unwrap().len() != 1 {
                    return;
                }
                panel_js(a, "document.querySelector('.entry .btn').click()");
            }
            32 => {
                if a.panel.running() {
                    return;
                }
                unsafe {
                    t.engine().ExecuteScript(w!("if (document.querySelector('h1').getAnimations().length) document.title='Highlighted'"),None).unwrap();
                }
            }
            33 => {
                if *t.title.borrow() != "Highlighted" {
                    return;
                }
                a.show_panel(Action::Bookmarks);
            }
            34 => {
                if !a.panel.visible() {
                    return;
                }
                panel_js(
                    a,
                    r#"const icon = document.querySelector('[data-bookmark] .site-icon canvas');
                    if (!icon) throw Error('Missing bookmark favicon');
                    const [r,g,b,a] = icon.getContext('2d').getImageData(16,16,1,1).data;
                    if (!a || r <= g || r <= b) throw Error('Expected red favicon center');
                    document.querySelector('#root .entry [title^=Redigera]').click()"#,
                );
            }
            35 => {
                panel_js(
                    a,
                    "document.querySelector('input[list]').value='Mina sidor';document.querySelector('form').requestSubmit()",
                );
            }
            36 => {
                if Settings::load(&a.profile).bookmarks[0].folder != "Mina sidor" {
                    return;
                }
                preview(&a.panel.web().unwrap(), "bookmarks.png");
            }
            37 => a.navigate(CONTROLS_URL.into()),
            38 => {
                if *t.title.borrow() != "Controls" {
                    return;
                }
                // This fixture explicitly opts in before exercising the local AI mock.
                a.edit_settings(|s| s.browser_ai = true);
                a.act(Action::Scripts);
            }
            39 => {
                if !a.panel.visible() {
                    return;
                }
                preview(&a.panel.web().unwrap(), "workspace.png");
            }
            40 => panel_js(
                a,
                "document.querySelector('.open-library').click(); document.querySelector('[data-template=click]').click()",
            ),
            41 => panel_js(
                a,
                "document.querySelector('#script-steps button[title^=Välj]').click()",
            ),
            42 => {
                assert!(a.panel.running() && a.panel.visible());
                assert_eq!(t.actual_url().as_deref(), Some(CONTROLS_URL));
                click_fixture(&t, "left");
            }
            43 => {
                if !a.panel.visible() {
                    return;
                }
                assert_eq!(*t.title.borrow(), "Controls");
                panel_js(
                    a,
                    r#"if(document.querySelector('[data-target=by]').value!=='id' ||
                    document.querySelector('[data-target=selector]').value!=='7:menu.more')throw Error('wrong target');
                    document.querySelector('.step-options').click();
                    document.querySelector('[data-action=preview]').click()"#,
                );
            }
            44 => {
                assert_eq!(*t.title.borrow(), "Controls");
                preview(&a.panel.web().unwrap(), "click.png");
                unsafe {
                    t.engine().ExecuteScript(w!("if(document.getElementById('7:menu.more').getAnimations().length)document.title='Preview only'"),None).unwrap();
                }
            }
            45 => {
                if *t.title.borrow() != "Preview only" {
                    return;
                }
                panel_js(
                    a,
                    "document.querySelector('#bar .btn:not(.primary)').click()",
                );
            }
            46 => {
                if *t.title.borrow() != "ID clicked" {
                    return;
                }
                panel_js(a, "document.querySelector('#bar .primary').click()");
            }
            47 => {
                let recipes = scripts::load(&a.profile).unwrap();
                if recipes.len() != 2 {
                    return;
                }
                assert_eq!(recipes[1].steps[0].by, "id");
                assert_eq!(recipes[1].steps[0].selector, "7:menu.more");
                run_fixture(
                    a,
                    r#"[
                  {"kind":"click","by":"id","selector":"absent","optional":true,"timeout":0},
                  {"kind":"focus","by":"label","selector":"Din ort"},
                  {"kind":"wait","by":"name","selector":"place"},
                  {"kind":"fill","by":"placeholder","selector":"Sök ort","value":"Västerås"},
                  {"kind":"select","by":"testid","selector":"choices","value":"Örebro"},
                  {"kind":"click","by":"button","selector":"VISA nästa","timeout":3000}
                ]"#,
                );
            }
            48 => {
                if *t.title.borrow() != "Smart steps passed" {
                    if !a.panel.running() {
                        panel_js(
                            a,
                            "if(window.lastResult)throw Error(window.lastResult.text)",
                        );
                    }
                    return;
                }
                run_fixture(
                    a,
                    r#"[{"kind":"click","by":"button","selector":"Open","optional":true}]"#,
                );
            }
            49 => {
                assert!(!a.panel.running());
                panel_js(
                    a,
                    "if(!window.lastResult.text.includes('Flera synliga')) throw Error(window.lastResult.text)",
                );
                run_fixture(
                    a,
                    r#"[{"kind":"click","by":"id","selector":"private-button"}]"#,
                );
            }
            50 => {
                assert!(!a.panel.running());
                panel_js(
                    a,
                    "if(!window.lastResult.text.includes('Skyddat')) throw Error(window.lastResult.text)",
                );
                run_fixture(a, r##"[{"kind":"click","by":"id","selector":"#delete"}]"##);
            }
            51 => {
                assert!(!a.panel.running());
                panel_js(
                    a,
                    "if(!window.lastResult.text.includes('spärrat')) throw Error(window.lastResult.text)",
                );
                assert_eq!(*t.title.borrow(), "Smart steps passed");
                preview(&a.panel.web().unwrap(), "script-library.png");
            }
            stage => studio::step(a, stage - 52),
        }
        println!(
            "OK step {}: {}, blocked {}",
            self.stage,
            t.title.borrow(),
            t.blocked.get()
        );
        self.stage += 1;
    }

    fn check_background(&self, a: &App, urls: &[&str]) -> bool {
        assert_eq!(a.active.get(), 0);
        assert_eq!(Some(a.current().unwrap().document()), self.middle_document);
        let tabs = a.tab_list();
        if tabs.len() < urls.len() + 1 || tabs.iter().any(|t| t.loading.get()) {
            return false;
        }
        assert_eq!(tabs.len(), urls.len() + 1);
        for (tab, url) in tabs[1..].iter().zip(urls) {
            assert_eq!(tab.actual_url().as_deref(), Some(*url));
        }
        for i in (1..tabs.len()).rev() {
            if let Some(side) = a.rail() {
                middle_click(a, 24., side.row_y(i) + 18., false);
                continue;
            }
            let layout = a.layout();
            let x = (0..layout.w as i32)
                .find(|&x| layout.hit(x as f32, 24.) == Action::Tab(i))
                .unwrap();
            middle_click(a, x as f32 + 12., 24., false);
        }
        assert_eq!(a.tabs.borrow().len(), 1);
        assert!(a.is_current(&tabs[0]));
        true
    }
}

// Exercise the actual hit test and mouse capture without moving the system cursor.
fn middle_click(a: &App, x: f32, y: f32, shift: bool) {
    use windows::Win32::System::SystemServices::{MK_MBUTTON, MK_SHIFT};
    let (x, y) = if y == 68.
        && let Some(top) = a.toolbar()
    {
        let action = a.layout().hit(x, y);
        let b = top.all().find(|b| b.action == action).unwrap();
        (top.left + b.x + b.width / 2., b.y + 17.)
    } else {
        (x, y)
    };
    let point = LPARAM(((a.px(y) << 16) | a.px(x)) as isize);
    let keys = if shift { MK_SHIFT.0 } else { 0 };
    unsafe {
        SendMessageW(
            a.hwnd,
            WM_MBUTTONDOWN,
            Some(WPARAM((keys | MK_MBUTTON.0) as usize)),
            Some(point),
        );
        SendMessageW(
            a.hwnd,
            WM_MBUTTONUP,
            Some(WPARAM(keys as usize)),
            Some(point),
        );
    }
}

// Send pointer events only to this test's local, offscreen WebView. The
// picker ignores untrusted DOM clicks, so exercise its real capture path.
fn click_fixture(t: &Tab, button: &str) {
    for kind in ["mousePressed", "mouseReleased"] {
        let payload =
            serde_json::json!({"type":kind,"button":button,"x":100,"y":250,"clickCount":1});
        let done =
            webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|hr, _| hr));
        unsafe {
            t.engine()
                .CallDevToolsProtocolMethod(
                    w!("Input.dispatchMouseEvent"),
                    &HSTRING::from(payload.to_string()),
                    &done,
                )
                .unwrap();
        }
    }
}

fn run_fixture(a: &App, steps: &str) {
    panel_js(
        a,
        "window.chrome.webview.addEventListener('message',({data})=>window.lastResult=data,{once:true})",
    );
    let js = format!(
        "window.chrome.webview.postMessage({{cmd:'scriptRun',recipe:{{id:'test',name:'test',origin:'https://norr-login.test',steps:{steps}}}}})"
    );
    panel_js(a, &js);
}

// Render the native toolbar to an offscreen bitmap for layout checks.
fn render_toolbar(a: &App, filename: &str) {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let mut r = a.client();
        r.bottom = a.px(a.top());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: 40,
                biWidth: r.right,
                biHeight: r.bottom,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let bitmap =
            CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0).unwrap();
        let old = SelectObject(dc, bitmap.into());
        a.paint_interface(a.painter.get().unwrap(), dc);
        let (x, y, _, _) = a.address_rect();
        let _ = SetViewportOrgEx(dc, a.px(x), a.px(y), None);
        SendMessageW(
            a.edit,
            WM_PRINTCLIENT,
            Some(WPARAM(dc.0 as usize)),
            Some(LPARAM(PRF_CLIENT as isize)),
        );
        let _ = GdiFlush();
        let len = (r.right * r.bottom * 4) as u32;
        let mut bmp = b"BM".to_vec();
        for value in [
            54 + len,
            0,
            54,
            40,
            r.right as u32,
            r.bottom as u32,
            0x200001,
            0,
            len,
            0,
            0,
            0,
            0,
        ] {
            bmp.extend(value.to_le_bytes());
        }
        bmp.extend_from_slice(std::slice::from_raw_parts(
            pixels.cast::<u8>(),
            len as usize,
        ));
        std::fs::write(profile().join(filename), bmp).unwrap();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
    }
}

fn panel_js(a: &App, js: &str) {
    check_js(&a.panel.web().unwrap(), js);
}

fn check_js(web: &ICoreWebView2, js: &str) {
    let cb = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(|hr, text| {
        if hr.is_err() || text != "true" {
            PANEL_TEST_ERROR.with(|slot| slot.replace(Some(text)));
        }
        Ok(())
    }));
    let script = format!(
        "(()=>{{try{{{js};return true}}catch(e){{return e.message+' '+document.body.innerText.slice(0,200)}}}})()"
    );
    unsafe {
        web.ExecuteScript(&HSTRING::from(script), &cb).unwrap();
    }
}

fn preview(web: &ICoreWebView2, filename: &'static str) {
    unsafe {
        let stream = CreateStreamOnHGlobal(Default::default(), true).unwrap();
        let reader = stream.clone();
        let done = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            result?;
            reader.Seek(0, STREAM_SEEK_SET, None)?;
            let mut data = vec![0u8; 8 * 1024 * 1024];
            let mut n = 0;
            reader
                .Read(data.as_mut_ptr().cast(), data.len() as u32, Some(&mut n))
                .ok()?;
            std::fs::write(profile().join(filename), &data[..n as usize])?;
            Ok(())
        }));
        web.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &done,
        )
        .unwrap();
    }
}

#[test]
#[ignore = "Kör Norr utanför skärmen med en tillfällig profil. Kräver Windows och WebView2."]
fn browser_smoke() {
    std::fs::create_dir(profile()).unwrap();
    shell::run(false, None, None, None).unwrap();
    assert!(profile().join("start.png").is_file());
    assert!(profile().join("site-toolbar.bmp").is_file());
    let saved = Settings::load(&profile());
    assert_eq!(saved.blocked, 4);
    assert_eq!(saved.bookmarks[0].folder, "Mina sidor");
    assert_eq!(vault::list(&profile()).unwrap().len(), 1);
    assert_eq!(
        scripts::load(&profile()).unwrap()[0].steps[0].selector,
        "h1"
    );
    assert_eq!(saved.exceptions.len(), 0);
    assert_eq!(saved.bookmarks.len(), 1);
    assert_eq!(
        crate::favicon::Cache::load(&profile(), &saved.bookmarks)
            .entries()
            .len(),
        1
    );
    assert!(!saved.auto_accept_cookies);
}
