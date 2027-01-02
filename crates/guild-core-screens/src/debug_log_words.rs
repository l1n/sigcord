//! The debug log screen's questions and words, once for both apps (see
//! DESIGN.md, Shared logic; the log itself is crates/guild-log's). Each
//! app had its own copy of Send's question, and they differed on the rest:
//! the computer copied the newest 1 MB and cleared without asking; the
//! phone copied 200 KB and asked first. The log's own note
//! (`guild_log::NOTE`) is this [`NOTE`] in English.

use crate::admin_view::Confirm;
use crate::lang::{self, Word};
use crate::{tr, word};

/// Copy Log takes the newest this much: enough for a paste. Android can't
/// put much more on its clipboard (a Binder transaction is 1 MB, and the
/// text goes over as UTF-16), and a paste box seldom takes more.
pub const COPY_BYTES: u64 = 200 * 1024;

/// The backend before linking, as the log's header says it.
// Not translated: whoever reads the log reads English.
pub const NOT_LINKED: &str = "not linked yet";

/// The page's own words.
#[derive(serde::Serialize)]
pub struct Page {
    pub title: Word,
    pub about: Word,
    pub off: Word,
    pub empty: Word,
    pub copy: Word,
    // A phone's, opened by shaking it.
    pub shaken: Word,
    pub turn_off: Word,
}

pub const PAGE: Page = Page {
    title: word!("Debug log"),
    about: word!("What the app did, to help find a problem."),
    off: word!("Off: the log couldn't be opened.", in "in place of the debug log's size"),
    empty: word!("(empty)", in "in place of what's in the debug log"),
    copy: word!("Copy Log", in "a button: the debug log"),
    shaken: word!("Opened by shaking the phone."),
    turn_off: word!("Turn off", in "a button: shaking the phone doesn't open the debug log any more"),
};

/// Shaking was turned off from the page it opened: where it's turned on.
pub fn shake_off() -> String {
    let setting = crate::settings_words::words().rows.shake.title;
    tr!("Shaking is off. {settings} → {setting} turns it back on.", in "the debug log, and the setting that shaking the phone opens it", settings = crate::settings_words::SETTINGS)
}

/// Something on the page that didn't work.
pub fn failed(why: &str) -> String {
    tr!("Couldn’t do that: {why}", in "the debug log: sharing, copying or clearing it")
}

/// Said before the log is shared, and once it's copied.
pub const NOTE: Word = word!("The log has no messages, names or numbers, but shows what the app did. Share it only with people you trust.", in "the debug log");

/// Send to Developer's question.
pub fn send_confirm() -> Confirm {
    Confirm {
        title: tr!("Send to Developer", in "a button and the question after it: sends the debug log").into(),
        body: tr!("Send your debug log to the sigcord developer? It has no messages, names or numbers.").into(),
        action: tr!("Send", in "a button: sends the debug log to the developer").into(),
        danger: false,
        reason: None,
    }
}

/// Share's question: the log's `note` (what's in it, and whom to share it with).
pub fn share_confirm(note: &str) -> Confirm {
    Confirm { title: tr!("Share Debug Log", in "a button and the question after it").into(), body: note.into(), action: tr!("Share", in "a button: gives the debug log to another app").into(), danger: false, reason: None }
}

/// Clear's question: what the log has goes.
pub fn clear_confirm() -> Confirm {
    Confirm {
        title: tr!("Clear Debug Log", in "a button and the question after it").into(),
        body: tr!("Start the log afresh? What it has now is deleted.").into(),
        action: tr!("Clear", in "a button: deletes what's in the debug log").into(),
        danger: true,
        reason: None,
    }
}

/// After Copy Log: done, and the log's `note`.
pub fn copied(note: &str) -> String {
    lang::sentences([tr!("Copied.", in "the debug log"), note])
}

/// After Send to Developer went.
pub const SENT: Word = word!("Sent. It's in your chat with the developer.", in "the debug log");

/// Send to Developer that didn't go, and why.
pub fn not_sent(why: &str) -> String {
    tr!("Couldn't send it: {why}", in "the debug log, and why it can't be sent")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_and_words() {
        assert_eq!(send_confirm().action, "Send");
        assert!(send_confirm().body.contains("no messages, names or numbers"));
        assert!(clear_confirm().danger, "it deletes");
        assert!(!share_confirm("n").danger);
        assert_eq!(share_confirm("The note.").body, "The note.");
        assert_eq!(copied("The note."), "Copied. The note.");
        assert_eq!(not_sent("offline"), "Couldn't send it: offline");
        assert_eq!(failed("no room"), "Couldn’t do that: no room");
        assert_eq!(shake_off(), "Shaking is off. Settings → Shake to open debug log turns it back on.");
        assert_eq!(COPY_BYTES, 204_800);
    }

    #[test]
    fn made_up() {
        let all = || serde_json::json!([PAGE, send_confirm(), share_confirm(NOTE.text()), clear_confirm(), SENT, not_sent("offline"), failed("no room")]);
        assert_eq!(crate::all_whole::all_whole(all), 19);
    }
}
