//! The real window follows every captured mouse move, even at high refresh
//! rates. A short independent ease lifts and settles the frame. The WebView
//! stays the same size, with no screenshot or page resize per frame.
use super::*;
use std::time::Instant;
use windows::Win32::Foundation::POINT;

pub(super) const TIMER: usize = 3;
const LIFT_MS: f32 = 152.;
const SETTLE_MS: f32 = 162.;
const STRIP_MS: f32 = 185.;

fn progress(ms: f32, duration: f32) -> f32 {
    let t = (ms / duration).clamp(0., 1.);
    1. - (1. - t).powi(3)
}
fn elapsed(start: Instant, duration: f32) -> f32 {
    progress(start.elapsed().as_secs_f32() * 1000., duration)
}
pub(super) fn animate() -> bool {
    let mut enabled = 0i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
        .is_ok()
            && enabled != 0
    }
}
#[derive(Clone, Copy)]
struct Strip {
    start: Instant,
    removal: Option<(Layout, usize)>,
}
#[derive(Clone, Copy)]
struct Slide {
    start: Instant,
    duration: f32,
    to: POINT,
    delta: POINT,
}
impl Slide {
    fn position(self, t: f32) -> POINT {
        POINT {
            x: self.to.x + ((1. - t) * self.delta.x as f32).round() as i32,
            y: self.to.y + ((1. - t) * self.delta.y as f32).round() as i32,
        }
    }
}

#[derive(Default)]
pub(super) struct Motion {
    strip: Cell<Option<Strip>>,
    slide: Cell<Option<Slide>>,
    ticking: Cell<bool>,
    pub dock: Cell<bool>,
}

fn position(hwnd: HWND, p: POINT) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            p.x,
            p.y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}
impl Motion {
    pub fn animation(&self) -> Option<chrome::StripAnimation> {
        self.strip.get().map(|a| chrome::StripAnimation {
            progress: elapsed(a.start, STRIP_MS),
            removal: a.removal,
        })
    }
    fn timer(&self, hwnd: HWND) {
        let needed = self.strip.get().is_some() || self.slide.get().is_some();
        if self.ticking.get() == needed {
            return;
        }
        if needed {
            if unsafe { SetTimer(Some(hwnd), TIMER, 12, None) } != 0 {
                self.ticking.set(true);
            } else {
                self.strip.set(None);
                if let Some(s) = self.slide.take() {
                    position(hwnd, s.to);
                }
            }
        } else {
            self.ticking.set(false);
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER);
            }
        }
    }
    pub fn stop_arrival(&self, hwnd: HWND) {
        self.slide.set(None);
        if self.strip.take().is_some()
            && let Some(a) = app_for(hwnd)
        {
            a.redraw();
        }
        self.timer(hwnd);
    }
}

impl App {
    fn animate_strip(&self, removal: Option<(Layout, usize)>) {
        if animate() {
            self.motion.strip.set(Some(Strip {
                start: Instant::now(),
                removal,
            }));
            self.motion.timer(self.hwnd);
        }
        self.redraw();
    }
    pub(super) fn animate_departure(&self, previous: Layout, index: usize) {
        self.animate_strip(Some((previous, index)));
    }
    pub(super) fn animate_arrival(&self, new_window: bool) {
        self.animate_strip(None);
        if new_window && self.motion.strip.get().is_some() {
            let mut r = RECT::default();
            if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() {
                let to = POINT {
                    x: r.left,
                    y: r.top,
                };
                self.slide_from(
                    POINT {
                        x: to.x,
                        y: to.y + self.px(28.),
                    },
                    to,
                    LIFT_MS,
                );
            }
        }
    }
    fn slide_from(&self, from: POINT, to: POINT, duration: f32) {
        self.motion.slide.set(Some(Slide {
            start: Instant::now(),
            duration,
            to,
            delta: POINT {
                x: from.x - to.x,
                y: from.y - to.y,
            },
        }));
        self.motion.timer(self.hwnd);
        self.step_slide();
    }
    pub(super) fn follow_pointer(&self, to: POINT, first: bool, changing_dock: bool) {
        if changing_dock && animate() {
            // The grab moves away from the destination strip as it lights up.
            // Retarget from the current offset to avoid a jump on reversal.
            let mut r = RECT::default();
            if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() {
                self.slide_from(POINT { x: to.x, y: r.top }, to, 118.);
            } else {
                position(self.hwnd, to);
            }
        } else if first && animate() {
            self.slide_from(
                POINT {
                    x: to.x,
                    y: to.y + self.px(32.),
                },
                to,
                LIFT_MS,
            );
        } else if let Some(mut sliding) = self.motion.slide.get() {
            // Moving the destination rather than restarting the easing curve
            // keeps the window locked to the pointer even on rapid reversals.
            sliding.to = to;
            self.motion.slide.set(Some(sliding));
            self.step_slide();
        } else {
            position(self.hwnd, to);
        }
    }
    pub(super) fn settle(&self, to: POINT) {
        let mut r = RECT::default();
        self.motion.stop_arrival(self.hwnd);
        if animate() && unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() {
            self.slide_from(
                POINT {
                    x: r.left,
                    y: r.top,
                },
                to,
                SETTLE_MS,
            );
        } else {
            position(self.hwnd, to);
        }
    }
    fn step_slide(&self) {
        let Some(s) = self.motion.slide.get() else {
            return;
        };
        let t = elapsed(s.start, s.duration);
        if t >= 1. {
            self.motion.slide.set(None);
        }
        if !self.minimized.get()
            && !self.fullscreen.get()
            && !unsafe { IsZoomed(self.hwnd) }.as_bool()
        {
            position(self.hwnd, s.position(t));
        }
    }
    pub(super) fn motion_tick(&self) {
        self.step_slide();
        if let Some(a) = self.motion.strip.get() {
            if elapsed(a.start, STRIP_MS) >= 1. {
                self.motion.strip.set(None);
            }
            self.redraw();
        }
        self.motion.timer(self.hwnd);
    }
}
#[test]
fn easing_has_no_overshoot_or_tail() {
    for duration in [LIFT_MS, SETTLE_MS, STRIP_MS] {
        assert_eq!(progress(0., duration), 0.);
        assert_eq!(progress(duration * 1.1, duration), 1.);
        let steps: Vec<_> = (0..=100)
            .map(|i| progress(duration * i as f32 / 100., duration))
            .collect();
        assert!(steps.windows(2).all(|s| s[0] <= s[1] && s[1] <= 1.));
        assert!(steps[50] > 0.75);
    }
}
#[test]
fn window_tracks_pointer_without_resetting_lift() {
    let mut slide = Slide {
        start: Instant::now(),
        duration: LIFT_MS,
        to: POINT { x: -120, y: 50 },
        delta: POINT { x: 0, y: 32 },
    };
    let p = slide.position(0.5);
    slide.to = POINT { x: 300, y: -50 };
    let q = slide.position(0.5);
    assert_eq!((q.x - p.x, q.y - p.y), (420, -100));
    assert_eq!(slide.position(1.), slide.to);
}
