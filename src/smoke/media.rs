//! A separate integration test because WebView2 shows a real PiP window.
use super::*;

thread_local! {
    pub(super) static ENABLED: Cell<bool> = const { Cell::new(false) };
}

pub(super) const URL: &str = "https://norr-login.test/media";
pub(super) const YOUTUBE: &str = "https://www.youtube.com/watch?v=abcDEF_9-12";
pub(super) const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>Media</title>
<div id="player"></div>
<script>
const v = document.createElement('video');
document.querySelector('#player').attachShadow({mode:'open'}).append(v);
v.muted = v.disablePictureInPicture = true;
v.onenterpictureinpicture = () => document.title = 'Floating';
v.onleavepictureinpicture = () => setTimeout(() => {
    document.title = v.disablePictureInPicture ? 'Restored' : 'Video error: lost hint';
}, 0);
const canvas = document.createElement('canvas'), ctx = canvas.getContext('2d');
setInterval(() => { ctx.fillStyle = '#5252bb'; ctx.fillRect(0,0,300,150); }, 80);
v.srcObject = canvas.captureStream(10);
v.play().then(() => document.title = 'Playing');
addEventListener('message', e => { if (e.source === document.querySelector('iframe')?.contentWindow) document.title = e.data; });
</script>"#;

// Keep the real PiP implementation. Only the device chooser is a test double.
pub(super) const EMBEDDED: &str = r#"<!doctype html><video muted></video><script>
const v = document.querySelector('video');
const canvas = document.createElement('canvas'), ctx = canvas.getContext('2d');
setInterval(() => { ctx.fillStyle = '#286d47'; ctx.fillRect(0,0,300,150); }, 80);
const report = msg => parent.postMessage(msg, '*');
document.addEventListener('toggle', event => {
    if (event.newState === 'open') report(event.target.textContent);
}, true);
v.srcObject = canvas.captureStream(10);
v.play().then(() => report('Embedded'));
addEventListener('message', event => {
    if (event.source === parent && event.data === 'pause-for-sleep') {
        v.pause();
        report('Embedded paused');
    }
});
v.onenterpictureinpicture = () => report('Frame floating');
v.onleavepictureinpicture = () => report('Frame restored');
Object.defineProperty(v, 'remote', {value: {
    state: 'disconnected',
    prompt() { report('Video picker'); return Promise.reject(new DOMException('Cancel', 'NotAllowedError')); }
}});
</script>"#;

