//! What stands in an age-restricted channel's place until we say we're 18
//! or older. The computer's explanation won: that nobody checks, and what
//! the regular Signal app shows. The phone said it's asked once.

use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: Word,
    pub ask: Word,
    pub note: Word,
    pub go_on: Word,
    /// The mark beside its name, and what it means.
    pub mark: Word,
    pub marked: Word,
}

pub const WORDS: Words = Words {
    title: super::channel::WORDS.age,
    ask: word!("This channel is age-restricted. Are you 18 or older?"),
    note: word!("Nobody checks: you're telling this app, which then shows age-restricted channels on this device. The regular Signal app shows the group as usual."),
    go_on: word!("Continue", in "a button: yes, 18 or older"),
    mark: word!("18+", in "a small mark beside a channel's name: only for adults"),
    marked: word!("Age-restricted", in "what the mark 18+ beside a channel means"),
};

/// The title where its name isn't shown beside it.
pub fn named(channel: &str) -> String {
    tr!("#{channel} is age-restricted", in "a heading")
}
