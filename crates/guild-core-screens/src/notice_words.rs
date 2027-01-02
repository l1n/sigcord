//! What a phone says in a moment's notice over whatever's open, for things
//! its store does itself, and what it calls somebody whose name it doesn't
//! have (see DESIGN.md, Shared logic). The computer says the same of a
//! message that's too far back.

use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

#[derive(Serialize)]
pub struct Words {
    pub someone: Word,
    /// Our own name, until we have it.
    pub you: Word,
    pub too_far_back: Word,
    pub view_once_only: Word,
}

pub const WORDS: Words = Words {
    someone: word!("Someone", in "a person whose name isn't known"),
    you: word!("You", in "yourself, in a list of people"),
    too_far_back: word!("That message is too far back to show here."),
    view_once_only: word!("View-once is for photos and videos."),
};

/// Somebody in the call turned our microphone off.
pub fn muted_you(name: &str) -> String {
    tr!("{name} muted you.", in "a call")
}

/// An announcement channel's posts go to `channel` ("Night Owls › #news") now.
pub fn following(channel: &str) -> String {
    tr!("Following: new posts here go to {channel}.")
}

pub fn not_downloaded(file: &str) -> String {
    tr!("Couldn’t download {file}", in "a file somebody sent")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use serde_json::json;

    #[test]
    fn in_english() {
        assert_eq!(muted_you("Ada"), "Ada muted you.");
        assert_eq!(following("Night Owls › #news"), "Following: new posts here go to Night Owls › #news.");
        assert_eq!(not_downloaded("owl.png"), "Couldn’t download owl.png");
    }

    #[test]
    fn made_up() {
        assert_eq!(all_whole(|| json!([WORDS, muted_you("Ada"), following("#news"), not_downloaded("owl.png")])), 7);
    }
}
