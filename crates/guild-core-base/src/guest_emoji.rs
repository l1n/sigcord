//! Emoji of other Discord servers in a bridged one's messages (guests): a
//! message or a reaction that has one is drawn with its picture, and nothing
//! offers them (docs/design/bridges-fletcher-emoji.md, Other servers' emoji).
//! They're in the manifest as the server's own are; the bridge says which
//! sticker packs are theirs (`Bridge::guests`).

use crate::manifest::{CustomEmoji, Manifest};

impl Manifest {
    /// Whether a sticker pack holds guests.
    pub fn is_guest(&self, pack_id: &str) -> bool {
        self.bridges.iter().any(|b| b.guests.contains(pack_id))
    }

    /// What its people can pick.
    pub fn own_emoji(&self) -> impl Iterator<Item = &CustomEmoji> {
        self.emoji.iter().filter(|e| !self.is_guest(&e.pack.pack_id))
    }

    pub fn guest_emoji(&self) -> impl Iterator<Item = &CustomEmoji> {
        self.emoji.iter().filter(|e| self.is_guest(&e.pack.pack_id))
    }
}
