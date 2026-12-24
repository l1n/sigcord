//! What a message from our phone's history (`Engine::transferred`) brings
//! besides itself: its pin, and who viewed or played it. Live, both come
//! as events of their own, and one that came live before the phone's copy
//! landed is newer, so it holds.

use super::*;

/// At most this many early unpins are held.
const EARLY_MAX: usize = 2000;

/// Messages unpinned before the phone's copy of them came (saved only
/// while a transfer is under way, as `early_patches`).
#[derive(Default)]
pub(super) struct EarlyUnpins(pub(super) HashSet<MessageRef>);

impl Engine {
    /// A live pin or unpin: remember an unpin whose message we don't have.
    pub(super) fn note_unpin(&mut self, target: &MessageRef, pinned: bool) {
        if pinned {
            self.early_unpins.0.remove(target);
        } else if self.lookup(target).is_none() {
            if self.early_unpins.0.len() >= EARLY_MAX {
                self.early_unpins.0.clear();
            }
            self.early_unpins.0.insert(target.clone());
            self.state_dirty |= self.late.running;
        }
    }

    /// The phone had it pinned: so do we, in the order the pins were made.
    pub(super) fn pin_from_phone(&mut self, r: &MessageRef, pin: crate::history::HistoryPin) {
        if self.early_unpins.0.remove(r) || pin.until.is_some_and(|u| u <= self.wall()) {
            return;
        }
        let list = self.pins.entry(r.group).or_default();
        if list.iter().any(|p| &p.target == r) {
            return;
        }
        let i = list.partition_point(|p| p.at <= pin.at);
        // Who pinned it the archive doesn't say, and we show it nowhere.
        list.insert(i, Pin { target: r.clone(), by: r.author.clone(), at: pin.at, until: pin.until });
    }

    /// Who the phone says viewed or played this message of ours, then any
    /// receipt that came live before it.
    pub(super) fn viewed_from_phone(&mut self, r: &MessageRef, msg: &mut StoredMessage, by: Vec<Aci>) {
        if r.author == self.me && viewed::viewable(msg).is_some() {
            for a in by.into_iter().filter(|a| a != &self.me) {
                Patch::Viewed(a).apply(msg);
            }
        }
        self.viewed_arrived(r, msg);
    }
}
