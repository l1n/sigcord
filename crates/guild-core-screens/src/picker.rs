//! The panel for emoji, GIFs and stickers (see DESIGN.md, The expression
//! panel): its words, what's in the stickers' one scroll and in what
//! order, and which stickers what's being typed offers. The parts that
//! read packs are in `client/picker.rs`.

use crate::backend::Sticker;
use crate::ids::PackRef;
use crate::lang::Word;
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// The panel's three choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    #[default]
    Emoji,
    Gifs,
    Stickers,
}

/// What a message box offers, a chat's and a thread's alike: a GIF or a
/// sticker can be a reply on Signal (stickers.md), which is what puts it
/// in a thread. Both go at once, by themselves, so slowmode holds them
/// (`now`: a message may go now) as it does a poll, and an edit takes
/// neither.
pub fn choices(editing: bool, now: bool) -> Vec<Choice> {
    if editing || !now {
        vec![Choice::Emoji]
    } else {
        vec![Choice::Emoji, Choice::Gifs, Choice::Stickers]
    }
}

/// What the panel opens on, kept on this device: the choice last used and
/// the keyboard's height, upright and on its side, so the panel is the
/// keyboard's size before the keyboard has been seen this run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PanelPrefs {
    #[serde(default)]
    pub choice: Choice,
    #[serde(default)]
    pub keyboard: f32,
    #[serde(default)]
    pub keyboard_wide: f32,
}

/// What a section of the stickers' scroll is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionKind {
    Recent,
    Pack,
    /// The server's custom emoji, to send big.
    Emoji,
}

/// One section: a small title, then its stickers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerSection {
    /// "recent", or the pack's id: what the strip and the scroll agree on.
    pub key: String,
    pub kind: SectionKind,
    pub title: String,
    #[serde(default)]
    pub pack: Option<PackRef>,
    /// The strip's picture; none for Recent (a clock).
    #[serde(default)]
    pub cover: Option<u32>,
    /// None: the pack's list hasn't been read yet (`sticker_pack` reads it).
    pub stickers: Option<Vec<Sticker>>,
}

/// The title over the server's emoji among the stickers.
pub fn server_emoji_title(server: &str) -> String {
    match server.trim() {
        "" => tr!("Server emoji, sent big").into(),
        server => tr!("{server} emoji, sent big", in "a server's own emoji, among the stickers"),
    }
}

/// The sections in order: what was sent last, the server's own packs,
/// ours, and last the server's emoji. They're the smallest pictures here
/// and have a place of their own under Emoji, so they don't come before
/// the stickers; but as a sticker is the only way people on Signal's own
/// app see one, they stay.
pub fn in_order(recents: Vec<Sticker>, packs: Vec<StickerSection>) -> Vec<StickerSection> {
    let recent = (!recents.is_empty()).then(|| StickerSection { key: "recent".into(), kind: SectionKind::Recent, title: WORDS.recent.text().into(), pack: None, cover: None, stickers: Some(recents) });
    let (emoji, packs): (Vec<_>, Vec<_>) = packs.into_iter().partition(|p| p.kind == SectionKind::Emoji);
    // A pack with nothing in it has nothing to show or jump to.
    recent.into_iter().chain(packs).chain(emoji).filter(|s| s.stickers.as_ref().is_none_or(|l| !l.is_empty())).collect()
}

/// What a message box's text asks stickers for: the box holds one emoji
/// and nothing else (Signal's rule), or `:word` alone, of two letters or
/// more. None for anything else, so nobody writing a sentence sees them.
pub fn suggest_query(text: &str) -> Option<&str> {
    let t = text.trim();
    if crate::emoji::is_emoji_grapheme(t) {
        return Some(t);
    }
    let word = t.strip_prefix(':')?;
    let word = word.strip_suffix(':').unwrap_or(word);
    (word.chars().count() >= 2 && word.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+'))).then_some(word)
}

/// Every word the panel says that takes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    /// The composer's button, and the same one while the panel is open.
    pub open: Word,
    pub keyboard: Word,
    /// The computer's three buttons, each with a panel of its own.
    pub open_emoji: Word,
    pub open_gifs: Word,
    pub open_stickers: Word,
    pub emoji: Word,
    pub gifs: Word,
    pub stickers: Word,
    /// Each choice's search box.
    pub search_emoji: Word,
    pub search_gifs: Word,
    pub search_stickers: Word,
    pub clear_search: Word,
    /// Sections: Recent for stickers, Frequently Used for emoji.
    pub recent: Word,
    pub frequent: Word,
    pub results: Word,
    pub no_emoji: Word,
    pub no_stickers: Word,
    /// The stickers' last tiles, and the button to manage packs.
    pub add_pack: Word,
    pub make_sticker: Word,
    pub manage: Word,
    /// No packs at all.
    pub none_yet: Word,
    pub none_yet_note: Word,
    /// A pack whose list couldn't be read, with a tap to try again.
    pub pack_failed: Word,
    /// The handle at the panel's top, for a screen reader.
    pub taller: Word,
    pub shorter: Word,
}

