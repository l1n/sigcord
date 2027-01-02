//! What AutoMod's settings say once saved, once for both apps (see
//! docs/design/shared-logic.md). Only the phone said anything ("AutoMod
//! blocks 3 words and blocks suspected spam."); the computer saved
//! silently.

use crate::{tr, tr_n};

/// The notice after saving AutoMod's settings: the preset word lists on
/// (`lists`), our own blocked words (`words`), the spam rule and the
/// mention limit, in one sentence, or that AutoMod is off.
pub fn saved(lists: usize, words: usize, spam: bool, mention_limit: Option<u32>) -> String {
    let mut does = vec![];
    if lists > 0 {
        does.push(tr_n!(lists, "uses 1 word list", "uses {lists} word lists", in "what AutoMod does, in a list after its name"));
    }
    if words > 0 {
        does.push(tr_n!(words, "blocks 1 word", "blocks {words} words", in "what AutoMod does, in a list after its name"));
    }
    if spam {
        does.push(tr!("blocks suspected spam", in "what AutoMod does, in a list after its name").into());
    }
    if let Some(n) = mention_limit {
        does.push(tr_n!(n, "allows 1 mention a message", "allows {n} mentions a message", in "what AutoMod does, in a list after its name"));
    }
    if does.is_empty() {
        return tr!("AutoMod is off.").into();
    }
    tr!("AutoMod {does}.", in "what it does, in a list: AutoMod uses 1 word list, blocks 3 words and blocks suspected spam.", does = crate::lang::list(&does))
}

#[cfg(test)]
mod tests {
    use super::saved;

    #[test]
    fn one_sentence() {
        assert_eq!(saved(0, 0, false, None), "AutoMod is off.");
        assert_eq!(saved(0, 1, false, None), "AutoMod blocks 1 word.");
        assert_eq!(saved(1, 3, false, None), "AutoMod uses 1 word list and blocks 3 words.");
        assert_eq!(saved(2, 3, true, Some(5)), "AutoMod uses 2 word lists, blocks 3 words, blocks suspected spam and allows 5 mentions a message.");
        assert_eq!(saved(0, 0, false, Some(1)), "AutoMod allows 1 mention a message.");
    }
}
