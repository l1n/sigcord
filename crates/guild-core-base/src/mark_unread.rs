//! Mark Unread, ours (see DESIGN.md, Navigation: Mark Unread): what this
//! device keeps about chats marked unread here, and the rule for how long
//! a mark holds. The engine's side, which moves the read position, is
//! `engine/mark_unread.rs`.
//!
//! All of it stays on this device. Signal's read sync only moves forward
//! and we never write Signal's storage, so nothing here is sent anywhere:
//! no read receipt, no sync message.

use crate::ids::GroupId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One chat marked unread here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// How far the chat was read before it was marked: Signal heard that
    /// much read already (from us, or from the device that read it), so
    /// reading it again doesn't tell anyone twice.
    pub told: u64,
    /// Marked as a whole chat (its menu), Signal's way: a mark on the chat,
    /// its read position left where it was. Otherwise it was marked from a
    /// message, which moved the read position back.
    #[serde(default)]
    pub chat: bool,
}

/// Chats marked unread here, saved with the engine.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MarkedUnread {
    #[serde(default)]
    marks: BTreeMap<GroupId, Mark>,
    /// Marked during this visit to the chat: the open chat's own reading
    /// leaves it unread until the chat is next opened. In memory only: a
    /// restart is a new visit.
    #[serde(skip)]
    held: BTreeSet<GroupId>,
}

impl MarkedUnread {
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Mark `g` unread, read up to `read_up_to` until now; `chat` for the
    /// chat's menu. Held until the chat is next opened.
    pub fn mark(&mut self, g: GroupId, read_up_to: u64, chat: bool) {
        let m = self.marks.entry(g).or_default();
        // Marked twice: the first mark's read position is what Signal heard.
        m.told = m.told.max(read_up_to);
        m.chat |= chat;
        self.held.insert(g);
    }

    /// Marked during this visit: the open chat's reading doesn't read it.
    pub fn holds(&self, g: &GroupId) -> bool {
        self.held.contains(g)
    }

    /// The chat is being opened: a new visit, so the mark no longer holds
    /// against its reading. The mark itself stays until that read.
    pub fn visit(&mut self, g: &GroupId) {
        self.held.remove(g);
    }

    /// The chat was read (or read elsewhere): its mark goes.
    pub fn end(&mut self, g: &GroupId) -> Option<Mark> {
        self.held.remove(g);
        self.marks.remove(g)
    }

    /// Marked unread as a whole chat: shown as Signal's mark is.
    pub fn chat(&self, g: &GroupId) -> bool {
        self.marks.get(g).is_some_and(|m| m.chat)
    }

    pub fn get(&self, g: &GroupId) -> Option<Mark> {
        self.marks.get(g).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(n: u8) -> GroupId {
        GroupId([n; 32])
    }

    #[test]
    fn a_mark_holds_until_the_next_visit_and_lasts_until_read() {
        let mut m = MarkedUnread::default();
        m.mark(g(1), 50, false);
        assert!(m.holds(&g(1)) && !m.chat(&g(1)));
        assert!(!m.holds(&g(2)));
        m.visit(&g(1));
        assert!(!m.holds(&g(1)), "opened again: its reading reads it");
        assert_eq!(m.get(&g(1)), Some(Mark { told: 50, chat: false }), "still marked until that read");
        assert_eq!(m.end(&g(1)), Some(Mark { told: 50, chat: false }));
        assert!(m.is_empty() && m.end(&g(1)).is_none());
    }

    #[test]
    fn marked_twice_keeps_what_signal_heard_first() {
        let mut m = MarkedUnread::default();
        m.mark(g(1), 50, false);
        // The first mark moved the read position back to 20.
        m.mark(g(1), 20, true);
        assert_eq!(m.get(&g(1)), Some(Mark { told: 50, chat: true }));
        assert!(m.chat(&g(1)));
    }

    #[test]
    fn saved_without_the_hold() {
        let mut m = MarkedUnread::default();
        m.mark(g(3), 7, true);
        let back: MarkedUnread = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert!(back.chat(&g(3)), "the mark lasts");
        assert!(!back.holds(&g(3)), "a restart is a new visit");
        let old: MarkedUnread = serde_json::from_str("{}").unwrap();
        assert!(old.is_empty());
    }
}
