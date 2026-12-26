//! Where a chat's notification leads (docs/design/notifications.md, What a
//! tap opens). Its text is the chat's newest message from someone else, so
//! the tap goes where that one shows: in the chat, or in its thread, which
//! the chat itself doesn't show. Asked at the tap rather than put in the
//! notification: macOS and Linux give back only its tag. One for reactions
//! to a message of ours leads to that message.

use super::*;

/// The chat went (left, deleted, no longer ours to see) while its
/// notification was up: the app stays where it is and says so.
pub const GONE: &str = "That chat isn't here any more.";

/// A message in a thread: the thread, and the message to open it at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InThread {
    pub thread: String,
    pub author: String,
    pub sent_at: u64,
}

impl Engine {
    /// The thread the chat's newest message from someone else is in, if
    /// it's in one. `ours`: our message sent then, instead.
    pub fn notified_thread(&mut self, g: &GroupId, ours: Option<u64>) -> Option<InThread> {
        if self.age_gated(g) {
            return None;
        }
        if let Some(sent_at) = ours {
            let m = self.lookup(&MessageRef { group: *g, author: self.me.clone(), sent_at }).filter(|m| !m.deleted)?;
            return Some(InThread { thread: self.thread_of_unsent(g, &m)?, author: m.author.0, sent_at });
        }
        self.ensure_loaded(g);
        let m = self.messages.get(g)?.iter().rev().find(|m| m.author != self.me && !m.deleted)?;
        let thread = self.thread_of_unsent(g, m)?;
        Some(InThread { thread, author: m.author.0.clone(), sent_at: m.sent_at })
    }
}
