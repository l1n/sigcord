//! Sending an edit. It's the whole message again: what it leaves out, the
//! message loses for everyone, its link's card included (see DESIGN.md,
//! Link cards).

use super::*;

impl Client {
    /// Send `msg` as the new form of our message from `sent_at`, with its
    /// cards for the backend to keep, and record it as it went.
    pub(super) async fn send_edit(&self, group: &GroupId, sent_at: u64, msg: OutgoingMessage) -> BResult<Vec<Change>> {
        let r = MessageRef { group: *group, author: self.me(), sent_at };
        let previews = self.inner.engine.lock().unwrap().lookup(&r).map(|m| m.previews).unwrap_or_default();
        let msg = self.with_timer(group, OutgoingMessage { edit_of: Some(sent_at), previews, ..msg });
        let sent = self.inner.backend.send_full(group, msg.clone()).await?;
        // Some backends answer with the edit's own time.
        Ok(self.inner.engine.lock().unwrap().record_sent_with(*group, &msg, Sent { sent_at, ..sent }))
    }
}
