//! The debug log screen's questions and words, once for both apps (see
//! DESIGN.md, Shared logic; the log itself is crates/guild-log's). Each
//! app had its own copy of Send's question, and they differed on the rest:
//! the computer copied the newest 1 MB and cleared without asking; the
//! phone copied 200 KB and asked first. The log's note (`guild_log::NOTE`)
//! is passed in, since core doesn't hold the log.

use crate::admin_view::Confirm;

/// Copy Log takes the newest this much: enough for a paste. Android can't
/// put much more on its clipboard (a Binder transaction is 1 MB, and the
/// text goes over as UTF-16), and a paste box seldom takes more.
pub const COPY_BYTES: u64 = 200 * 1024;

/// The backend before linking, as the log's header says it.
pub const NOT_LINKED: &str = "not linked yet";

/// Send to Developer's question.
pub fn send_confirm() -> Confirm {
    Confirm {
        title: "Send to Developer".into(),
        body: "Send your debug log to the sigcord developer? It has no messages, names or numbers.".into(),
        action: "Send".into(),
        danger: false,
        reason: None,
    }
}

/// Share's question: the log's `note` (what's in it, and whom to share it with).
pub fn share_confirm(note: &str) -> Confirm {
    Confirm { title: "Share Debug Log".into(), body: note.into(), action: "Share".into(), danger: false, reason: None }
}

/// Clear's question: what the log has goes.
pub fn clear_confirm() -> Confirm {
    Confirm {
        title: "Clear Debug Log".into(),
        body: "Start the log afresh? What it has now is deleted.".into(),
        action: "Clear".into(),
        danger: true,
        reason: None,
    }
}

/// After Copy Log: done, and the log's `note`.
pub fn copied(note: &str) -> String {
    format!("Copied. {note}")
}

/// After Send to Developer went.
pub const SENT: &str = "Sent. It's in your chat with the developer.";

/// Send to Developer that didn't go, and why.
pub fn not_sent(why: &str) -> String {
    format!("Couldn't send it: {why}")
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
        assert_eq!(COPY_BYTES, 204_800);
    }
}