pub(super) fn step(a: &App, stage: usize, server: &str) -> bool {
    let t = a.current().unwrap();
    let title = t.title.borrow().clone();
    let js = |code: &str| unsafe {
        t.engine()
            .ExecuteScript(&HSTRING::from(code), None)
            .unwrap();
    };
    match stage {
        0 => a.navigate(URL.into()),
        1 if title == "Playing" => a.show_panel(Action::Menu),
        2 if a.panel.visible() => {
            preview(&a.panel.web().unwrap(), "menu.png");
            panel_js(
                a,
                "setTimeout(()=>document.querySelector('.media button').click(),120)",
            );
        }
        3 if title == "Floating" => {
            a.act(Action::Add);
            t.simulate_idle();
            a.tick();
        }
        4 => {
            assert!(!a.tabs.borrow()[0].sleeping.get());
            a.tabs.borrow()[0].assert_memory_target(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
            a.close_tab(1);
            a.act(Action::PictureInPicture);
        }
        5 if title == "Restored" => js(&format!(
            "v.pause(); const f=document.createElement('iframe'); f.allow='picture-in-picture'; f.style='position:fixed;left:0;top:170px;width:200px;height:160px;border:0'; f.src='{server}embedded'; document.body.append(f)"
        )),
        6 if title == "Embedded" => a.act(Action::PictureInPicture),
        7 if title == "Öppna bild-i-bild" => {
            click_fixture(&t, "left");
            return false;
        }
        7 if title == "Frame floating" => a.act(Action::PictureInPicture),
        8 if title == "Frame restored" => a.show_panel(Action::Menu),
        9 if a.panel.visible() => {
            panel_js(a, "document.querySelector('[data-screen=cast]').click()")
        }
        10 => {
            panel_js(
                a,
                "setTimeout(()=>document.querySelector('[data-action=castVideo]').click(),120)",
            );
        }
        11 if title == "Casta video" => {
            click_fixture(&t, "left");
            return false;
        }
        11 if title == "Video picker" => a.act(Action::ViewSource),
        12 if a.active.get() == 1 => {
            assert_eq!(t.url.borrow().as_str(), format!("view-source:{URL}"));
            assert!(t.actual_url().is_none());
            assert!(title.starts_with("Källkod"), "{title}");
            preview(t.engine(), "source.png");
            let done =
                webview2_com::ExecuteScriptCompletedHandler::create(Box::new(|hr, value| {
                    if hr.is_err() || value != "true" {
                        unexpected_notice("Missing source or active page scripts");
                    }
                    Ok(())
                }));
            unsafe {
                t.engine().ExecuteScript(w!("!!document.querySelector('td.line-number') && document.body.innerText.includes('<script>') && typeof v === 'undefined'"), &done).unwrap();
            }
        }
        13 if profile().join("source.png").is_file() => {
            let first = a.tabs.borrow()[0].clone();
            first.simulate_idle();
            a.tick();
            // A muted, embedded video is still playing after the picker.
            // Pause it explicitly before expecting the tab to suspend.
            assert!(!first.ready_for_sleep(Duration::ZERO));
            unsafe {
                first.engine().ExecuteScript(
                    w!("document.querySelector('iframe').contentWindow.postMessage('pause-for-sleep', '*')"),
                    None,
                ).unwrap();
            }
        }
        14 if a.tabs.borrow()[0].sleeping.get() => {
            a.act(Action::Refresh);
        }
        14 => {
            let first = a.tabs.borrow()[0].clone();
            if *first.title.borrow() == "Embedded paused" && first.ready_for_sleep(Duration::ZERO) {
                a.tick();
            }
            return false;
        }
        15 => {
            assert!(t.is_source());
            a.navigate(HOME.into());
        }
        16 if t.actual_url().as_deref() == Some(HOME) => a.act(Action::Back),
        17 if t.is_source() => {
            assert_eq!(t.url.borrow().as_str(), format!("view-source:{URL}"));
            a.close_tab(1);
            assert_eq!(*a.current().unwrap().title.borrow(), "Embedded paused");
            a.navigate(YOUTUBE.into());
        }
        18 if title == "Playing" => {
            js("v.onpause = () => document.title = 'Local paused'");
            a.show_panel(Action::Menu);
        }
        19 if a.panel.visible() => {
            panel_js(a, "document.querySelector('[data-screen=cast]').click()");
        }
        20 => {
            preview(&a.panel.web().unwrap(), "cast.png");
            panel_js(
                a,
                r#"
                if (!root.innerText.includes('YouTube') || !root.innerText.includes('Test-TV'))
                    throw Error('Missing Chromecast list on watch page');
                const device=document.querySelector('[data-device="0"]');
                setTimeout(()=>device.click(),120);
            "#,
            );
        }
        21 if title == "Local paused" => {
            panel_js(
                a,
                "if (!root.innerText.includes('Spelar upp')) throw Error('Missing playback'); document.querySelector('.cast-list .btn').click()",
            );
        }
        22 => {
            panel_js(
                a,
                "if (!root.innerText.includes('Pausad')) throw Error('Did not pause'); document.querySelector('.cast-list .danger').click()",
            );
        }
        23 => {
            panel_js(
                a,
                "if (!document.querySelector('[data-device]')) throw Error('Did not stop')",
            );
        }
        24 => {
            a.act(Action::Quit);
        }
        _ => return false,
    }
    true
}

#[test]
#[ignore = "Visar kort ett lokalt bild-i-bild-fönster. Kräver Windows och WebView2."]
fn media_smoke() {
    ENABLED.set(true);
    std::fs::create_dir(profile()).unwrap();
    shell::run(false, None, None, None).unwrap();
    assert!(profile().join("source.png").is_file());
    assert!(profile().join("cast.png").is_file());
}
