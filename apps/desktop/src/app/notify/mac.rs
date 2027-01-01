//! Chats' notifications on the Mac, where GPUI's API stops short: a Reply
//! you type in the notification, and the sender's picture.
//!
//! GPUI sets its own `UNUserNotificationCenter` delegate once, when the app
//! first asks it for responses (app.rs, at start), and never again. Right
//! after, `install` puts a thin delegate of ours in front of it: it keeps
//! the text of a typed reply for `take_typed`, then passes every call on to
//! GPUI's unchanged (all but showing a quiet one: `will_present`). So GPUI still delivers each response (tag and action)
//! to `notification_response`, and that picks the text up. There's one
//! delegate on the center at a time; ours only adds to GPUI's. If anything
//! ever replaced it, posts fall back to a Reply button that opens the chat,
//! so a text field is never offered where we couldn't read it.
//!
//! Chats' notifications are posted from here, under our own categories.
//! GPUI mustn't post one with buttons meanwhile: registering its category
//! would replace ours (macOS keeps one set per app). Calls, the friend map,
//! event reminders and summaries go through GPUI, without buttons. A
//! chat's is taken down from here too, on the same thread and in order, so
//! one just read can't be posted after it was taken down.

use super::making::{Making, Ticket};
use super::{MARK_READ, REPLY};
use block2::RcBlock;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{Bool, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSSet, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction, UNNotificationActionOptions, UNNotificationAttachment,
    UNNotificationCategory, UNNotificationCategoryOptions, UNNotificationInterruptionLevel, UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNTextInputNotificationAction, UNTextInputNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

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
    /// It has a chat's buttons.
    pub buttons: bool,
    /// We may post there: offer Reply.
    pub reply: bool,
    /// The picture to attach (macOS takes the file).
    pub photo: Option<PathBuf>,
    /// Less of the one that's up, in its place, into Notification Center
    /// without a banner; nothing where none is (`Shown::quiet`).
    pub quiet: bool,
    /// News, into Notification Center without a banner (`Shown::silent`).
    pub silent: bool,
}

enum Job {
    Show(Note),
    Dismiss(String),
    /// The language changed.
    Words,
}

/// Posts and withdrawals, in order, off the main thread: the center's
/// calls can wait on the notification service.
static POSTER: OnceLock<Sender<Job>> = OnceLock::new();
static MAKING: LazyLock<Making> = LazyLock::new(Making::default);
/// How long the center may take to answer before the next one's turn.
const ANSWER: Duration = Duration::from_secs(5);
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

fn send(job: Job) {
    if let Some(p) = POSTER.get() {
        let _ = p.send(job);
    }
}

/// One's being made, its picture on the way (`Making::begin`).
pub(super) fn begin(tag: &str, quiet: bool) -> Ticket {
    MAKING.begin(tag, quiet)
}

/// Post it, unless its chat was read since or a newer one began.
pub(super) fn show(ticket: Ticket, note: Note) {
    let photo = note.photo.clone();
    let mut sent = false;
    MAKING.done(ticket, |quiet| {
        sent = true;
        send(Job::Show(Note { quiet, ..note }))
    });
    if !sent {
        drop_photo(photo);
    }
}

/// Take a chat's (or a failed reply's) down, from before a restart too.
pub(super) fn dismiss(tag: &str) {
    MAKING.take_back(tag, || send(Job::Dismiss(tag.to_string())));
}

/// A picture macOS won't be taking.
fn drop_photo(photo: Option<PathBuf>) {
    if let Some(p) = photo {
        let _ = std::fs::remove_file(p);
    }
}

