//! Emoji & Stickers: a server's own emoji, making them, and its sticker
//! packs. The computer says what Signal's app shows for each, the phone
//! called that the "fallback"; "server emoji" is the phone's, and what the
//! packs' rows say on both.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub upload: Word,
    pub upload_go: Word,
    pub note: Word,
    pub upload_tip: Word,
    pub cant_upload: Word,
    pub none: Word,
    pub animated: Word,
    pub signal_shows: Word,
    pub remove: Word,

    // Uploading.
    pub name: Word,
    pub name_hint: Word,
    pub upload_note: Word,
    pub choose: Word,
    pub no_gifs: Word,
    pub name_rule: Word,

    /// Over those of other servers (`guest_emoji.rs`).
    pub guests_heading: Heading,
    pub guests_note: Word,

    // Its sticker packs.
    pub packs_heading: Heading,
    pub packs_note: Word,
    pub add_pack_heading: Heading,
    pub pack_link: Word,
    pub pack_name: Word,
    pub add: Word,
    pub pack_note: Word,
    /// The phone's, whose box for the link opens from a row.
    pub add_pack: Word,
    pub next: Word,
}

pub const WORDS: Words = Words {
    upload: word!("Upload Emoji", in "a button, and the title of its form"),
    upload_go: word!("Upload", in "a button: emoji for a server"),
    note: word!("Use them as :name: in messages and reactions. They're a Signal sticker pack, so they can be sent as stickers too.", in "a server's own emoji"),
    upload_tip: word!("Uploads a Signal sticker pack"),
    cant_upload: word!("This account can't upload sticker packs"),
    none: word!("No server emoji yet."),
    animated: word!("Animated", in "a tag on an emoji that moves"),
    signal_shows: word!("Signal app shows", in "before an ordinary emoji: what stands in for a server's own in Signal's apps"),
    remove: word!("Remove Emoji", in "a button: a server's own"),

    // Uploading.
    name: word!("Emoji's name", in "a box"),
    name_hint: word!("name", in "an empty box: an emoji's, in small letters"),
    upload_note: word!("Uploaded as one Signal sticker pack. PNG, or APNG and WebP to animate. Names are used as :name: in messages; the emoji on the right is what the regular Signal app shows for reactions."),
    choose: word!("Choose PNG, APNG or WebP images", in "over the window where files are picked"),
    no_gifs: word!("Animated GIFs need converting to APNG or animated WebP first: Signal stickers can't be GIFs."),
    name_rule: word!("2–32 lowercase letters, digits or _", in "an emoji's name"),

    guests_heading: Heading(word!("From other Discord servers", in "a heading: over emoji")),
    guests_note: word!("In messages that came from Discord. They aren't in anyone's emoji picker. One you remove shows as its name, and doesn't come back."),

    // Its sticker packs.
    packs_heading: Heading(word!("Sticker packs", in "a heading")),
    packs_note: word!("Packs added here show in everyone's sticker picker."),
    add_pack_heading: Heading(word!("Add a Signal sticker pack", in "a heading")),
    pack_link: word!("The sticker pack's link", in "a box"),
    pack_name: word!("Pack name", in "an empty box: a sticker pack's"),
    add: word!("Add", in "a button: what the box beside it says goes into the list"),
    add_pack: word!("Add a sticker pack", in "a button, and the title of what it opens"),
    next: word!("Next", in "a button: the sticker pack whose link was typed shows next, to be added"),
    pack_note: word!("Copy the link from Signal's sticker pack share button or signal.art."),
};

/// "Emoji — 12".
pub fn heading(n: usize) -> String {
    lang::headed(tr!("Emoji", in "a heading: a server's own"), n)
}

/// Under a pack: what it is, and the start of its id.
pub fn pack_line(holds_emoji: bool, id: &str) -> String {
    let kind = if holds_emoji { tr!("holds server emoji", in "a sticker pack") } else { tr!("sticker pack", in "what this is, before its id") };
    // Not translated: an id, cut short.
    lang::facts([kind.to_string(), format!("{}…", id.chars().take(8).collect::<String>())])
}

pub fn not_a_pack() -> String {
    tr!("That isn't a Signal sticker pack link ({example})", example = "https://signal.art/addstickers/#pack_id=…&pack_key=…")
}

/// Files picked that can't be one, by name.
pub fn skipped(names: &[String]) -> String {
    tr!("Skipped {files}: emoji must be PNG, APNG or WebP. Convert a GIF to APNG or animated WebP first.", files = lang::commas(names))
}

pub fn taken(name: &str) -> String {
    tr!(":{name}: is taken", in "an emoji's name: the server has one called that")
}

pub fn unusable(why: &str) -> String {
    lang::because(tr!("That image can't be used"), why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs() {
        assert_eq!(pack_line(true, "0123456789abcdef"), "holds server emoji · 01234567…");
        assert_eq!(pack_line(false, "0123"), "sticker pack · 0123…");
        assert!(not_a_pack().ends_with("#pack_id=…&pack_key=…)"));
    }

    #[test]
    fn files() {
        assert_eq!(heading(5), "Emoji — 5");
        assert!(skipped(&["a.gif".into(), "b.gif".into()]).starts_with("Skipped a.gif, b.gif: "));
        assert_eq!(unusable("it's empty"), "That image can't be used: it's empty");
    }
}
