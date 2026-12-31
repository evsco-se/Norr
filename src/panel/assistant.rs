//! Explicit, document-scoped reads for the assistant. The page never gets a
//! command channel, the user's question, or the model's response.
use super::*;

const FAILED: &str = "Kunde inte läsa sidan. Försök igen.";
const PAGE: &str = include_str!("../../assets/assistant-page.js");
const ELEMENTS: &str = include_str!("../../assets/script-elements.js");

pub(super) fn instructions() -> String {
    // Static resources only. Never interpolate page or model data into HTML.
    json!({
        "common": include_str!("../../skills/norr-webbskript/SKILL.md"),
        "steps": include_str!("../../skills/norr-webbskript/references/steg.md"),
        "code": include_str!("../../skills/norr-webbskript/references/javascript.md"),
    })
    .to_string()
    .replace('<', "\\u003c")
}

pub(super) struct Capture {
    owner: Weak<App>,
    epoch: u64,
    tab: Weak<Tab>,
    document: u64,
    origin: String,
    token: Zeroizing<String>,
    context: Cell<Option<u64>>,
    recording: bool,
}

enum Phase {
    Frame,
    World(String),
    Read,
}

impl App {
    pub(crate) fn browser_ai_changed(&self) {
        let p = &self.panel;
        if !self.settings.borrow().browser_ai {
            self.cancel_capture();
            p.ai.take();
            p.ai_revision.take();
            p.ai_keys.borrow_mut().clear();
            if let Some(download) = p.model_download.borrow().as_ref() {
                download.cancel();
            }
        }
        // Keep unsaved scripts intact when another window changes the setting.
        if p.controller.borrow().is_some() && !p.asked_by_page() {
            self.panel_state("update");
        }
    }

    pub(super) fn cancel_capture(&self) {
        if let Some(c) = self.panel.capture.take()
            && c.recording
            && let Some(context) = c.context.get()
            // NavigationStarting may already have advanced the document id.
            // Cleanup targets only the original isolated context and token.
            && let Some(tab) = c.tab.upgrade()
            && let Some(web) = tab.page()
        {
            let params = HSTRING::from(c.params(context, "cancel"));
            let _ = unsafe {
                web.CallDevToolsProtocolMethod(
                    w!("Runtime.callFunctionOn"),
                    &params,
                    &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
                )
            };
        }
    }

    pub(super) fn assistant_page(&self, data: &Value) {
        if data["op"] == "cancel" {
            self.cancel_capture();
            return;
        }
        let Some(id) = data["id"].as_u64() else {
            return;
        };
        if let Err(error) = self.read_page(id, data) {
            self.cancel_capture();
            self.panel
                .send(json!({"event":"aiPageResult","id":id,"error":i18n::tr(&error)}));
        }
    }

    fn read_page(&self, id: u64, data: &Value) -> Result<(), String> {
        if !self.ai_allowed(None) || self.panel.running() || self.panel.code.borrow().is_some() {
            return Err(BAD.into());
        }
        let (tab, url) = self.target()?;
        let origin = scripts::origin(&url).ok_or(NOT_READY)?;
        if tab.own_page()
            || tab.is_source()
            || data["origin"] != origin
            || data["document"] != tab.document().to_string()
        {
            return Err(NOT_READY.into());
        }
        let web = tab.page().ok_or(NOT_READY)?;
        let op = data["op"].as_str().ok_or(BAD)?;
        if matches!(op, "poll" | "stop") {
            let capture = self.panel.capture.borrow().clone();
            let c = capture
                .filter(|c| c.recording && c.valid(self))
                .ok_or(NOT_READY)?;
            return c.call(web, id, op, Phase::Read);
        }
        if !matches!(op, "summary" | "targets" | "start") {
            return Err(BAD.into());
        }
        self.cancel_capture();
        let c = Rc::new(Capture {
            owner: self.panel_owner(),
            epoch: self.panel.epoch.get(),
            tab: Rc::downgrade(&tab),
            document: tab.document(),
            origin,
            token: vault::generate()?,
            context: Cell::new(None),
            recording: op == "start",
        });
        self.panel.capture.replace(Some(c.clone()));
        c.call(web, id, op, Phase::Frame)
    }
}

impl Capture {
    fn valid(&self, app: &App) -> bool {
        app.ai_allowed(None)
            && app.target().is_ok_and(|(t, url)| {
                self.tab.ptr_eq(&Rc::downgrade(&t))
                    && t.document() == self.document
                    && scripts::origin(&url).as_ref() == Some(&self.origin)
            })
    }

    fn params(&self, context: u64, op: &str) -> String {
        json!({
            "executionContextId":context, "returnByValue":true, "silent":true,
            "functionDeclaration": PAGE.replace("/*ELEMENTS*/", ELEMENTS),
            "arguments":[{"value":self.origin},{"value":op},{"value":self.token.as_str()}]
        })
        .to_string()
    }

