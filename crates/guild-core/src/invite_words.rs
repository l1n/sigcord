//! What the apps say around an invite link, once for both (see
//! docs/design/shared-logic.md): a link's preview line, Join's progress,
//! and the server's own link when there's none to share. Each app wrote
//! its own, and they drifted: "3 members · a Signal group · someone lets
//! you in" on the computer, "3 members · Signal group · Asks to join" on
//! the phone; "You're in. It shows in your server list." against "You're
//! in this server." for a plain group too; "Signal is turning the link
//! on…" against "Making the link…".

use serde::Serialize;

/// How long Join waits for a server's account to answer for its vanity
/// name (`Client::resolve_vanity`), which [`resolving`] tells people.
pub const RESOLVE_WAIT_SECS: u64 = 20;

/// The words with nothing to fill in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct InviteWords {
    /// A listing's or a link's preview, while it's looked up.
    pub looking_up: &'static str,
    /// Its preview couldn't be had.
    pub lookup_failed: &'static str,
    /// A link with no name of its own (a listing posted by hand).
    pub unnamed: &'static str,
    /// Join pressed, until it's done.
    pub joining: &'static str,
    /// We asked to join; an admin lets us in.
    pub asked: &'static str,
    /// The server's link is off.
    pub link_off: &'static str,
    /// The link is on but Signal hasn't made it yet.
    pub link_coming: &'static str,
}

pub const WORDS: InviteWords = InviteWords {
    looking_up: "Looking up the link…",
    lookup_failed: "Couldn't look up the link",
    unnamed: "A Signal group",
    joining: "Joining…",
    asked: "Asked to join. You'll be in once an admin lets you in.",
    link_off: "The invite link is off.",
    link_coming: "Signal is turning the link on…",
};

/// A link's preview under its title: "3 members · Signal group · An
/// admin approves new members". A plain Signal group says so; a link
/// that asks says who answers, in Signal's words (its group link's line
/// says the same: `plain_group`).
pub fn preview_facts(member_count: u32, server: bool, approval: bool) -> String {
    let mut out = vec![if member_count == 1 { "1 member".to_string() } else { format!("{member_count} members") }];
    if !server {
        out.push("Signal group".into());
    }
    if approval {
        out.push("An admin approves new members".into());
    }
    out.join(" · ")
}

/// While Join asks a server's account for the link behind its name.
pub fn resolving(name: &str) -> String {
    format!("Asking {name} for its invite link… This can take up to {RESOLVE_WAIT_SECS} seconds.")
}

/// In: where it shows now, a server in the server list, a plain group
/// with the chats.
pub fn joined(server: bool) -> &'static str {
    if server {
        "You're in. It shows in your server list."
    } else {
        "You're in. It shows with your chats."
    }
}

/// After a spent link's status ("Expired", "Used up"): what to do about
/// it, for someone who may set its limits ([`crate::admin_view::ServerCaps`]'s
/// `invites`), and for someone who may not.
pub fn spent_advice(can_set: bool) -> &'static str {
    if can_set {
        "Pick new limits to turn the link back on."
    } else {
        "Ask an admin for a new link."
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
        assert!(WORDS.looking_up.ends_with('…') && WORDS.link_coming.ends_with('…'));
    }
}
