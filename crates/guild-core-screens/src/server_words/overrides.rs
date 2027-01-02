//! A channel's Permissions: what @everyone, a role or one member may do in
//! it, whatever their server roles say. What an override can change is
//! `channel_editor`'s (`override_choices`).
//!
//! The computer's explanation spelt out its three buttons (✗, / and ✓);
//! the phone's words say what an override is, and its buttons have names.

use super::Heading;
use crate::lang::{self, Word};
use crate::word;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: Word,
    pub intro: Word,
    /// The computer's three buttons, which are pictures.
    pub buttons: Word,
    pub seen_in_overview: Word,
    pub none: Word,
    pub add: Word,
    pub add_title: Word,
    pub remove: Word,
    pub roles_heading: Heading,
    pub members_heading: Heading,
    pub allow: Word,
    pub deny: Word,
    pub inherit: Word,
}

pub const WORDS: Words = Words {
    title: crate::menu_words::PERMISSIONS,
    intro: word!("Overrides change what the server's roles allow, in this channel only. A member's own override wins over their roles', and a role's over @everyone's. People who manage the server aren't limited."),
    buttons: word!("✗ denies, / follows their server roles, ✓ allows.", in "three buttons"),
    seen_in_overview: word!("Who can see the channel is set in Overview."),
    none: word!("No overrides: everyone has what their roles give them."),
    add: word!("Add role or member", in "a button: to who has their own permissions in a channel"),
    add_title: word!("Add an override for…", in "a heading over roles and members to choose from"),
    remove: word!("Remove override", in "a button"),
    roles_heading: Heading(word!("Roles", in "a heading: to choose from")),
    members_heading: Heading(word!("Members", in "a heading: to choose from")),
    allow: word!("Allow", in "a choice: what somebody may do in a channel"),
    deny: word!("Deny", in "a choice: what somebody may do in a channel"),
    inherit: word!("As the role", in "a choice: what somebody may do in a channel is what their server roles say"),
};

/// The computer's, over the overrides.
pub fn intro() -> String {
    lang::sentences([WORDS.intro.text(), WORDS.buttons.text(), WORDS.seen_in_overview.text()])
}
