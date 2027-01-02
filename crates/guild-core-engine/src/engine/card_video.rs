//! A link card's video in its card (docs/design/card-videos.md). It's a
//! message of its own, and by the rule in [`crate::card_video::belongs`]
//! has no row where its card is: it's in the card's view
//! (`MessageView::card_video`), and isn't unread, notified, passed on or
//! counted as spam beside it. Everything else finds it as any message: the
//! media page, search, storage, reports, deletes.
//!
//! Whether it's in the card is worked out each time, from the two messages
//! as they are. So whichever came first, and whatever was edited since,
//! every device shows the same. Only a deleted one can't be told any more:
//! that it was in a card is noted as it's deleted
//! (`StoredMessage::was_in_card`), and without the note it leaves the line
//! that any deleted message does.

use super::*;
use crate::card_video::{belongs, card_at, loops, may_belong, video_at};
use std::borrow::Cow;

impl Engine {
    /// Whether `m` shows in its card, and has no row.
    pub(super) fn in_card(&self, g: &GroupId, m: &StoredMessage) -> bool {
        m.was_in_card || may_belong(m) && self.lookup(&MessageRef { group: *g, author: m.author.clone(), sent_at: card_at(m.sent_at) }).is_some_and(|card| belongs(m, &card))
    }

    /// [`Self::in_card`] for what's just arriving, before it's a message.
    pub(super) fn comes_into_card(&self, r: &MessageRef, body: &str, quote: Option<&Quote>, sticker: Option<&Sticker>, attachments: &[Attachment], meta: &MessageMeta) -> bool {
        if attachments.len() != 1 || quote.is_none() || meta.poll.is_some() {
            return false;
        }
        self.lookup(&MessageRef { sent_at: card_at(r.sent_at), ..r.clone() }).is_some_and(|card| {
            let video = StoredMessage {
                sent_at: r.sent_at,
                body: body.into(),
                quote: quote.cloned(),
                sticker: sticker.cloned(),
                attachments: attachments.to_vec(),
                edited: false,
                deleted: false,
                view_once: meta.view_once,
                poll: None,
                previews: meta.previews.clone(),
                call: meta.call.clone(),
                special: meta.special.clone(),
                ..card.clone()
            };
            belongs(&video, &card)
        })
    }

    /// Where `r` shows: itself, or the message whose card it's in. A jump
    /// goes there.
    pub fn row_of(&self, r: &MessageRef) -> MessageRef {
        match self.lookup(r) {
            Some(m) if self.in_card(&r.group, &m) => MessageRef { sent_at: card_at(r.sent_at), ..r.clone() },
            _ => r.clone(),
        }
    }

    /// The message after `card` if it has no row: its card's video, or
    /// what's left of one.
    fn folded(&self, g: &GroupId, card: &StoredMessage) -> Option<StoredMessage> {
        let r = MessageRef { group: *g, author: card.author.clone(), sent_at: video_at(card.sent_at) };
        self.lookup(&r).filter(|v| v.was_in_card || belongs(v, card))
    }

    fn video_of(&self, g: &GroupId, card: &StoredMessage) -> Option<StoredMessage> {
        // Most messages have no card: no need to look.
        card.previews.first()?;
        self.folded(g, card).filter(|v| !v.deleted)
    }

    /// The video in a message's card, as a message of its own.
    pub(super) fn card_video(&self, g: &GroupId, msg: &StoredMessage, manifest: Option<&Manifest>) -> Option<Box<MessageView>> {
        let mut v = self.video_of(g, msg)?;
        v.attachments.iter_mut().for_each(|a| a.gif = loops(a));
        Some(Box::new(self.message_view(g, &v, manifest)))
    }

    /// Which message goes when `r` does: the video in its card.
    pub fn goes_with(&self, r: &MessageRef) -> Option<MessageRef> {
        let v = self.video_of(&r.group, &self.lookup(r)?)?;
        Some(MessageRef { sent_at: v.sent_at, ..r.clone() })
    }

    /// How many of a chat's messages in memory have no row, for a page of
    /// as many rows as were asked for.
    pub fn card_videos(&self, g: &GroupId) -> usize {
        self.messages.get(g).into_iter().flatten().filter(|m| self.in_card(g, m)).count()
    }

