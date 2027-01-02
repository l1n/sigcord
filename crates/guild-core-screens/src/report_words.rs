//! The report form's words (see DESIGN.md, Reporting, and Shared logic).
//! The computer's were Discord's Title Case ("Report Message", "Send
//! Report", the form titled "Report Ada"); the phone's in sentence case,
//! its member form titled "Report member" with "About Ada" under it, and
//! its member row "Report Ada" where the computer's said "Report". One
//! copy, Discord's: a member's row says "Report", as Block does, and the
//! form names them.

use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

/// A message's action (the computer's hover bar, the phone's message
/// sheet) and the form's title for one: a message's action word, kept once.
pub use crate::chat_words::REPORT_MESSAGE;
/// A member's menu or card.
pub const REPORT: Word = word!("Report", in "somebody's menu: reports them to the server's moderators");
/// The reasons' heading.
pub const WHY: Word = word!("Why are you reporting this?");
/// The note's box: its label and placeholder.
pub const NOTE_LABEL: Word = word!("Anything else? (optional)", in "over the box for a note, in a report to the moderators");
pub const NOTE_HINT: Word = word!("What happened? Moderators see this.");
pub const SEND: Word = word!("Send Report", in "a button: sends a report to the server's moderators");

/// The form's title: about a message, or about `name`.
pub fn title(message: bool, name: &str) -> String {
    if message {
        REPORT_MESSAGE.to_string()
    } else {
        tr!("Report {name}", in "a title: reports them to the server's moderators")
    }
}

/// Over a server's Reports: who sees them. To one who doesn't, that.
pub fn about(moderator: bool, server: &str) -> String {
    if moderator {
        tr!("What members of {server} reported. Only its moderators get reports, and see who sent each: Signal tells every app who sent a message. Other moderators see what you do here.")
    } else if server.ends_with('s') {
        // English writes a name that ends in "s" its own way.
        tr!("Only {server}’ moderators see its reports.")
    } else {
        tr!("Only {server}’s moderators see its reports.")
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
    Words { report_message: REPORT_MESSAGE.text(), report: REPORT.text(), why: WHY.text(), note_label: NOTE_LABEL.text(), note_hint: NOTE_HINT.text(), send: SEND.text() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discords_words() {
        assert_eq!(title(true, "Ada"), "Report Message");
        assert_eq!((about(false, "Night Owls").as_str(), about(false, "Den").as_str()), ("Only Night Owls’ moderators see its reports.", "Only Den’s moderators see its reports."));
        assert_eq!(title(false, "Ada"), "Report Ada");
        let w = words();
        assert_eq!((w.report_message, w.report, w.send), ("Report Message", "Report", "Send Report"));
    }
}