/// The buttons the Mac holds for us, in the language there is now.
pub(super) fn words_changed() {
    send(Job::Words);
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
        let (tx, rx) = channel::<Job>();
        let worker = std::thread::Builder::new().name("sigcord-notifications".into()).spawn(move || {
            let center = UNUserNotificationCenter::currentNotificationCenter();
            autoreleasepool(|_| setup(&center));
            super::photo::sweep_stale();
            for job in rx {
                autoreleasepool(|_| work(&*center, job));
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
    categories(center);
}

/// The buttons, which the Mac keeps with their words: again when those
/// change.
fn categories(center: &UNUserNotificationCenter) {

    let action = |id: &str, title: &str| UNNotificationAction::actionWithIdentifier_title_options(&NSString::from_str(id), &NSString::from_str(title), UNNotificationActionOptions::empty());
    // Core's words, as every app's notifications say them.
    let words = guild_core::notify_buttons::buttons();
    let read = action(MARK_READ, words.mark_read);
    // No Foreground option: sending doesn't bring the window up.
    let typed = Retained::into_super(UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
        &NSString::from_str(REPLY),
        &NSString::from_str(words.reply),
        UNNotificationActionOptions::empty(),
        &NSString::from_str(words.send),
        &NSString::from_str(words.reply_placeholder),
    ));
    let category = |id: &str, actions: &[Retained<UNNotificationAction>]| {
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(&NSString::from_str(id), &NSArray::from_retained_slice(actions), &NSArray::new(), UNNotificationCategoryOptions::empty())
    };
    let all = [category(CHAT, &[read.clone()]), category(CHAT_REPLY, &[read.clone(), typed]), category(CHAT_OPEN, &[read, action(REPLY, words.reply)])];
    center.setNotificationCategories(&NSSet::from_retained_slice(&all));
}

/// Whether our delegate still gets the center's calls.
fn ours_in_place(center: &UNUserNotificationCenter) -> bool {
    center.delegate().is_some_and(|d| Retained::as_ptr(&d) as *const () as usize == OURS.load(Ordering::Relaxed))
}

/// Where notifications are up: the system's center, or a test's.
trait Desk {
    /// The buttons again, in other words.
    fn words_changed(&self) {}
    fn is_up(&self, tag: &str) -> bool;
    /// Done once it's up.
    fn post(&self, note: Note);
    fn remove(&self, tag: &str);
}

fn work(desk: &(impl Desk + ?Sized), job: Job) {
    match job {
        Job::Show(note) if note.quiet && !desk.is_up(&note.tag) => drop_photo(note.photo),
        Job::Show(note) => desk.post(note),
        Job::Dismiss(tag) => desk.remove(&tag),
        Job::Words => desk.words_changed(),
    }
}

impl Desk for UNUserNotificationCenter {
    fn words_changed(&self) {
        categories(self);
    }

    fn is_up(&self, tag: &str) -> bool {
        let (tx, up) = channel();
        let tag = tag.to_string();
        let answer = RcBlock::new(move |all: NonNull<NSArray<UNNotification>>| {
            // SAFETY: a valid array for the call.
            let all = unsafe { all.as_ref() };
            let _ = tx.send(all.iter().any(|n| n.request().identifier().to_string() == tag));
        });
        self.getDeliveredNotificationsWithCompletionHandler(&answer);
        up.recv_timeout(ANSWER).unwrap_or(false)
    }

    fn post(&self, note: Note) {
        post(self, note);
    }

    fn remove(&self, tag: &str) {
        let ids = NSArray::from_retained_slice(&[NSString::from_str(tag)]);
        self.removePendingNotificationRequestsWithIdentifiers(&ids);
        self.removeDeliveredNotificationsWithIdentifiers(&ids);
    }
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
    if note.buttons {
        content.setCategoryIdentifier(&NSString::from_str(category));
    }
    if note.quiet || note.silent {
        content.setInterruptionLevel(UNNotificationInterruptionLevel::Passive);
    }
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
    let (tx, up) = channel();
    let done = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: when non-null, `error` is a valid NSError for the call.
        if let Some(e) = unsafe { error.as_ref() } {
            tracing::warn!("notification not shown: {}", e.localizedDescription());
        }
        let _ = tx.send(());
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
    // Up before the next's turn: that may take it down again.
    let _ = up.recv_timeout(ANSWER);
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
            // Ours that says less than before, or isn't worth one: GPUI
            // would put up a banner.
            if notification.request().content().interruptionLevel() == UNNotificationInterruptionLevel::Passive {
                return done.call((UNNotificationPresentationOptions::List,));
            }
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

    /// The center, for the tests: what's up, quietly or not.
    #[derive(Default)]
    struct Fake(RefCell<Vec<(String, String, bool)>>);

    impl Desk for Fake {
        fn is_up(&self, tag: &str) -> bool {
            self.0.borrow().iter().any(|(t, ..)| t == tag)
        }
        fn post(&self, note: Note) {
            self.remove(&note.tag);
            self.0.borrow_mut().push((note.tag, note.body, note.quiet));
        }
        fn remove(&self, tag: &str) {
            self.0.borrow_mut().retain(|(t, ..)| t != tag);
        }
    }

    /// Posts and withdrawals by turns, as the worker takes them: one that
    /// says less goes where one is up, silently, and nowhere else.
    #[test]
    fn a_quiet_one_only_takes_anothers_place() {
        let desk = Fake::default();
        let show = |tag: &str, body: &str, quiet: bool| work(&desk, Job::Show(Note { tag: tag.into(), title: "t".into(), body: body.into(), buttons: true, reply: true, photo: None, quiet, silent: false }));
        let up = || desk.0.borrow().clone();
        show("g1", "Ada: hi (+1 more)", false);
        show("g2", "never up", true);
        show("g1", "Ada: hi", true);
        assert_eq!(up(), [("g1".into(), "Ada: hi".into(), true)]);
        work(&desk, Job::Dismiss("g1".into()));
        show("g1", "read, or swept away", true);
        assert_eq!(up(), []);
    }

    /// A picture made for one that's never posted isn't left behind.
    #[test]
    fn the_picture_of_one_not_posted_goes() {
        let file = |what: &str| {
            let p = std::env::temp_dir().join(format!("sg-mac-note-{what}-{}.png", std::process::id()));
            std::fs::write(&p, b"png").unwrap();
            p
        };
        let note = |photo: PathBuf, quiet: bool| Note { tag: "pic".into(), title: "t".into(), body: "b".into(), buttons: true, reply: true, photo: Some(photo), quiet, silent: false };
        let (read, quiet) = (file("read"), file("quiet"));
        let ticket = begin("pic", false);
        dismiss("pic");
        show(ticket, note(read.clone(), false));
        assert!(!read.exists());
        work(&Fake::default(), Job::Show(note(quiet.clone(), true)));
        assert!(!quiet.exists());
    }
}
