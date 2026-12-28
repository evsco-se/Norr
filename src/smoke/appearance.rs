//! Exercise the real settings controls and the reusable start-page document.
use super::*;

thread_local! {pub(super) static ENABLED: Cell<bool> = const { Cell::new(false) };}
pub(super) fn step(a: &App, stage: usize) -> bool {
    let tab = a.current().unwrap();
    let choose = |key: &str, value: &str| {
        check_js(
            tab.engine(),
            &format!(
                r#"const field=document.querySelector('select[data-key="{key}"]');
        if(!field) throw Error('missing {key}');
        field.value='{value}';field.dispatchEvent(new Event('change',{{bubbles:true}}));"#
            ),
        )
    };
    let verify = |lang: &str, theme: &str, title: &str| {
        assert_eq!(i18n::LANGUAGES[i18n::language()], lang);
        assert_eq!(i18n::light(), theme == "light");
        assert_eq!(*tab.title.borrow(), title);
        let saved = Settings::load(&profile());
        assert_eq!(saved.language, lang);
        assert_eq!(saved.ui_theme, theme);
        assert_eq!(saved.color_scheme, "auto");
        check_js(
            tab.engine(),
            &format!(
                r#"
            if(document.documentElement.lang!=='{lang}'||document.documentElement.dataset.theme!=='{theme}'||
               document.title!=='{title}'||document.querySelector('#heading').textContent!=='{title}'||
               document.querySelector('[data-key="ui_theme"]').value!=='{theme}'||
               document.querySelector('[data-key="language"]').value!=='{lang}') throw Error('appearance mismatch');
            if(getComputedStyle(document.documentElement).colorScheme!=='{theme}') throw Error('scheme');
        "#
            ),
        );
    };
    match stage {
        0 => {
            check_js(
                tab.engine(),
                "document.querySelector('input').value='Keep this draft'",
            );
            a.open(navigation::page_url("installningar"));
        }
        1 if *tab.title.borrow() == "Inställningar" => choose("ui_theme", "light"),
        2 => {
            verify("sv", "light", "Inställningar");
            choose("language", "en");
        }
        3 => {
            verify("en", "light", "Settings");
            check_js(
                tab.engine(),
                "document.getElementById('utseende').scrollIntoView()",
            );
        }
        4 => {
            preview(tab.engine(), "settings-light.png");
            render_toolbar(a, "toolbar-light.bmp");
        }
        5 => choose("language", "de"),
        6 => {
            verify("de", "light", "Einstellungen");
            choose("language", "es");
        }
        7 => {
            verify("es", "light", "Configuración");
            choose("language", "fr");
        }
        8 => {
            verify("fr", "light", "Paramètres");
            choose("ui_theme", "dark");
        }
        9 => {
            verify("fr", "dark", "Paramètres");
            choose("ui_theme", "light");
        }
        10 => {
            verify("fr", "light", "Paramètres");
            choose("language", "en");
        }
        11 => {
            verify("en", "light", "Settings");
            a.select(0);
        }
        12 => {
            assert_eq!(*tab.title.borrow(), "New tab");
            check_js(
                tab.engine(),
                r#"const field=document.querySelector('input');
                if(field.value!=='Keep this draft'||!field.placeholder.startsWith('Search')||
                   document.documentElement.dataset.theme!=='light') throw Error('new tab');
                field.value='';"#,
            );
        }
        13 => {
            preview(tab.engine(), "home-light.png");
            render_toolbar(a, "home-toolbar.bmp");
        }
        14 => a.open_mode(HOME.into(), TabFocus::Foreground, true),
        15 if tab.private => {
            assert_eq!(*tab.title.borrow(), "New incognito tab");
            check_js(
                tab.engine(),
                "if(!document.querySelector('.private-note').textContent.includes('browsing in incognito'))throw Error('private note')",
            );
        }
        16 => {
            render_toolbar(a, "private-toolbar.bmp");
            preview(tab.engine(), "private-light.png");
        }
        17 if profile().join("private-light.png").is_file() => a.show_panel(Action::Menu),
        18 if a.panel.visible() => {
            panel_js(
                a,
                r#"if(document.documentElement.lang!=='en' ||
                document.documentElement.dataset.theme!=='light' ||
                !document.querySelector('[data-screen="vault"]').textContent.includes('Passwords'))
                throw Error('panel language or theme')"#,
            );
            preview(&a.panel.web().unwrap(), "menu-light.png");
        }
        19 if profile().join("menu-light.png").is_file() => {
            a.hide_panel();
            a.act(Action::Page("om"));
        }
        20 if *tab.title.borrow() == "About Norr" => {
            check_js(
                tab.engine(),
                r#"if(document.documentElement.dataset.theme !== 'light' ||
                    document.getElementById('licenser').textContent !== 'Licenses' ||
                    !root.innerText.includes('All rights reserved')) throw Error('About translation');
                    root.querySelector('summary').click();"#,
            );
        }
        21 => preview(tab.engine(), "about-light.png"),
        22 if profile().join("about-light.png").is_file() => a.act(Action::Quit),
        _ => return false,
    }
    true
}

#[test]
#[ignore = "Runs the real Norr settings and WebView2 in a temporary profile."]
fn appearance_smoke() {
    ENABLED.set(true);
    std::fs::create_dir(profile()).unwrap();
    shell::run(false, None, None, None).unwrap();
    for file in [
        "settings-light.png",
        "home-light.png",
        "private-light.png",
        "toolbar-light.bmp",
        "menu-light.png",
        "about-light.png",
    ] {
        assert!(profile().join(file).is_file());
    }
    let settings = Settings::load(&profile());
    assert_eq!(settings.language, "en");
    assert_eq!(settings.ui_theme, "light");
}
