//! Every word about App lock, hiding sigcord and the incognito keyboard,
//! for each system: only what's true there. The apps have none of their own.

use super::{Able, Device, Os, Settings, AFTER};
use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

/// The page they're on: the computer's settings, and the phone's row for it.
pub const PAGE: Word = word!("Privacy & Safety");

const LOCK: &str = "App lock";

/// What a message's notification says while sigcord is locked, in place of
/// the message (Signal-Android's words).
pub const LOCKED_MESSAGE: &str = "Locked message";
/// The same for a reaction to ours and an event's reminder, whose
/// notifications say more than who it was.
pub const LOCKED_REACTION: &str = "A reaction to your message";
pub const LOCKED_EVENT: &str = "An event is starting now";

/// What the phone's native code and Dart say outside the app: the friend
/// map's notifications while locked (theirs say it all in the title), and
/// its home screen widgets for as long as App lock is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Outside {
    /// A notification whose words aren't known any more.
    pub message: &'static str,
    pub map_title: &'static str,
    pub map_body: &'static str,
    pub widget_title: &'static str,
    pub widget_body: &'static str,
}

pub const OUTSIDE: Outside = Outside {
    message: LOCKED_MESSAGE,
    map_title: "Friend map",
    map_body: "Something new from a friend",
    widget_title: "Hidden by App lock",
    widget_body: "Tap to open your friend map",
};

/// The computer's menu item, and Settings' row.
pub const LOCK_NOW: &str = "Lock sigcord";

/// Why the system's check is raised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Unlock,
    TurnOn,
    TurnOff,
    Longer,
}

/// What the lock screen says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Screen {
    pub title: &'static str,
    /// Under it: how to unlock, or why the last try couldn't be made.
    pub line: &'static str,
    pub button: &'static str,
}

/// A setting's row: a switch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    pub title: &'static str,
    pub note: String,
    pub on: bool,
    /// It can be switched now; if not, `note` says why.
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub secs: u32,
    pub label: &'static str,
    /// What's chosen.
    pub on: bool,
}

/// App lock's rows. The last two only while it's on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LockRows {
    pub switch: Row,
    /// When it locks by itself: title, note, what's chosen, and the choices.
    pub after_title: &'static str,
    pub after_note: &'static str,
    pub after_label: &'static str,
    pub after: Vec<Choice>,
    pub now: &'static str,
}

/// Settings' page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub title: &'static str,
    /// What's on it, under its row in the phone's settings.
    pub about: &'static str,
    /// None where nothing can be relied on: `no_lock` says why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock: Option<LockRows>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_lock: Option<&'static str>,
    /// Hiding sigcord; none where the system has no way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide: Option<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incognito: Option<Row>,
}

/// "this phone", "this Mac", "this PC".
const fn machine(os: Os) -> &'static str {
    match os {
        Os::Android | Os::Ios => "this phone",
        Os::Mac => "this Mac",
        Os::Windows => "this PC",
        Os::Linux | Os::Web => "this computer",
    }
}

/// How to unlock it, after `$why`.
macro_rules! unlock_with {
    ($os:expr, $why:literal) => {
        match $os {
            Os::Android => concat!($why, "Unlock with your fingerprint, face, or this phone’s PIN, pattern or password."),
            Os::Ios => concat!($why, "Unlock with Face ID, Touch ID or this phone’s passcode."),
            Os::Mac => concat!($why, "Unlock with Touch ID or this Mac’s password."),
            Os::Windows => concat!($why, "Unlock with Windows Hello."),
            // Never shown: no lock there.
            Os::Linux | Os::Web => concat!($why, "Unlock to see your chats."),
        }
    };
}

const fn how(os: Os) -> &'static str {
    unlock_with!(os, "")
}

/// Its settings couldn't be read, so nobody knows whether it was on.
const fn unread(os: Os) -> &'static str {
    unlock_with!(os, "sigcord couldn’t read its App lock settings, so it’s locked. ")
}

