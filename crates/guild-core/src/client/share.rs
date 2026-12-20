//! The share picker's chats (see `share.rs`), from the views every app
//! already reads.

use super::*;
use crate::share::{targets, ShareTarget};

impl Client {
    /// Every chat something shared in could go to: Signal's own first,
    /// then each server's, only those we're in that take a plain message.
    /// [`crate::share::matching`] searches it.
    pub fn share_targets(&self) -> Vec<ShareTarget> {
        targets(&self.servers(), |id| self.channels(id))
    }
}
