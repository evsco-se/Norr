//! Exercise the real sandboxed editor and the WinHTTP reply path locally.
use super::*;
use std::{
    io::Read,
    net::TcpStream,
    sync::atomic::{AtomicUsize, Ordering},
};

const START: &str = "Hur hittar jag alla underrubriker på sidan?";
const FOLLOW_UP: &str = "Visa antalet i en flyttbar ruta.";
const FIRST_REPLY: &str =
    "Använd `page.all(\"h2\")` för att hitta synliga underrubriker. Du får tillbaka en lista.";
const SECOND_REPLY: &str = r#"**Antal underrubriker**

Läs rubrikerna och visa antalet i en ruta som du kan flytta.

```javascript
const rubriker = await page.all("h2");
await gui.show({
  title: "Underrubriker",
  text: "Antal på sidan: " + rubriker.length
});
```

Byt ut `h2` mot `h3` om du vill räkna nästa rubriknivå."#;

enum ModelTest {
    Worker,
    Chat,
    Assistant,
}

fn reply(socket: &mut TcpStream, data: serde_json::Value) {
    let json = data.to_string();
    write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len()).unwrap();
}

fn model_request(server: &TcpListener) -> (TcpStream, String, Option<serde_json::Value>) {
    let (socket, _) = server.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut length = 0;
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            break;
        }
        assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
        if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = size.trim().parse::<usize>().unwrap();
        }
    }
    assert!(length <= 512 * 1024);
    let body = (length != 0).then(|| {
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    });
    (reader.into_inner(), first, body)
}

fn local_model(test: ModelTest) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        server.local_addr().unwrap()
    );
    std::thread::spawn(move || {
        let turns = match test {
            ModelTest::Worker | ModelTest::Assistant => 1,
            ModelTest::Chat => 2,
        };
        let mut history = Vec::new();
        // The first request discovers the models. Both the script and the
        // conversation must then use the selected second entry.
        for turn in 0..=turns {
            let (mut socket, first, body) = model_request(&server);
            if turn == 0 {
                assert!(first.starts_with("GET /v1/models "));
                assert!(body.is_none());
                reply(
                    &mut socket,
                    serde_json::json!({
                        "data": [{"id":"norr-small"}, {"id":"norr-test"}]
                    }),
                );
                continue;
            }
            assert!(first.starts_with("POST /v1/chat/completions "));
            let request = body.unwrap();
            assert_eq!(request["model"], "norr-test");
            let messages = request["messages"].as_array().unwrap();
            let text = match test {
                ModelTest::Assistant => {
                    assert_eq!(messages.len(), 2);
                    assert!(
                        messages[0]["content"]
                            .as_str()
                            .unwrap()
                            .contains("Stegskript från numrerade mål")
                    );
                    let question = messages[1]["content"].as_str().unwrap();
                    assert!(question.contains("Din ort") && question.contains("Visa fler"));
                    for private in ["Hemlig testtext", "Hej Ada!", "Ta bort", "private-button"] {
                        assert!(!question.contains(private));
                    }
                    r#"{"name":"Markera ort","steps":[{"target":1,"kind":"highlight"}]}"#
                }
                ModelTest::Worker => {
                    assert_eq!(messages.len(), 1);
                    assert_eq!(messages[0]["role"], "user");
                    assert_eq!(messages[0]["content"], "Hälsa på Ada");
                    "Hej Ada!"
                }
                ModelTest::Chat if turn == 1 => {
                    assert_eq!(messages.len(), 2);
                    assert_eq!(messages[0]["role"], "system");
                    assert!(!messages[0]["content"].as_str().unwrap().trim().is_empty());
                    assert_eq!(messages[1]["role"], "user");
                    assert_eq!(messages[1]["content"], START);
                    history.clone_from(messages);
                    FIRST_REPLY
                }
                ModelTest::Chat => {
                    assert_eq!(messages.len(), 4);
                    assert_eq!(&messages[..2], &history);
                    assert_eq!(messages[2]["role"], "assistant");
                    assert_eq!(messages[2]["content"], FIRST_REPLY);
                    assert_eq!(messages[3]["role"], "user");
                    assert_eq!(messages[3]["content"], FOLLOW_UP);
                    SECOND_REPLY
                }
            };
            reply(
                &mut socket,
                serde_json::json!({
                    "choices":[{"message":{"role":"assistant","content":text}}]
                }),
            );
        }
    });
    endpoint
}

