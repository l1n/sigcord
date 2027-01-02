//! A plain Signal group's settings and its Add People (`plain_group` has
//! its rules, and the words that go with them). Signal's words. The phone
//! said "Photo" for Change photo, "Group link" for the switch under that
//! heading, and "Add people" without where; the computer put who lets new
//! members in into the switch's name.

use super::Heading;
use crate::lang::Word;
use crate::{tr, word};

words! {
    link_copied: Word = word!("Group link copied."),
    /// Changing its name and description, on the phone.
    edit: Word = word!("Edit", in "a button: a Signal group's name and description"),
    edit_title: Word = word!("Edit group", in "a heading: a Signal group's name and description"),
    name: Word = word!("Group name (required)", in "an empty box to write in"),
    description: Word = word!("Description", in "a box: what a Signal group is about"),
    change_photo: Word = word!("Change photo", in "a button: a Signal group's"),
    remove_photo: Word = word!("Remove photo", in "a button: a Signal group's"),
    choose_photo: Word = word!("Choose a group photo", in "over the window where files are picked"),
    saving: Word = word!("Saving…", in "a Signal group's settings"),
    gone: Word = word!("You're no longer in this group.", in "in place of a Signal group's settings"),

    members: Heading = Heading(word!("Members", in "a heading: who's in a Signal group")),
    you: Word = word!("You", in "beside your own name among a group's members"),
    admin: Word = word!("Admin", in "beside the name of a group's admin"),
    make_admin: Word = word!("Make admin", in "a button: a member of a Signal group"),
    remove_admin: Word = word!("Remove as admin", in "a button: somebody stays in a group, and isn't its admin any more"),
    /// The computer's button on somebody's row, and the phone's in the menu
    /// of their name, which has the room.
    remove: Word = word!("Remove", in "a button beside somebody's name: takes them out of the Signal group"),
    remove_from_group: Word = word!("Remove from group", in "a row in somebody's menu: takes them out of the Signal group"),
    invited: Word = word!("Invited", in "beside the name of somebody who was asked to join a Signal group, and hasn't yet"),
    cancel_invite: Word = word!("Cancel invite", in "a button: somebody who was asked to join a Signal group"),
    requests: Heading = Heading(word!("Requests to join", in "a heading: people who want into a Signal group")),
    approve: Word = word!("Approve", in "a button: lets somebody into a Signal group"),
    deny: Word = word!("Deny", in "a button: somebody who asks to join a Signal group"),

    link: Heading = Heading(word!("Group link", in "a heading: the link that lets people into a Signal group")),
    share_link: Word = word!("Share a link that adds people to this group", in "a switch"),
    approve_new: Word = word!("Approve new members", in "a switch: who comes by a Signal group's link waits for an admin"),
    approve_new_note: Word = word!("An admin lets in people who join by the link", in "under: Approve new members"),
    copy: Word = word!("Copy", in "a button: a Signal group's link"),
    share: Word = word!("Share", in "a button: gives a Signal group's link to another app"),
    reset_link: Word = word!("Reset link", in "a button: a Signal group's link stops working, and there's a new one"),

    permissions: Heading = Heading(word!("Permissions", in "a heading: what a Signal group's members may do")),
    leave: Word = word!("Leave group", in "a button: a Signal group"),

    // Add People.
    add_people: Word = word!("Add people", in "a button: to a Signal group"),
    search: Word = word!("Search contacts", in "in an empty search box"),
    add_note: Word = word!("Signal adds them at once, or invites them if it can't yet.", in "over a list of people to add to a group"),
    loading: Word = word!("Loading contacts…"),
    nobody: Word = word!("No one matches.", in "a search among people found nobody"),
    all_here: Word = word!("Everyone you know is already here.", in "a list of people to add to a group, and it's empty"),
    added: Word = word!("Added", in "beside the name of somebody who was just added to a group"),
    add: Word = word!("Add", in "a button beside somebody's name: adds them to a group"),
}

/// Add People's title, for a group that may have no name.
pub fn add_title(group: &str) -> String {
    match group.trim() {
        "" => tr!("Add people to the group", in "a heading: a Signal group without a name").into(),
        name => tr!("Add people to {group}", in "a heading: a Signal group", group = name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_without_a_name() {
        assert_eq!((add_title("Family"), add_title(" ")), ("Add people to Family".into(), "Add people to the group".into()));
    }
}
