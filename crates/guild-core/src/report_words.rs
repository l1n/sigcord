//! The report form's words (see DESIGN.md, Reporting, and Shared logic).
//! The computer's were Discord's Title Case ("Report Message", "Send
//! Report", the form titled "Report Ada"); the phone's in sentence case,
//! its member form titled "Report member" with "About Ada" under it, and
//! its member row "Report Ada" where the computer's said "Report". One
//! copy, Discord's: a member's row says "Report", as Block does, and the
//! form names them.

use serde::Serialize;

/// A message's action (the computer's hover bar, the phone's message
/// sheet) and the form's title for one: a message's action word, kept once.
pub use crate::chat_words::REPORT_MESSAGE;
/// A member's menu or card.
pub const REPORT: &str = "Report";
/// The reasons' heading.
pub const WHY: &str = "Why are you reporting this?";
/// The note's box: its label and placeholder.
pub const NOTE_LABEL: &str = "Anything else? (optional)";
pub const NOTE_HINT: &str = "What happened? Moderators see this.";
pub const SEND: &str = "Send Report";

/// The form's title: about a message, or about `name`.
pub fn title(message: bool, name: &str) -> String {
    if message {
        REPORT_MESSAGE.into()
    } else {
        format!("Report {name}")
    }
}

/// The words above, for the phone (`sg_pure`'s `report_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub report_message: &'static str,
    pub report: &'static str,
    pub why: &'static str,
    pub note_label: &'static str,
    pub note_hint: &'static str,
    pub send: &'static str,
}

pub fn words() -> Words {
    Words { report_message: REPORT_MESSAGE, report: REPORT, why: WHY, note_label: NOTE_LABEL, note_hint: NOTE_HINT, send: SEND }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discords_words() {
        assert_eq!(title(true, "Ada"), "Report Message");
        assert_eq!(title(false, "Ada"), "Report Ada");
        let w = words();
        assert_eq!((w.report_message, w.report, w.send), ("Report Message", "Report", "Send Report"));
    }
}
