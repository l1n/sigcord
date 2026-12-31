//! Which of the open chat's messages the list holds: a page of the newest,
//! more as the reader goes up, and past three pages only those around what
//! they read (`guild_core::present::held`), the rest given back a page at a
//! time on the way (`Client::newer_than`). As on the phone
//! (mobile/app/lib/held_messages.dart; docs/design/navigation.md, Keeping
//! your place). Every message held is made and laid out again at each change
//! in the chat, so a long way up made each of them slower. The place read
//! stays where it is throughout (place.rs).

use super::older::PAGE;
use super::*;
use guild_core::present;

/// `limit` messages, up to the one sent `before`; None: up to the newest.
#[derive(Clone, Copy, Debug)]
pub(super) struct Held {
    pub limit: usize,
    pub before: Option<u64>,
    /// When the chat's newest was sent, held or not.
    pub newest_at: u64,
    /// Something else is to show than what was read: that needn't stay.
    pub moved: bool,
    /// As last drawn, the list ended short of the newest: its end isn't the
    /// chat's, whatever's held since.
    pub short: bool,
}

impl Default for Held {
    fn default() -> Self {
        Held { limit: PAGE, before: None, newest_at: 0, moved: false, short: false }
    }
}

impl GuildApp {
    /// The newest aren't held.
    pub(super) fn more_below(&self) -> bool {
        self.held.before.is_some()
    }

    /// Hold a message `depth` back, sent then, with what's before it: and
    /// all that came since, unless that's too many, then a page of it.
    pub(super) fn reach(&mut self, depth: usize, sent_at: u64) {
        let Some(g) = self.selected_gid() else { return };
        let limit = present::limit_for(depth, if self.more_below() { PAGE } else { self.held.limit });
        (self.held.limit, self.held.before) = if present::held(limit, 0).1 == limit {
            (limit, None)
        } else {
            let n = self.client.newer_than(&g, sent_at);
            (n.count + 1 + PAGE, n.before)
        };
        self.held.moved = true;
    }

    /// The newest page, whatever was held.
    pub(super) fn hold_newest(&mut self) {
        self.held = Held { newest_at: self.held.newest_at, short: self.held.short, moved: true, ..Held::default() };
    }

    /// Down to the newest, for something of ours about to be there.
    pub(super) fn to_newest(&mut self) {
        if self.more_below() {
            self.hold_newest();
            self.reload_messages();
            self.jumps.want = Some(unread::Want::Bottom);
        }
        self.scroll.scroll_to_bottom();
    }

    /// While drawing, before the list is made: near the end of what's held,
    /// the next page. (A list about to be sent somewhere isn't there yet.)
    pub(super) fn page_down(&mut self) {
        let (left, view) = (self.scroll.max_offset().y + self.scroll.offset().y, self.scroll.bounds().size.height);
        if !self.more_below() || self.jumps.want.is_some() || view <= px(0.) || left > view {
            return;
        }
        let (Some(g), Some(last)) = (self.selected_gid(), self.messages.last()) else { return };
        let n = self.client.newer_than(&g, last.sent_at);
        (self.held.limit, self.held.before) = (self.messages.len() + n.count, n.before);
        self.reload_messages();
    }

    /// Past three pages, the ends far from the one read go. `follow`: that's
    /// the newest.
    pub(super) fn let_go(&mut self, follow: bool) {
        let len = self.messages.len();
        let read = match follow {
            true => len.checked_sub(1),
            false => self.jumps.place.reading(&self.scroll).and_then(|(author, at)| self.messages.iter().position(|m| m.sent_at == at && m.author == author)),
        };
        let Some(read) = read else { return };
        let (from, mut to) = present::held(len, read);
        // `before` can't part two of the same moment.
        while to < len && self.messages[to].sent_at == self.messages[to - 1].sent_at {
            to += 1;
        }
        if (from, to) == (0, len) {
            return;
        }
        if let Some(m) = self.messages.get(to) {
            self.held.before = Some(m.sent_at);
        }
        self.held.limit = to - from;
        self.messages.truncate(to);
        self.messages.drain(..from);
    }
}
