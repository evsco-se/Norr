//! Live tab tear-off. Win32 capture and all gesture state stay on the
//! original UI window. A separate frame owns the very same WebView2 during
//! the gesture and after release. Esc reverses the transfer.
use super::*;

pub(crate) struct Flight {
    window: Weak<App>,
    active: Weak<Tab>,
    index: usize,
    grab: f32,
    // Only the last tab moves the original window instead of splitting it.
    restore: Option<WINDOWPLACEMENT>,
}

fn grab_x(layout: &Layout, index: usize, pressed: f32) -> f32 {
    layout
        .tabs()
        .find(|(i, _, _)| *i == index)
        .map_or(92., |(_, x, w)| 10. + (pressed - x).clamp(0., w))
}

fn follow_at(p: POINT, scale: f32, grab: f32, docking: bool) -> POINT {
    // Leave the pointer and the receiving strip uncovered. This also keeps
    // WindowFromPoint independent of window transparency or WebView internals.
    let gap = if docking {
        chrome::TAB_ROW_HEIGHT + 3.
    } else {
        10.
    };
    POINT {
        x: p.x - (scale * grab).round() as i32,
        y: p.y + (gap * scale).round() as i32,
    }
}

impl App {
    pub(crate) fn held_frame(&self) -> Option<Rc<App>> {
        self.flight
            .borrow()
            .as_ref()?
            .window
            .upgrade()
            .filter(|w| !w.closing.get())
    }

    pub(crate) fn begin_flight(&self, tab: &Rc<Tab>, p: POINT) {
        if self.lifting.get()
            || self.closing.get()
            || self.fullscreen.get()
            || self.flight.borrow().is_some()
        {
            return;
        }
        // A sleeping restored tab has no live controller yet. Leave its
        // normal on-drop activation in place. Never load a URL for a preview.
        if tab.page().is_none() && self.tabs.borrow().len() > 1 {
            return;
        }
        self.lifting.set(true);
        let result = self.lift(tab, p);
        self.lifting.set(false);
        if let Ok(Some(state)) = result {
            self.flight.replace(Some(state));
            // Synchronous COM calls can dispatch WM_CANCELMODE or steal capture.
            if self.drag.borrow().is_none() || self.closing.get() {
                self.finish_flight(tab, None, None);
            }
        }
    }

