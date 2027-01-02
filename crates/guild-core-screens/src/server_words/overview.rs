//! The server settings' window itself and its Overview, making a server,
//! and the rows that lead to each page (the phone's server menu and
//! settings, which say under each what's in it; its two lists said it in
//! two ways).

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    // The window.
    pub no_permission: Word,
    pub gone: Word,
    pub unsaved: Word,
    /// Beside Save Changes: as they were.
    pub reset: Word,
    pub delete: Word,

    // The Overview page, and making a server.
    pub title: Word,
    pub name: Word,
    pub name_heading: Heading,
    pub icon: Word,
    pub icon_heading: Heading,
    pub icon_emoji: Word,
    pub icon_optional: Word,
    pub icon_note: Word,
    /// In the box as a server is made: an emoji, the same in every language.
    pub new_icon: &'static str,
    pub description: Word,
    pub description_heading: Heading,
    pub description_hint: Word,
    pub titles_note: Word,
    pub needs_name: Word,

    pub create_title: Word,
    pub create_note: Word,
    /// Makes what the form over it describes: a server, a category, and on
    /// the phone a channel or a role.
    pub create: Word,
    pub from_template_ask: Word,
    pub have_invite_ask: Word,
    /// Beside the phone's two ways to a new server.
    pub create_line: Word,
    pub template_line: Word,
    pub join_line: Word,

    // What's behind each row of the phone's server menu and settings.
    pub with_link: Word,
    pub without_link: Word,
    pub join_requests_line: Word,
    pub events_line: Word,
    pub overview_line: Word,
    pub discovery_line: Word,
    pub audit_line: Word,
    pub automod_line: Word,
    pub rules_line: Word,
    pub onboarding_line: Word,
    pub template_page_line: Word,
    pub webhooks_line: Word,
    pub commands_line: Word,
    pub follows_line: Word,
    pub roles_line: Word,
    pub emoji_line: Word,
    pub channels_and_roles: Word,
    pub channels_and_roles_line: Word,
    pub server_rules: Word,
    pub channel_line: Word,
    pub own_profile_line: Word,
    pub resync: Word,

    // The row under a server's name on the computer, for who runs it.
    pub add_channel: Word,
    pub add_category: Word,
    pub add_role: Word,
    pub invite: Word,
    pub emoji: Word,
    pub settings: Word,
}

pub const WORDS: Words = Words {
    // The window.
    no_permission: word!("You don't have permission to change this server's settings"),
    gone: word!("You're no longer in this server."),
    unsaved: word!("Careful — you have unsaved changes!"),
    reset: word!("Reset", in "a button: undoes changes that aren't saved yet"),
    delete: word!("Delete Server", in "the last row of a server's settings, for its owner"),

    // The Overview page, and making a server.
    title: word!("Server Overview", in "a heading"),
    name: word!("Server name", in "a box"),
    name_heading: Heading(word!("Server name", in "a box")),
    icon: word!("Icon, one emoji", in "a box: a server's"),
    icon_heading: Heading(word!("Icon", in "a heading over a box: a server's, one emoji")),
    icon_emoji: word!("Icon emoji", in "a box: a server's"),
    icon_optional: word!("Icon emoji (optional)", in "an empty box: a server's"),
    icon_note: word!("One emoji. Leave it empty to show the server's initials."),
    new_icon: "✨",
    description: word!("Description", in "a box: what a server is about"),
    description_heading: Heading(word!("Description", in "a box: what a server is about")),
    description_hint: word!("What's this server about? (optional)", in "an empty box"),
    titles_note: word!("The name and description are also the titles of the server's Signal groups."),
    needs_name: word!("A server needs a name."),

    create_title: word!("Create a Server", in "a heading, and what opens it"),
    create_note: word!("A server is a hidden sync group plus one Signal group per channel."),
    create: word!("Create", in "a button: makes what the form over it describes"),
    from_template_ask: word!("Starting from a template?", in "before the link Create from Template"),
    have_invite_ask: word!("Have an invite already?", in "before the link Join a Server"),
    create_line: word!("Makes the Signal groups for it", in "under Create a Server"),
    template_line: word!("Paste a template someone shared", in "under Create from Template"),
    join_line: word!("With an invite link", in "under Join a Server"),

    // What's behind each row of the phone's server menu and settings.
    with_link: word!("Invite link and contacts", in "under Invite People"),
    without_link: word!("From your contacts, or turn on a link", in "under Invite People"),
    join_requests_line: word!("People asking to join with the link", in "under Join Requests"),
    events_line: word!("See and schedule events"),
    overview_line: word!("Name, description and icon", in "under Server Settings"),
    discovery_line: word!("List the server in directory channels", in "under Discovery"),
    audit_line: word!("Who changed what", in "under Audit Log"),
    automod_line: word!("Blocked words", in "under AutoMod"),
    rules_line: word!("What members agree to before posting", in "under Rules Screening"),
    onboarding_line: word!("Questions that give roles and channels", in "under Onboarding"),
    template_page_line: word!("Share this server's layout", in "under Server Template"),
    webhooks_line: word!("Let other services post in a channel", in "under Webhooks"),
    commands_line: word!("What bots here answer, by bot", in "under Slash Commands"),
    follows_line: word!("Announcements followed into this server", in "under Channels Followed"),
    roles_line: word!("Create, edit and delete roles", in "under Roles"),
    emoji_line: word!("Upload and remove server emoji", in "under Emoji & Stickers"),
    channels_and_roles: word!("Channels & Roles", in "a server's menu: your answers to its questions, which give you both"),
    channels_and_roles_line: word!("Change your answers to the server's questions", in "under Channels & Roles"),
    server_rules: word!("Server Rules", in "a server's menu: opens them"),
    channel_line: word!("Creates a new Signal group", in "under Create Channel"),
    own_profile_line: word!("How you appear in this server", in "under Edit Server Profile"),
    resync: word!("Re-sync server settings", in "a server's menu: asks the others' apps for the server as it is now"),

    // The row under a server's name on the computer, for who runs it.
    add_channel: word!("+ Channel", in "a small button: makes a channel"),
    add_category: word!("+ Category", in "a small button: makes a category"),
    add_role: word!("+ Role", in "a small button: makes a role"),
    invite: word!("Invite", in "a small button: people to the server"),
    emoji: word!("Emoji", in "a small button: a server's own"),
    settings: word!("Settings", in "a small button: a server's"),
};

/// Under the server's description: whose it is, how many are in it, and
/// where its name and description also show.
pub fn owned_by(owner: &str, members: usize) -> String {
    let facts = lang::facts([tr!("Owned by {owner}", in "a server"), tr_n!(n = members, "1 member", "{n} members")]);
    lang::sentences([lang::ended(&facts), WORDS.titles_note.text().to_string()])
}

/// In an empty box, what might go in it.
pub fn example(what: &str) -> String {
    tr!("e.g. {example}", in "an empty box: what might go in it", example = what)
}

/// Under Onboarding, once there are questions.
pub fn questions(n: usize) -> String {
    tr_n!(n, "1 question for new members", "{n} questions for new members")
}

/// Under Join Requests.
pub fn waiting(n: usize) -> String {
    tr_n!(n, "1 waiting", "{n} waiting", in "people who asked to join a server")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_it_is() {
        assert_eq!(owned_by("Ada", 5), "Owned by Ada · 5 members. The name and description are also the titles of the server's Signal groups.");
        assert!(owned_by("Ada", 1).starts_with("Owned by Ada · 1 member. "));
    }
}
