//! Groups the app keeps for itself, such as the update group (see
//! DESIGN.md, One watcher, in core): it reads them, but people never see them. Not in
//! Home or its badge, the inbox, search, the quick switcher, groups in
//! common or share targets, and never a notification. Saved with the state,
//! so they're hidden from the first view after a restart, before the app
//! says which again (`Client::set_app_groups`).

use super::*;

impl Engine {
    /// Replaces the app's groups; the lists change if they do.
    pub fn set_app_groups(&mut self, groups: &[GroupId]) -> Vec<Change> {
        let new: HashSet<GroupId> = groups.iter().copied().collect();
        if new == self.app_groups {
            return vec![];
        }
        self.app_groups = new;
        self.state_dirty = true;
        vec![Change::Servers, Change::Channels { server: HOME.into() }]
    }

    pub fn app_groups(&self) -> Vec<GroupId> {
        self.app_groups.iter().copied().collect()
    }

    /// One of the app's own groups: listed nowhere. A deleted server's
    /// groups are kept out of sight the same way (engine/deleted.rs).
    pub(crate) fn app_group(&self, g: &GroupId) -> bool {
        self.app_groups.contains(g) || self.of_deleted(g)
    }
}
