//! Where things are found: search, the quick switcher, the inbox and what
//! another app shares to us (`search`, `switcher`, `inbox_words` and
//! `share` have their rules). The phone called the inbox's button
//! Mentions, which is what it opens on; its button is Inbox, as Discord's.

use super::Heading;
use crate::lang::Word;
use crate::{tr, word};

words! {
    // Search.
    search: Word = word!("Search", in "a button, and in the empty box to search messages in"),
    everywhere: Word = word!("Search everywhere", in "a button: messages in all your chats"),
    here: Word = word!("Search this server", in "a button: messages in this server's channels"),
    /// The switch on the phone between the two: a server's name, or this.
    all_chats: Word = word!("Everywhere", in "where a search looks"),
    this_server: Word = word!("This server", in "where a search looks"),
    clear: Word = word!("Clear", in "a button: empties the search box"),
    searching: Word = word!("Searching…", in "for messages"),
    options: Heading = Heading(word!("Search options", in "a heading: what narrows a search")),
    jump: Word = super::message::WORDS.jump,

    // The quick switcher.
    where_to: Word = word!("Where would you like to go?", in "in an empty box: a chat's or a server's name goes there"),
    recent: Heading = Heading(word!("Recent and unread", in "a heading: chats")),
    tip: Word = word!("PROTIP: Start searches with @, #, ! or * to narrow results: people, channels, voice channels or servers."),
    channels: Word = word!("Channels", in "a button that narrows a search to them"),
    people: Word = word!("People", in "a button that narrows a search to them"),
    servers: Word = word!("Servers", in "a button that narrows a search to them"),
    voice: Word = word!("Voice", in "a button that narrows a search to voice channels"),

    // The inbox.
    inbox: Word = word!("Inbox", in "a button: messages that mention you, and replies to yours"),
    mentions: Word = word!("Mentions", in "a heading: messages that mention you, and replies to yours"),
    read_all: Word = word!("Mark all read", in "a button: the messages that mention you"),
    loading: Word = crate::chat_media::LOADING,

    // Shared from another app.
    share_to: Word = word!("Share to…", in "a heading: which chat gets what another app shares"),
    search_chats: Word = word!("Search chats and channels", in "in an empty search box"),
    no_chats: Word = word!("No chats match", in "a search"),
}

/// Under a search's count: what was looked for, and where.
pub fn query_in(query: &str, place: &str) -> String {
    tr!("“{query}” in {place}", in "under how many results a search has: what was looked for, and where", query = crate::bidi::apart(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert!(query_in("owls", "Night Owls").ends_with("” in Night Owls"));
        assert_eq!((WORDS.options.text(), WORDS.recent.text()), ("SEARCH OPTIONS".into(), "RECENT AND UNREAD".into()));
    }
}
