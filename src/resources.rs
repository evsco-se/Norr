//! Windows low-memory notifications and tab retirement. All controller work runs
//! on the window thread. The OS thread pool only posts a message on transitions.
use crate::{App, Tab};
use std::{cell::Cell, rc::Rc, time::Duration};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, WPARAM},
        System::{
            Memory::{
                CreateMemoryResourceNotification, HighMemoryResourceNotification,
                LowMemoryResourceNotification, QueryMemoryResourceNotification,
            },
            Threading::{
                CreateThreadpoolWait, PTP_CALLBACK_INSTANCE, PTP_WAIT, SetThreadpoolWait,
                WaitForThreadpoolWaitCallbacks,
            },
        },
        UI::WindowsAndMessaging::{PostMessageW, WM_APP},
    },
    core::{BOOL, Owned, Result},
};

pub(super) const PRESSURE_CHANGED: u32 = WM_APP + 17;

// Do not repeatedly signal a manual-reset event. Wait for recovery after a
// warning and rearm for the next warning only once memory is plentiful again.
pub(super) struct Pressure {
    wait: Owned<PTP_WAIT>,
    low: Owned<HANDLE>,
    recovered: Owned<HANDLE>,
    waiting_for_recovery: Cell<bool>,
}

impl Pressure {
    pub fn watch(hwnd: HWND) -> Result<Self> {
        unsafe extern "system" fn notify(
            _: PTP_CALLBACK_INSTANCE,
            target: *mut std::ffi::c_void,
            _: PTP_WAIT,
            _: u32,
        ) {
            // The context is the HWND value itself, never a pointer to Rust data.
            let _ =
                unsafe { PostMessageW(Some(HWND(target)), PRESSURE_CHANGED, WPARAM(0), LPARAM(0)) };
        }
        unsafe {
            let low = Owned::new(CreateMemoryResourceNotification(
                LowMemoryResourceNotification,
            )?);
            let recovered = Owned::new(CreateMemoryResourceNotification(
                HighMemoryResourceNotification,
            )?);
            let wait = Owned::new(CreateThreadpoolWait(Some(notify), Some(hwnd.0), None)?);
            SetThreadpoolWait(*wait, Some(*low), None);
            Ok(Self {
                wait,
                low,
                recovered,
                waiting_for_recovery: Cell::new(false),
            })
        }
    }

    fn low_now(&self) -> bool {
        let mut flag = BOOL::default();
        unsafe { QueryMemoryResourceNotification(*self.low, &mut flag) }.is_ok() && flag.as_bool()
    }

    fn rearm(&self) -> bool {
        // A window message alone is never authorization to unload tabs.
        let low = self.low_now();
        self.waiting_for_recovery.set(low);
        let event = if low { *self.recovered } else { *self.low };
        unsafe { SetThreadpoolWait(*self.wait, Some(event), None) };
        low
    }
}

impl Drop for Pressure {
    fn drop(&mut self) {
        unsafe {
            SetThreadpoolWait(*self.wait, None, None);
            WaitForThreadpoolWaitCallbacks(*self.wait, true);
        }
    }
}

fn discard_delay(minutes: u32, pressure: bool) -> Option<Duration> {
    if pressure {
        // Leave recently switched tabs alone, even during a warning.
        Some(Duration::from_secs(30))
    } else {
        (minutes != 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
    }
}

impl App {
    pub(super) fn memory_changed(&self) {
        if self.pressure.as_ref().is_some_and(Pressure::rearm) {
            self.manage_idle_tabs();
        }
    }

    pub(super) fn manage_idle_tabs(&self) {
        if self.closing.get()
            || self.tabs.borrow().len() <= 1
            || self.lifting.get()
            || self.floating.get().is_some()
            || self.drag.borrow().is_some()
        {
            return;
        }
        let (idle, discard) = {
            let s = self.settings.borrow();
            if !s.sleep_tabs {
                return;
            }
            let pressure = s.discard_pressure
                && self
                    .pressure
                    .as_ref()
                    .is_some_and(|p| p.waiting_for_recovery.get() && p.low_now());
            let seconds = if pressure { 30 } else { s.sleep_after };
            (
                Duration::from_secs(seconds.into()),
                discard_delay(s.discard_after, pressure),
            )
        };
        // Clone only live candidates. A restored session can contain hundreds
        // of dormant tabs and needs no allocations here until a tab is hidden.
        let candidates: Vec<_> = self
            .tabs
            .borrow()
            .iter()
            .enumerate()
            .filter(|(i, tab)| {
                *i != self.active.get()
                    && tab.ready_for_sleep(idle)
                    && (!tab.sleeping.get() || discard.is_some())
            })
            .map(|(i, tab)| (i, tab.clone()))
            .collect();
        let mut changed = false;
        for (index, tab) in candidates {
            // A COM callback can have selected, closed or moved an earlier tab.
            let current = || {
                index != self.active.get()
                    && self
                        .tabs
                        .borrow()
                        .get(index)
                        .is_some_and(|t| Rc::ptr_eq(t, &tab))
            };
            if !current() {
                continue;
            }
            if !tab.sleeping.get() {
                tab.maybe_sleep(idle);
                continue;
            }
            let Some(delay) = discard else { continue };
            if !tab.can_discard(delay)
                || self.downloads.borrow().active()
                || self.panel.running()
                || self.requires_private(&tab.url.borrow())
            {
                continue;
            }
            if !tab.confirmed_suspended() {
                tab.wake();
                continue;
            }
            if !current() || !tab.can_discard(delay) {
                continue;
            }
            let fresh = Tab::dormant(
                tab.url.borrow().clone(),
                tab.title.borrow().clone(),
                false,
                tab.pinned.get(),
            );
            fresh.favicon.adopt(&tab.favicon);
            fresh.muted.set(tab.muted.get());
            self.tabs.borrow_mut()[index] = fresh;
            tab.close();
            changed = true;
        }
        if changed {
            self.redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pressure_is_independent_of_timed_discard() {
        assert_eq!(discard_delay(0, false), None);
        assert_eq!(discard_delay(15, false), Some(Duration::from_secs(900)));
        for configured in [0, 15, 240] {
            assert_eq!(
                discard_delay(configured, true),
                Some(Duration::from_secs(30))
            );
        }
        let mut settings = crate::Settings::default();
        assert!(settings.discard_pressure);
        settings.set("discard_pressure", &false.into()).unwrap();
        assert!(!settings.discard_pressure);
    }
}