    fn lift(&self, tab: &Rc<Tab>, p: POINT) -> Result<Option<Flight>> {
        let Some(index) = self.tabs.borrow().iter().position(|t| Rc::ptr_eq(t, tab)) else {
            return Ok(None);
        };
        let grab = grab_x(
            &self.layout(),
            index,
            self.press_at.get().x as f32 / self.scale.get(),
        );
        let active = self
            .current()
            .map(|t| Rc::downgrade(&t))
            .unwrap_or_default();
        if self.tabs.borrow().len() == 1 {
            let Some(frame) = app_for(self.hwnd) else {
                return Ok(None);
            };
            let mut placed = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            unsafe {
                GetWindowPlacement(self.hwnd, &mut placed)?;
            }
            self.floating.set(Some(self.hwnd));
            if unsafe { IsZoomed(self.hwnd) }.as_bool() {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                }
            }
            self.redraw();
            return Ok(Some(Flight {
                window: Rc::downgrade(&frame),
                active,
                index,
                grab,
                restore: Some(placed),
            }));
        }
        let Some(env) = self.environment.get() else {
            return Ok(None);
        };
        let mut r = RECT::default();
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            GetWindowRect(self.hwnd, &mut r)?;
            GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info).ok()?;
        }
        let max = unsafe { IsZoomed(self.hwnd) }.as_bool();
        let work = info.rcWork;
        let width = (if max {
            self.px(1280.)
        } else {
            r.right - r.left
        })
        .min(work.right - work.left);
        let height = (if max { self.px(840.) } else { r.bottom - r.top })
            .min((work.bottom - work.top - self.px(54.)).max(self.px(440.)));
        let mut at = follow_at(p, self.scale.get(), grab, false);
        if motion::animate() {
            at.y += self.px(32.);
        }
        let draft = create_window(
            self.shared.clone(),
            None,
            Some(env.clone()),
            None,
            Some([at.x, at.y, width, height, 0]),
            interface::Chrome::new()?,
        )?;
        let frame = draft.browser.clone();
        let _scope = enter_app(&frame);
        draft.prepare()?;
        if self.drag.borrow().is_none() || self.closing.get() {
            return Ok(None);
        }
        frame.floating.set(Some(self.hwnd));
        self.transfer_tab(tab, &frame, 0, Transfer::Lift(draft))?;
        if !frame.is_current(tab) {
            return Ok(None);
        }
        Ok(Some(Flight {
            window: Rc::downgrade(&frame),
            active,
            index,
            grab,
            restore: None,
        }))
    }

    pub(crate) fn track_flight(&self, p: POINT, first: bool, docking: bool) {
        let Some(frame) = self.held_frame() else {
            return;
        };
        let Some(grab) = self.flight.borrow().as_ref().map(|s| s.grab) else {
            return;
        };
        let changing = frame.motion.dock.replace(docking) != docking;
        if changing {
            frame.redraw();
        }
        frame.follow_pointer(
            follow_at(p, frame.scale.get(), grab, docking),
            first,
            changing,
        );
    }

    pub(crate) fn finish_flight(
        &self,
        tab: &Rc<Tab>,
        p: Option<POINT>,
        target: Option<(Rc<App>, usize)>,
    ) {
        let Some(state) = self.flight.take() else {
            return;
        };
        let Some(frame) = state.window.upgrade().filter(|w| !w.closing.get()) else {
            return;
        };
        let _scope = enter_app(&frame);
        frame.motion.stop_arrival(frame.hwnd);
        frame.motion.dock.set(false);
        let split = state.restore.is_none();
        let undo = p.is_none();
        let receiver = if undo && split {
            app_for(self.hwnd).map(|a| (a, state.index))
        } else {
            target
        };
        if let Some((dest, slot)) = receiver {
            let kind = if undo {
                Transfer::Undo(state.active.upgrade())
            } else {
                Transfer::Dock
            };
            let moved = with_app(&dest, || frame.transfer_tab(tab, &dest, slot, kind));
            if moved.is_ok() && dest.tabs.borrow().iter().any(|t| Rc::ptr_eq(t, tab)) {
                frame.floating.set(None);
                if frame.tabs.borrow().is_empty() {
                    unsafe {
                        let _ = ShowWindow(frame.hwnd, SW_HIDE);
                    }
                } else if split {
                    frame.register_frame();
                }
                dest.save_session();
                return;
            }
            // If COM refuses a transfer, preserve the live document in the
            // floating frame rather than destroying it on a failed rollback.
            frame.post(Command::Notice(
                "Fliken gick inte att flytta tillbaka. Den är kvar i sitt eget fönster.",
            ));
        }
        frame.floating.set(None);
        if split {
            frame.register_frame();
        }
        if undo && let Some(place) = state.restore {
            unsafe {
                let _ = SetWindowPlacement(frame.hwnd, &place);
            }
            frame.redraw();
            return;
        }
        if let Some(pointer) = p {
            frame.land(pointer, state.grab, split.then_some(self));
        }
        if !frame.tabs.borrow().is_empty() {
            unsafe {
                let _ = SetForegroundWindow(frame.hwnd);
            }
            if frame.is_current(tab) {
                if *tab.url.borrow() == HOME {
                    frame.focus_address();
                } else {
                    tab.focus();
                }
                tab.moved();
            }
            frame.redraw();
            frame.save_session();
        }
    }

    fn land(&self, pointer: POINT, grab: f32, source: Option<&App>) {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut r = RECT::default();
        unsafe {
            if !GetMonitorInfoW(
                MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .as_bool()
                || GetWindowRect(self.hwnd, &mut r).is_err()
            {
                return;
            }
        }
        let mut work = info.rcWork;
        if let Some(source) = source {
            let mut origin = RECT::default();
            if unsafe { GetWindowRect(source.hwnd, &mut origin) }.is_ok()
                && origin.left < work.right
                && origin.right > work.left
                && pointer.y >= origin.top + source.px(chrome::TAB_ROW_HEIGHT)
            {
                work = expose_strip(
                    work,
                    origin.top.max(work.top),
                    source.px(52.),
                    self.px(440.),
                );
            }
        }
        // Keep the grab point stable. Clamp only on release so every window
        // ends up entirely on the chosen monitor, even at its edges.
        let pos = window_at(
            pointer,
            work,
            r.right - r.left,
            r.bottom - r.top,
            (self.px(grab), 0),
        );
        if pos[2] != r.right - r.left || pos[3] != r.bottom - r.top {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    pos[2],
                    pos[3],
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        self.settle(POINT {
            x: pos[0],
            y: pos[1],
        });
    }
}

#[test]
fn grip_uses_the_dragged_tab_on_all_displays() {
    let l = Layout::new(1920., 0, 4, 0);
    assert_eq!(grab_x(&l, 2, 550.), 60.);
    for scale in [1., 1.25, 1.5, 2.] {
        let p = POINT { x: -1030, y: -250 };
        let f = follow_at(p, scale, 60., false);
        assert!(f.y > p.y);
        assert_eq!(p.x - f.x, (60. * scale).round() as i32);
        assert!(follow_at(p, scale, 60., true).y >= p.y + (scale * chrome::TAB_ROW_HEIGHT) as i32);
        let moved = follow_at(
            POINT {
                x: p.x + 72,
                y: p.y - 36,
            },
            scale,
            60.,
            false,
        );
        assert_eq!((moved.x - f.x, moved.y - f.y), (72, -36));
    }
}
