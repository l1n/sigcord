//! The plain group we already have with just the people picked, for New
//! Group and Introduce (see `client/new_group.rs`).

use super::*;

impl Engine {
    /// The plain group we may write in with exactly `who` (us among them),
    /// no one invited and yet to come: the one last used,
    /// `posting` being our newest messages still on their way.
    pub(crate) fn plain_group_of(&self, who: &BTreeSet<Aci>, posting: &HashMap<GroupId, u64>) -> Option<&GroupInfo> {
        self.groups
            .values()
            .filter(|g| &g.members == who && g.pending.is_empty() && self.group_rights(Some(g)).send)
            .filter(|g| dm_peer(&g.group.id).is_none() && self.is_plain(&g.group.id) && !self.plain_hidden(&g.group.id) && !self.app_group(&g.group.id))
            .max_by_key(|g| (self.last_activity(&g.group.id).max(posting.get(&g.group.id).copied().unwrap_or(0)), g.group.id))
    }
}
