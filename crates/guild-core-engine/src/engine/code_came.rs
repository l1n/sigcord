//! A link code we sent ourselves from our phone (docs/design/linking.md, A
//! computer shows the code): someone is adding sigcord there and looks at
//! this computer next, so the app is told at once rather than waiting for
//! Note to Self to be opened.

use super::*;

impl Engine {
    /// Only what `link_code::drawable` lets through: ours, in Note to Self,
    /// and still good. From another device: a code typed here is no news.
    pub(super) fn code_came(&self, group: &GroupId, msg: &StoredMessage) -> Option<Change> {
        if !self.written_elsewhere(group, msg) {
            return None;
        }
        let note_to_self = dm_peer(group).is_some_and(|p| p == self.me);
        let d = crate::link_code::drawable(&msg.body, note_to_self, msg.author == self.me, msg.sent_at, now_ms())?;
        Some(Change::LinkCode { url: d.url, until: d.until })
    }
}
