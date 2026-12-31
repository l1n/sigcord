//! The question every app asks the same way before something hard to undo.
//! `asks` and the pages' own modules word them.

use serde::{Deserialize, Serialize};

/// A question before something hard to undo: its title, what it does, and
/// the button that does it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    pub action: String,
    /// The button is red: it deletes, removes or blocks (Delete, Kick,
    /// Ban, Block), or gives something up (Leave Server, Transfer
    /// Ownership), as Discord's are; a time out, which ends by itself,
    /// or ending a poll, which keeps its results, isn't.
    #[serde(default)]
    pub danger: bool,
    /// A field for why, under the body: Kick's and Ban's reason.
    #[serde(default)]
    pub reason: Option<crate::mod_reason::ReasonField>,
}