pub const WORDS: Words = Words {
    open: word!("Emoji, GIFs and stickers"),
    keyboard: word!("Keyboard", in "a button: back to the keyboard, from the emoji, GIFs and stickers in its place"),
    open_emoji: word!("Select Emoji", in "a button by the message box: opens the emoji"),
    open_gifs: word!("Send a GIF"),
    open_stickers: word!("Send a Sticker"),
    emoji: word!("Emoji", in "a tab, beside GIFs and Stickers"),
    gifs: word!("GIFs", in "a tab, beside Emoji and Stickers"),
    stickers: word!("Stickers", in "a tab, beside Emoji and GIFs"),
    search_emoji: word!("Search emoji", in "in an empty search box"),
    search_gifs: word!("Search GIPHY", in "in an empty search box: GIPHY is the service the GIFs are from"),
    search_stickers: word!("Search stickers by emoji or name"),
    clear_search: word!("Clear search", in "a button: empties the search box"),
    recent: word!("Recent", in "a heading: the stickers you sent last"),
    frequent: word!("Frequently Used", in "a heading: the emoji you use most"),
    results: word!("Results", in "a heading: the emoji or stickers a search found"),
    no_emoji: word!("No emoji match that search."),
    // For translators: “heart” is a word that finds stickers by their emoji. That works in English only.
    no_stickers: word!("No stickers match that. Try an emoji, or a word like “heart”."),
    add_pack: word!("Add a pack", in "a button: more stickers"),
    make_sticker: word!("Make a sticker"),
    manage: word!("Manage sticker packs"),
    none_yet: word!("No stickers yet"),
    none_yet_note: word!("Sticker packs you install in Signal show here. Tap a sticker someone sent to add its pack."),
    pack_failed: word!("Couldn’t load this pack. Tap to try again.", in "a pack of stickers"),
    taller: word!("Show more", in "a button, as a screen reader says it: makes the panel of emoji, GIFs and stickers taller"),
    shorter: word!("Show less", in "a button, as a screen reader says it: makes the panel of emoji, GIFs and stickers shorter"),
};

#[cfg(test)]
mod tests {
    use super::*;

    fn st(pack: &str, id: u32) -> Sticker {
        Sticker { pack: PackRef { pack_id: pack.into(), pack_key: "k".into() }, sticker_id: id, emoji: "🦉".into() }
    }

    fn section(key: &str, kind: SectionKind, stickers: Option<Vec<Sticker>>) -> StickerSection {
        StickerSection { key: key.into(), kind, title: key.into(), pack: None, cover: Some(0), stickers }
    }

    #[test]
    fn recents_first_and_the_servers_emoji_last() {
        let packs = vec![
            section("emoji", SectionKind::Emoji, Some(vec![st("emoji", 0)])),
            section("theirs", SectionKind::Pack, None),
            section("empty", SectionKind::Pack, Some(vec![])),
            section("mine", SectionKind::Pack, Some(vec![st("mine", 0)])),
        ];
        let keys = |s: Vec<StickerSection>| s.into_iter().map(|s| s.key).collect::<Vec<_>>();
        assert_eq!(keys(in_order(vec![st("mine", 0)], packs.clone())), ["recent", "theirs", "mine", "emoji"], "one not read yet stays, an empty one goes");
        assert_eq!(keys(in_order(vec![], packs)), ["theirs", "mine", "emoji"]);
    }

    #[test]
    fn what_goes_at_once_waits_as_a_poll_does() {
        assert_eq!(choices(false, true), [Choice::Emoji, Choice::Gifs, Choice::Stickers]);
        for (editing, now) in [(false, false), (true, true), (true, false)] {
            assert_eq!(choices(editing, now), [Choice::Emoji], "editing {editing}, now {now}");
        }
    }

    #[test]
    fn only_one_emoji_or_a_word_after_a_colon_asks() {
        assert_eq!(suggest_query("🦉"), Some("🦉"));
        assert_eq!(suggest_query(" ❤️ "), Some("❤️"));
        assert_eq!(suggest_query(":owl"), Some("owl"));
        assert_eq!(suggest_query(":owl:"), Some("owl"));
        for no in ["", ":", ":o", "owl", "🦉🦉", "look 🦉", "see :owl", ":owl eyes", ":)", ":-)"] {
            assert_eq!(suggest_query(no), None, "{no:?}");
        }
    }
}
