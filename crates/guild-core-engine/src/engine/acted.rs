//! Acting in a chat reads it, as Signal and Discord do: sending a message
//! (a reply, a file, a sticker, a GIF, a voice note, a poll), reacting,
//! voting or editing marks everything the chat held at that moment read.
//! So does a message of ours from another device (Signal's sent
//! transcript), as Signal's apps do.
//!
//! "Held at that moment" is the newest message's time when we acted, not
//! our message's own time: a message that came in while a file uploaded
//! stays unread, and one from a clock running ahead that was already here
//! is read. Opening a chat still reads all of it (`Engine::mark_read`).
//!
//! Our own actions tell our other devices and the senders, through the
//! same `Backend::mark_read` as opening a chat (`Client::acted`). A
//! message from another device doesn't: that device read the chat itself.
//! Messages our app sends by itself (a followed post passed on, an
//! AutoMod alert, an app's answer we post) aren't acting: only the
//! client's user actions call `acted`. From another device we can tell a
//! passed-on post or a webhook's by its header, so those don't read
//! either; a call line isn't a message we wrote.

use super::*;

/// Our own actions, per chat (in memory only).
#[derive(Default)]
pub(super) struct Acting {
    /// When we last acted in each chat (the engine's clock): the apps put
    /// a visit's NEW line and bar away once this moves past the
    /// [`super::unread::UnreadMarker::acted`] they took.
    stamps: HashMap<GroupId, u64>,
    /// Recording a send of this device's (`record_sent_with`): it's not a
    /// message from another device.
    pub recording: bool,
}

impl Engine {
    /// The chat's newest message's time: where its read position goes if
    /// we act in it now.
    pub fn newest_at(&self, group: &GroupId) -> u64 {
        self.activity.get(group).map(|a| a.last).unwrap_or(0)
    }

    /// Our newest message held here, wherever it shows: in the chat, in a
    /// thread or as a card's video. A new one's time is after it. Once the
    /// chat's newest page is prepared.
    pub fn newest_of_ours(&self, group: &GroupId) -> u64 {
        self.messages.get(group).into_iter().flatten().filter(|m| m.author == self.me).map(|m| m.sent_at).max().unwrap_or(0)
    }

    /// When we last acted in this chat, here or on another device (the
    /// engine's clock; 0 if not since starting).
    pub fn acted_in(&self, group: &GroupId) -> u64 {
        self.acting.stamps.get(group).copied().unwrap_or(0)
    }

    /// We acted in this chat when its newest message was `up_to` (see
    /// [`Engine::newest_at`]): that and everything before it is read, and
    /// Signal's "marked unread" stops showing, as opening the chat does.
    /// Returns the messages from others newly read, to tell our other
    /// devices and the senders.
    pub fn read_by_acting(&mut self, group: &GroupId, up_to: u64) -> Vec<MessageRef> {
        if self.chats.read_here(group) {
            self.state_dirty = true;
        }
        self.read_through(group, up_to)
    }

    /// A message of ours that reached us from another device: the chat is
    /// read up to it there, so here too.
    pub(super) fn sent_elsewhere(&mut self, group: GroupId, msg: &StoredMessage) {
        if !self.written_elsewhere(&group, msg) {
            return;
        }
        self.device_used();
        // What the chat held when it came, which includes it.
        let up_to = self.newest_at(&group).max(msg.sent_at);
        self.read_through(&group, up_to);
    }

    /// Written by us on another device, not passed on by our app there.
    pub(super) fn written_elsewhere(&self, group: &GroupId, msg: &StoredMessage) -> bool {
        if msg.author != self.me || self.acting.recording || msg.call.is_some() {
            return false;
        }
        !self.server_of_group(group).is_some_and(|m| self.crosspost_of(m, group, msg).is_some() || self.webhook_of(m, group, msg).is_some())
    }

    fn read_through(&mut self, group: &GroupId, up_to: u64) -> Vec<MessageRef> {
        let now = self.now();
        self.acting.stamps.insert(*group, now);
        // Acting reads a chat marked unread here too (engine/mark_unread.rs).
        let told = self.end_mark(group);
        let seen = self.chat_reactions_seen(group);
        let a = self.activity.get(group).copied().unwrap_or_default();
        if up_to <= a.read_up_to {
            self.tell_read(group);
            return seen;
        }
        let mut newly = self.others_after(group, a.read_up_to);
        newly.retain(|r| r.sent_at <= up_to);
        let rest = self.unread_after(group, up_to);
        newly.retain(|r| r.sent_at > told);
        newly.extend(seen);
        self.start_timers(group, up_to);
        let mentions = self.mentions_among(group, &rest);
        let a = self.activity.entry(*group).or_default();
        a.read_up_to = up_to;
        a.unread = rest.len() as u32;
        a.mentions = mentions;
        if self.store.is_some() {
            self.dirty_activity.insert(*group);
        } else {
            self.state_dirty = true;
        }
        self.tell_read(group);
        newly
    }

