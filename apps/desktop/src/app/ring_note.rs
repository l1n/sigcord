//! A ring's system notification: one for each ring, tagged with the ring's
//! own key from core (`RingNotice::key`: `call-<id>` for a 1:1 call,
//! `ring-<group>-<n>` for a group's), never its chat's, so it never takes
//! the place of the chat's messages, and it's taken down exactly when that
//! ring stops ringing: answered or declined here, cancelled, taken on
//! another of our devices, or let go. Signal Desktop's goes the same way.
//! What rings is core's (`GroupCallState::ringing_keys`); a click opens the
//! call's chat. See docs/design/calls.md, A ring's notification.

use super::*;
use guild_core::calls::words::RingWords;

impl GuildApp {
    /// Post the ring `key` (core's), in `w`'s words, for `chat` (a group,
    /// as base64).
    pub(super) fn post_ring(&mut self, key: String, chat: String, w: RingWords, cx: &mut Context<Self>) {
        notify::show_system(SystemNotification { tag: key.clone().into(), title: w.title.into(), body: w.body.into(), actions: vec![] }, true, None, cx);
        self.call.ring_notes.retain(|(k, _)| *k != key);
        self.call.ring_notes.push((key, chat));
    }

    /// After each turn of the call state: the notification of each ring
    /// no longer ringing goes, and only that.
    pub(super) fn ring_notes_follow(&mut self, cx: &mut Context<Self>) {
        if self.call.ring_notes.is_empty() {
            return;
        }
        let ringing = self.call.state.ringing_keys();
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.call.ring_notes).into_iter().partition(|(k, _)| ringing.contains(k));
        self.call.ring_notes = keep;
        for (key, _) in gone {
            notify::dismiss_system(&key, cx);
        }
    }

    /// The chat a ring's notification is for, by its tag.
    pub(super) fn ring_note_chat(&self, tag: &str) -> Option<String> {
        self.call.ring_notes.iter().find(|(k, _)| k == tag).map(|(_, chat)| chat.clone())
    }
}
