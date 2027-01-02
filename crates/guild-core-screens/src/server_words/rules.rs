//! Rules Screening: a server's rules as its managers write them. What
//! members see is `rules_words`'.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub intro: Word,
    /// After it, where an empty list says no more.
    pub none_off: Word,
    pub heading: Heading,
    pub none: Word,
    pub new: Word,
    pub hint: Word,
    pub add: Word,
    pub remove: Word,
    pub move_up: Word,
    pub move_down: Word,
}

pub const WORDS: Words = Words {
    intro: word!("Members agree to these before they can post or react. Changing them asks everyone to agree again. People who manage the server don't have to."),
    none_off: word!("Leave none to turn screening off.", in "a server's rules"),
    heading: Heading(word!("Rules", in "a heading: a server's")),
    none: word!("No rules, so members can post right away."),
    new: word!("New rule", in "a box"),
    hint: word!("e.g. Be kind. No harassment or hate speech.", in "an empty box: a server's rule"),
    add: word!("Add Rule", in "a button"),
    remove: word!("Remove Rule", in "a button"),
    move_up: crate::server_folders::MOVE_UP,
    move_down: crate::server_folders::MOVE_DOWN,
};

/// A box with one of them.
pub fn nth(n: usize) -> String {
    tr!("Rule {n}", in "a box: one of a server's rules")
}

/// How many of those who have to have agreed.
pub fn agreed(agreed: usize, members: usize) -> String {
    tr_n!(n = members, "{agreed} of 1 member has agreed to the current rules.", "{agreed} of {n} members have agreed to the current rules.", agreed = agreed)
}

/// What the phone says over them: with what an empty list would mean.
pub fn intro_and_none() -> String {
    lang::sentences([WORDS.intro.text(), WORDS.none_off.text()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_agreed() {
        assert_eq!(agreed(3, 5), "3 of 5 members have agreed to the current rules.");
        assert_eq!(agreed(0, 1), "0 of 1 member has agreed to the current rules.");
    }
}
