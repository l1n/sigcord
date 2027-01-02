//! A server's invites: Invite People, the Invites page (the link, the
//! codes that ride on it, the vanity name), Join Requests, and Join a
//! Server. What a link is for and how joining goes are `invite_words`',
//! the link's modes and limits `admin_view`'s.
//!
//! The apps differed in "Look Up" and "Preview", "Create Invite" and "New
//! invite", "Clear" and "Remove", and the page of join requests still told
//! people to pick "Ask me first", a mode that's been "Ask to join" since
//! the modes are core's.

use super::Heading;
use crate::admin_view::INVITE_MODES;
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    // Invite People: the contacts.
    pub contacts_heading: Heading,
    pub loading: Word,
    pub all_here: Word,
    pub search: Word,
    pub no_match: Word,
    pub invite: Word,
    pub invited: Word,
    pub adds_everywhere: Word,
    pub on_sigcord: Word,
    pub on_sigcord_note: Word,

    // The link.
    pub intro: Word,
    pub link_heading: Heading,
    /// Under the contacts, where the page comes second.
    pub or_link_heading: Heading,
    pub expire_after: Word,
    pub expire_after_heading: Heading,
    pub max_uses: Word,
    pub max_uses_heading: Heading,
    pub expired: Word,
    pub copy: Word,
    pub copied: Word,
    pub copy_link: Word,
    pub link_copied: Word,
    pub share_link: Word,
    pub reset_link: Word,
    pub reset_link_tip: Word,

    // The codes.
    pub codes_heading: Heading,
    pub codes_note: Word,
    pub no_codes: Word,
    pub create: Word,
    pub new_title: Word,
    pub create_and_copy: Word,
    pub creating: Word,
    pub new_expires_heading: Heading,
    pub new_max_uses_heading: Heading,
    pub link_first: Word,
    pub delete: Word,

    // The vanity name.
    pub vanity: Word,
    pub vanity_heading: Heading,
    pub vanity_note: Word,
    pub vanity_off: Word,
    pub vanity_turned_off: Word,
    pub vanity_use: Word,
    pub saving: Word,
    pub remove_vanity: Word,
    pub copy_name: Word,
    pub name_copied: Word,

    // Who asked to join.
    pub by_link: Word,
    pub let_in: Word,
    pub let_in_signal: Word,
    pub turn_down: Word,

    // Join a Server.
    pub join_title: Word,
    pub join_intro: Word,
    pub link_or_name: Word,
    pub link_or_name_heading: Heading,
    pub paste: Word,
    pub look_up: Word,
    pub not_working: Word,
}

pub const WORDS: Words = Words {
    contacts_heading: Heading(word!("Add from contacts", in "a heading: people to invite to a server")),
    loading: word!("Loading contacts…"),
    all_here: word!("Everyone in your contacts is already here.", in "nobody is left to invite to a server"),
    search: word!("Search contacts", in "an empty search box"),
    no_match: word!("No one matches.", in "a search among your contacts"),
    invite: word!("Invite", in "a button: somebody to a server"),
    invited: word!("Invited", in "in place of a button: somebody, to a server"),
    adds_everywhere: word!("Adds them to every open channel's Signal group", in "under somebody's name, in a list of whom to invite to a server"),
    on_sigcord: word!("They use sigcord (add them to the sync group)", in "a box to tick: whom you invite to a server"),
    on_sigcord_note: word!("People on the regular Signal app are added to channel groups only; untick the box for them."),

    intro: word!("The server's link: who it lets in, and for how long."),
    link_heading: Heading(word!("Invite link", in "a heading: a server's")),
    or_link_heading: Heading(word!("Or, send an invite link", in "a heading, after a list of people to invite one by one")),
    expire_after: word!("Expire after", in "an invite link: how long it works"),
    expire_after_heading: Heading(word!("Expire after", in "an invite link: how long it works")),
    max_uses: word!("Max uses", in "an invite link: how many can join with it"),
    max_uses_heading: Heading(word!("Max uses", in "an invite link: how many can join with it")),
    expired: word!("Expired", in "an invite link"),
    copy: word!("Copy", in "a button: an invite link"),
    copied: word!("Copied", in "on the Copy button, once a link was copied"),
    copy_link: word!("Copy link", in "a button: an invite link"),
    link_copied: word!("Invite link copied."),
    share_link: word!("Share link", in "a button: an invite link"),
    reset_link: word!("Reset link", in "a button: an invite link stops working, and there's a new one"),
    reset_link_tip: word!("Reset link: the old one stops working", in "a button: an invite link"),

    codes_heading: Heading(word!("Invites", in "a heading: the codes people can join a server with")),
    codes_note: word!("Each invite is the server's link with a code: its own expiry and uses, and who made it. People coming with one in this app are let in by its maker's app while it's good. Signal's own apps see the ordinary link. Resetting the link retires every invite."),
    no_codes: word!("No invites yet.", in "the codes people can join a server with"),
    create: word!("Create Invite", in "a button: a code people can join a server with"),
    new_title: word!("New Invite", in "a heading: making a code people can join a server with"),
    create_and_copy: word!("Create and Copy", in "a button: an invite, whose link is copied"),
    creating: word!("Creating…", in "on a button: an invite"),
    new_expires_heading: Heading(word!("New invite expires after", in "a heading: how long it works")),
    new_max_uses_heading: Heading(word!("New invite max uses", in "a heading: how many can join with it")),
    link_first: word!("Turn the invite link on first."),
    delete: word!("Delete invite", in "a button: a code people can join a server with"),

    vanity: word!("Vanity name", in "a server's own name to join by, like nightowls.01"),
    vanity_heading: Heading(word!("Vanity name", in "a server's own name to join by, like nightowls.01")),
    vanity_note: word!("A Signal username people can type to join instead of a link, like nightowls.01. It must be a member's account that stays online (guild-admind is ideal): it answers a \"join\" message with the invite link, so the link has to be on."),
    vanity_off: word!("Off: people need the link.", in "a server's own name to join by"),
    vanity_turned_off: word!("The vanity name is off.", in "a server's own name to join by"),
    vanity_use: word!("People join with it under Join a Server.", in "a server's own name to join by"),
    saving: word!("Saving…", in "on a button"),
    remove_vanity: word!("Remove", in "a button: turns off a server's own name to join by"),
    copy_name: word!("Copy name", in "a button: a server's own name to join by"),
    name_copied: word!("Name copied.", in "a server's own name to join by"),

    by_link: word!("Asked through the invite link", in "under somebody's name: how they asked to join a server"),
    let_in: word!("Let in", in "a button: somebody who asked may join the server"),
    let_in_signal: word!("Let in (Signal app only)", in "a button: somebody who asked may join the server's channels, without sigcord's own group"),
    turn_down: word!("Turn down", in "a button: somebody who asked can't join the server"),

    join_title: word!("Join a Server", in "a heading, and what opens it"),
    join_intro: word!("Paste an invite link, or type a server's name, to see the server and join it."),
    link_or_name: word!("Invite link or server name", in "a box"),
    link_or_name_heading: Heading(word!("Invite link or server name", in "a box")),
    paste: word!("Paste", in "a button: what was copied goes into the box"),
    look_up: word!("Look Up", in "a button: what an invite link or a server's name leads to"),
    not_working: word!("That link doesn't work. It may have been reset or turned off.", in "an invite link"),
};

