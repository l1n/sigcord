//! A disappearing message, once erased, stays erased (see DESIGN.md,
//! Scale and storage). Signal names a message by its author and
//! timestamp, and the same one can come again: a sender's Retry goes out
//! under the same timestamp (so whoever got it the first time drops the
//! copy), Signal delivers again what it wasn't told we got, and someone's
//! shared history or the phone's transfer may hold it. A copy of a
//! message we still have is dropped as a duplicate; a copy of one that
//! disappeared here had nothing to match, and came back, notified again,
//! its timer not started. So erasing one keeps its key: in `removed` until the save
//! that erases it from disk, then in the store; with no store, in
//! `erased`, saved with the state.

use super::*;

impl Engine {
    /// A disappearing message erased here: any copy of it is refused.
    pub(crate) fn is_erased(&self, r: &MessageRef) -> bool {
        self.removed.contains(r) || self.erased.contains(r) || self.store.as_ref().is_some_and(|s| s.erased(r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{GroupInfo, MessageMeta};
    use crate::history::HistoryItem;
    use crate::store::Store;

    fn aci(w: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
    }

    const G: GroupId = GroupId([7; 32]);
    const AT: u64 = 1_000;

    /// An engine in a group with Ada (1) and Bob (2), with or without a store.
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

    fn ada_says(body: &str, sent_at: u64) -> BackendEvent {
        BackendEvent::Message {
            group: G, author: aci(1), sent_at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of: None,
            meta: MessageMeta { expire_timer: Some(60), ..Default::default() },
        }
    }

    fn bodies(e: &mut Engine) -> Vec<String> {
        e.prepare_view(&G, 50, None);
        e.messages_view(&G, 50, None).into_iter().map(|m| m.body).collect()
    }

    /// Every way a copy can come: Signal again (or Ada's Retry), Bob's
    /// shared history (timer stripped), the phone's transfer. None of
    /// them notifies.
    fn copies_come(e: &mut Engine) {
        e.handle(ada_says("secret", AT));
        let copy = HistoryItem { author: aci(1), sent_at: AT, body: "secret".into(), ..Default::default() };
        e.history_arrived(G, &aci(2), vec![copy.clone()]);
        e.transferred(G, vec![HistoryItem { expires_in: Some(60), ..copy }]);
        assert!(e.take_notifications().iter().all(|n| n.read.is_some()), "no notification shows it again");
    }

    /// Ada's disappearing message, read and run out.
    fn read_and_expired(e: &mut Engine) {
        e.handle(ada_says("secret", AT));
        assert_eq!(e.take_notifications().len(), 1, "the first time, it notifies");
        e.mark_read(&G);
        assert_eq!(bodies(e), ["secret"]);
        e.expire(u64::MAX / 2);
        assert!(bodies(e).is_empty());
    }

    #[test]
    fn without_a_store_copies_stay_gone_across_a_restart() {
        let mut e = engine(None);
        read_and_expired(&mut e);
        copies_come(&mut e);
        assert!(bodies(&mut e).is_empty());
        assert_eq!(e.activity[&G].unread, 0, "not unread again either");

        let snap: EngineSnapshot = serde_json::from_slice(&serde_json::to_vec(&e.snapshot()).unwrap()).unwrap();
        let mut back = engine(None);
        back.restore(snap);
        copies_come(&mut back);
        assert!(bodies(&mut back).is_empty());
        // Another of Ada's is still welcome.
        back.handle(ada_says("hello", AT + 1));
        assert_eq!(bodies(&mut back), ["hello"]);
    }

    #[test]
    fn with_a_store_copies_stay_gone_before_and_after_the_save_and_a_restart() {
        let store = Arc::new(Store::in_memory().unwrap());
        let mut e = engine(Some(&store));
        read_and_expired(&mut e);
        // Before the save lands: the erasure is still on its way.
        let saving = e.outbox();
        copies_come(&mut e);
        store.write(&saving, false).unwrap();
        e.written(&saving);
        let rest = e.take_outbox();
        store.write(&rest, false).unwrap();
        assert!(bodies(&mut e).is_empty());
        assert!(store.erased(&MessageRef { group: G, author: aci(1), sent_at: AT }), "the store keeps its key");
        // After it: the store's key.
        copies_come(&mut e);
        assert!(bodies(&mut e).is_empty());

        let snap = e.snapshot();
        assert!(snap.erased.is_empty(), "the store has them");
        e.detach_store();
        let mut back = Engine::new(aci(0));
        back.restore(snap);
        back.attach_store(store.clone(), Limits { window: 3, budget: 5 });
        copies_come(&mut back);
        assert!(bodies(&mut back).is_empty());
        assert_eq!(back.activity[&G].unread, 0);
    }

    /// A state file's erasures move into a store that opens later, as its
    /// messages do.
    #[test]
    fn erasures_move_into_a_store_with_the_messages() {
        let mut e = engine(None);
        read_and_expired(&mut e);
        let snap = e.snapshot();
        let store = Arc::new(Store::in_memory().unwrap());
        let mut back = Engine::new(aci(0));
        back.restore(snap);
        back.attach_store(store.clone(), Limits { window: 3, budget: 5 });
        let ops = back.take_outbox();
        store.write(&ops, false).unwrap();
        assert!(store.erased(&MessageRef { group: G, author: aci(1), sent_at: AT }));
        copies_come(&mut back);
        assert!(bodies(&mut back).is_empty());
    }
}
