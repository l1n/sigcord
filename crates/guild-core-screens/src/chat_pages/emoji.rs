//! Emoji: the computer's search in the picker, Customize Reactions, and
//! what a server's own emoji is. The phone's Customize Reactions said "Tap
//! a reaction" and named the list it can't change "the list Signal keeps
//! for your account", which is what it is; the computer called it your
//! phone's.

use super::Heading;
use crate::emoji_use::QuickSource;
use crate::lang::{self, Word};
use crate::{tr, word};

words! {
    none_note: Word = word!("Try another word, like “heart” or “owl”. Esc clears the search.", in "under: No emoji match, for a search"),
    customize: Word = word!("Customize Reactions", in "a button, and the heading of what it opens: the six emoji offered first on a message"),
    reset: Word = word!("Reset", in "a button: the emoji offered first on a message are the usual ones again"),
    pick: Word = word!("Pick a reaction, then the emoji to put in its place."),
    /// After it, on the computer.
    where_shown: Word = word!("They show when you hover a message and in calls.", in "the emoji offered first as reactions"),
    animated: Word = word!("Animated", in "of an emoji that moves"),
    /// The heading over a server's own, in the sheet of reactions.
    servers: Heading = Heading(word!("Server emoji", in "a heading: a server's own")),
    /// In place of the name of a server that has none yet.
    server: Word = word!("Server", in "a heading over a server's own emoji, in place of its name"),
}

/// A search that found nothing (`query` comes in its quotation marks).
pub fn none_match(query: &str) -> String {
    tr!("No emoji match {query}", in "{query} is what was typed, in quotation marks")
}

/// Over what a search found.
pub fn results(query: &str) -> String {
    lang::capitals(&tr!("Results for {query}", in "a heading over the emoji a search found; {query} is what was typed, in quotation marks")).into()
}

/// The server a custom emoji in the picker is from.
pub fn from_server(server: &str) -> String {
    tr!("From {server}", in "under the name of a server's own emoji")
}

/// What a custom emoji is; `server`: ours, if it's of one.
pub fn about(server: Option<&str>) -> String {
    match server.map(str::trim) {
        None => tr!("A custom emoji from another server").into(),
        Some("") => tr!("A custom emoji from this server").into(),
        Some(server) => tr!("A custom emoji from {server}"),
    }
}

/// Where the quick reactions are from, and where a choice is kept.
pub fn quick_note(source: QuickSource, phone: bool) -> String {
    let from = match source {
        QuickSource::Signal => tr!("From your Signal account.", in "the emoji offered first as reactions"),
        QuickSource::Here if phone => tr!("Chosen on this phone.", in "the emoji offered first as reactions"),
        QuickSource::Here => tr!("Chosen on this computer.", in "the emoji offered first as reactions"),
        QuickSource::Default => tr!("Signal's defaults.", in "the emoji offered first as reactions"),
    };
    let kept = if phone {
        tr!("Saved on this phone only: sigcord can't change the list Signal keeps for your account yet, and a change there takes over again.", in "the emoji offered first as reactions")
    } else {
        tr!("Saved on this computer only: sigcord can't change the list Signal keeps for your account yet, and a change there takes over again.", in "the emoji offered first as reactions")
    };
    lang::sentences([from, kept])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!(results("“owl”"), "RESULTS FOR “OWL”");
        assert_eq!(about(Some("Night Owls")), "A custom emoji from Night Owls");
        assert_eq!(about(Some("")), "A custom emoji from this server");
        let n = quick_note(QuickSource::Here, true);
        assert!(n.starts_with("Chosen on this phone. Saved on this phone only:"), "{n}");
        assert!(quick_note(QuickSource::Default, false).starts_with("Signal's defaults. Saved on this computer only:"));
    }
}
