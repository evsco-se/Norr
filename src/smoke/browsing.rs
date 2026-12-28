//! Offscreen test of real WebView2 profiles, navigation and the local panels.
use super::*;

thread_local! {
    pub(super) static ENABLED: Cell<bool> = const { Cell::new(false) };
}

pub(super) const PAGE: &str = r#"<!doctype html><meta charset=utf-8>
<title>Storage check</title>
<script>
const mode = location.pathname === "/ordinary" ? "normal" : "private";
const before = [document.cookie, localStorage.getItem("profile")].join("/");
document.cookie = "profile=" + mode + "; Path=/";
localStorage.setItem("profile", mode);
document.title = mode + ":" + before;
</script>"#;

// An ordinary origin redirects the tab to a listed host.
fn redirect(target: String) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/start", server.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&client).read_line(&mut line).unwrap();
        write!(client, "HTTP/1.1 302 Found\r\nLocation: {target}\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    url
}

pub(super) fn step(a: &App, scenario: &Scenario) -> bool {
    let tab = a.current().unwrap();
    let title = tab.title.borrow().clone();
    let site = &scenario.server;
    let visits = || {
        // Visits are batched on a five-second timer. Exercise that same write
        // path and wait for it before reopening the encrypted SQLite rows.
        a.history.borrow_mut().flush_later(&a.profile);
        disk::finish();
        history::History::load(&a.profile)
    };
    let js = |code: &str| unsafe {
        tab.engine()
            .ExecuteScript(&HSTRING::from(code), None)
            .unwrap();
    };
    match scenario.stage {
        0 => {
            assert!(visits().entries().is_empty());
            a.navigate(format!("{site}ordinary"));
        }
        1 if title == "normal:/" => {
            assert_eq!(visits().entries()[0].url, format!("{site}ordinary"));
            a.act(Action::AddPrivate);
        }
        2 if title == "Ny inkognitoflik" => {
            assert!(tab.private);
            preview(tab.engine(), "private.png");
            render_toolbar(a, "private-toolbar.bmp");
        }
        3 if profile().join("private.png").exists() => a.navigate(format!("{site}private")),
        4 if title.starts_with("private:") => {
            assert_eq!(
                title, "private:/",
                "ordinary cookies or local storage leaked"
            );
            assert_eq!(visits().entries().len(), 1);
            a.middle_click(Action::Reload, TabFocus::Foreground);
        }
        5 if a.active.get() == 2 => {
            assert!(tab.private);
            assert_eq!(title, "private:profile=private/private");
            a.close_tab(2);
            a.close_tab(1);
            assert!(a.closed.borrow().is_empty());
            assert_eq!(visits().entries().len(), 1);
            a.act(Action::Refresh);
        }
        6 if title == "normal:profile=normal/normal" => a.show_panel(Action::Menu),
        7 if a.panel.visible() => {
            preview(&a.panel.web().unwrap(), "menu.png");
            panel_js(
                a,
                "setTimeout(()=>document.querySelector('[data-screen=privacy]').click(),100)",
            );
        }
        8 => {
            panel_js(
                a,
                "if (!root.matches('.privacy') || root.querySelector('input') || !root.innerText.includes('Windows Hello')) throw Error('List not locked')",
            );
            preview(&a.panel.web().unwrap(), "locked.png");
        }
        9 => {
            a.exercise_domain_lock("127.0.0.2");
            assert!(visits().entries().is_empty());
            a.hide_panel();
            a.navigate(format!("{site}auto"));
        }
        10 if tab.private => {
            assert_eq!(title, "private:/", "last private session was retained");
            assert_eq!(
                a.tabs.borrow()[0].url.borrow().as_str(),
                format!("{site}ordinary")
            );
            assert!(visits().entries().is_empty());
            a.close_tab(1);
            assert!(a.closed.borrow().is_empty());
            a.act(Action::Home);
        }
        11 if *tab.url.borrow() == HOME => js(&format!("location.assign('{site}auto')")),
        12 if tab.private => {
            assert_eq!(title, "private:/");
            assert_eq!(
                scenario
                    .requests
                    .try_iter()
                    .filter(|p| p == "/auto")
                    .count(),
                2
            );
            a.close_tab(1);
            a.navigate(redirect(format!("{site}redirected")));
        }
        13 if tab.private => {
            assert_eq!(title, "private:/");
            assert_eq!(
                scenario
                    .requests
                    .try_iter()
                    .filter(|p| p == "/redirected")
                    .count(),
                1
            );
            assert!(visits().entries().is_empty());
            a.close_tab(1);
            assert!(a.closed.borrow().is_empty());
            assert_eq!(*a.current().unwrap().url.borrow(), HOME);
            a.navigate(LOGIN.into());
        }
        14 if title == "Login fixture" => {
            a.navigate(CONTROLS_URL.into());
        }
        15 if *tab.url.borrow() == CONTROLS_URL => {
            assert_eq!(visits().entries().len(), 2);
            js("history.pushState(null, '', '/controls/panel')");
        }
        16 if tab.url.borrow().ends_with("/controls/panel") => {
            assert_eq!(visits().entries().len(), 3);
            a.act(Action::History);
        }
        17 if *tab.url.borrow() == navigation::page_url("historik") => {
            preview(tab.engine(), "history.png");
        }
        18 => {
            check_js(
                tab.engine(),
                r#"
                if (!root.matches('.history') || root.querySelectorAll('.entry').length !== 3) throw Error('Missing history');
                const search = root.querySelector('input');
                search.value = 'login fixture';
                search.dispatchEvent(new Event('input'));
                if (root.querySelectorAll('.entry').length !== 1) throw Error('History search');
                root.querySelector('.entry .remove').click();
            "#,
            );
        }
        19 if visits().entries().len() == 2 => {
            assert_eq!(visits().entries()[0].url, format!("{CONTROLS_URL}/panel"));
            check_js(
                tab.engine(),
                "bar.querySelector('.btn').click(); root.querySelector('.danger').click()",
            );
        }
        20 if visits().entries().is_empty() => {
            assert!(a.closed.borrow().is_empty());
            check_js(
                tab.engine(),
                "if (!root.querySelector('.empty') || !document.querySelector('#status').hidden) throw Error('Clear failed')",
            );
        }
        // A new tab can start loading while its document scripts register.
        // An immediate redirect still needs the filter before the first script.
        21 => a.open_mode(redirect(VIDEO_URL.to_owned()), TabFocus::Foreground, true),
        22 if title == "Video pass 1" => {
            assert!(tab.private && tab.video_filter_available());
            assert_eq!(*tab.url.borrow(), VIDEO_URL);
            assert!(visits().entries().is_empty());
            a.act(Action::Page("installningar#om"));
        }
        23 if title == "Inställningar" => {
            check_js(
                tab.engine(),
                r##"document.querySelector('a[href="/om#licenser"]').click()"##,
            );
        }
        24 if title == "Om Norr" => {
            assert!(!tab.private);
            assert_eq!(navigation::page_name(&tab.url.borrow()), Some("om"));
            preview(tab.engine(), "about.png");
        }
        25 if profile().join("about.png").is_file() => check_js(
            tab.engine(),
            r#"
            const docs = root.querySelectorAll('details pre');
            if (docs.length !== 4 || !docs[0].textContent.includes('All rights reserved')
                || !docs[1].textContent.includes('Attribution-ShareAlike')
                || !docs[2].textContent.includes('Mozilla Public License')
                || !docs[3].textContent.includes('WebView2LoaderStatic')) throw Error('License text missing');
            root.querySelector('details:last-child summary').click();
            const search = root.querySelector('input[type=search]');
            search.value = 'WebView2LoaderStatic';
            search.dispatchEvent(new Event('input'));
            if (!docs[3].innerText.includes('Microsoft Corporation') || docs[3].innerText.includes('EasyPrivacy'))
                throw Error('Notice search failed');
            "#,
        ),
        26 => a.act(Action::Quit),
        _ => return false,
    }
    true
}

#[test]
#[ignore = "Kräver Windows och WebView2. Körs utan att visa en Windows Hello-dialog."]
fn browsing_smoke() {
    ENABLED.set(true);
    std::fs::create_dir(profile()).unwrap();
    shell::run(false, None, None, None).unwrap();
    assert!(privacy::Domains::load(&profile()).matches("http://127.0.0.2/"));
    assert!(history::History::load(&profile()).entries().is_empty());
}
