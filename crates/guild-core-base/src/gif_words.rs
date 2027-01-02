//! The GIF favourites' and GIF search's words, once for both apps (see
//! DESIGN.md, Shared logic). The computer wrote "Save to Favourites" and
//! "Remove from Favourites", the phone "Save to favourites" and "Remove
//! from favourites"; GIF search turned off was "Search GIFs with GIPHY"
//! with "Open Settings" on one and "GIF search is off" with "GIF search
//! settings" on the other. Discord's Title Case; the app's own spelling
//! of favourite, which both apps share.

use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

/// The picker's tab and its heading.
pub const FAVOURITES: Word = word!("Favourites", in "a tab of the GIF picker, and its heading: GIFs kept to send again");
/// GIPHY's popular ones, before a search.
pub const TRENDING: Word = word!("Trending", in "GIFs many people send just now: a heading");
/// A GIF's star (the computer's), or the phone's row for it.
pub const SAVE: Word = word!("Save to Favourites", in "a button: a GIF");
/// A starred GIF's star, already saved.
pub const SAVED: Word = word!("In your favourite GIFs", in "of a GIF, on its star");
pub const REMOVE: Word = word!("Remove from Favourites", in "a button: a GIF");
/// Said once one is saved.
pub const SAVED_NOTICE: Word = word!("Saved to your favourite GIFs.");
/// Under Save in a message's actions: where it's kept.
pub const SAVE_NOTE: Word = word!("Send it again from GIFs", in "under: Save to Favourites");
pub const NONE_YET: Word = word!("No favourite GIFs yet");

/// GIF search with no GIPHY key yet: what it needs, and the button to
/// where the key goes (each app's settings).
pub const SEARCH_OFF: Word = word!("Search GIFs with GIPHY", in "a heading, where GIF search isn't set up yet");
pub const SEARCH_OFF_NOTE: Word = word!("GIF search uses your own free GIPHY API key. Get one at developers.giphy.com, then add it in settings.");
pub const OPEN_SETTINGS: Word = word!("Open Settings", in "a button: sigcord's settings, for the GIPHY key");

/// A message's Save row for its `n`th GIF (from 1) of the `of` it has
/// that may be saved: plain Save for one.
pub fn save_label(n: usize, of: usize) -> String {
    if of <= 1 {
        SAVE.text().into()
    } else {
        tr!("Save GIF {n} to Favourites", in "a button: one of a message's several GIFs, by its number")
    }
}

/// How to fill an empty favourites tab: a click on a star on the
/// computer, a long press on a phone (`touch`).
pub fn none_yet_note(touch: bool) -> &'static str {
    if touch {
        tr!("Long-press a GIF someone sent, or one you find here, and choose Save to Favourites.", in "how to fill an empty list; Save to Favourites is a button")
    } else {
        tr!("Click the star on a GIF someone sent, or on one you find in Search, to keep it here.", in "how to fill an empty list; Search is a tab beside it")
    }
}

/// The words above that take nothing, for the phone (on `chat_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub favourites: &'static str,
    pub trending: &'static str,
    pub save: &'static str,
    pub saved: &'static str,
    pub remove: &'static str,
    pub saved_notice: &'static str,
    pub save_note: &'static str,
    pub none_yet: &'static str,
    pub search_off: &'static str,
    pub search_off_note: &'static str,
    pub open_settings: &'static str,
}

pub fn words() -> Words {
    Words {
        favourites: FAVOURITES.text(),
        trending: TRENDING.text(),
        save: SAVE.text(),
        saved: SAVED.text(),
        remove: REMOVE.text(),
        saved_notice: SAVED_NOTICE.text(),
        save_note: SAVE_NOTE.text(),
        none_yet: NONE_YET.text(),
        search_off: SEARCH_OFF.text(),
        search_off_note: SEARCH_OFF_NOTE.text(),
        open_settings: OPEN_SETTINGS.text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_labels() {
        assert_eq!(save_label(1, 1), "Save to Favourites");
        assert_eq!(save_label(2, 3), "Save GIF 2 to Favourites");
    }

    #[test]
    fn each_app_says_how_it_saves() {
        assert!(none_yet_note(true).starts_with("Long-press"));
        assert!(none_yet_note(false).starts_with("Click the star"));
        assert!(none_yet_note(true).contains(SAVE.text()), "names the row it points to");
    }
}
