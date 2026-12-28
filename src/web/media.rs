//! Ask each WebView2 frame about its own videos, then operate on just one.
//! A cross-origin player never needs access to its parent or siblings.
use super::*;
use crate::chromecast::{Candidate, youtube_id};
use std::rc::Weak;
mod idle;

const SCRIPT: &str = include_str!("../../assets/media.js");
const MISSING: &str = "Hittade ingen video som är redo att spelas. Starta videon och försök igen.";
const NO_PIP: &str = "Det går inte att visa den här videon i bild-i-bild.";
const NO_CAST: &str = "Spelarens enhetslista är inte tillgänglig. För Chromecast väljer du enheten direkt under Casta.";

#[derive(Default)]
pub(super) struct Media {
    main: Rc<Frame>,
    children: RefCell<Vec<Rc<Frame>>>,
    request: Cell<u64>,
}

#[derive(Default)]
struct Frame {
    child: Option<ICoreWebView2Frame2>,
    document: Cell<u64>,
    pending: Cell<Option<(Action, Instant)>>,
    pip: Cell<bool>,
    casting: Cell<bool>,
    playing: Cell<bool>,
    retained: Cell<bool>,
}

impl Frame {
    fn reset(&self) {
        self.document.set(self.document.get().wrapping_add(1));
        self.pending.take();
        self.pip.set(false);
        self.casting.set(false);
        self.playing.set(false);
        self.retained.set(false);
    }

    fn active(&self) -> bool {
        self.pip.get() || self.casting.get() || self.playing.get() || self.retained.get()
    }

    fn execute(
        &self,
        tab: &Tab,
        js: &HSTRING,
        cb: &ICoreWebView2ExecuteScriptCompletedHandler,
    ) -> Result<()> {
        unsafe {
            match &self.child {
                Some(frame) => frame.ExecuteScript(js, cb),
                None => tab
                    .page()
                    .ok_or(windows::Win32::Foundation::E_POINTER)?
                    .ExecuteScript(js, cb),
            }
        }
    }

    // Page messages are only playback hints. They cannot invoke a command or
    // supply notice text. Accept one result per user request in this frame.
    fn message(&self, tab: &Rc<Tab>, status: &str) {
        let requested = self.pending.get().and_then(|(action, start)| {
            (start.elapsed() < Duration::from_secs(60)).then_some(action)
        });
        match status {
            "retain" => {
                self.retained.set(true);
                tab.wake();
            }
            "playing" => {
                self.playing.set(true);
                tab.wake();
            }
            "paused" => {
                self.playing.set(false);
                tab.trim_hidden();
            }
            "pip" if requested == Some(Action::PictureInPicture) => {
                self.pip.set(true);
                // The user may have hidden this tab after requesting PiP.
                tab.wake();
            }
            "inline" => self.pip.set(false),
            "casting" if requested == Some(Action::CastVideo) => {
                self.casting.set(true);
                tab.wake();
            }
            "disconnected" => self.casting.set(false),
            "done" | "failed" | "missing" => {
                self.pending.take();
                if let Some(action) = requested
                    && status != "done"
                    && let Some(a) = tab.owner().filter(|a| a.is_current(tab))
                {
                    a.post(Command::Notice(match (status, action) {
                        ("missing", _) => MISSING,
                        (_, Action::CastVideo) => NO_CAST,
                        _ => NO_PIP,
                    }));
                }
            }
            _ => {}
        }
    }
}

impl Media {
    pub(super) fn active(&self) -> bool {
        self.main.active() || self.children.borrow().iter().any(|frame| frame.active())
    }
}

