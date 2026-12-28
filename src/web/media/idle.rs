//! Consult each frame in its own origin before suspending. A timeout, script
//! error, missing frame or stale answer never authorizes unloading its page.
use super::*;

struct Check {
    tab: Weak<Tab>,
    document: u64,
    idle: Duration,
    hidden: Option<Instant>,
    frames: Vec<(Weak<Frame>, u64)>,
    remaining: Cell<usize>,
    children: Cell<Option<usize>>,
}

impl Check {
    fn answer(&self, count: Option<usize>) {
        self.children
            .set(self.children.get().and_then(|n| n.checked_add(count?)));
        self.remaining.set(self.remaining.get() - 1);
        if self.remaining.get() != 0 {
            return;
        }
        let Some(tab) = self.tab.upgrade() else {
            return;
        };
        tab.checking_sleep.set(false);
        if tab.document() != self.document
            || tab.hidden.get() != self.hidden
            || tab.owner().is_none()
        {
            return;
        }
        // Every frame except the top belongs to exactly one parent, even
        // across origins. Missing support for a nested frame fails closed.
        let children = self.frames.len() - 1;
        if self.children.get() != Some(children)
            || tab.media.children.borrow().len() != children
            || self
                .frames
                .iter()
                .any(|(frame, id)| frame.upgrade().is_none_or(|f| f.document.get() != *id))
        {
            // Do not repeatedly probe a blocked or opaque document. Try
            // again on a new document or after the tab is brought forward.
            tab.sleep_veto.set(true);
            tab.wake();
            return;
        }
        tab.suspend(self.idle);
    }
}

impl Tab {
    pub(in crate::web) fn check_activity(self: &Rc<Self>, idle: Duration) {
        let frames: Vec<_> = std::iter::once(&self.media.main)
            .chain(self.media.children.borrow().iter())
            .map(|frame| (Rc::downgrade(frame), frame.document.get()))
            .collect();
        let check = Rc::new(Check {
            tab: Rc::downgrade(self),
            document: self.document(),
            idle,
            hidden: self.hidden.get(),
            remaining: Cell::new(frames.len()),
            frames,
            children: Cell::new(Some(0)),
        });
        self.checking_sleep.set(true);
        let script = HSTRING::from("document[Symbol.for('norr.safeToSleep')]?.()");
        for (frame, _) in &check.frames {
            let completion = check.clone();
            let done = ExecuteScriptCompletedHandler::create(Box::new(move |hr, value| {
                completion.answer(hr.ok().and_then(|_| value.parse().ok()));
                Ok(())
            }));
            if frame
                .upgrade()
                .is_none_or(|frame| frame.execute(self, &script, &done).is_err())
            {
                check.answer(None);
            }
        }
    }
}
