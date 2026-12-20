//! Chats' notifications on the Mac, where GPUI's API stops short: a Reply
//! you type in the notification, and the sender's picture.
//!
//! GPUI sets its own `UNUserNotificationCenter` delegate once, when the app
//! first asks it for responses (app.rs, at start), and never again. Right
//! after, `install` puts a thin delegate of ours in front of it: it keeps
//! the text of a typed reply for `take_typed`, then passes every call on to
//! GPUI's unchanged. So GPUI still delivers each response (tag and action)
//! to `notification_response`, and that picks the text up. There's one
//! delegate on the center at a time; ours only adds to GPUI's. If anything
//! ever replaced it, posts fall back to a Reply button that opens the chat,
//! so a text field is never offered where we couldn't read it.
//!
//! Chats' notifications are posted from here, under our own categories.
//! GPUI mustn't post one with buttons meanwhile: registering its category
//! would replace ours (macOS keeps one set per app). Calls, the friend map,
//! event reminders and summaries go through GPUI, without buttons.

use super::{MARK_READ, REPLY};
use block2::RcBlock;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{Bool, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSSet, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction, UNNotificationActionOptions, UNNotificationAttachment,
    UNNotificationCategory, UNNotificationCategoryOptions, UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNTextInputNotificationAction, UNTextInputNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;

/// Mark as Read only (a message request, or a chat we can't post in).
const CHAT: &str = "sigcord-chat";
/// Mark as Read, and Reply typed in the notification.
const CHAT_REPLY: &str = "sigcord-chat-reply";
/// Mark as Read, and a Reply button that opens the chat: for when our
/// delegate isn't the center's, so typed text wouldn't reach us.
const CHAT_OPEN: &str = "sigcord-chat-open";

/// A chat's notification.
pub(super) struct Note {
    /// The chat's group: a newer one replaces it, and responses carry it.
    pub tag: String,
    pub title: String,
    pub body: String,
    /// We may post there: offer Reply.
    pub reply: bool,
    /// The picture to attach (macOS takes the file).
    pub photo: Option<PathBuf>,
}

/// Posts, in order, off the main thread: the center's calls can wait on
/// the notification service.
static POSTER: OnceLock<Sender<Note>> = OnceLock::new();
/// Our delegate's address, to tell whether it's still the center's.
static OURS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The center holds its delegate weakly; this keeps ours (main thread).
    static KEEP: RefCell<Option<Retained<TypedReplies>>> = const { RefCell::new(None) };
}

/// Whether chats' notifications go through here.
pub(super) fn ready() -> bool {
    POSTER.get().is_some()
}

pub(super) fn show(note: Note) {
    if let Some(p) = POSTER.get() {
        let _ = p.send(note);
    }
}

/// Put our delegate in front of GPUI's and start posting. Main thread,
/// after GPUI's delegate is set; false (GPUI's buttons are used) if it
/// isn't.
pub(super) fn install() -> bool {
    if ready() {
        return true;
    }
    autoreleasepool(|_| {
        // UserNotifications aborts outside an app bundle.
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return false;
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let Some(gpui) = center.delegate() else { return false };
        let (tx, rx) = channel::<Note>();
        let worker = std::thread::Builder::new().name("sigcord-notifications".into()).spawn(move || {
            let center = UNUserNotificationCenter::currentNotificationCenter();
            autoreleasepool(|_| setup(&center));
            super::photo::sweep_stale();
            for note in rx {
                autoreleasepool(|_| post(&center, note));
            }
        });
        if let Err(e) = worker {
            tracing::warn!("notifications: no worker thread: {e}");
            return false;
        }
        let ours = TypedReplies::new(gpui);
        center.setDelegate(Some(ProtocolObject::from_ref(&*ours)));
        OURS.store(Retained::as_ptr(&ours) as usize, Ordering::Relaxed);
        KEEP.with(|k| *k.borrow_mut() = Some(ours));
        let _ = POSTER.set(tx);
        true
    })
}