pub fn screen(d: Device, trouble: bool, unread_settings: bool) -> Screen {
    let line = match (trouble, unread_settings) {
        (true, _) => later(d),
        (_, true) => unread(d.os),
        _ => how(d.os),
    };
    Screen { title: "sigcord is locked", line, button: "Unlock" }
}

/// Why, in the system's own dialog. The Mac's says "sigcord is trying to …"
/// before it.
pub const fn reason(os: Os, why: Why) -> &'static str {
    match (os, why) {
        (Os::Mac, Why::Unlock) => "unlock your chats",
        (Os::Mac, Why::TurnOn) => "turn on App lock",
        (Os::Mac, Why::TurnOff) => "turn off App lock",
        (Os::Mac, Why::Longer) => "wait longer before it locks",
        (_, Why::Unlock) => "Unlock sigcord",
        (_, Why::TurnOn) => "Turn on App lock",
        (_, Why::TurnOff) => "Turn off App lock",
        (_, Why::Longer) => "Wait longer before sigcord locks",
    }
}

/// The system couldn't ask just now: too many wrong tries, mostly.
pub const fn later(d: Device) -> &'static str {
    match d.os {
        Os::Android | Os::Ios => "This phone can’t check it’s you right now. Lock the phone, unlock it, and try again.",
        Os::Mac => "This Mac can’t check it’s you right now. Try again in a moment.",
        Os::Windows => "Windows Hello can’t check it’s you right now. Try again in a moment.",
        Os::Linux | Os::Web => "Try again in a moment.",
    }
}

/// App lock was to be turned on, with nothing to unlock it by.
pub const fn set_up_first(d: Device) -> &'static str {
    match d.os {
        Os::Android => "App lock uses this phone’s own screen lock, and it has none. Set one in Android’s settings first.",
        Os::Ios => "App lock uses this phone’s passcode, and it has none. Set one in iOS’s settings first.",
        Os::Mac => "App lock uses your account’s password on this Mac, and it has none. Set one in System Settings first.",
        Os::Windows => "App lock uses Windows Hello, and it isn’t set up. Set a PIN in Windows’ settings, under Sign-in options, first.",
        Os::Linux | Os::Web => "",
    }
}

/// It let somebody in unasked: the device's own lock is gone.
pub const fn no_lock_any_more(d: Device) -> &'static str {
    match d.os {
        Os::Android | Os::Ios => "This phone has no screen lock any more, so App lock can’t check it’s you, and let you in.",
        Os::Mac => "Your account on this Mac has no password any more, so App lock can’t check it’s you, and let you in.",
        Os::Windows => "Windows Hello isn’t set up any more, so App lock can’t check it’s you, and let you in.",
        Os::Linux | Os::Web => "",
    }
}

pub fn not_saved(why: &str) -> String {
    format!("Couldn’t save the setting: {why}")
}

/// Starting to share the screen from sigcord while sigcord is hidden: what
/// the others won't see. None where nothing's hidden.
pub const fn sharing_note(d: Device, hidden: bool) -> Option<&'static str> {
    match d.os {
        _ if !hidden => None,
        Os::Android => Some("The others see everything but sigcord, which is blank: it’s hidden in Privacy & Safety."),
        Os::Mac | Os::Windows => Some("The others may see everything but sigcord: it’s hidden in Privacy & Safety."),
        // iPhones show it, and Linux has nothing to hide it with.
        Os::Ios | Os::Linux | Os::Web => None,
    }
}

/// The one of [`AFTER`] that `secs` is, or comes before.
fn choice_of(secs: u32) -> u32 {
    AFTER.into_iter().find(|a| secs <= *a).unwrap_or(AFTER[AFTER.len() - 1])
}

fn after_label(secs: u32) -> &'static str {
    match choice_of(secs) {
        0 => "At once",
        60 => "After 1 minute",
        300 => "After 5 minutes",
        900 => "After 15 minutes",
        1800 => "After 30 minutes",
        _ => "After 1 hour",
    }
}

