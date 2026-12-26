//! Telling the apps' notifications that a chat was read, here or on
//! another of our devices, so what's read comes down and what's held never
//! goes up (see docs/design/notifications.md, Read somewhere else).
//!
//! It goes the messages' own way, as one of them (`Notification::read`):
//! in order with them, `notify_fold` knows which side of the read each is.
//!
//! What a read sync names isn't always a message we have as such:
//!
//! - It can come before the message it reads (one that had to be sent
//!   again, say, hours later if its sender was away). It's held, as
//!   Signal's apps hold it, and the message is read as it comes: not
//!   unread, and not notified of.
//! - For an edited message Signal's apps give the time of its latest edit
//!   (an iPhone names only the newest message it read, by that time alone),
//!   so an unread message's edits are remembered by theirs.
//!
//! Both are saved with the state: a phone's app seldom runs from the one
//! to the other.

use super::*;
use std::collections::VecDeque;

/// At most this many are held of each, the oldest let go first: some reads
/// are for messages we'll never have (from before this device was linked,
/// a control group's).
const HELD: usize = 500;
/// How long a notification may have been up, for [`Engine::read_chats`].
const STILL_UP: u64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReadSyncs {
    /// Those that came before their message: (author, sent_at).
    early: VecDeque<(Aci, u64)>,
    /// Each edit's time, and the message it's of.
    edits: VecDeque<(u64, MessageRef)>,
}

/// `x` at the end, the oldest gone if there are too many.
fn hold<T: PartialEq>(q: &mut VecDeque<T>, x: T) {
    if !q.contains(&x) {
        if q.len() >= HELD {
            q.pop_front();
        }
        q.push_back(x);
    }
}

impl ReadSyncs {
    pub(super) fn is_empty(&self) -> bool {
        self.early.is_empty() && self.edits.is_empty()
    }

    pub(super) fn take(&mut self, author: &Aci, sent_at: u64) -> bool {
        match self.early.iter().position(|(a, t)| *t == sent_at && a == author) {
            Some(i) => self.early.remove(i).is_some(),
            None => false,
        }
    }
}

impl Engine {
    /// This chat was read as far as its read marker says now.
    pub(super) fn tell_read(&mut self, group: &GroupId) {
        let a = self.activity.get(group).copied().unwrap_or_default();
        // To its end: whoever did saw the reactions to ours too.
        if a.unread == 0 {
            self.chat_reactions_seen(group);
        }
        // Read: nobody needs to name them any more.
        let edits = self.read_syncs.edits.len();
        self.read_syncs.edits.retain(|(_, r)| r.group != *group || r.sent_at > a.read_up_to);
        self.state_dirty |= self.read_syncs.edits.len() != edits;
        let note = Notification { group: group.to_base64(), read: Some(a.unread), read_up_to: a.read_up_to, ..Default::default() };
        match self.notes.last_mut() {
            Some(last) if last.read.is_some() && last.group == note.group => *last = note,
            _ => self.notes.push(note),
        }
    }

    /// Every chat with nothing unread, as if just read: for an app that
    /// may have missed one's reading (it has only now started, or fell
    /// behind) while its notification stays up. Only those with a message in
    /// the last [`STILL_UP`]; an older one's notification is hardly there.
    /// The same for reactions looked at since (engine/reaction_notes.rs).
    pub fn read_chats(&self) -> Vec<Notification> {
        let since = self.wall().saturating_sub(STILL_UP);
        let read = self.activity.iter().filter(|(g, a)| a.unread == 0 && a.last >= since && !self.looks_like_control(g));
        let read = read.map(|(g, a)| Notification { group: g.to_base64(), read: Some(0), read_up_to: a.read_up_to, ..Default::default() });
        read.chain(self.reactions_gone(since)).collect()
    }

