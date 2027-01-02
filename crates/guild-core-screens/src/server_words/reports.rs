//! Reports as a server's moderators read them, and reporting spam to
//! Signal. The form that sends one is `report_words`', what moderators can
//! do about one the report's own (`ReportView`).

use crate::lang::Word;
use crate::{tr, tr_n, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: Word,
    pub title_note: Word,
    pub none: Word,
    pub jump: Word,
    pub to_moderators: Word,
    pub spam: Word,
    pub spam_note: Word,
    pub nobody: Word,
}

pub const WORDS: Words = Words {
    title: word!("Reports", in "a server's menu, and a heading: what members reported to its moderators"),
    title_note: word!("What members reported to the moderators", in "under Reports"),
    none: word!("No reports. You're all caught up."),
    jump: word!("Jump", in "a button: to the message that was reported"),
    to_moderators: word!("To this server's moderators", in "under Report, in somebody's menu"),
    spam: word!("Report Spam", in "a chat's menu: tells Signal"),
    spam_note: word!("Tell Signal, as Signal's apps do", in "under Report Spam"),
    nobody: word!("There's no one to report here: Signal doesn't say who added you to this group."),
};

/// What a report is about: a message of theirs, or them.
pub fn what(name: &str, channel: Option<&str>) -> String {
    match channel {
        Some(channel) => tr!("Message by {name} in {channel}", in "a report"),
        None => tr!("About {name}", in "a report"),
    }
}

pub fn by(name: &str) -> String {
    tr!("Reported by {name}")
}

/// A reported message's files, which don't come with the report.
pub fn files(n: usize) -> String {
    tr_n!(n, "1 file (not sent with the report)", "{n} files (not sent with the report)")
}

/// What the reporter wrote, in quotation marks.
pub fn note(text: &str) -> String {
    tr!("“{text}”", in "what somebody wrote, in the language's quotation marks")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reports_lines() {
        assert_eq!(what("Ada", Some("#general")), "Message by Ada in #general");
        assert_eq!(what("Ada", None), "About Ada");
        assert_eq!(files(1), "1 file (not sent with the report)");
        assert_eq!(files(2), "2 files (not sent with the report)");
    }
}
