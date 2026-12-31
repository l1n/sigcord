//! Who's waiting for us under Signal (Home), for the faces on its button
//! (docs/design/app-badge.md, Who's waiting; `views/waiting.rs` has what
//! the apps draw). It's asked with the very chats the button's count was
//! made of, so the faces and the count can't disagree.

use super::*;
use crate::views::waiting::{Waiting, FACES};

/// How far back a chat is looked through for the message that counts: a
/// muted one's may be well behind what else was said there, and the
/// servers list is made with every message.
const LOOK: usize = 200;

impl Engine {
    /// Whose newest unread messages these chats hold, newest first, each
    /// person once. `by_mention`: the count is of mentions, in muted chats
    /// (`Badge::for_server`), so who mentioned us is who's waiting.
    pub fn waiting(&self, chats: &[&GroupId], by_mention: bool) -> Waiting {
        let counted = |g: &GroupId| if by_mention { self.mentions(g) } else { self.unread(g) };
        let mut chats: Vec<(u64, &GroupId)> = chats.iter().filter(|g| counted(g) > 0).map(|g| (self.last_activity(g), *g)).collect();
        chats.sort_unstable_by(|a, b| b.cmp(a));
        let mut people: Vec<(u64, Aci)> = vec![];
        for (last, g) in chats {
            // Enough, all later than anything this chat has, or any after
            // it: a big account's other chats aren't read.
            if people.get(FACES).is_some_and(|p| p.0 > last) {
                break;
            }
            let Some((at, who)) = self.waits_in(g, by_mention) else { continue };
            match people.iter_mut().find(|p| p.1 == who) {
                Some(p) => p.0 = p.0.max(at),
                None => people.push((at, who)),
            }
            people.sort_unstable_by(|a, b| b.cmp(a));
        }
        Waiting::of(people.into_iter().map(|(_, who)| (self.person_ref(&who, None), !self.asks(&who))))
    }

    /// A chat's: the other person of a 1:1 one, whoever wrote a group's
    /// newest unread message (as its notification does: core reads no group
    /// photos), and when. Nobody we've blocked: what they wrote before is
    /// still counted, but they're not to be listened to.
    fn waits_in(&self, g: &GroupId, by_mention: bool) -> Option<(u64, Aci)> {
        if let Some(peer) = dm_peer(g) {
            let newest = self.newest_unread(g, false).map_or(self.last_activity(g), |(at, _)| at);
            return (peer != self.me && !self.blocked.contains(&peer)).then_some((newest, peer));
        }
        // A count of mentions can be a guess, after another device read part
        // of the chat (`read_to`).
        by_mention.then(|| self.newest_unread(g, true)).flatten().or_else(|| self.newest_unread(g, false))
    }

    /// The newest unread message in a chat from someone else, wherever it
    /// is: in memory, not yet written, or only on disk.
    fn newest_unread(&self, g: &GroupId, mentions_us: bool) -> Option<(u64, Aci)> {
        let read = self.activity.get(g)?.read_up_to;
        let counts = |m: &StoredMessage| {
            m.author != self.me
                && !self.blocked.contains(&m.author)
                && (!mentions_us || self.mention_in(g, &m.author, m.sent_at, &m.body, &m.ranges, m.quote.as_ref()).is_some())
        };
        let key = |m: &StoredMessage| (m.sent_at, m.author.clone());
        let held = self.messages.get(g).into_iter().flat_map(|l| l.iter().rev()).take_while(|m| m.sent_at > read).take(LOOK).find(|m| counts(m));
        // What's in memory is the chat's newest end, if it was opened.
        if held.is_some() && self.loaded.contains(g) {
            return held.map(key);
        }
        let waiting = self.pending.get(g).into_iter().flatten().filter(|m| m.sent_at > read && counts(m)).map(key).max();
        let mut stored = None;
        if let Some(store) = &self.store {
            let mut looked = 0;
            store.scan_newest(g, &mut |m| {
                looked += 1;
                if m.sent_at <= read || looked > LOOK {
                    return false;
                }
                if counts(&m) && !self.removed.contains(&MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at }) {
                    stored = Some(key(&m));
                }
                stored.is_none()
            });
        }
        held.map(key).max(waiting).max(stored)
    }

    /// Their message request waits for our answer.
    fn asks(&self, who: &Aci) -> bool {
        dm_group(who).is_some_and(|g| self.groups.contains_key(&g) && self.is_request(&g))
    }
}

#[cfg(test)]
mod tests;
