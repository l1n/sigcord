//! Data and storage's settings, kept with the state
//! (`crate::data_settings`), and the chat limits done: messages past them
//! are erased as disappearing ones are, here and in the store, and a copy
//! that comes again stays gone (docs/design/storage-and-downloads.md, Chat
//! limits).

use super::*;
use crate::auto_download::{Connection, Kind};
use crate::data_settings::DataSettings;
use crate::keep_messages::Limits as ChatLimits;
use crate::photo_quality::Quality;

impl Engine {
    pub fn data_settings(&self) -> &DataSettings {
        &self.data
    }

    fn set_data(&mut self, next: DataSettings) -> bool {
        let changed = next != self.data;
        if changed {
            self.data = next;
            self.state_dirty = true;
        }
        changed
    }

    /// Whether it changed anything.
    pub fn set_auto_download(&mut self, c: Connection, kind: Kind, on: bool) -> bool {
        let mut next = self.data.clone();
        next.auto_download.set(c, kind, on);
        self.set_data(next)
    }

    pub fn set_photo_quality(&mut self, photos: Quality) {
        self.set_data(DataSettings { photos, ..self.data.clone() });
    }

    pub fn set_fetch_new(&mut self, fetch_new: bool) -> bool {
        let changed = self.set_data(DataSettings { fetch_new, ..self.data.clone() });
        if changed {
            self.forget_fetched();
        }
        changed
    }

    pub fn set_share_files(&mut self, share_files: bool) -> bool {
        self.set_data(DataSettings { share_files, ..self.data.clone() })
    }

    pub fn set_chat_limits(&mut self, limits: ChatLimits) {
        self.set_data(DataSettings { limits, ..self.data.clone() });
    }

    /// The thread a message is in, if it's in one.
    pub fn thread_with(&self, r: &MessageRef) -> Option<String> {
        let roots = self.thread_roots(self.server_of_group(&r.group)?, &r.group);
        if roots.is_empty() {
            return None;
        }
        self.thread_of(&r.group, &roots, &self.lookup(r)?, &mut HashMap::new())
    }

    /// What finding the messages past the chat limits takes, if there are
    /// limits: [`PastLimits::find`] reads the key of every message in the
    /// store, which on a big one is no thing to do with the engine locked.
    pub fn past_limits(&self) -> Option<PastLimits> {
        let limits = self.data.limits;
        if !limits.any() {
            return None;
        }
        let before = limits.keep.ms().map(|ms| now_ms().saturating_sub(ms));
        let most = limits.length.map(|n| n as usize);
        let held = match &self.store {
            Some(_) => BTreeSet::new(),
            None => self
                .messages
                .iter()
                .flat_map(|(g, list)| {
                    let cut = most.map_or(0, |n| list.len().saturating_sub(n));
                    list.iter().enumerate().filter(move |(i, m)| *i < cut || before.is_some_and(|b| m.sent_at < b)).map(|(_, m)| MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at })
                })
                .collect(),
        };
        Some(PastLimits { limits, before, most, store: self.store.clone(), held })
    }

    /// Erase what was found past `limits`, from memory and (at the next
    /// flush) the disk, unless they've changed since: then it's looked for
    /// again. What isn't in the store yet waits for the next look, soon
    /// after it is.
    pub fn erase_past(&mut self, limits: ChatLimits, mut gone: BTreeSet<MessageRef>) -> Vec<Change> {
        if limits != self.data.limits {
            return vec![];
        }
        // A server's own messages hold it together; those on their way out
        // of the store already are.
        gone.retain(|r| !self.is_control_group(&r.group) && !self.removed.contains(r));
        if gone.is_empty() {
            return vec![];
        }
        let groups: BTreeSet<GroupId> = gone.iter().map(|r| r.group).collect();
        for g in &groups {
            let went = |m: &StoredMessage| gone.contains(&MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at });
            if let Some(list) = self.messages.get_mut(g) {
                list.retain(|m| !went(m));
            }
            if let Some(list) = self.pending.get_mut(g) {
                list.retain(|m| !went(m));
            }
        }
        let ch = self.erased_now(gone);
        // Some hadn't been read.
        for g in &groups {
            let Some(a) = self.activity.get(g).copied().filter(|a| a.unread > 0) else { continue };
            let unread = self.unread_after(g, a.read_up_to);
            let mentions = self.mentions_among(g, &unread);
            if let Some(a) = self.activity.get_mut(g) {
                (a.unread, a.mentions) = (unread.len() as u32, mentions);
            }
            if self.store.is_some() {
                self.dirty_activity.insert(*g);
            } else {
                self.state_dirty = true;
            }
        }
        ch
    }
}

/// Where the messages past the chat limits are found
/// ([`Engine::past_limits`]).
pub struct PastLimits {
    pub limits: ChatLimits,
    before: Option<u64>,
    most: Option<usize>,
    store: Option<Arc<dyn MessageSource>>,
    /// With no store: found already, there are few.
    held: BTreeSet<MessageRef>,
}

