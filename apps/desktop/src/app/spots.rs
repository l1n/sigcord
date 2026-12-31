//! Each channel's place in its history, kept for the session as Discord
//! keeps it: back in a channel, you're where you left it. A NEW line wins
//! (the channel opens there, unread.rs), and leaving at the bottom forgets
//! the place, so the channel opens at the bottom with whatever came since.
//!
//! A place is the message at the top of the view, not a pixel offset: what
//! the list holds changes while we're away (new messages, edits, images
//! loading), and the message is what you were reading.

use super::unread::Want;
use super::*;

/// Where a channel was scrolled to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Spot {
    /// The message at the top of the view (author, sent_at); None: the
    /// channel's welcome header, the very top.
    pub top: Option<(String, u64)>,
    /// How many messages were shown, so older pages read in stay in.
    pub limit: usize,
}

#[derive(Default)]
pub(super) struct Spots {
    kept: HashMap<String, Spot>,
    /// The channel the message list drew last: the scroll handle's layout
    /// is that channel's (a call view, or two steps in one frame, leave it
    /// another's).
    pub drawn: Option<String>,
}

impl Spots {
    /// Leaving `group`: keep where it was, or (None, at the bottom) forget.
    pub fn leave(&mut self, group: &str, spot: Option<Spot>) {
        match spot {
            Some(s) => {
                self.kept.insert(group.to_string(), s);
            }
            None => {
                self.kept.remove(group);
            }
        }
    }

    /// Opening `group`: where to go back to, unless it opens at its NEW line.
    pub fn back_to(&self, group: &str, new_line: bool) -> Option<&Spot> {
        if new_line {
            return None;
        }
        self.kept.get(group)
    }
}

/// The message list child `item` shows, as a message index: the first
/// message at or below it (a divider counts as the message under it). None
/// for child 0, the welcome header.
pub(super) fn message_at(item: usize, len: usize, item_of: impl Fn(usize) -> usize) -> Option<usize> {
    if item == 0 {
        return None;
    }
    (0..len).find(|&ix| item_of(ix) >= item)
}

impl GuildApp {
    /// Leaving the open channel: keep where it's scrolled to.
    pub(super) fn keep_spot(&mut self) {
        let Some(group) = self.selected_group.clone() else { return };
        if self.nav.spots.drawn.as_deref() != Some(group.as_str()) {
            return;
        }
        let spot = (!self.is_at_bottom()).then(|| {
            let (item, _) = self.scroll.logical_scroll_top();
            let top = message_at(item, self.messages.len(), |ix| self.item_of(ix)).map(|ix| (self.messages[ix].author.clone(), self.messages[ix].sent_at));
            Spot { top, limit: if self.more_below() { older::PAGE } else { self.held.limit } }
        });
        self.nav.spots.leave(&group, spot);
    }

    /// Opening a channel with no NEW line: show as many messages as when
    /// we left, so its place is there to go back to.
    pub(super) fn recall_spot(&mut self) {
        let Some(group) = self.selected_group.as_deref() else { return };
        if let Some(s) = self.nav.spots.back_to(group, false) {
            self.held.limit = self.held.limit.max(s.limit);
        }
    }

    /// Where the channel just read opens if not at a NEW line: its kept
    /// place, if it still shows (or can show, further back).
    pub(super) fn spot_want(&mut self) -> Option<Want> {
        let group = self.selected_group.clone()?;
        let s = self.nav.spots.back_to(&group, self.jumps.visit.is_some())?.clone();
        let Some((author, sent_at)) = s.top else { return Some(Want::Item(0)) };
        let find = |msgs: &[MessageView]| msgs.iter().position(|m| m.author == author && m.sent_at == sent_at);
        let mut found = find(&self.messages);
        if found.is_none() {
            // Messages came in since (ours, from another device): further back now.
            let target = MessageRef { group: self.selected_gid()?, author: Aci(author.clone()), sent_at };
            if let Some(depth) = self.client.message_depth(&target) {
                self.reach(depth, sent_at);
                self.reload_messages();
                found = find(&self.messages);
            }
        }
        found.map(|ix| Want::Item(self.item_of(ix)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    fn spot(author: &str, sent_at: u64) -> Spot {
        Spot { top: Some((author.into(), sent_at)), limit: 50 }
    }

    #[test]
    fn a_channel_reopens_where_it_was_left() {
        let mut s = Spots::default();
        s.leave("a", Some(spot("ada", 10)));
        s.leave("b", Some(spot("bo", 20)));
        assert_eq!(s.back_to("a", false), Some(&spot("ada", 10)));
        assert_eq!(s.back_to("b", false), Some(&spot("bo", 20)), "each channel its own");
        assert_eq!(s.back_to("c", false), None, "never left: the bottom");
        // Left again further down: the newer place.
        s.leave("a", Some(spot("cy", 30)));
        assert_eq!(s.back_to("a", false), Some(&spot("cy", 30)));
    }

    #[test]
    fn the_new_line_wins_and_the_bottom_forgets() {
        let mut s = Spots::default();
        s.leave("a", Some(spot("ada", 10)));
        assert_eq!(s.back_to("a", true), None, "unread: open at the NEW line");
        assert_eq!(s.back_to("a", false), Some(&spot("ada", 10)), "kept for when it's read");
        s.leave("a", None);
        assert_eq!(s.back_to("a", false), None, "left at the bottom: back at the bottom");
        // The very top (the welcome header) is a place too.
        s.leave("b", Some(Spot { top: None, limit: 150 }));
        assert_eq!(s.back_to("b", false).map(|s| (s.top.clone(), s.limit)), Some((None, 150)));
    }

    #[test]
    fn the_top_child_maps_back_to_its_message() {
        // As older.rs lays the list out: the header, then the messages,
        // with the shared-history divider before message 2.
        let item_of = |ix: usize| ix + 1 + usize::from(ix >= 2);
        assert_eq!(message_at(0, 5, item_of), None, "the welcome header");
        assert_eq!(message_at(1, 5, item_of), Some(0));
        assert_eq!(message_at(2, 5, item_of), Some(1));
        assert_eq!(message_at(3, 5, item_of), Some(2), "the divider: the message under it");
        assert_eq!(message_at(4, 5, item_of), Some(2));
        assert_eq!(message_at(6, 5, item_of), Some(4));
        assert_eq!(message_at(9, 5, item_of), None, "past the end");
        assert_eq!(message_at(1, 0, item_of), None, "no messages");
    }
}
