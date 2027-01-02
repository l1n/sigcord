//! Following an announcement channel into another server (Discord's
//! Follow): the picker of where its posts go, and the server settings'
//! list of what's followed. The computer's words, which say when posts
//! come; the phone said "Channel follows", and "passed on by you".

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    /// Opens the picker, and is its button.
    pub follow: Word,
    pub follow_tip: Word,
    pub into_other: Word,
    pub into_other_note: Word,
    pub post_to: Heading,

    pub intro: Word,
    pub none: Word,
    /// Also the button of the question it asks (`asks::stop_following_confirm`).
    pub stop: Word,
}

pub const WORDS: Words = Words {
    follow: word!("Follow", in "a button: an announcement channel's posts come into another server"),
    follow_tip: word!("Pass this channel's posts on to a channel in another server"),
    into_other: word!("Follow into another server", in "a menu: an announcement channel"),
    into_other_note: word!("Its new posts show up in a channel there", in "under Follow into another server"),
    post_to: Heading(word!("Post to", in "a heading over channels to choose from")),

    intro: word!("Announcement channels from other servers whose posts show up here. The app of whoever followed passes each post on, headed by where it's from."),
    none: word!("No followed channels. Follow an announcement channel from another server with Follow in its header."),
    stop: word!("Stop following", in "a button: another server's news aren't posted in this one any more"),
};

/// The picker's title.
pub fn title(channel: &str) -> String {
    tr!("Follow #{channel}", in "a heading: its posts come into another server")
}

/// The picker's explanation.
pub fn about(channel: &str) -> String {
    tr!("New posts in #{channel} show up in the channel you pick, headed by where they're from. Your app passes them on, so it does that while it's running. Only posts from now on.")
}

/// Whose app brings a followed channel's posts.
fn by_whom(mine: bool, by: &str) -> String {
    if mine {
        tr!("passed on by your app", in "another server's posts").into()
    } else {
        tr!("passed on by {name}'s app", in "another server's posts", name = by)
    }
}

/// The same, on a line of its own.
pub fn passed_on(mine: bool, by: &str) -> String {
    lang::begun(&by_whom(mine, by))
}

/// The same with where they go, on the phone's one line.
pub fn into(target: &str, mine: bool, by: &str) -> String {
    lang::facts([tr!("into #{channel}", in "where another server's posts go", channel = target), by_whom(mine, by)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_passes_them_on() {
        assert_eq!(passed_on(true, "Ada"), "Passed on by your app");
        assert_eq!(into("news", false, "Ada"), "into #news · passed on by Ada's app");
    }
}
