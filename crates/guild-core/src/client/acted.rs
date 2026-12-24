//! Acting in a chat reads it (see `engine/acted.rs`): each of our own
//! actions takes the chat's newest message as it starts (`acting`) and,
//! once done, reads up to there (`acted`).

use super::*;

impl Client {
    /// The chat's newest message as we start acting in it: before an
    /// upload, so what comes in during it stays unread.
    pub(super) fn acting(&self, group: &GroupId) -> u64 {
        self.inner.engine.lock().unwrap().newest_at(group)
    }

    /// We acted in this chat (sent, reacted, voted, edited) when its newest
    /// message was `seen`: it's read up to there, here and, as opening it
    /// does, on our other devices and for the senders.
    pub(super) fn acted(&self, group: &GroupId, seen: u64) {
        let (newly, receipts) = {
            let mut e = self.inner.engine.lock().unwrap();
            let newly = e.read_by_acting(group, seen);
            self.tell_notes(&mut e);
            (newly, !e.is_request(group))
        };
        // Messages too, so the apps put the chat's NEW line and bar away.
        self.emit(vec![Change::Messages { group: *group }, Change::Servers]);
        self.report_read(group, newly, receipts);
    }

    /// When we last acted in this chat, here or on another device. Past
    /// an [`crate::engine::unread::UnreadMarker::acted`], the chat has been
    /// read since the marker was taken: its line and bar go.
    pub fn acted_in(&self, group: &GroupId) -> u64 {
        self.inner.engine.lock().unwrap().acted_in(group)
    }
}