/// Beside an invite's code.
pub fn made_by(name: &str) -> String {
    tr!("by {name}", in "an invite: who made it")
}

/// Once it's saved.
pub fn vanity_saved(name: &str) -> String {
    // For translators: {name} is a server's own name to join by, like nightowls.01.
    tr!("People can join with {name}.")
}

/// Under it while it's on: whose app answers.
pub fn vanity_on(name: &str, host: &str) -> String {
    // For translators: {name} is a server's own name to join by, like nightowls.01; {host} is a person.
    tr!("People can join with {name}. {host}'s app answers with the invite link.")
}

/// The examples in Join a Server's empty box, and under it.
pub fn join_hint() -> String {
    tr!("{link} or {name}", in "examples in an empty box: an invite link, or a server's name", link = "https://signal.group/#…", name = "nightowls.01")
}

pub fn join_examples() -> String {
    tr!("Links look like {link}; names like {name}", in "invite links and servers' names", link = "https://signal.group/#CjQKI…", name = "nightowls.01")
}

/// Join a Server's button, once it's known what the link leads to.
pub fn join_button(server: bool, approval: bool) -> &'static str {
    match (approval, server) {
        (true, _) => super::discovery::WORDS.ask_to_join.text(),
        (false, true) => tr!("Join Server", in "a button"),
        (false, false) => tr!("Join Group", in "a button: a Signal group"),
    }
}

/// In, where nothing else on the screen says what comes next.
pub fn joined_notice(server: &str) -> String {
    tr!("Joined {server}. Its channels show up as Signal adds you to them.")
}

/// Over the people who asked.
pub fn requests_note() -> String {
    tr!(
        "People who asked to join through the invite link. \"{let_in}\" adds them everywhere, for people on sigcord; \"{signal_only}\" adds them to the channels but not the hidden sync group, for people on the official Signal app.",
        in "the two in quotes are the buttons'",
        let_in = WORDS.let_in,
        signal_only = WORDS.let_in_signal
    )
}

/// Nobody waits: with a link that asks (`approval`), and with any other.
pub fn no_requests(mode: &str) -> String {
    let (asks, name, _) = &INVITE_MODES[1];
    if mode == *asks {
        tr!("Nobody's waiting. People who ask through the link show up here.", in "to join a server").into()
    } else {
        tr!("Nobody's waiting. Set the link to \"{mode}\" to choose who joins.", in "to join a server; mode is one of the link's: Ask to join", mode = name)
    }
}

pub fn was_let_in(name: &str) -> String {
    tr!("Let {name} in.", in "somebody who asked to join the server")
}

pub fn was_turned_down(name: &str) -> String {
    tr!("Turned down {name}.", in "somebody who asked to join the server")
}

/// What the phone hands other apps to share: whoever gets it may have any
/// language, or none of ours.
// Not translated: it leaves the device (docs/design/languages-lists.md).
pub fn share_text(server: Option<&str>, link: &str) -> String {
    format!("Join {} on Signal: {link}", server.unwrap_or("my server"))
}

/// Under a link that's stopped: why, and what to do about it.
pub fn spent_line(status: &str, can_set: bool) -> String {
    lang::sentences([lang::ended(status), crate::invite_words::spent_advice(can_set).to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_waits() {
        assert!(no_requests("approval").ends_with("show up here."));
        assert_eq!(no_requests("open"), "Nobody's waiting. Set the link to \"Ask to join\" to choose who joins.");
        assert!(requests_note().contains("\"Let in\" adds them everywhere"));
    }

    #[test]
    fn joining() {
        assert_eq!(join_button(true, true), "Ask to Join");
        assert_eq!(join_button(false, true), "Ask to Join");
        assert_eq!(join_button(true, false), "Join Server");
        assert_eq!(join_button(false, false), "Join Group");
        assert_eq!(join_hint(), "https://signal.group/#… or nightowls.01");
    }

    #[test]
    fn what_is_shared_stays_english() {
        let shared = lang::with(lang::MADE_UP, || share_text(None, "https://x"));
        assert_eq!(shared, "Join my server on Signal: https://x");
    }
}
