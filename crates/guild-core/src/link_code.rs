//! Signal's device-link codes, `sgnl://linkdevice?uuid=…&pub_key=…`: what a
//! new device shows as a QR code for the account's phone to scan. A phone
//! can't scan its own screen, so signal-guilds on the phone can share its
//! code to Note to Self, and signal-guilds on the computer draws it there as
//! a QR code.
//!
//! Only codes you sent yourself are drawn: someone getting you to scan
//! their code is how accounts are taken over, which is why Signal links by
//! camera only.

/// How long a code works: Signal closes its socket after about 90 s.
pub const LIFETIME_MS: u64 = 120_000;

/// The first link code in a message, if it has one.
pub fn find(text: &str) -> Option<&str> {
    let start = text.find("sgnl://linkdevice?")?;
    let rest = &text[start..];
    let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')')).unwrap_or(rest.len());
    let url = &rest[..end];
    let query = &url["sgnl://linkdevice?".len()..];
    let has = |k: &str| query.split('&').any(|p| p.strip_prefix(k).is_some_and(|v| v.starts_with('=') && v.len() > 1));
    (has("uuid") && has("pub_key")).then_some(url)
}

/// Whether to draw a message's code: ours, in Note to Self, and recent.
pub fn drawable(note_to_self: bool, mine: bool, sent_at: u64, now: u64) -> bool {
    note_to_self && mine && now.saturating_sub(sent_at) < LIFETIME_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_code_in_text() {
        let url = "sgnl://linkdevice?uuid=AbC-12_x&pub_key=BQ%2Bxyz%3D&capabilities=backup5";
        assert_eq!(find(url), Some(url));
        assert_eq!(find(&format!("scan me: {url}\nthanks")), Some(url));
        assert_eq!(find(&format!("<{url}>")), Some(url));
    }

    #[test]
    fn ignores_what_is_not_a_code() {
        assert_eq!(find("sgnl://linkdevice?uuid=abc"), None);
        assert_eq!(find("sgnl://linkdevice?uuid=&pub_key=x"), None);
        assert_eq!(find("https://signal.me/#p/+15555550100"), None);
        assert_eq!(find("sgnl://signal.group/#abc"), None);
        assert_eq!(find("hello"), None);
    }

    #[test]
    fn only_our_own_fresh_codes_are_drawn() {
        assert!(drawable(true, true, 1_000, 60_000));
        assert!(!drawable(false, true, 1_000, 60_000), "not in Note to Self");
        assert!(!drawable(true, false, 1_000, 60_000), "someone else's");
        assert!(!drawable(true, true, 1_000, 1_000 + LIFETIME_MS), "expired");
    }
}