    /// The message a read sync names by its author and time, or by its
    /// latest edit's. None if it hasn't come: the read waits for it.
    pub(super) fn read_named(&mut self, author: &Aci, time: u64) -> Option<MessageRef> {
        let edited = self.read_syncs.edits.iter().find(|(at, r)| *at == time && r.author == *author);
        let sent_at = edited.map_or(time, |(_, r)| r.sent_at);
        if let Some(group) = self.group_of(author, sent_at) {
            return Some(MessageRef { group, author: author.clone(), sent_at });
        }
        // Reads of our own are of reactions to them.
        if author != &self.me {
            hold(&mut self.read_syncs.early, (author.clone(), sent_at));
            self.state_dirty = true;
        }
        None
    }

    /// `r` was edited, at `at`: a read sync may name it so, or did already.
    pub(super) fn edit_arrived(&mut self, r: MessageRef, at: u64) -> Vec<Change> {
        let read = self.read_syncs.take(&r.author, at).then(|| (r.author.clone(), r.sent_at));
        // Not of one we've read (or our own).
        if r.author != self.me && self.activity.get(&r.group).is_none_or(|a| r.sent_at > a.read_up_to) {
            hold(&mut self.read_syncs.edits, (at, r));
            self.state_dirty = true;
        }
        read.map_or(vec![], |read| self.read_sync(&[read]))
    }

