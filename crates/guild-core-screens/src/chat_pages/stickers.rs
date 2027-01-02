//! Stickers: the picker's empty page, Manage Sticker Packs, a pack looked
//! at, and a server's packs on the phone (`picker`, `views::sticker_pack`
//! and `sticker_maker` have the rest). The phone asked "Add this pack to
//! Night Owls?" over "12 stickers by Ada", where a pack's own page says
//! "12 stickers · by Ada".

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};

words! {
    /// The computer's pane beside them.
    click_to_send: Word = word!("Click to send", in "under a sticker shown big"),
    point_at: Word = word!("Point at a sticker to see it big. Click to send."),
    none_yet_note: Word = word!("Sticker packs you install in Signal show here, from your phone. Click a sticker someone sent to add its pack, or add one by its link in Manage.", in "Manage is a page: Manage sticker packs"),
    pack_failed: Word = word!("Couldn't load this pack. Click to try again.", in "a pack of stickers"),

    // Manage Sticker Packs.
    title: Word = word!("Sticker packs", in "a heading"),
    create: Word = word!("Create sticker pack", in "a button"),
    this_servers: Heading = Heading(word!("This server's", in "a heading over sticker packs")),
    yours: Heading = Heading(word!("Yours, in every chat", in "a heading over sticker packs")),
    holds_emoji: Word = word!("Holds this server's emoji", in "under the name of a sticker pack"),
    for_everyone: Word = word!("Added for everyone here", in "under the name of a server's sticker pack"),
    installed: Word = word!("Installed in your Signal", in "under the name of a sticker pack"),
    move_up: Word = word!("Move up", in "a button: a sticker pack, in the list"),
    move_down: Word = word!("Move down", in "a button: a sticker pack, in the list"),
    remove: Word = word!("Remove", in "a button: a sticker pack"),
    none: Word = word!("No sticker packs yet."),
    by_link: Heading = Heading(word!("Add a pack by its link", in "a heading: a sticker pack")),
    link: Word = word!("The pack's link", in "a box: a sticker pack's"),
    open: Word = word!("Open", in "a button: shows the sticker pack whose link was pasted"),
    by_link_note: Word = word!("Opens the pack. Add puts it in your Signal's stickers, on all your devices.", in "under the box for a sticker pack's link; Add is a button on what opens"),

    // A pack, looked at.
    pack: Word = word!("Sticker pack", in "the name of what opens, as a screen reader says it"),
    loading: Word = word!("Loading…", in "a sticker pack"),
    try_again: Word = word!("Try again", in "a button: a sticker pack didn't load"),
    copy_link: Word = word!("Copy link", in "a button: a sticker pack's link"),
    copied: Word = word!("Copied", in "in place of Copy link, once it was pressed"),
    link_tip: Word = word!("The pack's signal.art link", in "of a button: copies it"),
    share: Word = word!("Share", in "a button: gives a sticker pack's link to another app"),

    // Added to a server, on the phone.
    untitled: Word = word!("Stickers", in "in place of the name of a sticker pack that has none"),
    pack_name: Word = word!("Name in the sticker picker", in "a box: what a server calls a sticker pack"),
    add_note: Word = word!("Everyone here gets it in their sticker picker. It stays the pack’s owner’s: they can’t be stopped from changing it."),
    add: Word = word!("Add pack", in "a button: a sticker pack, to a server"),

    // The maker's (`sticker_maker`), which it doesn't hand over.
    not_standard: Word = word!("Signal's stickers take standard emoji.", in "why a server's own emoji can't stand for a sticker"),
    packs: Word = word!("‹ Packs", in "a button: back to the list of the sticker packs you've made"),
    stickers: Heading = Heading(word!("Stickers", in "a heading: those in a pack that's being made")),
    link_heading: Heading = Heading(word!("Link", in "a heading: to a sticker pack that was published")),
    choose_square: Word = word!("Choose the square", in "a heading: which part of a picture a sticker shows"),
    use_square: Word = word!("Use square", in "a button: a sticker shows this part of its picture"),
    title_hint: Word = word!("Name your pack", in "in the empty box for a sticker pack's name"),
    author_name: Word = word!("Your name", in "in the empty box for who made a sticker pack"),
    add_pictures: Word = word!("Add pictures", in "a button: each becomes a sticker"),
    remove_emoji: Word = word!("Remove", in "an emoji: a sticker stands for it no longer"),
    not_a_picture: Word = word!("That isn't a picture file."),
}

/// Before a pack is added to a server, which may have no name yet.
pub fn add_title(server: &str) -> String {
    match server.trim() {
        "" => tr!("Add this pack to this server?", in "a sticker pack").into(),
        server => tr!("Add this pack to {server}?", in "a sticker pack"),
    }
}

pub fn added(pack: &str, server: &str) -> String {
    match (pack.trim(), server.trim()) {
        ("", "") => tr!("Added the pack to this server's stickers.").into(),
        ("", server) => tr!("Added the pack to {server}'s stickers."),
        (pack, "") => tr!("Added {pack} to this server's stickers.", in "a sticker pack"),
        (pack, server) => tr!("Added {pack} to {server}'s stickers.", in "a sticker pack"),
    }
}

/// A picture for a sticker couldn't be read, and what the system says.
pub fn not_read(why: &str) -> String {
    lang::ended(&lang::because(tr!("Couldn't read that file"), why))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_or_a_server_without_a_name() {
        assert_eq!(added("Owls", "Night Owls"), "Added Owls to Night Owls's stickers.");
        assert_eq!(added("", "Night Owls"), "Added the pack to Night Owls's stickers.");
        assert_eq!(added("Owls", ""), "Added Owls to this server's stickers.");
        assert_eq!(add_title(""), "Add this pack to this server?");
        assert_eq!(not_read("no such file"), "Couldn't read that file: no such file.");
    }
}
