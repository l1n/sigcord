//! Bridges to Discord: a bridge's own Signal account (guild-admind
//! `--bridge`, driven by a Discord bot) mirrors a Discord server as a
//! sigcord server it owns, and posts each Discord message as its author.
//!
//! A bridged post is an ordinary Signal message from the bridge's
//! account, `🪝 Name` then the text, as webhook posts are. Our apps show it
//! as Name when the manifest lists a [`crate::manifest::Bridge`] hosted by
//! its author; Signal's apps show the header line as it is. A Discord
//! channel's past is copied in as history (`Engine::bridge_import`), never
//! as Signal messages.

/// The body of a post made as `name`.
pub fn body(name: &str, text: &str) -> String {
    let head = crate::webhook::header(&crate::webhook::display_name("Discord", Some(name)));
    let text = text.trim_end();
    if text.is_empty() {
        head
    } else {
        format!("{head}\n{text}")
    }
}

/// What a sticker from Discord has for words. Of a message with both,
/// Signal's Android app shows only the words, its iPhone app only the
/// sticker; ours show the sticker ([`beside_sticker`]).
pub fn sticker_words(name: &str) -> String {
    // Not translated: it goes into the post, which everyone has the same of.
    format!("[sticker: {}]", name.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The body of a post that has a sticker, without what stands for it.
pub fn beside_sticker(body: &str) -> &str {
    match body.rsplit_once('\n') {
        Some((before, last)) if last.starts_with("[sticker: ") && last.ends_with(']') => before,
        _ => body,
    }
}

/// A post's name and text, if it has a bridge's header.
pub fn split(body: &str) -> Option<(&str, &str)> {
    let rest = body.strip_prefix("🪝 ")?;
    Some(rest.split_once('\n').unwrap_or((rest, "")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headed_bodies() {
        assert_eq!(body("Ada", "hi\n"), "🪝 Ada\nhi");
        assert_eq!(body("A\nda", ""), "🪝 Ada", "one line, and no empty text line");
        assert_eq!(body("  ", "x"), "🪝 Discord\nx");
        assert_eq!(split(&body("Ada", "two\nlines")), Some(("Ada", "two\nlines")));
        assert_eq!(split("🪝 Ada"), Some(("Ada", "")));
        assert_eq!(split("plain"), None);
    }

    #[test]
    fn a_stickers_words_are_for_signals_apps() {
        for name in ["Wave", "a\nb ]", "[x]"] {
            assert_eq!(beside_sticker(&body("Ada", &sticker_words(name))), "🪝 Ada");
        }
        assert_eq!(beside_sticker("🪝 Ada\nhi\n[sticker: Wave]"), "🪝 Ada\nhi");
        for other in ["🪝 Ada\nhi", "🪝 Ada\n[sticker: Wave] hi", "🪝 Ada", "[sticker: Wave]"] {
            assert_eq!(beside_sticker(other), other);
        }
    }
}
