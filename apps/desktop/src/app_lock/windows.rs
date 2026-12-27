//! App lock on Windows: Windows Hello's check, word of when another app
//! comes to the front and when the PC locks or sleeps, and our windows'
//! pictures. The hooks answer on the thread that set them, GPUI's, whose
//! loop delivers them.

use super::check::Check;
use guild_core::app_lock::{Able, Answer, Do};
use std::cell::RefCell;
use tokio::sync::{mpsc::UnboundedSender, oneshot};
use windows::core::{factory, w, BOOL, HSTRING};
use windows::Security::Credentials::UI::{UserConsentVerificationResult as Verified, UserConsentVerifier, UserConsentVerifierAvailability as Available};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterSuspendResumeNotification;
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, EnumThreadWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, RegisterClassW, SetWindowDisplayAffinity, DEVICE_NOTIFY_WINDOW_HANDLE,
    EVENT_SYSTEM_FOREGROUND, HWND_MESSAGE, PBT_APMSUSPEND, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE, WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
    WNDCLASSW, WTS_CONSOLE_DISCONNECT, WTS_SESSION_LOCK,
};
use windows_future::IAsyncOperation;

/// The PIN, a fingerprint or the face, over our window.
#[derive(Default)]
pub struct Hello {
    up: RefCell<Option<IAsyncOperation<Verified>>>,
}

impl Check for Hello {
    fn able(&self) -> Able {
        // On a thread of its own: waiting for it here would wait for this
        // thread's own messages. Wine, and Windows without Hello's service,
        // have no such class.
        let asked = std::thread::spawn(|| UserConsentVerifier::CheckAvailabilityAsync().map(|op| op.join())).join();
        match asked {
            Ok(Ok(Ok(a))) => able(a),
            // It's there, and couldn't say now.
            Ok(Ok(Err(_))) => Able::Yes,
            Ok(Err(_)) | Err(_) => Able::Never,
        }
    }

    fn ask(&self, reason: &'static str) -> oneshot::Receiver<Answer> {
        let (tx, rx) = oneshot::channel();
        // The question goes over this window, and to the front with it.
        let over = ours().first().copied().unwrap_or_default();
        // SAFETY: a window of ours, on its own thread.
        let asked = factory::<UserConsentVerifier, IUserConsentVerifierInterop>().and_then(|f| unsafe { f.RequestVerificationForWindowAsync::<IAsyncOperation<Verified>>(over, &HSTRING::from(reason)) });
        match asked {
            Ok(op) => {
                let said = op.when(move |r| {
                    let _ = tx.send(r.map_or(Answer::Later, answer));
                });
                if said.is_ok() {
                    *self.up.borrow_mut() = Some(op);
                }
            }
            Err(e) => {
                tracing::warn!("Windows Hello couldn't ask: {e}");
                let _ = tx.send(Answer::Later);
            }
        }
        rx
    }

    fn take_down(&self) {
        if let Some(op) = self.up.borrow_mut().take() {
            let _ = op.Cancel();
        }
    }
}

fn able(a: Available) -> Able {
    match a {
        // Busy: there is one.
        Available::Available | Available::DeviceBusy => Able::Yes,
        _ => Able::NotSetUp,
    }
}

fn answer(r: Verified) -> Answer {
    match r {
        Verified::Verified => Answer::Yes,
        Verified::Canceled => Answer::No,
        Verified::DeviceNotPresent | Verified::NotConfiguredForUser | Verified::DisabledByPolicy => Answer::NotSetUp,
        _ => Answer::Later,
    }
}

/// Our windows on this thread that show.
fn ours() -> Vec<HWND> {
    unsafe extern "system" fn each(w: HWND, all: LPARAM) -> BOOL {
        // SAFETY: the Vec below, for as long as the enumeration runs.
        unsafe {
            if IsWindowVisible(w).as_bool() {
                (*(all.0 as *mut Vec<HWND>)).push(w);
            }
        }
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    // SAFETY: `all` outlives the call.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(&raw mut all as isize)) };
    all
}

/// Leave our windows out of screenshots and shared screens (before Windows
/// 10 2004 they're black there), or let them back in.
#[cfg_attr(test, allow(dead_code))]
pub fn private(on: bool) {
    for w in ours() {
        // SAFETY: a window of this process.
        unsafe {
            if !on {
                let _ = SetWindowDisplayAffinity(w, WDA_NONE);
            } else if SetWindowDisplayAffinity(w, WDA_EXCLUDEFROMCAPTURE).is_err() {
                let _ = SetWindowDisplayAffinity(w, WDA_MONITOR);
            }
        }
    }
}

thread_local! {
    static SAID: RefCell<Option<UnboundedSender<Do>>> = const { RefCell::new(None) };
}

fn say(what: Do) {
    SAID.with_borrow(|s| {
        if let Some(s) = s {
            let _ = s.send(what);
        }
    });
}

/// Say when sigcord comes to the front and goes behind, and when the PC
/// locks, sleeps or changes to somebody else's session.
pub fn watch(said: UnboundedSender<Do>) {
    SAID.set(Some(said));
    // SAFETY: a hook without a module of its own, and a message-only window
    // of a class of ours; both last as long as the app.
    unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front), 0, 0, WINEVENT_OUTOFCONTEXT);
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(told), hInstance: module.into(), lpszClassName: w!("sigcord-app-lock"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(ear) = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None) else { return };
        if let Err(e) = WTSRegisterSessionNotification(ear, NOTIFY_FOR_THIS_SESSION) {
            tracing::warn!("App lock won't hear this PC lock: {e}");
        }
        if let Err(e) = RegisterSuspendResumeNotification(HANDLE(ear.0), DEVICE_NOTIFY_WINDOW_HANDLE) {
            tracing::warn!("App lock won't hear this PC sleep: {e}");
        }
    }
}

unsafe extern "system" fn front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    // Who's in front by now, not when it was said.
    // SAFETY: plain questions; the window may be gone, and is nobody's then.
    let ours = unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
        process == GetCurrentProcessId()
    };
    say(if ours { Do::InSight { call: false } } else { Do::OutOfSight });
}

unsafe extern "system" fn told(w: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let what = wp.0 as u32;
    match message {
        WM_WTSSESSION_CHANGE if what == WTS_SESSION_LOCK || what == WTS_CONSOLE_DISCONNECT => say(Do::SystemLocked),
        WM_POWERBROADCAST if what == PBT_APMSUSPEND => say(Do::SystemLocked),
        _ => {}
    }
    // SAFETY: what we were given.
    unsafe { DefWindowProcW(w, message, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn what_its_answers_mean() {
        assert_eq!([Verified::Verified, Verified::Canceled].map(answer), [Answer::Yes, Answer::No]);
        assert_eq!([Verified::DeviceNotPresent, Verified::NotConfiguredForUser, Verified::DisabledByPolicy].map(answer), [Answer::NotSetUp; 3]);
        assert_eq!([Verified::DeviceBusy, Verified::RetriesExhausted].map(answer), [Answer::Later; 2]);
        assert_eq!([Available::Available, Available::DeviceBusy, Available::NotConfiguredForUser].map(able), [Able::Yes, Able::Yes, Able::NotSetUp]);
    }
}