    // Use a separate world so overrides of DOM methods on a site cannot
    // subvert the input filters or capture synthetic events as user actions.
    fn call(
        self: &Rc<Self>,
        web: &ICoreWebView2,
        id: u64,
        op: &str,
        phase: Phase,
    ) -> Result<(), String> {
        let (method, params) = match &phase {
            Phase::Frame => (w!("Page.getFrameTree"), "{}".to_owned()),
            Phase::World(frame) => (
                w!("Page.createIsolatedWorld"),
                json!({"frameId":frame, "worldName":"Norr.Assistant"}).to_string(),
            ),
            Phase::Read => (
                w!("Runtime.callFunctionOn"),
                self.params(self.context.get().ok_or(FAILED)?, op),
            ),
        };
        let c = self.clone();
        let op = op.to_owned();
        let callback =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, text| {
                let Some(app) = c.owner.upgrade().filter(|a| {
                    a.panel.current(c.epoch)
                        && a.panel
                            .capture
                            .borrow()
                            .as_ref()
                            .is_some_and(|s| Rc::ptr_eq(&c, s))
                }) else {
                    return Ok(());
                };
                let result = if hr.is_ok() && c.valid(&app) && text.len() <= 256 * 1024 {
                    c.advance(&app, id, &op, phase, &text)
                } else {
                    Err(FAILED.into())
                };
                if result.is_err() {
                    app.cancel_capture();
                    app.panel
                        .send(json!({"event":"aiPageResult","id":id,"error":i18n::tr(FAILED)}));
                }
                Ok(())
            }));
        unsafe { web.CallDevToolsProtocolMethod(method, &HSTRING::from(params), &callback) }
            .map_err(|_| FAILED.to_owned())
    }

    fn advance(
        self: &Rc<Self>,
        app: &App,
        id: u64,
        op: &str,
        phase: Phase,
        raw: &str,
    ) -> Result<(), String> {
        let tab = self.tab.upgrade().ok_or(FAILED)?;
        let web = tab.page().ok_or(FAILED)?;
        let mut data: Value = serde_json::from_str(raw).map_err(|_| FAILED)?;
        if !data["exceptionDetails"].is_null() {
            return Err(FAILED.into());
        }
        match phase {
            Phase::Frame => {
                let frame = &data["frameTree"]["frame"];
                if frame["url"].as_str().and_then(scripts::origin).as_ref() != Some(&self.origin)
                    || !frame["unreachableUrl"].is_null()
                {
                    return Err(FAILED.into());
                }
                self.call(
                    web,
                    id,
                    op,
                    Phase::World(frame["id"].as_str().ok_or(FAILED)?.to_owned()),
                )
            }
            Phase::World(_) => {
                self.context
                    .set(Some(data["executionContextId"].as_u64().ok_or(FAILED)?));
                self.call(web, id, op, Phase::Read)
            }
            Phase::Read => {
                let value = sanitize(op, data["result"]["value"].take()).ok_or(FAILED)?;
                if value["active"] != true {
                    app.panel.capture.take();
                }
                app.panel
                    .send(json!({"event":"aiPageResult","id":id,"value":value}));
                Ok(())
            }
        }
    }
}

fn sanitize(op: &str, data: Value) -> Option<Value> {
    if op == "summary" {
        let text = data["text"].as_str()?;
        return (text.chars().count() <= 12000 && !text.contains('\0'))
            .then(|| json!({"text":text,"truncated":data["truncated"] == true}));
    }
    let targets = op == "targets";
    let name = if targets { "targets" } else { "steps" };
    let entries = data[name].as_array()?;
    if entries.len() > if targets { 50 } else { 30 } {
        return None;
    }
    let mut list = Vec::new();
    for item in entries {
        let kind = item["kind"].as_str()?;
        let by = item["by"].as_str()?;
        let selector = item["selector"].as_str()?;
        if !(matches!(kind, "click" | "fill" | "select") || targets && kind == "highlight")
            || !scripts::valid_pick(by, selector)
        {
            return None;
        }
        let mut step = json!({"kind":kind,"by":by,"selector":selector});
        if targets {
            step["label"] = json!(
                item["label"]
                    .as_str()?
                    .chars()
                    .take(100)
                    .collect::<String>()
            );
        }
        list.push(step);
    }
    if targets {
        Some(json!({"targets":list}))
    } else {
        Some(json!({"steps":list,"active":data["active"].as_bool()? && op != "stop"}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_data_is_bounded_and_cannot_supply_a_command_or_value() {
        let step = json!({"kind":"fill","by":"id","selector":"q","value":"secret","cmd":"aiAsk"});
        let data = json!({"steps":[step],"active":true,"event":"aiReply"});
        assert_eq!(
            sanitize("stop", data),
            Some(json!({
                "steps":[{"kind":"fill","by":"id","selector":"q"}],"active":false
            }))
        );
        assert!(sanitize("poll", json!({"steps":vec![step;31],"active":true})).is_none());
        assert!(
            sanitize(
                "targets",
                json!({"targets":[{"kind":"click","by":"css",
            "selector":"input[value=secret]","label":""}]})
            )
            .is_none()
        );
        assert!(sanitize("summary", json!({"text":"x".repeat(12001)})).is_none());
    }

    #[test]
    fn script_instructions_fit_the_provider_limit() {
        let encoded = instructions();
        assert!(!encoded.contains('<'));
        let skill: Value = serde_json::from_str(&encoded).unwrap();
        for mode in ["steps", "code"] {
            assert!(
                skill["common"].as_str().unwrap().len() + skill[mode].as_str().unwrap().len() + 2
                    <= 8192
            );
        }
    }
}
