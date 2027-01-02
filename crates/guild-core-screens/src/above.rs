//! What's above the oldest message here of a chat, and the line an app shows
//! there (see docs/design/history-for-new-members.md, What's above).

use crate::chat_pages::message::WORDS;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Above {
    /// Nothing: here it begins, as far as anyone could tell us.
    Start,
    /// There may be more: not asked for yet, or whoever has it hasn't
    /// answered.
    More,
    /// We have asked, and it may still come.
    Asking,
    /// Nobody who was asked had anything older to share.
    All,
}

/// What an app shows there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Top {
    /// The chat's welcome, which says that it begins here. Only then.
    pub begins: bool,
    /// The line there otherwise, and whether something's on its way.
    pub line: Option<&'static str>,
    pub asking: bool,
}

impl Above {
    pub fn top(self) -> Top {
        let line = match self {
            Above::Start => None,
            Above::More => Some(&WORDS.older_to_come),
            Above::Asking => Some(&WORDS.asking_older),
            Above::All => Some(&WORDS.all_shared),
        };
        Top { begins: self == Above::Start, line: line.map(|w| w.text()), asking: self == Above::Asking }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_start_reads_as_one() {
        for a in [Above::Start, Above::More, Above::Asking, Above::All] {
            let t = a.top();
            assert_eq!((t.begins, t.line.is_none(), t.asking), (a == Above::Start, a == Above::Start, a == Above::Asking));
        }
    }
}
