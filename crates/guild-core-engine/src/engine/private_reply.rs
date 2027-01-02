//! Replying privately: a 1:1 message that quotes one from a group both are
//! in (see docs/design/private-replies.md).

use super::*;
use crate::views::QuotedIn;

impl Engine {
    /// The quote of a message that came to `chat`, as we keep it. One that
    /// names another chat counts only where Signal's apps take it: in a 1:1
    /// chat (not Note to Self), of the other person's own message. Else it
    /// goes, and the message stays.
    pub(super) fn allowed_quote(&self, chat: &GroupId, author: &Aci, quote: Quote) -> Option<Quote> {
        if quote.group.is_none_or(|g| g == *chat) {
            return Some(Quote { group: None, ..quote });
        }
        let peer = dm_peer(chat).filter(|p| *p != self.me)?;
        let theirs = if *author == self.me { peer } else { self.me.clone() };
        (quote.author == theirs).then_some(quote)
    }

    /// Whether the author of a message in `group` can be answered 1:1: a
    /// person other than us, who wrote it. `relayed`: a webhook's, a
    /// bridge's or a followed channel's post, whose author only carried it.
    pub(super) fn answers_privately(&self, group: &GroupId, msg: &StoredMessage, relayed: bool) -> bool {
        !relayed && !msg.deleted && msg.author != self.me && dm_peer(group).is_none() && dm_group(&msg.author).is_some() && !self.is_blocked(&msg.author)
    }

    /// Whether a message to `chat` may quote `r` from another chat. Of one
    /// we no longer have only its author is known.
    pub fn may_quote_privately(&self, chat: &GroupId, r: &MessageRef) -> bool {
        if dm_group(&r.author) != Some(*chat) || r.author == self.me {
            return false;
        }
        let Some(msg) = self.lookup(r) else { return true };
        let relayed = self.server_of_group(&r.group).is_some_and(|m| self.crosspost_of(m, &r.group, &msg).is_some() || self.webhook_of(m, &r.group, &msg).is_some());
        self.answers_privately(&r.group, &msg, relayed)
    }

    /// Where a private reply's original is, if we know the chat.
    pub(super) fn quoted_in(&self, q: &Quote) -> Option<QuotedIn> {
        let group = q.group?;
        if !self.groups.contains_key(&group) {
            return None;
        }
        let server = self.server_of_group(&group);
        let thread = server.and_then(|m| {
            let msg = self.lookup(&MessageRef { group, author: q.author.clone(), sent_at: q.sent_at })?;
            self.thread_of(&group, &self.thread_roots(m, &group), &msg, &mut HashMap::new())
        });
        Some(QuotedIn { group: group.to_base64(), server: server.map(|m| m.server_id.0.clone()), thread, name: self.place_title(&group) })
    }
}
