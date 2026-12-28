//! Manual, single-document login filling. The helper is fixed code executed
//! in an isolated JS world so page overrides of DOM methods do not apply.
//! Credentials are separate by-value arguments and never JS source text.
use super::*;

const FAILED: &str = "Det gick inte att fylla i inloggningen på den här sidan.";
const FUNCTION: &str = include_str!("../../assets/fill.js");

pub(super) struct Fill {
    pub owner: Weak<App>,
    pub epoch: u64,
    pub tab: Weak<Tab>,
    pub document: u64,
    pub site: String,
    pub id: String,
}

type Next = fn(Fill, &App, &ICoreWebView2, &Value) -> Result<(), String>;

impl Fill {
    // All calls use the embedded WebView's own API. No debugging port or
    // external process is used. Revalidate the page on every async boundary.
    pub(super) fn call(
        self,
        web: &ICoreWebView2,
        method: PCWSTR,
        params: &str,
        next: Next,
    ) -> Result<(), String> {
        let callback =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, text| {
                let Some(a) = self.owner.upgrade().filter(|a| a.panel.current(self.epoch)) else {
                    return Ok(());
                };
                let Some(tab) = self.tab.upgrade().filter(|t| {
                    a.is_current(t)
                        && !t.loading.get()
                        && t.document() == self.document
                        && t.actual_url().as_deref().and_then(vault::origin).as_ref()
                            == Some(&self.site)
                }) else {
                    a.panel.error(NOT_READY);
                    return Ok(());
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    a.panel.error(FAILED);
                    return Ok(());
                };
                if hr.is_err() || !value["exceptionDetails"].is_null() {
                    a.panel.error(FAILED);
                } else if let Some(web) = tab.page()
                    && let Err(error) = next(self, &a, web, &value)
                {
                    a.panel.error(&error);
                }
                Ok(())
            }));
        let params = Zeroizing::new(params.encode_utf16().chain([0]).collect::<Vec<_>>());
        unsafe { web.CallDevToolsProtocolMethod(method, PCWSTR(params.as_ptr()), &callback) }
            .map_err(|_| FAILED.to_string())
    }

    pub(super) fn isolate(self, _: &App, web: &ICoreWebView2, tree: &Value) -> Result<(), String> {
        let frame = &tree["frameTree"]["frame"];
        let url = frame["url"].as_str().ok_or(FAILED)?;
        if vault::origin(url).as_ref() != Some(&self.site) || !frame["unreachableUrl"].is_null() {
            return Err(FAILED.into());
        }
        let params =
            json!({"frameId":frame["id"].as_str().ok_or(FAILED)?, "worldName":"Norr.Login"});
        self.call(
            web,
            w!("Page.createIsolatedWorld"),
            &params.to_string(),
            Self::populate,
        )
    }

    fn populate(self, a: &App, web: &ICoreWebView2, world: &Value) -> Result<(), String> {
        #[derive(serde::Serialize)]
        struct Argument<'a> {
            value: &'a str,
        }
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Call<'a> {
            execution_context_id: u64,
            function_declaration: &'static str,
            arguments: [Argument<'a>; 3],
            return_by_value: bool,
            silent: bool,
        }
        let context = world["executionContextId"].as_u64().ok_or(FAILED)?;
        let (user, password) = vault::get(&a.profile, &self.id, &self.site)?;
        let call = Call {
            execution_context_id: context,
            function_declaration: FUNCTION,
            arguments: [
                Argument { value: &self.site },
                Argument { value: &user },
                Argument { value: &password },
            ],
            return_by_value: true,
            silent: true,
        };
        let params = Zeroizing::new(serde_json::to_string(&call).map_err(|_| FAILED)?);
        self.call(web, w!("Runtime.callFunctionOn"), &params, Self::done)
    }

    fn done(self, a: &App, _: &ICoreWebView2, result: &Value) -> Result<(), String> {
        match result["result"]["value"].as_str() {
            Some("") => {
                a.post(Command::ClosePanel(self.epoch));
                Ok(())
            }
            Some(reason) if reason.len() <= 256 => Err(reason.into()),
            _ => Err(FAILED.into()),
        }
    }
}
