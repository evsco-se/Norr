//! Browsing history and the Windows Hello protected domain editor. Neither
//! list belongs in the state sent when an unrelated menu is opened.
use super::*;

const LOCK_AFTER: Duration = Duration::from_secs(60);

impl Panel {
    pub(super) fn check_domains_timeout(&self) {
        if self
            .domains_unlocked
            .get()
            .is_some_and(|at| at.elapsed() >= LOCK_AFTER)
        {
            self.domains_unlocked.take();
            let asking = self.answering();
            let page = self.trusted.borrow().as_ref().and_then(Weak::upgrade);
            self.answer_to(page.as_ref());
            self.send(json!({"event": "privacyLocked"}));
            self.page.replace(asking);
        }
    }

    fn clear_engine_history(&self, owner: Weak<App>) {
        // The panel always uses the normal profile, even over an InPrivate tab.
        // Leave cookies, site data and downloads intact.
        const FAILED: &str =
            "Norrs historik rensades, men WebView2 kunde inte rensa sin webbhistorik.";
        let epoch = self.epoch.get();
        let page = self.answering();
        let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
            if hr.is_ok() {
                return Ok(());
            }
            if let Some(page) = page {
                if let Some(tab) = page.upgrade().filter(|t| t.own_page())
                    && let Some(a) = crate::app_for_tab(&tab)
                {
                    let previous = a.panel.answering();
                    a.panel.answer_to(Some(&tab));
                    a.panel.error(FAILED);
                    a.panel.page.replace(previous);
                }
            } else if let Some(a) = owner.upgrade().filter(|a| a.panel.current(epoch)) {
                a.panel.error(FAILED);
            }
            Ok(())
        }));
        let Some(web) = self.web() else { return };
        let clear = web.cast::<ICoreWebView2_13>().and_then(|web| unsafe {
            web.Profile()?
                .cast::<ICoreWebView2Profile2>()?
                .ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY, &done)
        });
        if clear.is_err() {
            self.error(FAILED);
        }
    }
}

impl App {
    // Detached windows share the profile's undo stack.
    pub(crate) fn retain_closed(&self, keep: impl Fn(&String) -> bool) {
        let mut closed = self.closed.borrow_mut();
        let count = closed.len();
        closed.retain(keep);
        if count != closed.len() {
            database::activity::save_closed(&self.profile, &closed);
        }
    }

    // Exercise the native authorization boundary without opening a biometric
    // prompt in the offscreen integration test.
    #[cfg(test)]
    pub(crate) fn exercise_domain_lock(&self, domain: &str) {
        let add = json!({"cmd":"privacyAdd", "domain": domain});
        let remove = json!({"cmd":"privacyRemove", "domain": domain});
        assert!(self.handle_panel(add.clone()).is_err());
        self.unlock_domains().unwrap();
        self.handle_panel(add).unwrap();
        self.panel
            .domains_unlocked
            .set(Some(Instant::now() - LOCK_AFTER));
        assert!(self.handle_panel(remove.clone()).is_err());
        self.unlock_domains().unwrap();
        self.handle_panel(json!({"cmd":"privacyLock"})).unwrap();
        assert!(self.handle_panel(remove).is_err());
    }

    pub(super) fn history_message(&self, cmd: &str, data: &Value) -> Result<(), &'static str> {
        let mut history = self.history.borrow_mut();
        match cmd {
            "historyClear" => {
                history.clear(&self.profile)?;
                self.retain_closed(|_| false);
                self.panel.clear_engine_history(self.panel_owner());
            }
            "historyRemove" => {
                let url = data["url"].as_str().ok_or(BAD)?;
                history.remove(&self.profile, url)?;
                self.retain_closed(|u| u != url);
            }
            "historyList" => history.flush_later(&self.profile),
            _ => return Err(BAD),
        }
        drop(history);
        self.send_history();
        if cmd != "historyClear" {
            self.refresh_history();
        }
        Ok(())
    }

    pub(crate) fn send_history(&self) {
        self.refresh_domains();
        let domains = self.domains.borrow();
        let history = self.history.borrow();
        let entries: Vec<_> = history
            .entries()
            .iter()
            .filter(|e| !domains.matches(&e.url))
            .collect();
        self.panel.send(json!({
            "event": "history", "entries": entries, "canRestore": !self.closed.borrow().is_empty()
        }));
    }

    pub(super) fn unlock_domains(&self) -> Result<(), &'static str> {
        self.refresh_domains();
        self.send_domains()
    }

    fn send_domains(&self) -> Result<(), &'static str> {
        let domains = self.domains.borrow();
        if !domains.available() {
            return Err("Det gick inte att läsa domänlistan. Alla webbplatser öppnas i inkognito.");
        }
        self.panel.domains_unlocked.set(Some(Instant::now()));
        self.panel.send(json!({
            "event": "domains", "entries": domains.entries(), "canRestore": !self.closed.borrow().is_empty()
        }));
        Ok(())
    }

    pub(super) fn privacy_message(&self, cmd: &str, data: &Value) -> Result<(), &'static str> {
        let p = &self.panel;
        if cmd == "privacyLock" {
            p.domains_unlocked.take();
            if matches!(*p.verification.borrow(), Some((Verification::Domains, _))) {
                p.verification.take();
            }
            return Ok(());
        }
        p.check_domains_timeout();
        if p.domains_unlocked.get().is_none() || !(p.shown.get() || p.asked_by_page()) {
            return Err("Lås upp domänlistan med Windows Hello först.");
        }
        let name = data["domain"].as_str().ok_or(BAD)?;
        let mut domains = self.domains.borrow_mut();
        match cmd {
            "privacyAdd" => domains.add(&self.profile, name)?,
            "privacyRemove" => domains.remove(&self.profile, name)?,
            _ => return Err(BAD),
        }
        self.retain_closed(|url| !domains.matches(url));
        let mut result = Ok(());
        if cmd == "privacyAdd" {
            let rules = domains.clone();
            result = self.history.borrow_mut().remove_matching(&self.profile, move |url| rules.matches(url))
                .map_err(|_| "Domänen sparades, men tidigare besök kunde inte tas bort från historikfilen.");
        }
        drop(domains);
        self.send_domains()?;
        result
    }
}
