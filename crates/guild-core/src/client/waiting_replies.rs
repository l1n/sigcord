//! Replies that wait for App lock (`engine/waiting_replies.rs`).

use super::*;

impl Client {
    /// Kept, and on disk when this returns: the app may be ended right
    /// after a notification's press.
    pub fn keep_reply(&self, group: &GroupId, text: &str) {
        self.inner.engine.lock().unwrap().keep_reply(*group, text);
        self.save_now();
    }

    /// Unlocked: what waited, once, for each chat's draft.
    pub fn take_replies(&self) -> Vec<(GroupId, String)> {
        self.inner.engine.lock().unwrap().take_replies()
    }
}
