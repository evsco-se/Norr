//! Verify a single privileged panel action using Windows Hello.
//! The UI thread remains free to service the window that owns the prompt.

use std::sync::Mutex;
use windows::{
    Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
    },
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
        System::WinRT::{
            IUserConsentVerifierInterop, RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::{HSTRING, Result, factory},
};
use windows_future::IAsyncOperation;

// Window messages are notifications, never proof of verification. Only the
// most recent request can succeed and its result is consumed at most once.
#[derive(PartialEq)]
enum Approval {
    Idle,
    Pending(usize),
    Verified(usize),
}
static APPROVAL: Mutex<Approval> = Mutex::new(Approval::Idle);

impl Approval {
    fn finish(&mut self, request: usize, success: bool) -> bool {
        if *self != Self::Pending(request) {
            return false;
        }
        *self = if success {
            Self::Verified(request)
        } else {
            Self::Idle
        };
        success
    }

    fn take(&mut self, request: usize) -> bool {
        if *self != Self::Verified(request) {
            return false;
        }
        *self = Self::Idle;
        true
    }
}

pub fn request_id() -> Option<usize> {
    let mut bytes = [0; size_of::<usize>()];
    // SAFETY: null handle selects the system RNG and the output is writable.
    if unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
        return None;
    }
    let id = usize::from_le_bytes(bytes);
    (id != 0).then_some(id)
}

pub fn verified(request: usize) -> bool {
    APPROVAL
        .lock()
        .is_ok_and(|mut approval| approval.take(request))
}

fn verify_on_worker(hwnd: HWND, message: &'static str) -> Result<bool> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: created only after RoInitialize succeeds on this thread.
            unsafe { RoUninitialize() };
        }
    }

    // SAFETY: this is a fresh worker thread. Drop WinRT objects before the
    // apartment, including on early returns and failed verification.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    if UserConsentVerifier::CheckAvailabilityAsync()?.join()?
        != UserConsentVerifierAvailability::Available
    {
        return Ok(false);
    }
    let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    let prompt = HSTRING::from(message);
    // SAFETY: the owner is the browser's top-level window. The interop
    // method returns an operation with UserConsentVerificationResult.
    let operation = unsafe {
        verifier
            .RequestVerificationForWindowAsync::<IAsyncOperation<UserConsentVerificationResult>>(
                hwnd, &prompt,
            )?
    };
    Ok(operation.join()? == UserConsentVerificationResult::Verified)
}

fn reply(hwnd: HWND, request: usize, msg: u32, success: bool) {
    let approved = APPROVAL
        .lock()
        .is_ok_and(|mut approval| approval.finish(request, success));
    // SAFETY: only scalar values cross the message queue. If the owner has
    // closed, an undelivered result never grants access to a password.
    if unsafe { PostMessageW(Some(hwnd), msg, WPARAM(request), LPARAM(approved as isize)) }.is_err()
    {
        // Clear any undeliverable approval without affecting a new request.
        let _ = verified(request);
    }
}

pub fn verify(hwnd: HWND, request: usize, msg: u32, message: &'static str) {
    let started = APPROVAL
        .lock()
        .map(|mut approval| *approval = Approval::Pending(request))
        .is_ok();
    if !started || request == 0 || hwnd.0.is_null() {
        reply(hwnd, request, msg, false);
        return;
    }
    // Transfer only the opaque window handle. Keep all WinRT objects local
    // to the worker that created them.
    let handle = hwnd.0 as usize;
    let worker = std::thread::Builder::new()
        .name("norr-hello".into())
        .spawn(move || {
            let owner = HWND(handle as *mut _);
            let verified = matches!(
                std::panic::catch_unwind(|| verify_on_worker(owner, message)),
                Ok(Ok(true))
            );
            reply(owner, request, msg, verified);
        });
    if worker.is_err() {
        reply(hwnd, request, msg, false);
    }
}

#[test]
fn only_the_current_verified_request_grants_access_once() {
    let mut state = Approval::Pending(10);
    assert!(!state.take(10));
    assert!(!state.finish(10, false));
    assert!(!state.take(10));
    state = Approval::Pending(11);
    assert!(!state.finish(10, true));
    assert!(state.finish(11, true));
    assert!(!state.take(10));
    assert!(state.take(11));
    assert!(!state.take(11));
    assert!(!state.finish(11, true));
}
