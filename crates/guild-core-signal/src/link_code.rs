//! Signal's device-link codes, `sgnl://linkdevice?uuid=…&pub_key=…`: what a
//! new device shows as a QR code for the account's phone to scan. A phone
//! can't scan its own screen, so sigcord on the phone can share its code to
//! Note to Self, and sigcord on the computer draws it as a QR code.
//!
//! Only codes you sent yourself are drawn: someone getting you to scan
//! their code is how accounts are taken over, which is why Signal links by
//! camera only.

use crate::linking::codes::LIFETIME;

/// When a code sent to Note to Self stops working (Unix ms): the computer
/// can't tell how old it was when it was sent. Ours alone, and Signal's
/// apps pass over a name they don't know in a code.
const UNTIL: &str = "&until=";

/// A code to send, saying how long it works.
pub fn stamped(url: &str, until: u64) -> String {
    format!("{url}{UNTIL}{until}")
}

/// The first link code in a message, if it has one, as it was sent.
pub fn find(text: &str) -> Option<&str> {
    let start = text.find("sgnl://linkdevice?")?;
    let rest = &text[start..];
    let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')')).unwrap_or(rest.len());
    let url = &rest[..end];
    let query = &url["sgnl://linkdevice?".len()..];
    let has = |k: &str| query.split('&').any(|p| p.strip_prefix(k).is_some_and(|v| v.starts_with('=') && v.len() > 1));
    (has("uuid") && has("pub_key")).then_some(url)
}

/// A code to draw, without its stamp, and until when it works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub url: String,
    pub until: u64,
}

/// The code in a message, if it's to be drawn: ours, in Note to Self, and
/// it still works. Whatever its stamp says, no code outlives Signal's 90
/// seconds from when it was sent.
pub fn drawable(text: &str, note_to_self: bool, mine: bool, sent_at: u64, now: u64) -> Option<Drawn> {
    if !note_to_self || !mine {
        return None;
    }
    let code = find(text)?;
    let last = sent_at + LIFETIME.as_millis() as u64;
    let (url, until) = match code.split_once(UNTIL) {
        // Only at the end, where `stamped` puts it.
        Some((url, at)) => (url, at.parse::<u64>().ok()?.min(last)),
        None => (code, last),
    };
    (now < until).then(|| Drawn { url: url.into(), until })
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

    const URL: &str = "sgnl://linkdevice?uuid=abc&pub_key=xyz";

    #[test]
    fn only_our_own_fresh_codes_are_drawn() {
        let drawn = |note, mine, now| drawable(URL, note, mine, 1_000, now);
        assert_eq!(drawn(true, true, 60_000), Some(Drawn { url: URL.into(), until: 91_000 }));
        assert_eq!(drawn(false, true, 60_000), None, "not in Note to Self");
        assert_eq!(drawn(true, false, 60_000), None, "someone else's");
        assert_eq!(drawn(true, true, 91_000), None, "it ran out");
        assert_eq!(drawable("no code", true, true, 1_000, 1_000), None);
    }

    /// Sent 20 s after it was shown: it has 70 left, not 90.
    #[test]
    fn a_stamped_code_ends_when_signal_ends_it() {
        let text = stamped(URL, 71_000);
        let drawn = |now| drawable(&text, true, true, 1_000, now);
        assert_eq!(drawn(70_999), Some(Drawn { url: URL.into(), until: 71_000 }), "drawn without its stamp");
        assert_eq!(drawn(71_000), None);
    }

    /// The stamp can only make it shorter, and nonsense isn't drawn.
    #[test]
    fn a_stamp_cant_keep_a_code_alive() {
        let far = stamped(URL, u64::MAX);
        assert_eq!(drawable(&far, true, true, 1_000, 2_000).unwrap().until, 91_000);
        assert_eq!(drawable(&far, true, true, 1_000, 91_000), None);
        assert_eq!(drawable(&format!("{URL}&until=soon"), true, true, 1_000, 2_000), None);
    }
}
