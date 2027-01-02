//! The words of a chat's own screens, once for both apps (see
//! docs/design/shared-logic.md): its messages, the box to write in, what's
//! picked and sent there, where things are found, and Home's list. The apps
//! wrote their own and said the same things in two ways; each page's file
//! says which won.
//!
//! What core had already stays where it is (`chat_words`, `picker`,
//! `dm_words`, `thread_words`, …): here is what only the apps said. A
//! page's words with nothing to fill in are its `WORDS`. The phone asks for
//! them by the page's key ([`page`]), and for a line with a name or a
//! number in it by the line's ([`Line`]), through `sg_pure`'s `chat_page`
//! and `chat_line`.

use crate::lang::{self, Word};
use crate::tr;
use serde::{Serialize, Serializer};
use std::borrow::Cow;

/// A page's words: a struct of them and the one there is of it.
macro_rules! words {
    ($($(#[$doc:meta])* $name:ident: $kind:ident = $said:expr,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
        pub struct Words {
            $($(#[$doc])* pub $name: $kind,)*
        }
        pub const WORDS: Words = Words { $($name: $said,)* };
    };
}

pub mod bots;
pub mod calls;
pub mod composer;
pub mod emoji;
pub mod find;
pub mod gifs;
pub mod group;
pub mod home;
pub mod location;
pub mod map;
mod line;
pub mod media;
pub mod message;
pub mod posts;
pub mod stickers;
pub mod stories;
pub mod voice;

pub use line::Line;

/// A small heading over a part of a page, in capitals where the language
/// has them (`lang::capitals`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading(pub Word);

impl Heading {
    pub fn text(self) -> Cow<'static, str> {
        lang::capitals(self.0.text())
    }
}

impl Serialize for Heading {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text())
    }
}

/// A button's tooltip on the computer, with the key that does the same:
/// "Save… (⌘S)".
pub fn with_key(action: &str, key: &str) -> String {
    tr!("{action} ({key})", in "a button's tooltip: what it does, and the key that does the same: Close (Esc)")
}

/// A page's words, by its key; none for a page there isn't.
pub fn page(key: &str) -> Option<serde_json::Value> {
    Some(match key {
        "bots" => serde_json::json!(bots::WORDS),
        "calls" => serde_json::json!(calls::WORDS),
        "composer" => serde_json::json!(composer::WORDS),
        "emoji" => serde_json::json!(emoji::WORDS),
        "find" => serde_json::json!(find::WORDS),
        "gifs" => serde_json::json!(gifs::WORDS),
        "group" => serde_json::json!(group::WORDS),
        "home" => serde_json::json!(home::WORDS),
        "location" => serde_json::json!(location::WORDS),
        "map" => serde_json::json!(map::WORDS),
        "media" => serde_json::json!(media::WORDS),
        "message" => serde_json::json!(message::WORDS),
        "posts" => serde_json::json!(posts::WORDS),
        "stickers" => serde_json::json!(stickers::WORDS),
        "stories" => serde_json::json!(stories::WORDS),
        "voice" => serde_json::json!(voice::WORDS),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;

    const PAGES: [&str; 16] = ["bots", "calls", "composer", "emoji", "find", "gifs", "group", "home", "location", "map", "media", "message", "posts", "stickers", "stories", "voice"];

    /// Each word is a phrase of its own: nothing glued, nothing bare.
    #[test]
    fn every_word_is_whole() {
        for key in PAGES {
            assert!(all_whole(|| page(key).unwrap()) > 0, "{key}");
        }
        assert_eq!(page("nowhere"), None);
    }

    #[test]
    fn a_key_after_what_it_does() {
        assert_eq!(with_key("Save…", "⌘S"), "Save… (⌘S)");
    }
}