impl PastLimits {
    pub fn find(&self) -> BTreeSet<MessageRef> {
        match &self.store {
            Some(s) => s.over_limits(self.before, self.most),
            None => self.held.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{GroupInfo, MessageMeta};
    use crate::keep_messages::Keep;
    use crate::store::Store;

    const G: GroupId = GroupId([7; 32]);
    const DAY: u64 = 86_400_000;

    fn aci(w: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
    }

    fn engine(store: Option<&Arc<Store>>) -> Engine {
        let mut e = Engine::new(aci(0));
        if let Some(s) = store {
            e.attach_store(s.clone(), Limits { window: 3, budget: 5 });
        }
        e.handle(BackendEvent::GroupUpdated {
            info: GroupInfo {
                group: GroupRef { id: G, master_key: None },
                title: "g".into(),
                description: String::new(),
                members: (0..3).map(aci).collect(),
                admins: Default::default(),
                announcement_only: false,
                pending: Default::default(),
                requesting: Default::default(),
                invite_link: None,
                disappearing_timer: None,
                access: Default::default(),
                avatar: String::new(),
                ended: false,
            },
        });
        e
    }

    fn says(sent_at: u64) -> BackendEvent {
        BackendEvent::Message { group: G, author: aci(1), sent_at, body: format!("m{sent_at}"), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta::default() }
    }

    fn trim(e: &mut Engine) -> Vec<Change> {
        let Some(p) = e.past_limits() else { return vec![] };
        let gone = p.find();
        e.erase_past(p.limits, gone)
    }

    fn flush(e: &mut Engine, s: &Store) {
        s.write(&e.take_outbox(), true).unwrap();
    }

    fn times(e: &mut Engine) -> Vec<u64> {
        e.prepare_view(&G, 50, None);
        e.messages_view(&G, 50, None).into_iter().map(|m| m.sent_at).collect()
    }

    #[test]
    fn off_until_chosen_and_kept() {
        let mut e = engine(None);
        e.handle(says(1));
        assert!(trim(&mut e).is_empty());
        e.set_chat_limits(ChatLimits { keep: Keep::Month, length: Some(100) });
        e.set_photo_quality(Quality::High);
        assert!(e.set_auto_download(Connection::Mobile, Kind::Videos, true));
        assert!(!e.set_auto_download(Connection::Mobile, Kind::Videos, true), "nothing new");
        let mut back = Engine::new(aci(0));
        back.restore(serde_json::from_value(serde_json::to_value(e.snapshot()).unwrap()).unwrap());
        assert_eq!(back.data_settings(), e.data_settings());
    }

    /// Set back to forever while the store was being looked through: what
    /// was found stays.
    #[test]
    fn limits_loosened_meanwhile_delete_nothing() {
        for stored in [false, true] {
            let store = Arc::new(Store::in_memory().unwrap());
            let mut e = engine(stored.then_some(&store));
            let now = now_ms();
            for days in [400, 0] {
                e.handle(says(now - days * DAY));
            }
            flush(&mut e, &store);
            e.set_chat_limits(ChatLimits { keep: Keep::Month, length: None });
            let p = e.past_limits().unwrap();
            let gone = p.find();
            assert_eq!(gone.len(), 1);
            e.set_chat_limits(ChatLimits::default());
            assert!(e.erase_past(p.limits, gone).is_empty());
            flush(&mut e, &store);
            assert_eq!(times(&mut e).len(), 2, "stored: {stored}");
        }
    }

    /// The oldest go, wherever they are, their count of unread with them;
    /// a copy that comes again stays gone.
    #[test]
    fn a_chat_is_cut_to_its_length() {
        for stored in [false, true] {
            let store = Arc::new(Store::in_memory().unwrap());
            let mut e = engine(stored.then_some(&store));
            let now = now_ms();
            for i in 0..8 {
                e.handle(says(now - 1000 + i));
            }
            flush(&mut e, &store);
            assert_eq!(e.activity[&G].unread, 8);
            e.set_chat_limits(ChatLimits { length: Some(5), ..Default::default() });
            assert_eq!(trim(&mut e), [Change::Messages { group: G }], "stored: {stored}");
            flush(&mut e, &store);
            assert_eq!(times(&mut e), (3..8).map(|i| now - 1000 + i).collect::<Vec<_>>());
            assert_eq!(e.activity[&G].unread, 5);
            assert!(trim(&mut e).is_empty(), "done");
            e.handle(says(now - 1000));
            flush(&mut e, &store);
            assert_eq!(times(&mut e).len(), 5);
        }
    }

    #[test]
    fn old_ones_go_by_age() {
        for stored in [false, true] {
            let store = Arc::new(Store::in_memory().unwrap());
            let mut e = engine(stored.then_some(&store));
            let now = now_ms();
            for days in [400, 200, 31, 29, 0] {
                e.handle(says(now - days * DAY));
            }
            flush(&mut e, &store);
            for (keep, left) in [(Keep::Year, 4), (Keep::SixMonths, 3), (Keep::Month, 2)] {
                e.set_chat_limits(ChatLimits { keep, length: None });
                assert!(!trim(&mut e).is_empty());
                flush(&mut e, &store);
                assert_eq!(times(&mut e).len(), left, "stored: {stored}, {keep:?}");
            }
        }
    }
}
