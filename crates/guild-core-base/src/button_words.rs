//! The buttons nearly every form and question has (see DESIGN.md, Shared
//! logic), for those that say no more than this. One that does what its
//! screen is about ("Delete Channel", "Create Role") is that screen's own.
//! What keeps a form's changes is "Save Changes" on the computer, as
//! Discord's is, and "Save" on the phone, whose bar has no room for more.

use crate::lang::Word;
use crate::word;
use serde::Serialize;

pub const CANCEL: Word = word!("Cancel", in "a button");
pub const CLOSE: Word = word!("Close", in "a button");
pub const SAVE: Word = word!("Save", in "a button: keeps what was changed in a form");
pub const SAVE_CHANGES: Word = word!("Save Changes", in "a button: keeps what was changed in a form");
pub const BACK: Word = word!("Back", in "a button: to the page or the question before");
pub use crate::settings_words::DONE;

/// Them, for the phone (`sg_pure`'s `button_words`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub cancel: Word,
    pub close: Word,
    pub save: Word,
    pub save_changes: Word,
    pub back: Word,
    pub done: Word,
}

pub const WORDS: Words = Words { cancel: CANCEL, close: CLOSE, save: SAVE, save_changes: SAVE_CHANGES, back: BACK, done: DONE };
