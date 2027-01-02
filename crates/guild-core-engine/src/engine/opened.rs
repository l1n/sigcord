//! A 1:1 chat with somebody we haven't accepted: a message request once
//! there's something in it to answer, and ours to write in until then, as
//! in Signal's apps (docs/design/message-requests.md).

use super::*;

impl Engine {
    /// Whether the chat asks what to do about its person's request. Signal's
    /// apps don't ask in one we opened ourselves where nobody has written
    /// yet: we can write at once, and that accepts them. What we'd give away
    /// by calls, typing, receipts or the friend map goes by `is_request`.
    pub(super) fn asks_request(&self, g: &GroupId) -> bool {
        self.is_request(g) && self.last_activity(g) > 0
    }

    /// We're writing in `g`, which accepts who it's with. At once, not when
    /// the message has gone: one that fails for good accepts them too. Not
    /// somebody we blocked: that's undone by Unblock alone.
    pub fn accept_by_writing(&mut self, g: &GroupId) -> Vec<Change> {
        let Some(peer) = dm_peer(g).filter(|p| *p != self.me && !self.blocked.contains(p)) else { return vec![] };
        if !self.accepted.insert(peer) {
            return vec![];
        }
        self.state_dirty = true;
        vec![Change::Channels { server: HOME.into() }]
    }

    /// Whether `g` is the 1:1 chat with somebody we blocked.
    pub(super) fn with_blocked(&self, g: &GroupId) -> bool {
        dm_peer(g).is_some_and(|p| self.blocked.contains(&p))
    }

    /// Whether `author`'s message, not in `g` yet, makes a chat we have open
    /// a request: the first in it, from somebody we haven't accepted.
    pub(super) fn becomes_request(&self, g: &GroupId, author: &Aci) -> bool {
        *author != self.me && self.is_request(g) && !self.asks_request(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aci(n: u8) -> Aci {
        Aci(uuid::Uuid::from_bytes([n; 16]).to_string())
    }

    fn said(group: GroupId, author: &Aci, sent_at: u64) -> BackendEvent {
        BackendEvent::Message { group, author: author.clone(), sent_at, body: "hello".into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta::default() }
    }

    /// Opened by us it's ours to write in; their first message makes it a
    /// request, and the apps are told to look again; ours accepts them.
    #[test]
    fn an_empty_chat_asks_nothing() {
        let (me, cy) = (aci(1), aci(3));
        let chat = dm_group(&cy).unwrap();
        let home = Change::Channels { server: HOME.into() };
        let asks = |e: &Engine| e.channels_view(HOME).categories.iter().flat_map(|c| &c.channels).any(|c| c.request);

        let mut e = Engine::new(me.clone());
        assert!(e.ensure_dm(&chat));
        assert!(e.is_request(&chat) && !asks(&e));
        let (changes, _) = e.handle(said(chat, &cy, 10));
        assert!(changes.contains(&home) && asks(&e));

        let mut e = Engine::new(me.clone());
        e.ensure_dm(&chat);
        e.handle(said(chat, &me, 10));
        e.handle(said(chat, &cy, 11));
        assert!(!e.is_request(&chat) && !asks(&e));
    }
}
