//! Groups the app keeps for itself (see `engine/app_groups.rs`).

use super::*;

impl Client {
    /// The groups this app keeps for itself (the update group): every
    /// list leaves them out and they never notify. Replaces the last set,
    /// and is kept across restarts.
    pub fn set_app_groups(&self, groups: &[GroupId]) {
        let ch = self.inner.engine.lock().unwrap().set_app_groups(groups);
        self.emit(ch);
    }

    pub fn app_groups(&self) -> Vec<GroupId> {
        self.inner.engine.lock().unwrap().app_groups()
    }
}
