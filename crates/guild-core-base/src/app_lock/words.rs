//! Every word about App lock, hiding sigcord and the incognito keyboard,
//! for each system: only what's true there. The apps have none of their own.

use super::{Able, Device, Os, Settings, AFTER};
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

/// The page they're on: the computer's settings, and the phone's row for it.
pub const PAGE: Word = word!("Privacy & Safety");

const LOCK: Word = word!("App lock", in "a setting: sigcord asks who it is before it opens");

/// What a message's notification says while sigcord is locked, in place of
/// the message (Signal-Android's words).
pub const LOCKED_MESSAGE: Word = word!("Locked message", in "a notification while sigcord is locked, in place of the message");
/// The same for a reaction to ours and an event's reminder, whose
/// notifications say more than who it was.
pub const LOCKED_REACTION: Word = word!("A reaction to your message", in "a notification while sigcord is locked");
pub const LOCKED_EVENT: Word = word!("An event is starting now", in "a notification while sigcord is locked");

/// What the phone's native code and Dart say outside the app: the friend
/// map's notifications while locked (theirs say it all in the title), and
/// its home screen widgets for as long as App lock is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Outside {
    /// A notification whose words aren't known any more.
    pub message: Word,
    pub map_title: Word,
    pub map_body: Word,
    pub widget_title: Word,
    pub widget_body: Word,
}

pub const OUTSIDE: Outside = Outside {
    message: LOCKED_MESSAGE,
    map_title: word!("Friend map", in "a notification's title while sigcord is locked: where it's from"),
    map_body: word!("Something new from a friend", in "a notification while sigcord is locked: on the friend map"),
    widget_title: word!("Hidden by App lock", in "a home screen widget, in place of the friend map"),
    widget_body: word!("Tap to open your friend map", in "a home screen widget whose map is hidden"),
};

/// The computer's menu item, and Settings' row.
pub const LOCK_NOW: Word = word!("Lock sigcord", in "a menu's item, and a button: lock it now");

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
    pub line: String,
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

/// How to unlock it.
fn how(os: Os) -> &'static str {
    match os {
        Os::Android => tr!("Unlock with your fingerprint, face, or this phone’s PIN, pattern or password."),
        Os::Ios => tr!("Unlock with Face ID, Touch ID or this phone’s passcode."),
        Os::Mac => tr!("Unlock with Touch ID or this Mac’s password."),
        Os::Windows => tr!("Unlock with Windows Hello."),
        // Never shown: no lock there.
        Os::Linux | Os::Web => tr!("Unlock to see your chats."),
    }
}

/// What it's for.
fn covers(os: Os) -> &'static str {
    match os {
        Os::Android | Os::Ios => tr!("It covers the screen, for when somebody else has this phone in their hands."),
        Os::Mac => tr!("It covers the screen, for when somebody else has this Mac in their hands."),
        Os::Windows => tr!("It covers the screen, for when somebody else has this PC in their hands."),
        Os::Linux | Os::Web => tr!("It covers the screen, for when somebody else has this computer in their hands."),
    }
}

pub fn screen(d: Device, trouble: bool, unread_settings: bool) -> Screen {
    let line = match (trouble, unread_settings) {
        (true, _) => later(d).into(),
        // Its settings couldn't be read, so nobody knows whether it was on.
        (_, true) => lang::sentences([tr!("sigcord couldn’t read its App lock settings, so it’s locked."), how(d.os)]),
        _ => how(d.os).into(),
    };
    Screen { title: tr!("sigcord is locked"), line, button: tr!("Unlock", in "a button: sigcord, while App lock has it locked") }
}

