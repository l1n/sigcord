//! What Discord's message box does with two things typed in it instead of
//! posting them: `+:tada:` reacts to the newest message, and `s/old/new`
//! edits your own last one (see docs/design/composing.md, Typed
//! shortcuts). Read here; `Client::run_typed` carries them out.

use crate::lang::Word;
use crate::{tr, word};
use std::ops::Range;

/// The reaction a `+…` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// `+:name:`: the server's own emoji or a standard one's shortcode. No
    /// such emoji: it's ordinary text.
    Name(String),
    /// `+🎉`: what picking a suggestion makes of the name.
    Emoji(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shortcut {
    React(Wanted),
    Replace { old: String, new: String },
}

/// The shortcut `text` is, if it's one and nothing more.
pub fn parse(text: &str) -> Option<Shortcut> {
    react(text.trim()).map(Shortcut::React).or_else(|| replacement(text))
}

/// Whether a composer's text goes to `Client::run_typed` rather than out
/// as a message: a "/" command, or a shortcut. In a `reply` a shortcut is
/// just text: it says which message it's about, and it isn't the one the
/// shortcut would act on.
pub fn runs(text: &str, reply: bool) -> bool {
    text.trim_start().starts_with('/') || (!reply && parse(text).is_some())
}

fn react(t: &str) -> Option<Wanted> {
    use unicode_segmentation::UnicodeSegmentation;
    let rest = t.strip_prefix('+')?;
    if let Some(name) = rest.strip_prefix(':').and_then(|r| r.strip_suffix(':')) {
        return crate::emoji::is_shortcode(name).then(|| Wanted::Name(name.into()));
    }
    let mut g = rest.graphemes(true);
    let one = g.next().filter(|_| g.next().is_none())?;
    crate::emoji::is_emoji_grapheme(one).then(|| Wanted::Emoji(one.into()))
}

/// `s/old/new`, on one line, `old` not empty. `\/` is a slash that doesn't
/// end `old`. Everything after the second slash is `new`, slashes and all
/// (so `s/a/b/` puts "b/"), as on Discord.
fn replacement(text: &str) -> Option<Shortcut> {
    let rest = text.trim_start().strip_prefix("s/")?;
    if rest.contains(['\n', '\r']) {
        return None;
    }
    let end = rest.char_indices().find(|&(i, c)| c == '/' && !rest[..i].ends_with('\\')).map(|(i, _)| i).filter(|&i| i > 0)?;
    let part = |s: &str| s.replace("\\/", "/");
    Some(Shortcut::Replace { old: part(&rest[..end]), new: part(&rest[end + 1..]) })
}

/// `source` (a message as typed, its mentions as `<@aci>`) with the first
/// `old` in it replaced; None if it isn't there. Letters inside a
/// mention's id aren't on screen, so they don't count: "a" would break it.
pub fn replace_first(source: &str, old: &str, new: &str) -> Option<String> {
    let mentions = mentions(source);
    let mut from = 0;
    while let Some(i) = source[from..].find(old).map(|i| i + from) {
        let hit = i..i + old.len();
        let cuts = mentions.iter().any(|m| hit.start < m.end && m.start < hit.end && !(hit.start <= m.start && m.end <= hit.end));
        if !cuts {
            return Some(format!("{}{new}{}", &source[..hit.start], &source[hit.end..]));
        }
        from = i + source[i..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

fn mentions(source: &str) -> Vec<Range<usize>> {
    source
        .match_indices("<@")
        .filter_map(|(i, _)| {
            let end = source[i..].find('>')? + i;
            crate::rich::is_aci(&source[i + 2..end]).then_some(i..end + 1)
        })
        .collect()
}

pub const NOTHING_TO_REACT_TO: Word = word!("There's no message here to react to.");
pub const CANT_REACT: Word = word!("The newest message here can't take a reaction.");
pub const GONE: Word = word!("The newest message was just deleted, so nothing was done.");
pub const NOTHING_TO_EDIT: Word = word!("You have no message here to change. To send this as text, put it in `backticks`.");
pub const CANT_EDIT: Word = word!("Your last message here can't be edited: only plain text can.");
pub const WOULD_BE_EMPTY: Word = word!("That would leave your last message empty. Delete it instead.");

pub fn not_in_it(old: &str) -> String {
    tr!("Your last message here doesn't say “{words}”, so nothing was changed. To send this as text, put it in `backticks`.", words = old)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Option<Shortcut> {
        Some(Shortcut::React(Wanted::Name(s.into())))
    }

    #[test]
    fn a_reaction_and_nothing_more() {
        assert_eq!(parse("+:tada:"), name("tada"));
        assert_eq!(parse(" +:owl_eyes: "), name("owl_eyes"), "a space around it, as picking one leaves");
        assert_eq!(parse("+:+1:"), name("+1"));
        for e in ["🎉", "👍🏽", "❤️", "👩‍🚀", "🇸🇪", "1️⃣"] {
            assert_eq!(parse(&format!("+{e} ")), Some(Shortcut::React(Wanted::Emoji(e.into()))));
        }
        for t in ["", "+", "+1", "+a", "+:", "+::", "+:tada", ":tada:", "🎉", "+ :tada:", "+:tada: yes", "a +:tada:", "+:a b:", "+:tada::tada:", "+🎉🎉", "+🎉 ok", "++:tada:", "`+:tada:`"] {
            assert_eq!(parse(t), None, "{t:?}");
        }
    }

    #[test]
    fn a_replacement() {
        let r = |old: &str, new: &str| Some(Shortcut::Replace { old: old.into(), new: new.into() });
        assert_eq!(parse("s/teh/the"), r("teh", "the"));
        assert_eq!(parse("s/a b/c d "), r("a b", "c d "), "spaces kept");
        assert_eq!(parse("s/teh/the/"), r("teh", "the/"), "Discord's: the rest is the new text");
        assert_eq!(parse("s/ very/"), r(" very", ""));
        assert_eq!(parse(r"s/and\/or/or"), r("and/or", "or"));
        for t in ["s/foo", "s/", "s//x", "s", "src/a/b", "/s/a/b", "is/a/b", "S/a/b", "s/a\n/b", r"s/a\/b"] {
            assert_eq!(parse(t), None, "{t:?}");
        }
    }

    #[test]
    fn what_core_runs() {
        assert!(runs("/shrug", false) && runs(" /shrug", true));
        assert!(runs("+:x:", false) && runs("s/a/b", false));
        assert!(!runs("+:x:", true) && !runs("s/a/b", true), "in a reply it's text");
        assert!(!runs("hi", false));
    }

    #[test]
    fn the_first_only_and_never_inside_a_mention() {
        assert_eq!(replace_first("teh cat, teh dog", "teh", "the").as_deref(), Some("the cat, teh dog"));
        assert_eq!(replace_first("The cat", "the", "a"), None, "case counts");
        let ada = "<@a0000000-0000-4000-8000-00000000000a>";
        let s = format!("hi {ada} are you");
        assert_eq!(replace_first(&s, "a", "A"), Some(format!("hi {ada} Are you")));
        assert_eq!(replace_first(&s, "0", "1"), None);
        assert_eq!(replace_first(&s, "<@", "x"), None);
        assert_eq!(replace_first(&s, ada, "all").as_deref(), Some("hi all are you"), "a whole one may go");
        assert_eq!(replace_first("éé", "é", "e").as_deref(), Some("eé"));
    }
}