// Never approve a download unless the fresh loopback server saw the first
// scan. A real Ollama or LM Studio instance on the machine must not be used.
static INSTALL_REQUESTS: AtomicUsize = AtomicUsize::new(0);
const OLLAMA_MODEL: &str = "qwen2.5-coder:1.5b";
const LM_MODEL: &str = "qwen/qwen3-0.6b";

fn mock_installer(lm: bool) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        server.local_addr().unwrap()
    );
    INSTALL_REQUESTS.store(0, Ordering::SeqCst);
    std::thread::spawn(move || {
        let last = if lm { 3 } else { 2 };
        for turn in 0..=last {
            let (mut socket, first, body) = model_request(&server);
            INSTALL_REQUESTS.fetch_add(1, Ordering::SeqCst);
            if lm {
                let data = match turn {
                    1 => {
                        assert!(first.starts_with("POST /api/v1/models/download "));
                        assert_eq!(body.unwrap(), serde_json::json!({"model": LM_MODEL}));
                        serde_json::json!({
                            "job_id":"job_01", "status":"downloading",
                            "downloaded_bytes":2048, "total_size_bytes":4096
                        })
                    }
                    2 => {
                        assert!(first.starts_with("GET /api/v1/models/download/status/job_01 "));
                        assert!(body.is_none());
                        serde_json::json!({"job_id":"job_01", "status":"completed"})
                    }
                    _ => {
                        assert!(first.starts_with("GET /v1/models "));
                        assert!(body.is_none());
                        if turn == 0 {
                            serde_json::json!({"data":[]})
                        } else {
                            serde_json::json!({"data":[{"id":LM_MODEL}]})
                        }
                    }
                };
                reply(&mut socket, data);
            } else if turn == 1 {
                assert!(first.starts_with("POST /api/pull "));
                let request = body.unwrap();
                assert_eq!(request["model"], OLLAMA_MODEL);
                assert_eq!(request["stream"].as_bool(), Some(true));
                let events = concat!(
                    r#"{"status":"pulling manifest"}"#,
                    "\n",
                    r#"{"status":"pulling aabbcc","digest":"sha256:aabbcc","total":4096,"completed":2048}"#,
                    "\n",
                    r#"{"status":"success"}"#,
                    "\n"
                );
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{events}", events.len()).unwrap();
            } else {
                assert!(first.starts_with("GET /api/tags "));
                assert!(body.is_none());
                let models = if turn == 0 {
                    serde_json::json!([])
                } else {
                    serde_json::json!([{"name":OLLAMA_MODEL, "model":OLLAMA_MODEL, "size":4096}])
                };
                reply(&mut socket, serde_json::json!({"models":models}));
            }
        }
    });
    endpoint
}

// The outer smoke loop advances on a timer. Wait for the browser to finish
// loading settings and handling async replies before interacting with them.
thread_local! {
    static NEXT: Cell<Option<usize>> = const { Cell::new(Some(0)) };
    static RETRIES: Cell<u8> = const { Cell::new(0) };
}

fn wait_for(a: &App, stage: usize, condition: &'static str) {
    NEXT.set(None);
    let callback =
        webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |hr, value| {
            if hr.is_ok() && value == "true" {
                RETRIES.set(0);
                NEXT.set(Some(stage + 1));
            } else if hr.is_ok() && RETRIES.get() < 15 {
                RETRIES.set(RETRIES.get() + 1);
                NEXT.set(Some(stage));
            } else {
                unexpected_notice(&format!("Studio {stage} waiting for {condition}: {value}"));
            }
            Ok(())
        }));
    let js = format!(
        "(() => {{ try {{ return ({condition}) ? true : document.querySelector('.ai-tools')?.innerText.slice(0,400); }} catch (e) {{ return e.message; }} }})()"
    );
    unsafe {
        a.panel
            .web()
            .unwrap()
            .ExecuteScript(&HSTRING::from(js), &callback)
            .unwrap();
    }
}

