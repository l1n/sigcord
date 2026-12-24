//! Whom a server's Signal groups may still hold though they must not,
//! kept (on disk too) until they're out (see `crate::removals`).

use super::*;
use crate::removals::{self, Owed};

impl Engine {
    /// A manifest of `sid`'s replaced `old`: note whom it puts out, if
    /// carrying it out is ours to do.
    pub(super) fn note_removals(&mut self, sid: &ServerId, old: &Manifest) {
        if !self.can_manage_signal(sid) {
            return;
        }
        let Some(s) = self.servers.get(sid) else { return };
        let new = removals::newly_out(old, &s.manifest);
        self.owe_removals(sid, new);
    }

    /// Remember these until they're done.
    pub(crate) fn owe_removals(&mut self, sid: &ServerId, new: Owed) {
        for (g, who) in new {
            let list = self.removals.entry(sid.clone()).or_default().entry(g).or_default();
            for a in who {
                self.state_dirty |= list.insert(a);
            }
        }
    }

    /// Forget what no longer needs doing, and give the rest.
    pub(crate) fn removals_left(&mut self, sid: &ServerId) -> Owed {
        let Some(owed) = self.removals.get(sid) else { return Owed::new() };
        let left = match self.servers.get(sid) {
            Some(s) => removals::still_owed(owed, &s.manifest, &self.groups, &self.me),
            None => Owed::new(),
        };
        if left != *owed {
            self.state_dirty = true;
            self.removals.insert(sid.clone(), left.clone());
        }
        if left.is_empty() {
            self.removals.remove(sid);
        }
        left
    }

    /// They're out of the group: Signal took the change, or had nothing
    /// left to do for it.
    pub(crate) fn removed_from(&mut self, sid: &ServerId, group: &GroupId, who: &[Aci]) {
        let Some(owed) = self.removals.get_mut(sid) else { return };
        if let Some(list) = owed.get_mut(group) {
            for a in who {
                self.state_dirty |= list.remove(a);
            }
            if list.is_empty() {
                owed.remove(group);
            }
        }
        if owed.is_empty() {
            self.removals.remove(sid);
        }
    }

    /// The servers with removals left.
    pub(crate) fn servers_removing(&self) -> Vec<ServerId> {
        self.removals.keys().filter(|s| self.servers.contains_key(*s)).cloned().collect()
    }

    /// As noted, whether or not it still needs doing.
    pub(crate) fn removals_noted(&self, sid: &ServerId) -> Option<&Owed> {
        self.removals.get(sid)
    }
}
