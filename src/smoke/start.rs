//! Edit both start surfaces in an isolated, offscreen WebView2 profile.
use super::*;

thread_local! {
    pub(super) static ENABLED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn step(a: &App, scenario: &Scenario) -> bool {
    let tab = a.current().unwrap();
    let js = |code: &str| check_js(tab.engine(), code);
    let site = &scenario.server;
    match scenario.stage {
        0 => js(&format!(
            r#"
            const byId = id => document.getElementById(id);
            byId('customize').click();
            if (!byId('editor').open) throw Error('Editor did not open');
            document.querySelector('button[data-theme=aurora]').click();
            byId('show-logo').click();
            byId('add-link').click();
            byId('link-title').value = 'Testlänk';
            byId('link-url').value = '{site}';
            for (const id of ['link-title', 'link-url'])
                byId(id).dispatchEvent(new Event('input', {{bubbles:true}}));
            byId('apply-link').click();
            "#
        )),
        1 => preview(tab.engine(), "start-editor.png"),
        2 if profile().join("start-editor.png").is_file() => {
            js("document.getElementById('save-start').click()");
        }
        3 if a.settings.borrow().start_page.background == "aurora" => {
            let saved = Settings::load(&a.profile).start_page;
            assert_eq!(saved.background, "aurora");
            assert!(!saved.show_logo);
            assert!(
                saved
                    .shortcuts
                    .unwrap()
                    .iter()
                    .any(|link| link.url == *site)
            );
            a.act(Action::Add);
        }
        4 => {
            assert!(!tab.private);
            assert_eq!(tab.actual_url().as_deref(), Some(HOME));
            js(&format!(
                r#"
                if (![...document.querySelectorAll('nav a')].some(a =>
                    a.href === '{site}' && a.innerText.includes('Testlänk') && a.getClientRects().length))
                    throw Error('Missing saved shortcut');
                if (document.querySelector('main h1')?.getClientRects().length)
                    throw Error('Logo still visible');
                "#
            ));
            preview(tab.engine(), "start-custom.png");
        }
        5 if profile().join("start-custom.png").is_file() => a.act(Action::AddPrivate),
        6 => {
            assert!(tab.private);
            js(r#"
                if (document.body.textContent.includes('Testlänk') ||
                    document.getElementById('customize')?.getClientRects().length)
                    throw Error('Normal customization exposed in private tab');
            "#);
        }
        7 => a.act(Action::Page("installningar")),
        8 if tab.own_page() => js(r#"
            const mode = document.querySelector('select[aria-label="När Norr startar"]');
            mode.selectedIndex = 3;
            mode.dispatchEvent(new Event('change', {bubbles:true}));
        "#),
        9 if a.settings.borrow().startup == "pages" => js(&format!(
            r#"
            const list = document.querySelector('.startup-pages');
            const url = list.querySelector('input[aria-label="Ny webbadress"]');
            url.value = '{site}';
            url.dispatchEvent(new Event('input', {{bubbles:true}}));
            [...list.querySelectorAll('button')].find(b => b.textContent.trim() === 'Lägg till').click();
            "#
        )),
        10 if !a.settings.borrow().startup_pages.is_empty() => {
            let saved = Settings::load(&a.profile);
            assert_eq!(saved.startup, "pages");
            assert_eq!(saved.startup_pages, [site.as_str()]);
            assert_eq!(saved.start_page.background, "aurora");
            preview(tab.engine(), "startup-settings.png");
        }
        11 if profile().join("startup-settings.png").is_file() => {
            // Exercise a live language/theme change with a customized page open.
            js(r#"
                for (const [key, value] of [['language','en'], ['ui_theme','light']]) {
                    const input = document.querySelector('select[data-key="'+key+'"]');
                    input.value = value;
                    input.dispatchEvent(new Event('change'));
                }
            "#);
        }
        12 if i18n::light() && i18n::language() == 1 => {
            js(r#"
                if (document.querySelector('[data-key=startup]').value !== 'pages' ||
                    !document.querySelector('.startup-pages').innerText.includes('Use open tabs'))
                    throw Error('Startup settings not translated');
            "#);
            preview(tab.engine(), "startup-settings-en.png");
        }
        13 if profile().join("startup-settings-en.png").is_file() => a.select(0),
        14 => js(r#"
            document.getElementById('customize').click();
            if (document.getElementById('save-start').textContent !== 'Save')
                throw Error('Editor not translated');
            document.getElementById('reset-start').click();
            if (document.querySelectorAll('nav a').length !== 5) throw Error('Reset');
            document.querySelector('button[data-theme="moon"]').click();
        "#),
        15 => preview(tab.engine(), "editor-light.png"),
        16 if profile().join("editor-light.png").is_file() => js(r#"
            const picker = document.getElementById('color');
            picker.value = '#ffcc66';
            picker.dispatchEvent(new Event('input'));
            if (getComputedStyle(document.body).backgroundColor !== 'rgb(255, 204, 102)')
                throw Error('Custom color overridden');
            document.getElementById('cancel-start').click();
        "#),
        17 => {
            js(r#"
                if (document.body.dataset.sky !== 'aurora' || document.querySelectorAll('nav a').length !== 6)
                    throw Error('Cancel did not restore saved settings');
            "#);
            a.open_mode(format!("{site}ordinary"), TabFocus::Background, false);
            a.open_mode(format!("{site}private"), TabFocus::Background, true);
            a.open_page("installningar");
        }
        18 if tab.own_page() => js(r#"
            document.querySelector('.startup-tabs button').click();
            document.querySelector('#status button').click();
        "#),
        19 if a.settings.borrow().startup_pages == [format!("{site}ordinary")] => {
            assert_eq!(
                Settings::load(&a.profile).startup_pages,
                [format!("{site}ordinary")]
            );
            a.act(Action::Quit);
        }
        _ => return false,
    }
    true
}

#[test]
#[ignore = "Kräver Windows och WebView2. Körs utanför skärmen med en tillfällig profil."]
fn start_smoke() {
    ENABLED.set(true);
    std::fs::create_dir(profile()).unwrap();
    shell::run(false, None, None, None).unwrap();
    assert!(profile().join("startup-settings.png").is_file());
}
