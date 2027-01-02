//! What the apps say around an invite link, once for both (see
//! docs/design/shared-logic.md): a link's preview line, Join's progress,
//! and the server's own link when there's none to share. Each app wrote
//! its own, and they drifted: "3 members · a Signal group · someone lets
//! you in" on the computer, "3 members · Signal group · Asks to join" on
//! the phone; "You're in. It shows in your server list." against "You're
//! in this server." for a plain group too; "Signal is turning the link
//! on…" against "Making the link…".

use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

/// How long Join waits for a server's account to answer for its vanity
/// name (`Client::resolve_vanity`), which [`resolving`] tells people.
pub const RESOLVE_WAIT_SECS: u64 = 20;

/// The words with nothing to fill in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct InviteWords {
    /// A listing's or a link's preview, while it's looked up.
    pub looking_up: Word,
    /// Its preview couldn't be had.
    pub lookup_failed: Word,
    /// A link with no name of its own (a listing posted by hand).
    pub unnamed: Word,
    /// Join pressed, until it's done.
    pub joining: Word,
    /// We asked to join; an admin lets us in.
    pub asked: Word,
    /// The server's link is off.
    pub link_off: Word,
    /// The link is on but Signal hasn't made it yet.
    pub link_coming: Word,
}

pub const WORDS: InviteWords = InviteWords {
    looking_up: word!("Looking up the link…", in "an invite link, before it can be joined"),
    lookup_failed: word!("Couldn't look up the link", in "an invite link"),
    unnamed: word!("A Signal group", in "in place of a group's name, where its invite link gives none"),
    joining: word!("Joining…", in "a server or group, by its invite link"),
    asked: word!("Asked to join. You'll be in once an admin lets you in."),
    link_off: word!("The invite link is off."),
    link_coming: word!("Signal is turning the link on…", in "a server's invite link"),
};

/// A link's preview under its title: "3 members · Signal group · An
/// admin approves new members". A plain Signal group says so; a link
/// that asks says who answers, in Signal's words (its group link's line
/// says the same: `plain_group`).
pub fn preview_facts(member_count: u32, server: bool, approval: bool) -> String {
    lang::facts([
        tr_n!(n = member_count, "1 member", "{n} members"),
        if server { String::new() } else { tr!("Signal group", in "what an invite link leads to, when it isn't a sigcord server").into() },
        if approval { tr!("An admin approves new members").into() } else { String::new() },
    ])
}

/// While Join asks a server's account for the link behind its name.
pub fn resolving(name: &str) -> String {
    // For translators: {name} is a server's own name to join by, like nightowls.01.
    tr_n!(
        n = RESOLVE_WAIT_SECS,
        "Asking {name} for its invite link… This can take up to 1 second.",
        "Asking {name} for its invite link… This can take up to {n} seconds."
    )
}

/// In: where it shows now, a server in the server list, a plain group
/// with the chats.
pub fn joined(server: bool) -> &'static str {
    if server {
        tr!("You're in. It shows in your server list.", in "after joining a server")
    } else {
        tr!("You're in. It shows with your chats.", in "after joining a Signal group")
    }
}

/// After a spent link's status ("Expired", "Used up"): what to do about
/// it, for someone who may set its limits ([`crate::admin_view::ServerCaps`]'s
/// `invites`), and for someone who may not.
pub fn spent_advice(can_set: bool) -> &'static str {
    if can_set {
        tr!("Pick new limits to turn the link back on.", in "after: an invite link has expired, or is used up")
    } else {
        tr!("Ask an admin for a new link.", in "after: an invite link has expired, or is used up")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_previews_line() {
        assert_eq!(preview_facts(1, true, false), "1 member");
        assert_eq!(preview_facts(12, false, false), "12 members · Signal group");
        assert_eq!(preview_facts(3, false, true), "3 members · Signal group · An admin approves new members");
        assert_eq!(preview_facts(0, true, true), "0 members · An admin approves new members");
    }

    #[test]
    fn joins_words() {
        assert_eq!(resolving("nightowls.01"), "Asking nightowls.01 for its invite link… This can take up to 20 seconds.");
        assert!(joined(true).contains("server list") && joined(false).contains("chats"));
        assert_ne!(spent_advice(true), spent_advice(false));
        assert!(WORDS.looking_up.text().ends_with('…') && WORDS.link_coming.text().ends_with('…'));
    }
}
