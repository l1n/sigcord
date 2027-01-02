//! Discover (the servers and the apps listed in our servers' directory
//! channels) and a server's Discovery page (its own listing). The phone's
//! words mostly: the computer's empty list said how to list something
//! ("with guild-admind --listing"), the phone's says where to look.

use super::Heading;
use crate::lang::{self, Word};
use crate::manifest::{MAX_LISTING, MAX_LISTING_TAGS};
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    /// The place, as its window's title.
    pub title: Word,
    pub servers: Word,
    pub apps: Word,
    pub servers_note: Word,
    pub apps_note: Word,
    pub search_servers: Word,
    pub search_apps: Word,
    pub clear_search: Word,
    /// A listed server's button, by how we stand with it.
    pub join: Word,
    pub ask_to_join: Word,
    pub joined: Word,
    pub asked: Word,
    /// The tag beside an app's name.
    pub app_tag: Word,
    pub add_app: Word,
    pub remove_app: Word,

    /// The Discovery page's.
    pub intro: Word,
    /// Why it can't be posted yet: it isn't listed, or nobody could join.
    pub list_first: Word,
    pub link_first: Word,
    pub description: Word,
    pub description_heading: Heading,
    pub description_hint: Word,
    pub tags: Word,
    pub tags_heading: Heading,
    pub tags_note: Word,
    pub tag_hint: Word,
    pub add_tag: Word,
    pub list: Word,
    pub save: Word,
    pub unlist: Word,
    pub saved: Word,
    pub unlisted: Word,
    pub post_heading: Heading,
    pub post_to: Word,
    pub post: Word,
    pub post_again: Word,
    pub posted: Word,
    pub again_note: Word,
    pub no_directories: Word,
    pub directories_heading: Heading,
    pub no_directories_here: Word,
}

pub const WORDS: Words = Words {
    title: word!("Discover", in "a heading: servers and apps to be found"),
    servers: word!("Servers", in "a tab: servers to be found"),
    apps: word!("Apps", in "a tab: bots to be found"),
    servers_note: word!("Servers listed in the directory channels of servers you're in."),
    apps_note: word!("Apps listed in the directory channels of servers you're in."),
    search_servers: word!("Search names, descriptions and tags", in "an empty search box: servers"),
    search_apps: word!("Search names, descriptions and commands", in "an empty search box: bots"),
    clear_search: word!("Clear", in "a button: empties the search box"),
    join: word!("Join", in "a button: a server"),
    ask_to_join: word!("Ask to Join", in "a button: a server whose admins let people in"),
    joined: word!("Joined", in "in place of Join: you're in this server"),
    asked: word!("Asked", in "in place of Ask to Join: an admin hasn't let you in yet"),
    app_tag: word!("APP", in "a small tag beside a bot's name"),
    add_app: word!("Add to My Apps", in "a button: a bot's commands work for you in any chat"),
    remove_app: word!("In My Apps · Remove", in "a button: it's among your apps, and a click takes it out"),

    intro: word!("List the server in directory channels, so people there can find it in Discover and join with its invite link."),
    list_first: word!("List the server first."),
    link_first: word!("Turn the invite link on first (Invites): a listing is joined by its link."),
    description: word!("Description", in "a box: what a server is about"),
    description_heading: Heading(word!("Description", in "a box: what a server is about")),
    description_hint: word!("What the server is about, for people who aren't in it yet"),
    tags: word!("Tags", in "a box: words a server can be found by"),
    tags_heading: Heading(word!("Tags", in "a box: words a server can be found by")),
    tags_note: word!("Letters, digits and dashes; five at most.", in "a server's tags"),
    tag_hint: word!("Add a tag (letters, digits and -)"),
    add_tag: word!("Add tag", in "a button: a word a server can be found by"),
    list: word!("List Server", in "a button: others can find it"),
    save: word!("Save Listing", in "a button"),
    unlist: word!("Unlist", in "a button: others can't find the server any more"),
    saved: word!("Listing saved. Post it to a directory to update it there."),
    unlisted: word!("Unlisted. Earlier posts stay where they are until you delete them."),
    post_heading: Heading(word!("Post listing", in "a heading: the channels a server's listing can go to")),
    post_to: word!("Post listing to…", in "a button: opens the channels to choose from"),
    post: word!("Post", in "a button: puts a server's listing in this channel"),
    post_again: word!("Post again", in "a button: puts a server's listing in this channel once more"),
    posted: word!("posted", in "after a channel's name: a server's listing was just put there"),
    again_note: word!("Posting again replaces your earlier post in that channel."),
    no_directories: word!("None of your servers has a directory channel yet. Turn on Directory channel in a channel's settings to make one."),
    directories_heading: Heading(word!("Directory channels in this server", in "a heading")),
    no_directories_here: word!("None. Turn on Directory channel in a channel's settings to let servers list themselves here."),
};