    /// How many of these unread messages count as mentions, by the rule
    /// they were counted by as they came (`Engine::mention_in`). Only the
    /// newest [`inbox::PER_CHAT`], as the inbox looks.
    pub(super) fn mentions_among(&self, group: &GroupId, unread: &[MessageRef]) -> u32 {
        let newest = unread.iter().rev().take(inbox::PER_CHAT);
        let msgs = newest.filter_map(|r| self.lookup(r)).filter(|m| !m.deleted);
        msgs.filter(|m| self.mention_in(group, &m.author, m.sent_at, &m.body, &m.ranges, m.quote.as_ref()).is_some()).count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    fn msg(g: GroupId, author: &str, sent_at: u64, body: &str) -> BackendEvent {
        BackendEvent::Message {
            group: g,
            author: aci(author),
            sent_at,
            body: body.into(),
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: Default::default(),
        }
    }

    fn unread(e: &Engine, g: &GroupId) -> (u32, u32) {
        let a = e.activity.get(g).copied().unwrap_or_default();
        (a.unread, a.mentions)
    }

    #[test]
    fn acting_reads_what_the_chat_held_and_no_further() {
        let mut e = Engine::new(aci("me"));
        let g = GroupId([7; 32]);
        e.handle(msg(g, "ada", 10, "one"));
        e.handle(msg(g, "ada", 20, "two"));
        let seen = e.newest_at(&g);
        // Came in after we acted (while a file uploaded, say).
        e.handle(msg(g, "bo", 30, "three"));
        assert_eq!(unread(&e, &g), (3, 0));
        let newly = e.read_by_acting(&g, seen);
        assert_eq!(newly.iter().map(|r| r.sent_at).collect::<Vec<_>>(), vec![10, 20]);
        assert_eq!(unread(&e, &g), (1, 0), "the later one stays unread");
        assert!(e.acted_in(&g) > 0);
        // Acting again at the same point reads nothing new.
        assert!(e.read_by_acting(&g, seen).is_empty());
        // Opening the chat still reads the rest.
        assert_eq!(e.mark_read(&g).len(), 1);
    }

    #[test]
    fn mentions_left_are_counted_again() {
        let mut e = Engine::new(aci("me"));
        let g = GroupId([8; 32]);
        let at_me = |sent_at| BackendEvent::Message {
            group: g,
            author: aci("ada"),
            sent_at,
            body: "\u{fffc} look".into(),
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: MessageMeta { ranges: vec![rich::BodyRange { start: 0, length: 1, kind: rich::RangeKind::Mention { aci: aci("me") } }], ..Default::default() },
        };
        e.handle(at_me(10));
        let seen = e.newest_at(&g);
        e.handle(msg(g, "ada", 20, "plain"));
        assert_eq!(unread(&e, &g), (2, 1));
        e.read_by_acting(&g, seen);
        assert_eq!(unread(&e, &g), (1, 0), "the mention was read; the plain one after it wasn't");
        e.handle(at_me(30));
        assert_eq!(unread(&e, &g), (2, 1));
    }

    #[test]
    fn a_message_of_ours_from_another_device_reads_the_chat_up_to_it() {
        let mut e = Engine::new(aci("me"));
        let g = GroupId([9; 32]);
        e.handle(msg(g, "ada", 10, "one"));
        e.handle(msg(g, "me", 20, "mine, from the phone"));
        assert_eq!(unread(&e, &g), (0, 0));
        assert!(e.acted_in(&g) > 0);
        e.handle(msg(g, "ada", 30, "after"));
        assert_eq!(unread(&e, &g), (1, 0));
        // Our own send here is recorded, not taken for another device's:
        // reading for it is `read_by_acting`'s, which tells the others.
        let before = e.acted_in(&g);
        e.record_sent(g, 40, &OutgoingMessage { body: "sent here".into(), ..Default::default() });
        assert_eq!(unread(&e, &g), (1, 0));
        assert_eq!(e.acted_in(&g), before);
    }
}