    /// [`Self::others_after`] without those in cards: what's unread.
    pub(super) fn unread_after(&self, g: &GroupId, after: u64) -> Vec<MessageRef> {
        let all = self.others_after(g, after);
        // In order of who and when, so a card is right before its video, or
        // was read. The rest aren't looked up: there may be thousands.
        let near = |i: usize, r: &MessageRef| r.sent_at == video_at(after) || i.checked_sub(1).is_some_and(|p| all[p].author == r.author && video_at(all[p].sent_at) == r.sent_at);
        let hidden: BTreeSet<usize> = all.iter().enumerate().filter(|(i, r)| near(*i, r) && self.lookup(r).is_some_and(|m| self.in_card(g, &m))).map(|(i, _)| i).collect();
        all.into_iter().enumerate().filter(|(i, _)| !hidden.contains(i)).map(|(_, r)| r).collect()
    }

    /// Which of the cards `r` has to do with (its own, and the one it may
    /// be in) have their video, before a change to it.
    pub(super) fn cards_near(&self, r: &MessageRef) -> [bool; 2] {
        self.cards_of(r).map(|c| self.lookup(&c).is_some_and(|m| self.folded(&c.group, &m).is_some()))
    }

    fn cards_of(&self, r: &MessageRef) -> [MessageRef; 2] {
        [r.clone(), MessageRef { sent_at: card_at(r.sent_at), ..r.clone() }]
    }

    /// `r` came or was changed. A video that's in its card now isn't unread
    /// any more, and one that isn't is again; and it disappears when its
    /// card's message does.
    pub(super) fn cards_changed(&mut self, r: &MessageRef, was: [bool; 2]) {
        for (card, was) in self.cards_of(r).into_iter().zip(was) {
            let Some(words) = self.lookup(&card) else { continue };
            let video = MessageRef { sent_at: video_at(card.sent_at), ..card.clone() };
            let folded = self.folded(&card.group, &words);
            if folded.is_some() != was {
                self.recount_video(&video, folded.is_some());
            }
            let timer = (words.expires_in, words.expire_start);
            if timer.0.is_some() && folded.is_some_and(|v| !v.deleted && (v.expires_in, v.expire_start) != timer) {
                self.change_message(&video, |m| (m.expires_in, m.expire_start) = timer);
            }
        }
    }

    fn recount_video(&mut self, video: &MessageRef, hidden: bool) {
        if video.author == self.me {
            return;
        }
        let Some(a) = self.activity.get_mut(&video.group).filter(|a| video.sent_at > a.read_up_to) else { return };
        a.unread = if hidden { a.unread.saturating_sub(1) } else { a.unread + 1 };
        a.mentions = a.mentions.min(a.unread);
        if self.store.is_some() {
            self.dirty_activity.insert(video.group);
        } else {
            self.state_dirty = true;
        }
    }

    /// The reactions of a message and of the video in its card: people on
    /// Signal's own apps react to either.
    pub(super) fn reactions_shown(&self, r: &MessageRef, msg: &StoredMessage) -> Option<Cow<'_, ReactionState>> {
        let own = self.reactions.get(r);
        let on_video = self.video_of(&r.group, msg).and_then(|v| self.reactions.get(&MessageRef { sent_at: v.sent_at, ..r.clone() }));
        match (own, on_video) {
            (Some(a), Some(b)) => Some(Cow::Owned(a.with(b))),
            (a, b) => a.or(b).map(Cow::Borrowed),
        }
    }

    /// Which message a reaction of ours shown on `r` is on, to take it back.
    pub(super) fn reacted_on(&self, r: &MessageRef, emoji: &ReactionEmoji) -> MessageRef {
        let ReactionEmoji::Unicode(emoji) = emoji else { return r.clone() };
        let mine = |r: &MessageRef| self.reactions.get(r).and_then(|st| st.signal_of(&self.me)) == Some(emoji);
        if mine(r) {
            return r.clone();
        }
        self.goes_with(r).filter(mine).unwrap_or_else(|| r.clone())
    }
}

#[cfg(test)]
mod tests;
