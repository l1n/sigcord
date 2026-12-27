//! App lock on a Mac: LocalAuthentication's check, word of when sigcord
//! goes behind another app and when the Mac locks or sleeps, and our
//! windows' pictures. All on the main thread, GPUI's.

use super::check::Check;
use block2::RcBlock;
use guild_core::app_lock::{Able, Answer, Do};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSError, NSString};
use std::cell::RefCell;
use std::ptr::{null_mut, NonNull};
use std::sync::Mutex;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

#[link(name = "LocalAuthentication", kind = "framework")]
extern "C" {}

/// LAPolicyDeviceOwnerAuthentication: Touch ID, or the account's password.
const OWNER: isize = 2;

/// Touch ID or this account's password.
#[derive(Default)]
pub struct LocalAuthentication {
    up: RefCell<Option<Retained<AnyObject>>>,
}

fn context() -> Retained<AnyObject> {
    // SAFETY: a plain `new` of a class the framework above has.
    unsafe { msg_send![class!(LAContext), new] }
}

impl Check for LocalAuthentication {
    fn able(&self) -> Able {
        let mut error: *mut NSError = null_mut();
        // SAFETY: as declared (BOOL, NSInteger, NSError **); asks nobody.
        let can: bool = unsafe { msg_send![&*context(), canEvaluatePolicy: OWNER, error: &mut error] };
        // SAFETY: an autoreleased error, or nil.
        let code = unsafe { error.as_ref() }.map(|e| e.code());
        // Anything else that stops it isn't "no password".
        if !can && code == Some(PASSCODE_NOT_SET) {
            Able::NotSetUp
        } else {
            Able::Yes
        }
    }

    fn ask(&self, reason: &'static str) -> oneshot::Receiver<Answer> {
        let (tx, rx) = oneshot::channel();
        let tx = Mutex::new(Some(tx));
        let context = context();
        // On a queue of the system's own.
        let answered = RcBlock::new(move |ok: Bool, error: *mut NSError| {
            // SAFETY: an error that lives as long as this call, or nil.
            let code = unsafe { error.as_ref() }.map(|e| e.code());
            if let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = tx.send(answer(ok.as_bool(), code));
            }
        });
        // SAFETY: as declared; the block is copied, and holds only Send things.
        unsafe {
            let _: () = msg_send![&*context, evaluatePolicy: OWNER, localizedReason: &*NSString::from_str(reason), reply: &*answered];
        }
        *self.up.borrow_mut() = Some(context);
        rx
    }

    fn take_down(&self) {
        if let Some(c) = self.up.borrow_mut().take() {
            // SAFETY: closes its dialog, if it's still up.
            unsafe {
                let _: () = msg_send![&*c, invalidate];
            }
        }
    }
}

const PASSCODE_NOT_SET: isize = -5;

fn answer(ok: bool, code: Option<isize>) -> Answer {
    match (ok, code) {
        (true, _) => Answer::Yes,
        // Failed; cancelled by them, by asking for the password there's
        // none of, by the system, by us; invalidated.
        (_, Some(-1 | -2 | -3 | -4 | -9 | -10)) => Answer::No,
        (_, Some(PASSCODE_NOT_SET)) => Answer::NotSetUp,
        _ => Answer::Later,
    }
}

/// Say when sigcord comes to the front and goes behind, and when the Mac
/// locks, sleeps or changes to somebody else's session. Told after the
/// event, not in it: hiding the app says so in the middle of our own update.
pub fn watch(said: UnboundedSender<Do>) {
    // SAFETY: the shared centers, on the main thread, where AppKit is.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSNotificationCenter), defaultCenter];
        on(&app, "NSApplicationDidBecomeActiveNotification", Do::InSight { call: false }, &said);
        on(&app, "NSApplicationDidResignActiveNotification", Do::OutOfSight, &said);
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        let workspace: Retained<AnyObject> = msg_send![&*workspace, notificationCenter];
        on(&workspace, "NSWorkspaceWillSleepNotification", Do::SystemLocked, &said);
        on(&workspace, "NSWorkspaceSessionDidResignActiveNotification", Do::SystemLocked, &said);
        let everyone: Retained<AnyObject> = msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
        on(&everyone, "com.apple.screenIsLocked", Do::SystemLocked, &said);
        // In front already, it isn't said again.
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let front: bool = msg_send![&*app, isActive];
        if front {
            let _ = said.send(Do::InSight { call: false });
        }
    }
}

/// `what` is said each time `center` posts `name`, from now on.
fn on(center: &AnyObject, name: &str, what: Do, said: &UnboundedSender<Do>) {
    let said = said.clone();
    let heard = RcBlock::new(move |_: NonNull<AnyObject>| {
        let _ = said.send(what);
    });
    // SAFETY: as declared; the center copies the block. What it returns is
    // only for taking the observer out again, which we never do: the center
    // keeps it.
    unsafe {
        let _: Retained<AnyObject> = msg_send![center, addObserverForName: &*NSString::from_str(name), object: null_mut::<AnyObject>(), queue: null_mut::<AnyObject>(), usingBlock: &*heard];
    }
}

