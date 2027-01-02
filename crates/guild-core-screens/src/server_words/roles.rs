//! Roles: the list, a role's form, and a member's roles. Discord's casing;
//! the list on the phone said "above your highest role" where a role at
//! that level is locked too.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub intro: Word,
    pub none: Word,
    pub create: Word,
    pub edit: Word,
    pub delete: Word,
    /// In its form, which says what it deletes.
    pub delete_short: Word,

    // A role's form.
    pub name: Word,
    pub name_heading: Heading,
    pub colour: Word,
    pub colour_heading: Heading,
    pub badge: Word,
    pub badge_heading: Heading,
    pub hoist: Word,
    pub mentionable: Word,
    pub permissions_heading: Heading,

    // A member's.
    pub heading: Heading,
    pub toggle_heading: Heading,
}

pub const WORDS: Words = Words {
    intro: word!("Members take the color of their highest role. You can change or delete roles below your own highest role."),
    none: word!("No roles yet."),
    create: word!("Create Role", in "a button, and the title of its form"),
    edit: word!("Edit Role", in "a button, and the title of its form"),
    delete: word!("Delete Role", in "a button"),
    delete_short: crate::asks::DELETE,

    // A role's form.
    name: word!("Role name", in "a box"),
    name_heading: Heading(word!("Role name", in "a box")),
    colour: word!("Color, hex", in "a box: a role's, like #5865F2"),
    colour_heading: Heading(word!("Color (hex)", in "a heading over a box: a role's, like #5865F2")),
    badge: word!("Badge emoji (optional)", in "a box: shown before a role's name"),
    badge_heading: Heading(word!("Badge emoji (optional)", in "a box: shown before a role's name")),
    hoist: word!("Show members with this role separately", in "a switch: in the list of a server's members"),
    mentionable: word!("Allow anyone to @mention this role", in "a switch"),
    permissions_heading: Heading(word!("Permissions", in "a heading: what a role's members may do")),

    // A member's.
    heading: Heading(word!("Roles", in "a heading: a member's")),
    toggle_heading: Heading(word!("Roles (click to toggle)", in "a heading: a member's, and a click gives or takes one")),
};

const LOCKED: Word = word!("at or above your highest role", in "why a role can't be changed");

/// Over a role's lock.
pub fn locked() -> String {
    lang::begun(LOCKED.text())
}

pub fn members(n: usize) -> String {
    tr_n!(n, "1 member", "{n} members")
}

/// Under a role in the phone's list.
pub fn line(n: usize, editable: bool) -> String {
    lang::facts([members(n), if editable { String::new() } else { LOCKED.text().into() }])
}

/// Under the switch that lets anyone mention it.
pub fn mention_note() -> String {
    let everyone = crate::manifest::Permissions::label("mention_everyone").unwrap_or_default();
    tr!("People with \"{permission}\" can always mention it.", in "a role; in quotes is a permission's name", permission = everyone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_roles_line() {
        assert_eq!(line(3, true), "3 members");
        assert_eq!(line(1, false), "1 member · at or above your highest role");
        assert_eq!(locked(), "At or above your highest role");
    }

    #[test]
    fn who_can_mention_it() {
        assert_eq!(mention_note(), "People with \"Mention @everyone, @here and All Roles\" can always mention it.");
    }
}
