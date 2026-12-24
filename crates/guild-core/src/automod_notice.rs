//! What AutoMod's settings say once saved, once for both apps (see
//! docs/design/shared-logic.md). Only the phone said anything ("AutoMod
//! blocks 3 words and blocks suspected spam."); the computer saved
//! silently.

/// The notice after saving AutoMod's settings: the preset word lists on
/// (`lists`), our own blocked words (`words`), the spam rule and the
/// mention limit, in one sentence, or that AutoMod is off.
pub fn saved(lists: usize, words: usize, spam: bool, mention_limit: Option<u32>) -> String {
    let n = |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    let mut parts = Vec::new();
    if lists > 0 {
        parts.push(format!("uses {}", n(lists, "word list", "word lists")));
    }
    if words > 0 {
        parts.push(format!("blocks {}", n(words, "word", "words")));
    }
    if spam {
        parts.push("blocks suspected spam".to_string());
    }
    if let Some(m) = mention_limit {
        parts.push(format!("allows {} a message", n(m as usize, "mention", "mentions")));
    }
    match parts.split_last() {
        None => "AutoMod is off.".into(),
        Some((last, [])) => format!("AutoMod {last}."),
        Some((last, rest)) => format!("AutoMod {} and {last}.", rest.join(", ")),
    }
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