/// GPUI's windows.
#[cfg_attr(test, allow(dead_code))]
fn windows() -> Vec<Retained<AnyObject>> {
    let Some(ours) = AnyClass::get(c"GPUIWindow") else { return vec![] };
    // SAFETY: on the main thread; NSApp and its windows exist while the app
    // runs (checked for nil).
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let Some(app) = app.as_ref() else { return vec![] };
        let all: Option<Retained<AnyObject>> = msg_send![app, windows];
        let Some(all) = all else { return vec![] };
        let n: usize = msg_send![&*all, count];
        (0..n)
            .map(|i| -> Retained<AnyObject> { msg_send![&*all, objectAtIndex: i] })
            .filter(|w| -> bool { msg_send![&**w, isKindOfClass: ours] })
            .collect()
    }
}

/// Ask macOS to leave our windows out of screenshots and shared screens
/// (NSWindow.sharingType = none), or let them back in.
#[cfg_attr(test, allow(dead_code))]
pub fn private(on: bool) {
    // NSWindowSharingNone = 0, NSWindowSharingReadOnly = 1.
    let kind: usize = if on { 0 } else { 1 };
    for w in windows() {
        // SAFETY: as declared, on the main thread.
        unsafe {
            let _: () = msg_send![&*w, setSharingType: kind];
        }
    }
}

thread_local! {
    static COVERS: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(vec![]) };
}

/// A plain view over each window's content, till [`drawn`]; and the app's
/// icon for one in the Dock, whose picture macOS keeps, till it's open.
#[cfg_attr(test, allow(dead_code))]
pub fn cover(on: bool) {
    drawn();
    // SAFETY: AppKit's views and windows, on the main thread, as declared.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let icon: Option<Retained<AnyObject>> = if on { msg_send![&*app, applicationIconImage] } else { None };
        for w in windows() {
            let _: () = msg_send![&*w, setMiniwindowImage: icon.as_deref()];
            let content: Option<Retained<AnyObject>> = msg_send![&*w, contentView];
            let Some(content) = content.filter(|_| on) else { continue };
            // A box, filled: a bare view would need a layer and a CGColor.
            let bounds: CGRect = msg_send![&*content, bounds];
            let new: Allocated<AnyObject> = msg_send![class!(NSBox), alloc];
            let view: Retained<AnyObject> = msg_send![new, initWithFrame: bounds];
            // NSBoxCustom, NSNoTitle, no border.
            let _: () = msg_send![&*view, setBoxType: 4usize];
            let _: () = msg_send![&*view, setTitlePosition: 0usize];
            let _: () = msg_send![&*view, setBorderWidth: 0f64];
            let colour: Retained<AnyObject> = msg_send![class!(NSColor), windowBackgroundColor];
            let _: () = msg_send![&*view, setFillColor: &*colour];
            // Its width and height follow the window's.
            let _: () = msg_send![&*view, setAutoresizingMask: 18usize];
            let _: () = msg_send![&*content, addSubview: &*view];
            COVERS.with_borrow_mut(|c| c.push(view));
        }
    }
}

/// The lock's on the screen: the covers go.
#[cfg_attr(test, allow(dead_code))]
pub fn drawn() {
    for view in COVERS.take() {
        // SAFETY: a view of ours, on the main thread.
        unsafe {
            let _: () = msg_send![&*view, removeFromSuperview];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn what_its_answers_mean() {
        assert_eq!(answer(true, None), Answer::Yes);
        assert_eq!([-1, -2, -4, -9].map(|c| answer(false, Some(c))), [Answer::No; 4], "wrong, or cancelled");
        assert_eq!(answer(false, Some(-5)), Answer::NotSetUp);
        // Locked out of Touch ID, in a remote session: never "no password".
        assert_eq!([Some(-8), Some(-1004), Some(-6), None].map(|c| answer(false, c)), [Answer::Later; 4]);
    }

    /// Through a center of our own: nothing reaches the Mac's.
    #[test]
    fn hears_what_the_mac_says() {
        let (said, mut heard) = tokio::sync::mpsc::unbounded_channel();
        // SAFETY: a private NSNotificationCenter, posted to on this thread.
        unsafe {
            let center: Retained<AnyObject> = msg_send![class!(NSNotificationCenter), new];
            on(&center, "sg-sleeps", Do::SystemLocked, &said);
            on(&center, "sg-behind", Do::OutOfSight, &said);
            for name in ["sg-behind", "sg-other", "sg-sleeps", "sg-sleeps"] {
                let _: () = msg_send![&*center, postNotificationName: &*NSString::from_str(name), object: null_mut::<AnyObject>()];
            }
        }
        drop(said);
        assert_eq!(std::iter::from_fn(|| heard.try_recv().ok()).collect::<Vec<_>>(), [Do::OutOfSight, Do::SystemLocked, Do::SystemLocked]);
    }
}
