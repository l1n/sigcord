//! What can be done about a message of ours that isn't sent yet, once for
//! both apps: the buttons in its strip, in order, and the same by a screen
//! reader's actions or the keyboard (docs/design/screen-readers.md). The
//! phone reads them from the view's JSON (`offers`).

use crate::outbox::SendingView;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SendAct {
    /// Answer Signal's spam check; then it goes again by itself.
    Verify,
    Retry,
    Delete,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub does: SendAct,
    pub label: &'static str,
}

/// Failed: Verify, if Signal's spam check held it up (Retry stays, so it's
/// never stuck if Signal keeps turning answers down: it may just ask
/// again); Retry, unless its file went before our copy of it was made,
/// which leaves nothing to retry; Delete. On its way: Cancel, while that
/// still stops it.
pub fn offers(s: &SendingView) -> Vec<Offer> {
    let all = [
        (s.failed() && s.verify, SendAct::Verify, "Verify"),
        (s.failed() && !s.file_gone, SendAct::Retry, "Retry"),
        (s.failed(), SendAct::Delete, "Delete"),
        (!s.failed() && s.can_cancel, SendAct::Cancel, "Cancel upload"),
    ];
    all.into_iter().filter(|(can, ..)| *can).map(|(_, does, label)| Offer { does, label }).collect()
}