    /// A message arrived: whether another of our devices had read it
    /// first. Then it's read, with what came before it, and its timer runs.
    pub(super) fn read_arrived(&mut self, r: &MessageRef, msg: &mut StoredMessage) -> bool {
        if !self.read_syncs.take(&r.author, r.sent_at) {
            return false;
        }
        self.state_dirty = true;
        if msg.expires_in.is_some() && msg.expire_start.is_none() {
            msg.expire_start = Some(self.now());
        }
        self.read_to(&r.group, r.sent_at);
        self.tell_read(&r.group);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    const G: GroupId = GroupId([7; 32]);

    fn msg(author: &str, sent_at: u64) -> BackendEvent {
        BackendEvent::Message {
            group: G,
            author: aci(author),
            sent_at,
            body: "hi".into(),
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: Default::default(),
        }
    }

    fn sync(e: &mut Engine, reads: &[(&str, u64)]) {
        e.handle(BackendEvent::ReadSync { reads: reads.iter().map(|(a, t)| (aci(a), *t)).collect() });
    }

    /// Each note taken: a message's time, or how a read left the chat (its
    /// marker, how many unread).
    fn notes(e: &mut Engine) -> Vec<Result<u64, (u64, u32)>> {
        e.take_notifications().into_iter().map(|n| n.read.map_or(Ok(n.sent_at), |left| Err((n.read_up_to, left)))).collect()
    }

    #[test]
    fn every_way_a_chat_is_read_is_told_in_order() {
        let mut e = Engine::new(aci("me"));
        for t in [10, 20, 30] {
            e.handle(msg("ada", t));
        }
        // Elsewhere, in part; then a message; then here.
        sync(&mut e, &[("ada", 10), ("ada", 20)]);
        e.handle(msg("ada", 40));
        e.mark_read(&G);
        assert_eq!(notes(&mut e), [Ok(10), Ok(20), Ok(30), Err((20, 1)), Ok(40), Err((40, 0))]);
        // Nothing new to read: the open chat's reading says nothing.
        e.mark_read(&G);
        assert_eq!(notes(&mut e), []);
        // Acting in it, and a message of ours from another device.
        e.handle(msg("ada", 50));
        e.read_by_acting(&G, 50);
        e.handle(msg("ada", 60));
        e.handle(msg("me", 70));
        assert_eq!(notes(&mut e), [Ok(50), Err((50, 0)), Ok(60), Err((70, 0))]);
        // One that came late, sent before what was read: its own read
        // tells, though the marker stays.
        e.handle(msg("ada", 65));
        sync(&mut e, &[("ada", 65)]);
        assert_eq!(notes(&mut e), [Ok(65), Err((70, 0))]);
        // A read of something we don't have is nobody's yet.
        sync(&mut e, &[("ada", 999)]);
        assert_eq!(notes(&mut e), []);
    }

    #[test]
    fn a_read_that_comes_first_reads_its_message_as_it_comes() {
        let mut e = Engine::new(aci("me"));
        e.handle(msg("ada", 10));
        sync(&mut e, &[("bo", 20)]);
        assert_eq!(notes(&mut e), [Ok(10)]);
        // Someone else's under the same time isn't it.
        e.handle(msg("cy", 20));
        assert_eq!(notes(&mut e), [Ok(20)]);
        e.handle(msg("bo", 20));
        assert_eq!(notes(&mut e), [Err((20, 0))], "no notification, and what came before is read with it");
        let a = e.activity[&G];
        assert_eq!((a.unread, a.read_up_to), (0, 20));
        // Once: the next is as any other.
        e.handle(msg("bo", 30));
        assert_eq!(notes(&mut e), [Ok(30)]);
        assert_eq!(e.activity[&G].unread, 1);
    }

    /// An iPhone names the newest message it read by its latest edit.
    #[test]
    fn a_read_can_name_a_message_by_its_edit() {
        let edit = |of: u64, at: u64| match msg("ada", at) {
            BackendEvent::Message { group, author, sent_at, quote, sticker, attachments, meta, .. } => {
                BackendEvent::Message { group, author, sent_at, body: "hi!".into(), quote, sticker, attachments, edit_of: Some(of), meta }
            }
            _ => unreachable!(),
        };
        let mut e = Engine::new(aci("me"));
        for t in [10, 20, 30] {
            e.handle(msg("ada", t));
        }
        e.handle(edit(20, 25));
        sync(&mut e, &[("ada", 25)]);
        assert_eq!(notes(&mut e), [Ok(10), Ok(20), Ok(30), Err((20, 1))], "the message it's an edit of, not all until the edit");
        // And before the edit is here.
        sync(&mut e, &[("ada", 35)]);
        assert_eq!(notes(&mut e), []);
        e.handle(edit(30, 35));
        assert_eq!(notes(&mut e), [Err((30, 0))]);
        assert_eq!(e.activity[&G].unread, 0);
        // The read, then the edit, then the message itself.
        sync(&mut e, &[("ada", 45)]);
        e.handle(edit(40, 45));
        e.handle(msg("ada", 40));
        assert_eq!(notes(&mut e), [Err((40, 0))]);
    }

    #[test]
    fn what_waits_is_bounded_and_the_oldest_goes_first() {
        let mut e = Engine::new(aci("me"));
        for t in 1..=HELD as u64 + 5 {
            sync(&mut e, &[("ada", t), ("ada", t), ("me", t)]);
        }
        assert_eq!(e.read_syncs.early.len(), HELD);
        let held = &mut e.read_syncs;
        assert!(!held.take(&aci("ada"), 5) && held.take(&aci("ada"), 6) && !held.take(&aci("ada"), 6));
        assert!(!held.take(&aci("bo"), 7));
    }

    /// What an app asks for as it starts: only what's all read, and lately.
    #[test]
    fn chats_with_nothing_unread_are_told_of_when_asked() {
        let mut e = Engine::new(aci("me"));
        let now = now_ms();
        let of = |g: u8, sent_at: u64| match msg("ada", sent_at) {
            BackendEvent::Message { author, body, quote, sticker, attachments, edit_of, meta, .. } => {
                BackendEvent::Message { group: GroupId([g; 32]), author, sent_at, body, quote, sticker, attachments, edit_of, meta }
            }
            _ => unreachable!(),
        };
        for (g, at) in [(1, now), (2, now), (3, now - STILL_UP - 60_000)] {
            e.handle(of(g, at));
        }
        for g in [1, 3] {
            e.mark_read(&GroupId([g; 32]));
        }
        let told: Vec<_> = e.read_chats().into_iter().map(|n| (n.group, n.read, n.read_up_to)).collect();
        assert_eq!(told, [(GroupId([1; 32]).to_base64(), Some(0), now)]);
    }
}
