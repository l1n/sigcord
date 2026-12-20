//! Which messages Signal's "Report spam" names (see DESIGN.md, Reporting):
//! the server GUIDs of someone's newest messages in a chat, as Signal's
//! apps pick them.

use super::*;

/// The most GUIDs one report names: Signal's server takes three (Signal
/// Desktop's `getMessageServerGuidsForSpam`, Android's `ReportSpamJob`).
pub const MAX_GUIDS: usize = 3;

impl Engine {
    /// The server GUIDs of `from`'s newest messages in `group` that came
    /// with one, newest first, at most [`MAX_GUIDS`]. Our own never have
    /// one; nor do messages from before we kept them, or from another
    /// device's history.
    pub fn spam_guids(&mut self, group: &GroupId, from: &Aci) -> Vec<String> {
        self.ensure_loaded(group);
        let mut out: Vec<String> = vec![];
        let held = self.messages.get(group).into_iter().flatten();
        let waiting = self.pending.get(group).into_iter().flatten();
        let mut all: Vec<&StoredMessage> = held.chain(waiting).filter(|m| &m.author == from).collect();
        all.sort_by(|a, b| b.sent_at.cmp(&a.sent_at));
        for m in all {
            if let Some(g) = m.server_guid.as_ref().filter(|g| !out.contains(g)) {
                out.push(g.clone());
                if out.len() == MAX_GUIDS {
                    break;
                }
            }
        }
        out
    }
}
