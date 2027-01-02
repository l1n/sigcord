//! Discord's unread marker and jumps: where a chat's unread messages
//! start (the red "NEW" line), and how far back a message is, so the apps
//! can show enough of the chat to scroll to it (a reply's original, a
//! search hit, a pin).
//!
//! Both read the chat as the apps show it: thread replies stay in their
//! threads, a card's video in its card, and a bot's answer for us alone counts where it shows.

use super::*;

/// How many of a chat's newest messages to look through, at most, for its
/// first unread message or a message to jump to. Beyond this the apps would
/// have to build thousands of rows to get there.
pub const SCAN: usize = 2000;

/// Discord's "NEW" line for a chat, taken as it's opened (before
/// `mark_read`, which moves the read position to the end).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadMarker {
    /// The first unread message the chat shows: the line goes above it.
    pub author: String,
    pub sent_at: u64,
    /// Unread messages from others in the chat (thread replies and our own
    /// messages left out), for "N new messages since …".
    pub count: u32,
    /// Only the newest [`SCAN`] messages were looked at, and the unread run
    /// goes back further: `count` is a floor ("N+").
    pub more: bool,
    /// `Client::messages`'s limit that reaches the first unread message.
    pub depth: usize,
    /// [`Engine::acted_in`] as the marker was taken. Once we act in the
    /// chat (send, react, vote, edit, here or on another device) it's read,
    /// so the apps put the line and the bar away (see `engine/acted.rs`).
    #[serde(default)]
    pub acted: u64,
}

/// What a chat shows after a message, for a list that has let go of its
/// newest end ([`crate::present::held`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Newer {
    /// How many the next page has.
    pub count: usize,
    /// `Client::messages`'s `before` for that page; None: it ends with the
    /// chat's newest.
    pub before: Option<u64>,
    /// How many there are from others, in all.
    pub others: usize,
}

impl Engine {
    /// The page after `sent_at` in a chat, oldest first.
    pub fn newer_than(&mut self, g: &GroupId, sent_at: u64) -> Newer {
        let none = Newer { count: 0, before: None, others: 0 };
        if self.age_gated(g) {
            return none;
        }
        self.load_back_to(g, sent_at);
        let Some(list) = self.messages.get(g) else { return none };
        let roots = self.server_of_group(g).map(|m| self.thread_roots(m, g)).unwrap_or_default();
        let mut memo = HashMap::new();
        let shown = list[list.partition_point(|m| m.sent_at <= sent_at)..].iter().filter(|m| (roots.is_empty() || self.thread_of(g, &roots, m, &mut memo).is_none()) && !self.in_card(g, m));
        let (mut out, mut last) = (none, sent_at);
        for m in shown {
            // Those of one moment stay together: `before` can't part them.
            if out.before.is_none() && out.count >= crate::limits::MESSAGE_PAGE && m.sent_at != last {
                out.before = Some(m.sent_at);
            }
            if out.before.is_none() {
                out.count += 1;
                last = m.sent_at;
            }
            out.others += usize::from(m.author != self.me);
        }
        let mine = |t: u64| t > sent_at && out.before.is_none_or(|b| t < b);
        out.count += self.ephemeral.iter().filter(|(eg, m)| eg == g && mine(m.sent_at)).count();
        out
    }

    /// Where a chat's unread messages start, or `None` when it has none.
    pub fn unread_marker(&mut self, g: &GroupId) -> Option<UnreadMarker> {
        if self.age_gated(g) {
            return None;
        }
        let a = self.activity.get(g).copied().unwrap_or_default();
        if a.unread == 0 {
            return None;
        }
        let reached = self.load_back_to(g, a.read_up_to);
        let shown = self.shown_after(g, a.read_up_to);
        let mine = |m: &StoredMessage| m.author == self.me;
        // Newest first: the last one from someone else is the first unread.
        let (ix, first) = shown.iter().enumerate().filter(|(_, m)| !mine(m)).last()?;
        let count = shown.iter().filter(|m| !mine(m)).count() as u32;
        // Stopped at the cap, with perhaps more unread before it.
        let more = !reached || shown.len() >= SCAN;
        let ephemeral = self.ephemeral_from(g, first.sent_at);
        let acted = self.acted_in(g);
        Some(UnreadMarker { author: first.author.0.clone(), sent_at: first.sent_at, count, more, depth: ix + 1 + ephemeral, acted })
    }

    /// How many of a chat's newest messages to show to reach `r` (it's the
    /// oldest of them). `None` when the chat doesn't show it: never here,
    /// expired or deleted for everyone and gone, in a thread, or more than
    /// [`SCAN`] back. A card's video is where its card is
    /// ([`Engine::row_of`]). A message deleted but kept as "This message was
    /// deleted." still has a depth; the apps tell by its view.
    pub fn message_depth(&mut self, r: &MessageRef) -> Option<usize> {
        if self.age_gated(&r.group) || self.removed.contains(r) || self.lookup(r).is_none() {
            return None;
        }
        let r = &self.row_of(r);
        self.load_back_to(&r.group, r.sent_at);
        let at = (r.sent_at, &r.author);
        let shown = self.shown_after(&r.group, r.sent_at.saturating_sub(1));
        // Newest first, so its place is how many show from it on.
        let ix = shown.iter().position(|m| (m.sent_at, &m.author) == at)?;
        Some(ix + 1 + self.ephemeral_from(&r.group, r.sent_at))
    }

    /// Load a chat's history into memory back to `since` (ms), or until
    /// [`SCAN`] messages are in. True if it got there (or to the start).
    fn load_back_to(&mut self, g: &GroupId, since: u64) -> bool {
        self.ensure_loaded(g);
        loop {
            let (len, first) = {
                let l = self.messages.entry(*g).or_default();
                (l.len(), l.first().map(|m| m.sent_at))
            };
            if first.is_some_and(|f| f <= since) || self.complete.contains(g) || self.store.is_none() {
                return true;
            }
            if len >= SCAN {
                return false;
            }
            self.prepare_view(g, (len + 200).min(SCAN), None);
            if self.messages.get(g).map(|l| l.len()).unwrap_or(0) == len {
                return true;
            }
        }
    }

    /// The chat's messages in memory newer than `after`, as it shows them
    /// (no thread replies or cards' videos), newest first, at most [`SCAN`].
    fn shown_after(&self, g: &GroupId, after: u64) -> Vec<&StoredMessage> {
        let Some(list) = self.messages.get(g) else { return vec![] };
        let roots = self.server_of_group(g).map(|m| self.thread_roots(m, g)).unwrap_or_default();
        let mut memo = HashMap::new();
        list.iter()
            .rev()
            .take_while(|m| m.sent_at > after)
            .filter(|m| (roots.is_empty() || self.thread_of(g, &roots, m, &mut memo).is_none()) && !self.in_card(g, m))
            .take(SCAN)
            .collect()
    }

    /// A bot's answers for us alone in this chat from `since` on: they show
    /// among the newest messages, so a limit that reaches back past them
    /// needs room for them.
    fn ephemeral_from(&self, g: &GroupId, since: u64) -> usize {
        self.ephemeral.iter().filter(|(eg, m)| eg == g && m.sent_at >= since).count()
    }
}
