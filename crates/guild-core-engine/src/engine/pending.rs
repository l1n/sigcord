//! People a server lists who are in none of its Signal groups: only asked
//! in, as Signal does without their profile key, or not even that yet. The
//! member list has them apart (see DESIGN.md, Reconciliation, "Invited,
//! not in yet").

use super::*;
use crate::lang::Word;
use crate::word;

pub(super) const TITLE: Word = word!("Pending", in "a heading in a server's member list: those who aren't in yet");

impl Engine {
    /// The line under `who`'s name if they aren't in yet; None if they are,
    /// or we see no group that would show it.
    pub(super) fn pending_line(&self, m: &Manifest, who: &Aci) -> Option<&'static str> {
        let member = m.members.get(who)?;
        if who == &self.me {
            return None;
        }
        let groups = || std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).filter_map(|g| self.groups.get(&g));
        let open = |c: &&Channel| m.can_view(who, c) && !c.opt_in;
        // One they should be in, that we're in ourselves: our copy of
        // another says nothing.
        let theirs = member.sync.then_some(m.control_group.id).into_iter().chain(m.channels.iter().filter(open).map(|c| c.group.id));
        if !theirs.filter_map(|g| self.groups.get(&g)).any(|g| g.members.contains(&self.me)) {
            return None;
        }
        if groups().any(|g| g.members.contains(who)) {
            None
        } else if groups().any(|g| g.pending.contains(who)) {
            Some(tr!("Invited, hasn’t accepted in Signal yet", in "under a member's name"))
        } else {
            Some(tr!("Not in its Signal groups yet", in "under a member's name: the server's groups"))
        }
    }
}