/// Ask once to notify (GPUI asks too, on its first post), and register our
/// categories.
fn setup(center: &UNUserNotificationCenter) {
    let asked = RcBlock::new(|granted: Bool, error: *mut NSError| {
        // SAFETY: when non-null, `error` is a valid NSError for the call.
        if let Some(e) = unsafe { error.as_ref() } {
            tracing::warn!("notification permission: {}", e.localizedDescription());
        } else if !granted.as_bool() {
            tracing::info!("notifications not allowed");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound, &asked);

    let action = |id: &str, title: &str| UNNotificationAction::actionWithIdentifier_title_options(&NSString::from_str(id), &NSString::from_str(title), UNNotificationActionOptions::empty());
    let read = action(MARK_READ, "Mark as Read");
    // No Foreground option: sending doesn't bring the window up.
    let typed = Retained::into_super(UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
        &NSString::from_str(REPLY),
        &NSString::from_str("Reply"),
        UNNotificationActionOptions::empty(),
        &NSString::from_str("Send"),
        &NSString::from_str("Message"),
    ));
    let category = |id: &str, actions: &[Retained<UNNotificationAction>]| {
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(&NSString::from_str(id), &NSArray::from_retained_slice(actions), &NSArray::new(), UNNotificationCategoryOptions::empty())
    };
    let all = [category(CHAT, &[read.clone()]), category(CHAT_REPLY, &[read.clone(), typed]), category(CHAT_OPEN, &[read, action(REPLY, "Reply")])];
    center.setNotificationCategories(&NSSet::from_retained_slice(&all));
}

/// Whether our delegate still gets the center's calls.
fn ours_in_place(center: &UNUserNotificationCenter) -> bool {
    center.delegate().is_some_and(|d| Retained::as_ptr(&d) as *const () as usize == OURS.load(Ordering::Relaxed))
}

fn post(center: &UNUserNotificationCenter, note: Note) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&note.title));
    content.setBody(&NSString::from_str(&note.body));
    let category = match (note.reply, note.reply && ours_in_place(center)) {
        (false, _) => CHAT,
        (true, true) => CHAT_REPLY,
        (true, false) => CHAT_OPEN,
    };
    content.setCategoryIdentifier(&NSString::from_str(category));
    if let Some(path) = &note.photo {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: no options dictionary.
        match unsafe { UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(&NSString::from_str("photo"), &url, None) } {
            Ok(a) => content.setAttachments(&NSArray::from_retained_slice(&[a])),
            Err(e) => {
                tracing::warn!("notification picture refused: {}", e.localizedDescription());
                let _ = std::fs::remove_file(path);
            }
        }
    }
    // A nil trigger delivers now; the tag as the identifier makes a newer
    // one for the chat replace the last, as GPUI's do.
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&note.tag), &content, None);
    let done = RcBlock::new(|error: *mut NSError| {
        // SAFETY: when non-null, `error` is a valid NSError for the call.
        if let Some(e) = unsafe { error.as_ref() } {
            tracing::warn!("notification not shown: {}", e.localizedDescription());
        }
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
}

struct Ivars {
    gpui: Retained<ProtocolObject<dyn UNUserNotificationCenterDelegate>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and TypedReplies
    // doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "SigcordTypedReplies"]
    #[ivars = Ivars]
    struct TypedReplies;

    unsafe impl NSObjectProtocol for TypedReplies {}

    unsafe impl UNUserNotificationCenterDelegate for TypedReplies {
        // Any thread. The text is kept before GPUI's delegate queues the
        // response for the main thread, so it's there when that arrives.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, center: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &block2::DynBlock<dyn Fn()>) {
            if let Some(typed) = response.downcast_ref::<UNTextInputNotificationResponse>() {
                let tag = response.notification().request().identifier().to_string();
                super::stash_typed(tag, typed.userText().to_string());
            }
            let gpui = &self.ivars().gpui;
            if gpui.respondsToSelector(sel!(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:)) {
                gpui.userNotificationCenter_didReceiveNotificationResponse_withCompletionHandler(center, response, done);
            } else {
                done.call(());
            }
        }

        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(&self, center: &UNUserNotificationCenter, notification: &UNNotification, done: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
            let gpui = &self.ivars().gpui;
            if gpui.respondsToSelector(sel!(userNotificationCenter:willPresentNotification:withCompletionHandler:)) {
                gpui.userNotificationCenter_willPresentNotification_withCompletionHandler(center, notification, done);
            } else {
                // GPUI's answer: show it even while we're in front.
                done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
            }
        }
    }
);

impl TypedReplies {
    fn new(gpui: Retained<ProtocolObject<dyn UNUserNotificationCenterDelegate>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { gpui });
        // SAFETY: NSObject's init is its designated initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use objc2::runtime::AnyProtocol;

    define_class!(
        // SAFETY: as above; a stand-in for GPUI's delegate.
        #[unsafe(super(NSObject))]
        #[name = "SigcordTestStandIn"]
        struct StandIn;

        unsafe impl NSObjectProtocol for StandIn {}

        unsafe impl UNUserNotificationCenterDelegate for StandIn {}
    );

    /// The class registers (objc2 checks its methods against the
    /// protocol's) and takes both calls, without touching the center.
    #[test]
    fn our_delegate_registers_and_takes_both_calls() {
        // SAFETY: NSObject's init.
        let stand_in: Retained<StandIn> = unsafe { msg_send![StandIn::alloc(), init] };
        let ours = TypedReplies::new(ProtocolObject::from_retained(stand_in));
        assert!(ours.respondsToSelector(sel!(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:)));
        assert!(ours.respondsToSelector(sel!(userNotificationCenter:willPresentNotification:withCompletionHandler:)));
        let protocol = AnyProtocol::get(c"UNUserNotificationCenterDelegate").expect("UserNotifications is linked");
        assert!(ours.conformsToProtocol(protocol));
    }
}
