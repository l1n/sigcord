//! Signal groups we're to leave, after deleting their channel or leaving
//! their server, until we're out (see `crate::unfinished`).

use super::*;
use crate::unfinished::{LeftGroup, Leaving};

impl Engine {
    /// These groups of `sid`'s are to be left, in this order.
    pub(crate) fn leave_later(&mut self, sid: &ServerId, name: &str, groups: Vec<LeftGroup>) {
        let l = self.leaving.entry(sid.clone()).or_default();
        l.server = name.into();
        for g in groups {
            l.groups.retain(|x| x.group != g.group);
            l.groups.push(g);
        }
        self.state_dirty = true;
    }

    /// What's still to be left, forgetting what a later change took back:
    /// a channel that's there after all, or a server that has us again.
    pub(crate) fn groups_to_leave(&mut self, sid: &ServerId) -> Vec<LeftGroup> {
        let Some(l) = self.leaving.get_mut(sid) else { return vec![] };
        if let Some(m) = self.servers.get(sid).map(|s| &s.manifest) {
            let n = l.groups.len();
            l.groups.retain(|g| match g.deleted {
                Some(_) => m.channel_by_group(&g.group).is_none() && m.control_group.id != g.group,
                None => !m.is_member(&self.me),
            });
            self.state_dirty |= l.groups.len() != n;
        }
        let out = l.groups.clone();
        if out.is_empty() {
            self.leaving.remove(sid);
        }
        out
    }

    /// We're out of it.
    pub(crate) fn group_left(&mut self, sid: &ServerId, g: &GroupId) {
        if let Some(l) = self.leaving.get_mut(sid) {
            l.groups.retain(|x| x.group != *g);
            if l.groups.is_empty() {
                self.leaving.remove(sid);
            }
            self.state_dirty = true;
        }
    }

    /// What's noted for `sid`, and the server's name.
    pub(crate) fn leaving_noted(&self, sid: &ServerId) -> Option<&Leaving> {
        self.leaving.get(sid)
    }

    /// Servers with edits not sent or groups to leave.
    pub(crate) fn servers_unfinished(&self) -> BTreeSet<ServerId> {
        self.servers_with_unsent().into_iter().chain(self.leaving.keys().cloned()).collect()
    }
}