/// Why, in the system's own dialog. The Mac's says "sigcord is trying to …"
/// before it, in the Mac's language.
pub fn reason(os: Os, why: Why) -> &'static str {
    match (os, why) {
        // For translators: macOS says this at the end of a sentence of its
        // own, "sigcord is trying to unlock your chats." Give the piece that
        // fits after macOS's words in your language: in German, where they
        // are "sigcord versucht, …", "deine Chats zu entsperren". It begins
        // small where your language does, and has no full stop.
        (Os::Mac, Why::Unlock) => tr!("unlock your chats", in "after macOS's own words: sigcord is trying to …"),
        (Os::Mac, Why::TurnOn) => tr!("turn on App lock", in "after macOS's own words: sigcord is trying to …"),
        (Os::Mac, Why::TurnOff) => tr!("turn off App lock", in "after macOS's own words: sigcord is trying to …"),
        // For translators: "it" is sigcord.
        (Os::Mac, Why::Longer) => tr!("wait longer before it locks", in "after macOS's own words: sigcord is trying to …"),
        (_, Why::Unlock) => tr!("Unlock sigcord", in "why the system asks who it is"),
        (_, Why::TurnOn) => tr!("Turn on App lock", in "why the system asks who it is"),
        (_, Why::TurnOff) => tr!("Turn off App lock", in "why the system asks who it is"),
        (_, Why::Longer) => tr!("Wait longer before sigcord locks", in "why the system asks who it is"),
    }
}

/// The system couldn't ask just now: too many wrong tries, mostly.
pub fn later(d: Device) -> &'static str {
    match d.os {
        Os::Android | Os::Ios => tr!("This phone can’t check it’s you right now. Lock the phone, unlock it, and try again."),
        Os::Mac => tr!("This Mac can’t check it’s you right now. Try again in a moment."),
        Os::Windows => tr!("Windows Hello can’t check it’s you right now. Try again in a moment."),
        Os::Linux | Os::Web => tr!("Try again in a moment."),
    }
}

/// App lock was to be turned on, with nothing to unlock it by.
pub fn set_up_first(d: Device) -> &'static str {
    match d.os {
        Os::Android => tr!("App lock uses this phone’s own screen lock, and it has none. Set one in Android’s settings first."),
        Os::Ios => tr!("App lock uses this phone’s passcode, and it has none. Set one in iOS’s settings first."),
        Os::Mac => tr!("App lock uses your account’s password on this Mac, and it has none. Set one in System Settings first."),
        Os::Windows => tr!("App lock uses Windows Hello, and it isn’t set up. Set a PIN in Windows’ settings, under Sign-in options, first."),
        Os::Linux | Os::Web => "",
    }
}

/// It let somebody in unasked: the device's own lock is gone.
pub fn no_lock_any_more(d: Device) -> &'static str {
    match d.os {
        Os::Android | Os::Ios => tr!("This phone has no screen lock any more, so App lock can’t check it’s you, and let you in."),
        Os::Mac => tr!("Your account on this Mac has no password any more, so App lock can’t check it’s you, and let you in."),
        Os::Windows => tr!("Windows Hello isn’t set up any more, so App lock can’t check it’s you, and let you in."),
        Os::Linux | Os::Web => "",
    }
}

pub fn not_saved(why: &str) -> String {
    tr!("Couldn’t save the setting: {why}", in "App lock's or another on the Privacy & Safety page")
}

/// Starting to share the screen from sigcord while sigcord is hidden: what
/// the others won't see. None where nothing's hidden.
pub fn sharing_note(d: Device, hidden: bool) -> Option<&'static str> {
    match d.os {
        _ if !hidden => None,
        Os::Android => Some(tr!("The others see everything but sigcord, which is blank: it’s hidden in Privacy & Safety.")),
        Os::Mac | Os::Windows => Some(tr!("The others may see everything but sigcord: it’s hidden in Privacy & Safety.")),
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
        0 => tr!("At once", in "when sigcord locks by itself: as you leave it"),
        60 => tr!("After 1 minute", in "when sigcord locks by itself, once you left it"),
        300 => tr!("After 5 minutes", in "when sigcord locks by itself, once you left it"),
        900 => tr!("After 15 minutes", in "when sigcord locks by itself, once you left it"),
        1800 => tr!("After 30 minutes", in "when sigcord locks by itself, once you left it"),
        _ => tr!("After 1 hour", in "when sigcord locks by itself, once you left it"),
    }
}