fn configure_model(a: &App, test: ModelTest) {
    panel_js(
        a,
        &r#"function set(field, value) {
        const input = document.querySelector('[data-ai=' + field + ']');
        input.value = value;
        input.dispatchEvent(new Event('input', {bubbles:true}));
    }
    const provider = document.querySelector('[data-ai=provider]');
    if (!['ollama','lmstudio'].includes(provider.value)) throw Error('Expected local AI');
    const endpoint = document.querySelector('#root').dataset.mockEndpoint = 'LOCAL_MODEL';
    set('endpoint', endpoint);
    set('model', '');
    if (document.querySelector('[data-ai=endpoint]').value !== endpoint) throw Error('Wrong discovery endpoint');
    document.querySelector('[data-ai=models]').click()"#
            .replace("LOCAL_MODEL", &local_model(test)),
    );
}

fn check_saved_chat(a: &App) {
    let saved = scripts::store::load(&a.profile).unwrap();
    let chats = saved.workspace["chats"].as_array().unwrap();
    let thread = chats
        .iter()
        .find(|t| t["title"] == START)
        .expect("Saved chat");
    assert_eq!(thread["id"], saved.workspace["active"]);
    assert_eq!(thread["model"], "norr-test");
    let messages = thread["messages"].as_array().unwrap();
    let expected = [
        ("user", START),
        ("assistant", FIRST_REPLY),
        ("user", FOLLOW_UP),
        ("assistant", SECOND_REPLY),
    ];
    assert_eq!(messages.len(), expected.len());
    for (message, (role, content)) in messages.iter().zip(expected) {
        assert_eq!(message["role"], role);
        assert_eq!(message["content"], content);
    }
}

fn ask(a: &App, question: &str) {
    panel_js(
        a,
        &r#"const endpoint = document.querySelector('#root').dataset.mockEndpoint;
        if (!endpoint || document.querySelector('.chat-model').title !== endpoint + ' · norr-test')
            throw Error('Chat is not using the loopback test server');
        const box = document.querySelector('textarea[data-ai=prompt]');
        box.value = QUESTION;
        box.dispatchEvent(new Event('input', {bubbles:true}));
        const send = document.querySelector('button[data-ai=send]');
        if (send.disabled) throw Error('Chat unavailable');
        send.click()"#
            .replace("QUESTION", &serde_json::to_string(question).unwrap()),
    );
}