/// An empty list: nothing listed at all, or nothing like what was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Empty {
    pub title: &'static str,
    pub body: &'static str,
}

pub fn empty(apps: bool, searching: bool) -> Empty {
    let (title, body) = match (searching, apps) {
        (true, true) => (tr!("Nothing matches that"), tr!("Try another word, or a command.", in "a search found no bots")),
        (true, false) => (tr!("Nothing matches that"), tr!("Try another word, or a tag.", in "a search found no servers")),
        (false, true) => (tr!("No apps listed yet"), tr!("Apps show here when a bot lists itself in a directory channel of a server you're in.")),
        (false, false) => (tr!("No servers listed yet"), tr!("Servers show here when they're posted in a directory channel of a server you're in.")),
    };
    Empty { title, body }
}

/// Under a listed server: where its listing is, and its name to join by
/// (where it isn't drawn beside the server's).
pub fn listed(server: &str, channel: &str, vanity: Option<&str>) -> String {
    lang::facts([
        tr!("Listed in {server} #{channel}", in "a server or a bot others can find"),
        // For translators: {name} is a server's own name to join by, like nightowls.01.
        vanity.map(|name| tr!("join by name {name}", in "after where a server is listed")).unwrap_or_default(),
    ])
}

/// Under a listed app: our servers it's in, and where its listing is.
pub fn app_listed(added: &[String], server: &str, channel: &str) -> String {
    if added.is_empty() {
        return listed(server, channel, None);
    }
    tr!("In {servers} · listed in {server} #{channel}", in "a bot: the servers of yours it's in, and where others can find it", servers = lang::commas(added))
}

/// A game or the like an app brings, on its card.
pub fn activity(name: &str) -> String {
    lang::facts([name, tr!("activity", in "after its name: something a bot brings that people open and use together")])
}

pub fn add_to(server: &str) -> String {
    tr!("Add to {server}", in "a button: a bot")
}

pub fn asked_to_join(server: &str) -> String {
    tr!("Asked to join {server}", in "in place of a button: a bot, which hasn't come yet")
}

/// After Add to …: what's still to come.
pub fn app_asked(app: &str, server: &str) -> String {
    tr!("Asked {app} to join {server}. It gets the Apps role when it does.")
}

/// After Add to My Apps; what the app may see comes after it.
pub fn app_added(app: &str) -> String {
    tr!("{app}'s commands now work in any chat.", in "a bot")
}

pub fn app_removed(app: &str) -> String {
    tr!("Removed {app} from your apps.")
}

pub fn app_not_added(app: &str, why: &str) -> String {
    lang::because(&tr!("Couldn't add {app}", in "a bot"), why)
}

/// "TAGS · 2 OF 5", where they're typed one by one.
pub fn tags_heading(n: usize) -> String {
    lang::capitals(&lang::facts([WORDS.tags.text().to_string(), tr!("{n} of {max}", in "how many there are, and how many there may be", max = MAX_LISTING_TAGS)])).into_owned()
}

/// In the empty box where they're typed in one go.
pub fn tags_hint() -> String {
    crate::tr_n!(n = MAX_LISTING_TAGS, "Up to {n} tags, separated by commas")
}

/// How much of the description there is: "120/300".
pub fn description_count(n: usize) -> String {
    // Not translated: numbers.
    format!("{n}/{MAX_LISTING}")
}

pub fn with_vanity(name: &str) -> String {
    // For translators: {name} is a server's own name to join by, like nightowls.01.
    tr!("Listings include the vanity name {name}.")
}

pub fn posted(server: &str, channel: &str) -> String {
    tr!("Posted to {server} #{channel}.", in "a server's listing")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_it_is() {
        assert_eq!(listed("Night Owls", "servers", None), "Listed in Night Owls #servers");
        assert_eq!(listed("Night Owls", "servers", Some("owls.01")), "Listed in Night Owls #servers · join by name owls.01");
        assert_eq!(app_listed(&[], "Night Owls", "servers"), "Listed in Night Owls #servers");
        assert_eq!(app_listed(&["Owl Den".into(), "Book Club".into()], "Night Owls", "servers"), "In Owl Den, Book Club · listed in Night Owls #servers");
    }

    #[test]
    fn tags_and_empties() {
        assert_eq!(tags_heading(2), format!("TAGS · 2 OF {MAX_LISTING_TAGS}"));
        assert_eq!(tags_hint(), "Up to 5 tags, separated by commas");
        assert_eq!(MAX_LISTING_TAGS, 5, "tags_note says five");
        assert_ne!(empty(true, false), empty(false, false));
        assert_eq!(empty(true, true).title, empty(false, true).title);
    }
}