fn lock_rows(d: Device, able: Able, s: Settings) -> LockRows {
    // Said plainly, on every system.
    let isnt = tr!("It isn’t encryption, and messages and calls still come in; notifications don’t show messages while it’s locked.");
    let (note, enabled) = match (able, s.on) {
        (Able::NotSetUp, false) => (set_up_first(d).to_string(), false),
        (Able::NotSetUp, true) => (lang::sentences([tr!("Not locking anything now.", in "App lock, whose device has no screen lock any more"), set_up_first(d)]), true),
        _ => (lang::sentences([how(d.os), covers(d.os), isnt]), true),
    };
    LockRows {
        switch: Row { title: LOCK.text(), note, on: s.on, enabled },
        after_title: tr!("Lock by itself", in "a setting: when sigcord does"),
        after_note: match d.os {
            Os::Android | Os::Ios => tr!("Once you’ve left sigcord or the screen’s gone off. It’s always locked when it starts."),
            Os::Mac => tr!("Once another app’s in front. It’s always locked when it starts, and when this Mac locks or sleeps."),
            _ => tr!("Once another app’s in front. It’s always locked when it starts, and when this PC locks or sleeps."),
        },
        after_label: after_label(s.after),
        after: AFTER.into_iter().map(|secs| Choice { secs, label: after_label(secs), on: secs == choice_of(s.after) }).collect(),
        now: LOCK_NOW.text(),
    }
}

fn hide_row(d: Device, s: Settings) -> Option<Row> {
    let locks = |also: &'static str| if s.on { also } else { "" };
    let (title, note) = match d.os {
        Os::Android => (
            tr!("Hide in the app switcher and screenshots", in "a setting: sigcord, from who looks at the phone"),
            lang::sentences([
                tr!("Android shows sigcord blank there, and in recordings and shared screens, yours in a call too."),
                locks(if d.hides_switcher_alone() { tr!("App lock hides it in the app switcher by itself.") } else { tr!("App lock does this by itself on Android 12 and older.") }),
            ]),
        ),
        Os::Ios => (
            tr!("Hide in the app switcher", in "a setting: sigcord, from who looks at the phone"),
            lang::sentences([tr!("A blank page stands there for sigcord. iPhones don’t let apps block screenshots."), locks(tr!("App lock does this by itself."))]),
        ),
        Os::Mac => (
            tr!("Hide in screenshots", in "a setting: sigcord's windows"),
            tr!("Asks macOS to leave sigcord’s windows out of screenshots, recordings and shared screens. From macOS 15 many apps capture them all the same.").to_string(),
        ),
        Os::Windows => (
            tr!("Hide in screenshots", in "a setting: sigcord's windows"),
            tr!("Windows leaves sigcord’s windows out of screenshots, recordings and shared screens.").to_string(),
        ),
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
            Os::Linux => tr!("App lock isn’t on Linux: its desktops have no one way for an app to ask who’s there. Lock your screen instead."),
            Os::Web => tr!("App lock isn’t in the browser. Lock your screen instead."),
            _ => tr!("App lock isn’t here: this system gives sigcord no way to check it’s you."),
        }),
        lock,
        hide: hide_row(d, s),
        // Only Android's keyboards can be asked, from 8 on.
        incognito: (d.os == Os::Android && d.sdk >= 26).then(|| Row {
            title: tr!("Incognito keyboard", in "a setting, as Signal calls it"),
            note: tr!("Asks your keyboard not to learn from what you type in sigcord. It’s a request: your keyboard may ignore it.").into(),
            on: s.incognito,
            enabled: true,
        }),
    }
}