impl Tab {
    #[cfg(test)]
    pub(crate) fn check_hidden_media_acks(self: &Rc<Self>) {
        // Recreate a valid user action acknowledged after the tab was hidden.
        // Confirm against the real WebView2 controller. Unsolicited messages
        // alone must not change the tab's target or create a media session.
        for (request, ack, end) in [
            (Action::PictureInPicture, "pip", "inline"),
            (Action::CastVideo, "casting", "disconnected"),
        ] {
            let frame = &self.media.main;
            assert!(frame.pending.get().is_none());
            frame.message(self, ack);
            self.assert_memory_target(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            assert!(!frame.active());
            frame.pending.set(Some((request, Instant::now())));
            frame.message(self, ack);
            assert!(frame.active());
            self.assert_memory_target(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
            frame.message(self, "done");
            frame.message(self, end);
            self.show(false, RECT::default());
            self.assert_memory_target(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
        }
    }

    pub(crate) fn in_pip(&self) -> bool {
        self.media.main.pip.get() || self.media.children.borrow().iter().any(|f| f.pip.get())
    }

    pub(super) fn main_media_message(self: &Rc<Self>, status: &str) {
        self.media.main.message(self, status);
    }

    pub(super) fn watch_media(self: &Rc<Self>, web: &ICoreWebView2) {
        let main = self.media.main.clone();
        unsafe {
            let _ = web.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |_, _| {
                    main.reset();
                    Ok(())
                })),
                &mut 0,
            );
            if let Ok(ext) = web.cast::<ICoreWebView2_4>() {
                let weak = Rc::downgrade(self);
                let _ = ext.add_FrameCreated(
                    &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                        if let (Some(t), Some(args)) = (weak.upgrade(), args) {
                            t.watch_frame(args.Frame()?);
                        }
                        Ok(())
                    })),
                    &mut 0,
                );
            }
        }
    }

    fn watch_frame(self: &Rc<Self>, child: ICoreWebView2Frame) {
        if self.pending_sleep.get() || self.sleeping.get() {
            self.sleep_veto.set(true);
            self.wake();
        }
        let Ok(engine) = child.cast::<ICoreWebView2Frame2>() else {
            return;
        };
        let frame = Rc::new(Frame {
            child: Some(engine.clone()),
            ..Default::default()
        });
        let weak = Rc::downgrade(self);
        let target = Rc::downgrade(&frame);
        unsafe {
            let destroyed = FrameDestroyedEventHandler::create(Box::new(move |_, _| {
                if let (Some(t), Some(f)) = (weak.upgrade(), target.upgrade()) {
                    f.reset();
                    t.media.children.borrow_mut().retain(|v| !Rc::ptr_eq(v, &f));
                }
                Ok(())
            }));
            if engine.add_Destroyed(&destroyed, &mut 0).is_err() {
                return;
            }
            let target = Rc::downgrade(&frame);
            let _ = engine.add_ContentLoading(
                &FrameContentLoadingEventHandler::create(Box::new(move |_, _| {
                    if let Some(f) = target.upgrade() {
                        f.reset();
                    }
                    Ok(())
                })),
                &mut 0,
            );
            let weak = Rc::downgrade(self);
            let target = Rc::downgrade(&frame);
            let _ = engine.add_WebMessageReceived(
                &FrameWebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(t), Some(f), Some(args)) = (weak.upgrade(), target.upgrade(), args)
                        && let Ok(raw) = string(|p| args.TryGetWebMessageAsString(p))
                        && let Some(status) = raw.strip_prefix("norr:media:")
                    {
                        f.message(&t, status);
                    }
                    Ok(())
                })),
                &mut 0,
            );
            if let Ok(nested) = child.cast::<ICoreWebView2Frame7>() {
                let weak = Rc::downgrade(self);
                let _ = nested.add_FrameCreated(
                    &FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                        if let (Some(t), Some(args)) = (weak.upgrade(), args) {
                            t.watch_frame(args.Frame()?);
                        }
                        Ok(())
                    })),
                    &mut 0,
                );
            }
        }
        self.media.children.borrow_mut().push(frame);
    }

    pub(crate) fn media_action(self: &Rc<Self>, action: Action) {
        self.search_media(Request::Player(action));
    }

    pub(crate) fn chromecast(self: &Rc<Self>, id: u64) {
        self.search_media(Request::Chromecast(id));
    }

    fn search_media(self: &Rc<Self>, action: Request) {
        if self.source.blocked() || self.page().is_none() {
            action.missing(self);
            return;
        }
        let id = self.media.request.get().wrapping_add(1);
        self.media.request.set(id);
        let mut frames = vec![self.media.main.clone()];
        frames.extend(self.media.children.borrow().iter().cloned());
        let search = Rc::new(Search {
            tab: Rc::downgrade(self),
            document: self.document(),
            id,
            action,
            remaining: Cell::new(frames.len()),
            best: RefCell::default(),
        });
        // A watch URL identifies the YouTube app video even before the
        // player has loaded or when another frame is showing an advert.
        if frames.len() == 1
            || (matches!(action, Request::Chromecast(_))
                && self.actual_url().and_then(|u| youtube_id(&u)).is_some())
        {
            search.run(&frames[0]);
            return;
        }
        let js = search.script(true);
        for frame in frames {
            let query = search.clone();
            let target = frame.clone();
            let document = frame.document.get();
            let done = ExecuteScriptCompletedHandler::create(Box::new(move |hr, text| {
                let score = if hr.is_ok() && target.document.get() == document {
                    text.parse().unwrap_or_default()
                } else {
                    0.
                };
                query.scored(&target, score);
                Ok(())
            }));
            if frame.execute(self, &js, &done).is_err() {
                search.scored(&frame, 0.);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Request {
    Player(Action),
    Chromecast(u64),
}

impl Request {
    fn missing(self, tab: &Tab) {
        if let Some(a) = tab.owner() {
            match self {
                Self::Chromecast(id) => a.cast_source(id, Err(MISSING)),
                Self::Player(_) => a.post(Command::Notice(MISSING)),
            }
        }
    }
}

struct Search {
    tab: Weak<Tab>,
    document: u64,
    id: u64,
    action: Request,
    remaining: Cell<usize>,
    best: RefCell<Option<(f64, Rc<Frame>, u64)>>,
}

impl Search {
    fn script(&self, probe: bool) -> HSTRING {
        let command = match self.action {
            Request::Chromecast(_) => "chromecast",
            Request::Player(Action::CastVideo) => "cast",
            _ => "pip",
        };
        if probe || command == "chromecast" {
            return HSTRING::from(format!("({SCRIPT})('{command}',{probe})"));
        }
        let label = crate::i18n::tr(if command == "pip" {
            "Öppna bild-i-bild"
        } else {
            "Casta video"
        });
        let caption = serde_json::json!(label);
        HSTRING::from(format!("({SCRIPT})('{command}',false,null,{caption})"))
    }

    fn current(&self) -> Option<Rc<Tab>> {
        self.tab.upgrade().filter(|t| {
            t.document() == self.document
                && t.media.request.get() == self.id
                && t.owner().is_some_and(|a| a.is_current(t))
        })
    }

    fn scored(self: &Rc<Self>, frame: &Rc<Frame>, score: f64) {
        if score > 0.
            && self
                .best
                .borrow()
                .as_ref()
                .is_none_or(|(s, _, _)| score > *s)
        {
            self.best
                .replace(Some((score, frame.clone(), frame.document.get())));
        }
        self.remaining.set(self.remaining.get() - 1);
        if self.remaining.get() == 0 && self.current().is_some() {
            if let Some((_, target, doc)) = self.best.take()
                && target.document.get() == doc
            {
                self.run(&target);
            } else {
                if let Some(tab) = self.current() {
                    self.action.missing(&tab);
                }
            }
        }
    }

    fn run(self: &Rc<Self>, frame: &Rc<Frame>) {
        let Some(t) = self.current() else { return };
        let action = match self.action {
            Request::Chromecast(id) => return self.capture(&t, frame, id),
            Request::Player(action) => action,
        };
        frame.pending.set(Some((action, Instant::now())));
        let request = self.clone();
        let target = frame.clone();
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |hr, text| {
            if (hr.is_err() || text != "true")
                && let Some(tab) = request.current()
            {
                target.message(&tab, "failed");
            }
            Ok(())
        }));
        if frame.execute(&t, &self.script(false), &done).is_err() {
            frame.message(&t, "failed");
        }
    }

    fn capture(self: &Rc<Self>, tab: &Rc<Tab>, frame: &Rc<Frame>, id: u64) {
        let request = self.clone();
        let target = frame.clone();
        let doc = frame.document.get();
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |hr, text| {
            let Some((a, tab)) = request.current().and_then(|t| t.owner().map(|a| (a, t))) else {
                return Ok(());
            };
            let Ok(candidate) =
                serde_json::from_str::<Candidate>(if hr.is_ok() && text.len() <= 65536 {
                    &text
                } else {
                    ""
                })
            else {
                a.cast_source(id, Err(MISSING));
                return Ok(());
            };
            if target.document.get() != doc
                || (target.child.is_none() && tab.actual_url().as_deref() != Some(&candidate.page))
            {
                a.cast_source(id, Err("Videon har ändrats. Välj mottagare igen."));
                return Ok(());
            }
            let media = match candidate.media() {
                Ok(m) => m,
                Err(e) => {
                    a.cast_source(id, Err(e));
                    return Ok(());
                }
            };
            let expected = serde_json::json!({"page":candidate.page,"source":candidate.source});
            let frame = Rc::downgrade(&target);
            let tab = Rc::downgrade(&tab);
            let pause = Box::new(move || {
                if let (Some(t), Some(f)) = (tab.upgrade(), frame.upgrade())
                    && f.document.get() == doc
                {
                    let js = HSTRING::from(format!("({SCRIPT})('pauseLocal',false,{expected})"));
                    let _ = f.execute(
                        &t,
                        &js,
                        &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
                    );
                }
            });
            a.cast_source(id, Ok((media, pause)));
            Ok(())
        }));
        if frame.execute(tab, &self.script(false), &done).is_err() {
            self.action.missing(tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_calls_and_muted_video_in_a_child_block_retirement() {
        let tab = Tab::new("https://media.test/".into(), false);
        tab.simulate_idle();
        tab.loading.set(false);
        tab.reloadable.set(true);
        tab.sleeping.set(true);
        let child = Rc::new(Frame::default());
        tab.media.children.borrow_mut().push(child.clone());
        assert!(tab.can_discard(Duration::ZERO));
        child.message(&tab, "playing");
        assert!(!tab.sleeping.get());
        assert!(!tab.ready_for_sleep(Duration::ZERO));
        child.message(&tab, "paused");
        assert!(tab.ready_for_sleep(Duration::ZERO));
        child.message(&tab, "retain");
        child.message(&tab, "paused");
        child.message(&tab, "done");
        assert!(!tab.ready_for_sleep(Duration::ZERO));
        child.reset();
        assert!(tab.ready_for_sleep(Duration::ZERO));
    }

    #[test]
    fn only_a_requested_session_keeps_the_tab_awake() {
        let tab = Tab::new("https://media.test/".into(), false);
        let frame = &tab.media.main;
        frame.message(&tab, "pip");
        frame.message(&tab, "casting");
        assert!(!tab.media.active());
        frame
            .pending
            .set(Some((Action::PictureInPicture, Instant::now())));
        frame.message(&tab, "casting");
        assert!(!tab.media.active());
        frame.message(&tab, "pip");
        frame.message(&tab, "done");
        assert!(tab.in_pip() && tab.media.active());
        frame.message(&tab, "inline");
        assert!(!tab.media.active());
        frame.pending.set(Some((Action::CastVideo, Instant::now())));
        frame.message(&tab, "casting");
        frame.message(&tab, "done");
        assert!(tab.media.active());
        frame.reset();
        assert!(!tab.media.active());
    }
}