pub(super) fn step(a: &App, tick: usize) {
    if tick == 0 {
        NEXT.set(Some(0));
        RETRIES.set(0);
    }
    let Some(stage) = NEXT.get() else { return };
    NEXT.set(Some(stage + 1));
    match stage {
        0 => {
            assert!(a.panel.docked());
            assert!(a.bounds().right < a.client().right);
            panel_js(a, "document.querySelector('[data-new-code]').click()");
        }
        1 => panel_js(
            a,
            r#"document.querySelector('[data-tool=examples]').click();
            const help = document.querySelector('.code-help');
            help.open = true;
            if(help.querySelectorAll('option').length < 15) throw Error('Missing examples');
            help.querySelector('button').click();
            const ed = document.querySelector('#code-editor');
            if(!ed.value.includes('gui.show')) throw Error('Missing snippet');
            const title = document.querySelector('.code-intro input');
            title.value = 'Räkna knappar';
            title.dispatchEvent(new Event('input'));
            ed.value = 'const knappar = await page.all("button");\nfor (const knapp of knappar) {\n  log(knapp.text);\n}\n\nawait gui.show({\n  title: "Knappar på sidan",\n  text: String(knappar.length)\n});';
            ed.dispatchEvent(new Event('input'));
            document.querySelector('[data-code=run]').click()"#,
        ),
        2 => preview(&a.panel.web().unwrap(), "javascript.png"),
        3 => {
            panel_js(
                a,
                r#"if(document.querySelector('#code-status').textContent !== 'Klart' ||
                !document.querySelector('#console').textContent.includes('Visa fler'))
                throw Error(document.querySelector('#code-status').textContent+' '+document.querySelector('#console').textContent);
                document.querySelector('[data-code=save]').click()"#,
            );
        }
        4 => {
            assert!(
                scripts::load(&a.profile)
                    .unwrap()
                    .iter()
                    .any(|r| r.code.as_ref().is_some_and(|s| s.contains("gui.show")))
            );
            panel_js(a, "document.querySelector('.code-intro .icon-btn').click()");
        }
        5 => panel_js(
            a,
            r##"const editor = document.querySelector('#code-editor');
            editor.value = 'if(typeof window !== "undefined" || typeof document !== "undefined" || self.chrome?.webview) throw Error("worker isolation");\nconst data = await file.readJSON();\nconst answer = await ai.ask("Hälsa på " + data.name);\nawait page.wait("#city");\nawait page.fill("#city", answer);\nlog(answer);';
            editor.dispatchEvent(new Event('input'));
            document.querySelector('[data-tool=ai]').click()"##,
        ),
        6 => wait_for(
            a,
            stage,
            "document.querySelector('[data-ai=settings]:enabled')",
        ),
        7 => panel_js(a, "document.querySelector('[data-ai=settings]').click()"),
        8 => configure_model(a, ModelTest::Worker),
        9 | 26 | 77 => wait_for(
            a,
            stage,
            r#"(() => {
                const list = document.querySelector('[data-ai=model-list]:not([hidden]):enabled');
                if (list) {
                    if (!list.querySelector('option[value="norr-small"]')) throw Error('Missing local model');
                    list.value = 'norr-test';
                    list.dispatchEvent(new Event('change', {bubbles:true}));
                    if (document.querySelector('[data-ai=model]').value !== 'norr-test')
                        throw Error('Model picker did not update the name');
                    document.querySelector('[data-ai=apply]').click();
                }
                return document.querySelector('textarea[data-ai=prompt]')?.getClientRects().length;
            })()"#,
        ),
        10 => panel_js(a, "document.querySelector('[data-code=run]').click()"),
        11 => wait_for(a, stage, "document.querySelector('input[type=file]')"),
        12 => panel_js(
            a,
            r#"const file = document.querySelector('input[type=file]');
            if(!file) throw Error(document.querySelector('#console').textContent || 'Missing file picker');
            const transfer = new DataTransfer();
            transfer.items.add(new File(['{"name":"Ada"}'],'test.json',{type:'application/json'}));
            file.files = transfer.files;
            file.dispatchEvent(new Event('change'))"#,
        ),
        13 => wait_for(
            a,
            stage,
            "document.querySelector('[data-ai=approve]:enabled')",
        ),
        14 => panel_js(
            a,
            r#"const endpoint = document.querySelector('#root').dataset.mockEndpoint;
            if (!endpoint || document.querySelector('.chat-review .hint').textContent !== endpoint)
                throw Error('Worker is not using the loopback test server');
            const consent = document.querySelector('[data-ai=approve]');
            if(!consent || !document.querySelector('.ai-tools pre').textContent.includes('Hälsa på Ada')) throw Error('Missing AI confirmation');
            consent.click()"#,
        ),
        15 => wait_for(
            a,
            stage,
            "document.querySelector('#code-status').textContent === 'Klart'",
        ),
        16 => {
            panel_js(
                a,
                r#"if(document.querySelector('#console').textContent.trim()!=='Hej Ada!')
                throw Error('AI reply: '+document.querySelector('#console').textContent+' '+document.querySelector('.ai-tools').innerText);
                const ed = document.querySelector('#code-editor');
                ed.value='while(true) {}'; ed.dispatchEvent(new Event('input'));
                document.querySelector('[data-code=run]').click()"#,
            );
            unsafe {
                a.current().unwrap().engine().ExecuteScript(w!("if(document.querySelector('#city').value === 'Hej Ada!')document.title = 'JavaScript passed'"), None).unwrap();
            }
        }
        17 => {
            assert_eq!(*a.current().unwrap().title.borrow(), "JavaScript passed");
            panel_js(a, "document.querySelector('#bar .stop').click()");
        }
        18 => panel_js(
            a,
            "if(document.querySelector('#code-status').textContent !== 'Avbrutet')throw Error('worker still running')",
        ),
        19 => panel_js(
            a,
            r#"const ed = document.querySelector('#code-editor');
            ed.value='page.hig'; ed.focus(); ed.setSelectionRange(8,8);
            ed.dispatchEvent(new Event('input'));
            ed.dispatchEvent(new KeyboardEvent('keydown',{key:'Tab',cancelable:true,bubbles:true}));
            if (!ed.value.includes('await page.highlight')) throw Error('Autocomplete failed '+ed.value);
            document.querySelector('[data-tool=functions]').click();
            if(document.querySelectorAll('.fn-call').length < 15) throw Error('Missing built-ins');
            document.querySelector('.fn-call').click();
            if(!ed.value.includes('await page.highlight("h1")\nlog(')) throw Error('Broken insertion '+ed.value);
            document.querySelector('.tool-pick').click()"#,
        ),
        20 => {
            assert!(a.panel.running() && a.panel.visible());
            click_fixture(&a.current().unwrap(), "left");
        }
        21 => {
            panel_js(
                a,
                r#"const css = document.querySelector('[aria-label="CSS-väljare"]').value;
                if (!css.includes('7:menu.more')) throw Error('Wrong selector '+css);
                document.querySelector('[data-method=click]').click()"#,
            );
        }
        22 => preview(&a.panel.web().unwrap(), "inspector.png"),
        23 => panel_js(a, "document.querySelector('[data-tool=ai]').click()"),
        24 => panel_js(a, "document.querySelector('[data-ai=settings]').click()"),
        25 => configure_model(a, ModelTest::Chat),
        27 => ask(a, START),
        28 => wait_for(
            a,
            stage,
            "[...document.querySelectorAll('.chat-markdown')].some(el => el.textContent.includes('page.all'))",
        ),
        29 => ask(a, FOLLOW_UP),
        30 => wait_for(
            a,
            stage,
            "document.querySelector('[data-chat=insert]:enabled')",
        ),
        31 => panel_js(
            a,
            r#"const code = document.querySelector('.chat-markdown pre');
            if (!code?.textContent.includes('await gui.show(') || code.textContent.includes('```'))
                throw Error('Missing rendered JavaScript block');
            if (document.querySelector('#code-editor').value.includes('const rubriker ='))
                throw Error('Suggestion inserted before approval');
            if (!document.querySelector('#root').classList.contains('chat-max')) document.querySelector('[data-ai=expand]').click();
            if (!document.querySelector('#root').classList.contains('chat-max')) throw Error('Chat did not expand')"#,
        ),
        32 => preview(&a.panel.web().unwrap(), "ai-chat.png"),
        33 => panel_js(
            a,
            r#"document.querySelector('[data-chat=insert]').click();
            const code = document.querySelector('#code-editor').value;
            if (!code.includes('const rubriker = await page.all("h2");') ||
                !code.includes('await gui.show(') || code.includes('```'))
                throw Error('Broken AI insertion '+code);
            const undo = document.querySelector('#status .btn');
            if (undo?.textContent !== 'Ångra') throw Error('Missing undo');
            undo.click();
            if (document.querySelector('#code-editor').value.includes('const rubriker =')) throw Error('Undo failed');
            if (!document.querySelector('#root').classList.contains('chat-max')) document.querySelector('[data-ai=expand]').click()"#,
        ),
        34 => panel_js(a, "document.querySelector('[data-ai=settings]').click()"),
        // Inspect the provider switch without saving or making any cloud request.
        35 => panel_js(
            a,
            r#"const provider = document.querySelector('[data-ai=provider]');
            const providers = [...provider.options].map(option => option.value);
            for (const id of ['ollama','lmstudio','openai','gemini','anthropic','openrouter','custom'])
                if (!providers.includes(id)) throw Error('Missing provider '+id);
            provider.value = 'openai';
            provider.dispatchEvent(new Event('change', {bubbles:true}));
            if (!document.querySelector('[data-ai=endpoint]').readOnly ||
                !document.querySelector('[data-ai=apply]').textContent.includes('ny chatt') ||
                document.querySelector('[data-ai=key]').value) throw Error('Provider switch retained private state')"#,
        ),
        36 => preview(&a.panel.web().unwrap(), "ai-providers.png"),
        37 => panel_js(a, "document.querySelector('[data-ai=back]').click()"),
        38 => wait_for(
            a,
            stage,
            "document.querySelector('[data-ai=new]:enabled')?.getClientRects().length",
        ),
        39 => panel_js(a, "document.querySelector('[data-ai=new]').click()"),
        40 => panel_js(
            a,
            r#"if (document.querySelector('[data-chat=insert]')) throw Error('New chat retained the old answer');
            document.querySelector('[data-ai=history]').click()"#,
        ),
        41 => wait_for(a, stage, "document.querySelector('[data-ai=thread]')"),
        42 => panel_js(
            a,
            r#"const previous = [...document.querySelectorAll('[data-ai=thread]')].find(t => t.textContent.includes('Hur hittar jag'));
            if (!previous) throw Error('Missing conversation');
            previous.click()"#,
        ),
        43 => wait_for(
            a,
            stage,
            "document.querySelector('[data-chat=insert]') && document.querySelector('.ai-tools').textContent.includes('Antal underrubriker')",
        ),
        44 => panel_js(
            a,
            r#"document.querySelector('.chat-model').click();
            if (document.querySelectorAll('.chat-provider').length < 7 ||
                !document.querySelector('.chat-model-choice[aria-pressed=true]')) throw Error('Missing provider list')"#,
        ),
        45 => preview(&a.panel.web().unwrap(), "ai-models.png"),
        46 => panel_js(
            a,
            r#"const search = document.querySelector('.chat-search input');
            search.value = 'norr-test';
            search.dispatchEvent(new Event('input'));
            if (document.querySelectorAll('.chat-model-choice').length !== 1) throw Error('Model filter failed');
            document.querySelector('.chat-model-choice').click();
            const editor = document.querySelector('#code-editor');
            editor.setSelectionRange(0,5);
            document.querySelector('[data-ai=attach]').click();
            document.querySelector('.chat-popup button').click();
            if (document.querySelector('.chat-attachment pre')?.textContent !== editor.value.slice(0,5))
                throw Error('Unexpected attachment');
            document.querySelector('.chat-attachment button').click();
            if (document.querySelector('.chat-attachment pre')) throw Error('Attachment not removed')"#,
        ),
        // Run the same UI flow twice against different local APIs.
        47 | 57 => {
            if stage == 47 {
                check_saved_chat(a);
            }
            panel_js(
                a,
                r#"if (!document.querySelector('#root').classList.contains('chat-max')) document.querySelector('[data-ai=expand]').click();
                document.querySelector('[data-ai=settings]').click()"#,
            );
        }
        48 | 58 => {
            let lm = stage == 58;
            panel_js(
                a,
                &r#"const provider = document.querySelector('[data-ai=provider]');
                provider.value = 'RUNTIME';
                provider.dispatchEvent(new Event('change', {bubbles:true}));
                const mock = document.querySelector('#root').dataset;
                mock.mockModel = 'MODEL';
                mock.mockEndpoint = 'ENDPOINT';
                const address = document.querySelector('[data-ai=endpoint]');
                address.value = mock.mockEndpoint;
                address.dispatchEvent(new Event('input',{bubbles:true}));
                if (address.value !== mock.mockEndpoint) throw Error('Wrong install endpoint');
                document.querySelector('[data-ai=local]').click()"#
                    .replace("RUNTIME", if lm { "lmstudio" } else { "ollama" })
                    .replace("MODEL", if lm { LM_MODEL } else { OLLAMA_MODEL })
                    .replace("ENDPOINT", &mock_installer(lm)),
            );
        }
        49 | 59 => wait_for(
            a,
            stage,
            r#"document.querySelector('[data-install="' + document.querySelector('#root').dataset.mockModel + '"]:enabled')?.getClientRects().length"#,
        ),
        50 => preview(&a.panel.web().unwrap(), "local-ai.png"),
        60 => preview(&a.panel.web().unwrap(), "local-lmstudio.png"),
        51 | 61 => {
            assert_eq!(
                INSTALL_REQUESTS.load(Ordering::SeqCst),
                1,
                "Expected only the mock server scan"
            );
            panel_js(
                a,
                r#"document.querySelector('[data-install="' + document.querySelector('#root').dataset.mockModel + '"]').click()"#,
            );
        }
        52 | 62 => wait_for(
            a,
            stage,
            "document.querySelector('[data-ai=confirm-install]:enabled')?.getClientRects().length",
        ),
        53 | 63 => {
            assert_eq!(
                INSTALL_REQUESTS.load(Ordering::SeqCst),
                1,
                "Download before confirmation"
            );
            panel_js(
                a,
                r#"const mock = document.querySelector('#root').dataset;
                if (document.querySelector('.local-status [title]')?.title !== mock.mockEndpoint ||
                    document.querySelector('.local-confirm code')?.textContent !== mock.mockModel)
                    throw Error('Unexpected install target');
                document.querySelector('[data-ai=confirm-install]').click()"#,
            );
        }
        54 | 64 => wait_for(
            a,
            stage,
            r#"document.querySelector('[data-use="' + document.querySelector('#root').dataset.mockModel + '"]:enabled')?.getClientRects().length"#,
        ),
        55 | 65 => {
            assert_eq!(
                INSTALL_REQUESTS.load(Ordering::SeqCst),
                if stage == 55 { 3 } else { 4 },
                "Missing scan after download"
            );
            panel_js(
                a,
                r#"document.querySelector('[data-use="' + document.querySelector('#root').dataset.mockModel + '"]').click()"#,
            );
        }
        56 | 66 => wait_for(
            a,
            stage,
            r#"(() => {
                const mock = document.querySelector('#root').dataset;
                return document.querySelector('.chat-model')?.title === mock.mockEndpoint + ' · ' + mock.mockModel
                   && !document.querySelector('.chat-markdown');
            })()"#,
        ),
        // The temporary LM server closed after the previous list request.
        // Opening the guide again should offer setup without starting anything.
        67 => panel_js(a, "document.querySelector('[data-ai=downloads]').click()"),
        68 => wait_for(
            a,
            stage,
            "document.querySelector('[data-ai=runtime]')?.textContent.includes('LM Studio') && !document.querySelector('[data-ai=confirm-install]')",
        ),
        69 => preview(&a.panel.web().unwrap(), "local-setup.png"),
        70 => a.act(Action::Assistant),
        71 if !a.panel.visible() => NEXT.set(Some(stage)),
        71 => wait_for(
            a,
            stage,
            "document.querySelector('[data-ai=summary]:enabled')",
        ),
        72 => panel_js(a, "document.querySelector('[data-ai=summary]').click()"),
        73 => wait_for(
            a,
            stage,
            "document.querySelector('.chat-attachment pre')?.textContent === 'Synlig testartikel'",
        ),
        74 => panel_js(
            a,
            "document.querySelector('[data-ai=new]').click(); document.querySelector('[data-ai=settings]').click()",
        ),
        75 => configure_model(a, ModelTest::Assistant),
        76 => wait_for(
            a,
            stage,
            "document.querySelector('[data-ai=model-list]:enabled')",
        ),
        78 => panel_js(a, "document.querySelector('[data-ai=targets]').click()"),
        79 => wait_for(
            a,
            stage,
            "document.querySelector('.chat-attachment pre')?.textContent.includes('Din ort')",
        ),
        80 => ask(a, "Markera fältet Din ort."),
        81 => wait_for(a, stage, "document.querySelector('[data-ai=review-steps]')"),
        82 => {
            assert!(!a.panel.running());
            preview(&a.panel.web().unwrap(), "assistant.png");
            panel_js(
                a,
                "document.querySelector('[data-ai=review-steps]').click()",
            );
        }
        83 => wait_for(
            a,
            stage,
            "document.querySelector('[data-target=selector]')?.value === 'city'",
        ),
        84 => {
            assert!(!a.panel.running());
            a.edit_settings(|s| s.browser_ai = false);
            a.refresh_browser_ai();
            panel_js(
                a,
                r#"window.chrome.webview.addEventListener('message', ({data}) => {
                    if (data.event === 'aiStorageError' && data.id === 49001) window.aiBlocked = true;
                });
                window.chrome.webview.postMessage({cmd:'aiLoad', id:49001})"#,
            );
        }
        85 => wait_for(a, stage, "window.aiBlocked === true"),
        _ => {
            assert!(profile().join("local-setup.png").is_file());
            assert!(profile().join("local-ai.png").is_file());
            assert!(profile().join("local-lmstudio.png").is_file());
            assert!(profile().join("ai-chat.png").is_file());
            assert!(profile().join("ai-providers.png").is_file());
            assert!(profile().join("ai-models.png").is_file());
            a.hide_panel();
            assert_eq!(a.bounds().right, a.client().right);
            a.act(Action::Quit);
        }
    }
}
