//! Groups in common (see `engine/in_common.rs` and DESIGN.md, Groups in
//! common): what the profile card, the friend map's card and a 1:1 chat
//! show about what we share with someone.

use super::*;

impl Client {
    /// The servers (with the channels we share) and plain Signal groups
    /// that list both us and `who` as members, from what we already hold:
    /// no network. Empty for ourselves.
    pub fn groups_in_common(&self, who: &Aci) -> crate::engine::in_common::InCommon {
        self.inner.engine.lock().unwrap().groups_in_common(who)
    }
}