fn lock_rows(d: Device, able: Able, s: Settings) -> LockRows {
    // Said plainly, on every system.
    let what = "It covers the screen, for when somebody else has {machine} in their hands. It isn’t encryption, and messages and calls still come in; notifications don’t show messages while it’s locked.";
    let what = what.replace("{machine}", machine(d.os));
    let (note, enabled) = match (able, s.on) {
        (Able::NotSetUp, false) => (set_up_first(d).to_string(), false),
        (Able::NotSetUp, true) => (format!("Not locking anything now. {}", set_up_first(d)), true),
        _ => (format!("{} {what}", how(d.os)), true),
    };
    LockRows {
        switch: Row { title: LOCK, note, on: s.on, enabled },
        after_title: "Lock by itself",
        after_note: match d.os {
            Os::Android | Os::Ios => "Once you’ve left sigcord or the screen’s gone off. It’s always locked when it starts.",
            Os::Mac => "Once another app’s in front. It’s always locked when it starts, and when this Mac locks or sleeps.",
            _ => "Once another app’s in front. It’s always locked when it starts, and when this PC locks or sleeps.",
        },
        after_label: after_label(s.after),
        after: AFTER.into_iter().map(|secs| Choice { secs, label: after_label(secs), on: secs == choice_of(s.after) }).collect(),
        now: LOCK_NOW,
    }
}

fn hide_row(d: Device, s: Settings) -> Option<Row> {
    let locks = |also: &str| if s.on { format!(" App lock {also}.") } else { String::new() };
    let (title, note) = match d.os {
        Os::Android => (
            "Hide in the app switcher and screenshots",
            format!(
                "Android shows sigcord blank there, and in recordings and shared screens, yours in a call too.{}",
                locks(if d.hides_switcher_alone() { "hides it in the app switcher by itself" } else { "does this by itself on Android 12 and older" })
            ),
        ),
        Os::Ios => (
            "Hide in the app switcher",
            format!("A blank page stands there for sigcord. iPhones don’t let apps block screenshots.{}", locks("does this by itself")),
        ),
        Os::Mac => (
            "Hide in screenshots",
            "Asks macOS to leave sigcord’s windows out of screenshots, recordings and shared screens. From macOS 15 many apps capture them all the same.".to_string(),
        ),
        Os::Windows => ("Hide in screenshots", "Windows leaves sigcord’s windows out of screenshots, recordings and shared screens.".to_string()),
        // X11 and Wayland have no way for an app to ask.
        Os::Linux | Os::Web => return None,
    };
    Some(Row { title, note, on: s.hide, enabled: true })
}

pub fn page(d: Device, able: Able, s: Settings) -> Page {
    let lock = (able != Able::Never).then(|| lock_rows(d, able, s));
    Page {
        title: PAGE.text(),
        about: match d.os {
            Os::Android => tr!("App lock, screenshots, incognito keyboard"),
            Os::Ios => tr!("App lock, app switcher"),
            _ => tr!("App lock, screenshots"),
        },
        no_lock: lock.is_none().then_some(match d.os {
            Os::Linux => "App lock isn’t on Linux: its desktops have no one way for an app to ask who’s there. Lock your screen instead.",
            Os::Web => "App lock isn’t in the browser. Lock your screen instead.",
            _ => "App lock isn’t here: this system gives sigcord no way to check it’s you.",
        }),
        lock,
        hide: hide_row(d, s),
        // Only Android's keyboards can be asked, from 8 on.
        incognito: (d.os == Os::Android && d.sdk >= 26).then(|| Row {
            title: "Incognito keyboard",
            note: "Asks your keyboard not to learn from what you type in sigcord. It’s a request: your keyboard may ignore it.".into(),
            on: s.incognito,
            enabled: true,
        }),
    }
}
