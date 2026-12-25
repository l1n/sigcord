//! The GIF favourites' and GIF search's words, once for both apps (see
//! DESIGN.md, Shared logic). The computer wrote "Save to Favourites" and
//! "Remove from Favourites", the phone "Save to favourites" and "Remove
//! from favourites"; GIF search turned off was "Search GIFs with GIPHY"
//! with "Open Settings" on one and "GIF search is off" with "GIF search
//! settings" on the other. Discord's Title Case; the app's own spelling
//! of favourite, which both apps share.

use serde::Serialize;

/// The picker's tab and its heading.
pub const FAVOURITES: &str = "Favourites";
/// GIPHY's popular ones, before a search.
pub const TRENDING: &str = "Trending";
/// A GIF's star (the computer's), or the phone's row for it.
pub const SAVE: &str = "Save to Favourites";
/// A starred GIF's star, already saved.
pub const SAVED: &str = "In your favourite GIFs";
pub const REMOVE: &str = "Remove from Favourites";
/// Said once one is saved.
pub const SAVED_NOTICE: &str = "Saved to your favourite GIFs.";
/// Under Save in a message's actions: where it's kept.
pub const SAVE_NOTE: &str = "Send it again from GIFs";
pub const NONE_YET: &str = "No favourite GIFs yet";

/// GIF search with no GIPHY key yet: what it needs, and the button to
/// where the key goes (each app's settings).
pub const SEARCH_OFF: &str = "Search GIFs with GIPHY";
pub const SEARCH_OFF_NOTE: &str = "GIF search uses your own free GIPHY API key. Get one at developers.giphy.com, then add it in settings.";
pub const OPEN_SETTINGS: &str = "Open Settings";

/// A message's Save row for its `n`th GIF (from 1) of the `of` it has
/// that may be saved: plain Save for one.
pub fn save_label(n: usize, of: usize) -> String {
    if of <= 1 {
        SAVE.into()
    } else {
        format!("Save GIF {n} to Favourites")
    }
}

/// How to fill an empty favourites tab: a click on a star on the
/// computer, a long press on a phone (`touch`).
pub fn none_yet_note(touch: bool) -> &'static str {
    if touch {
        "Long-press a GIF someone sent, or one you find here, and choose Save to Favourites."
    } else {
        "Click the star on a GIF someone sent, or on one you find in Search, to keep it here."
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
        favourites: FAVOURITES,
        trending: TRENDING,
        save: SAVE,
        saved: SAVED,
        remove: REMOVE,
        saved_notice: SAVED_NOTICE,
        save_note: SAVE_NOTE,
        none_yet: NONE_YET,
        search_off: SEARCH_OFF,
        search_off_note: SEARCH_OFF_NOTE,
        open_settings: OPEN_SETTINGS,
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
        assert!(none_yet_note(true).contains(SAVE), "names the row it points to");
    }
}
