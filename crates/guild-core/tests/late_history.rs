//! A phone's history that arrives late: resumed, brought by linking again,
//! or read from a backup. This device has lived on since it was written, so
//! it adds what's missing and undoes nothing.

use guild_core::backend::{BackendEvent, MessageMeta, RequestAnswer, TransferStatus};
use guild_core::engine::{Engine, EngineSnapshot, Limits};
use guild_core::history::{HistoryItem, HistoryPin, HistoryReaction};
use guild_core::ids::*;
use guild_core::store::Store;
use std::sync::Arc;

fn aci(w: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
}

fn item(author: &Aci, sent_at: u64, body: &str) -> HistoryItem {
    HistoryItem { author: author.clone(), sent_at, body: body.into(), ..Default::default() }
}

fn says(author: &Aci, group: GroupId, sent_at: u64, body: &str, edit_of: Option<u64>) -> BackendEvent {
    BackendEvent::Message {
        group, author: author.clone(), sent_at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of,
        meta: MessageMeta::default(),
    }
}

fn engine() -> (Engine, Arc<Store>) {
    let store = Arc::new(Store::in_memory().unwrap());
    let mut e = Engine::new(aci(0));
    e.attach_store(store.clone(), Limits { window: 50, budget: 500 });
    (e, store)
}

fn flush(e: &mut Engine, store: &Store) {
    store.write(&e.take_outbox(), true).unwrap();
    e.trim();
}

/// The app was closed and opened again.
fn reopened(mut e: Engine, store: &Arc<Store>) -> Engine {
    flush(&mut e, store);
    let snap: EngineSnapshot = serde_json::from_slice(&serde_json::to_vec(&e.snapshot()).unwrap()).unwrap();
    e.detach_store();
    let mut back = Engine::new(aci(0));
    back.restore(snap);
    back.attach_store(store.clone(), Limits { window: 50, budget: 500 });
    back
}

fn bodies(e: &mut Engine, g: &GroupId) -> Vec<String> {
    e.prepare_view(g, 100, None);
    e.messages_view(g, 100, None).into_iter().map(|m| if m.deleted { "(deleted)".into() } else { m.body }).collect()
}

fn chat(e: &Engine, g: &GroupId) -> Option<guild_core::views::ChannelView> {
    e.channels_view(guild_core::HOME).categories.into_iter().flat_map(|k| k.channels).find(|c| c.group == g.to_base64())
}

fn unread(e: &Engine, g: &GroupId) -> u32 {
    chat(e, g).map_or(0, |c| c.unread)
}

fn history(e: &mut Engine, group: GroupId, items: Vec<HistoryItem>) {
    e.handle(BackendEvent::History { group, items });
}

/// Ada wrote after linking and we haven't read it. The phone's copy holds
/// that message too, unread there as well.
#[test]
fn what_the_phone_hadnt_read_stays_unread() {
    let (mut e, _s) = engine();
    let (me, ada) = (aci(0), aci(1));
    let dm = dm_group(&ada).unwrap();
    e.handle(says(&ada, dm, 500, "live", None));
    let mut again = item(&ada, 500, "live");
    again.unread = true;
    let mut missed = item(&ada, 450, "you there?");
    missed.unread = true;
    history(&mut e, dm, vec![item(&ada, 100, "hi"), item(&me, 200, "hey"), missed, again]);
    assert_eq!(bodies(&mut e, &dm), ["hi", "hey", "you there?", "live"]);
    assert_eq!(unread(&e, &dm), 2);
    let m = e.unread_marker(&dm).expect("a NEW line");
    assert_eq!((m.sent_at, m.count), (450, 2));
}

/// What it had read is read here, though the message was here already.
#[test]
fn what_the_phone_had_read_is_read() {
    let (mut e, _s) = engine();
    let ada = aci(1);
    let dm = dm_group(&ada).unwrap();
    e.handle(says(&ada, dm, 500, "one", None));
    e.handle(says(&ada, dm, 600, "two", None));
    assert_eq!(unread(&e, &dm), 2);
    history(&mut e, dm, vec![item(&ada, 500, "one")]);
    assert_eq!((unread(&e, &dm), bodies(&mut e, &dm)), (1, vec!["one".into(), "two".into()]));
}

/// Read on the phone after it wrote the history: that read came first, and
/// waits for its message.
#[test]
fn a_read_since_the_history_was_written_counts() {
    let (mut e, _s) = engine();
    let ada = aci(1);
    let dm = dm_group(&ada).unwrap();
    e.read_sync(&[(ada.clone(), 300)]);
    let mut m = item(&ada, 300, "hello?");
    m.unread = true;
    history(&mut e, dm, vec![m]);
    assert_eq!((unread(&e, &dm), bodies(&mut e, &dm)), (0, vec!["hello?".into()]));
}

/// Marked unread here since: an old copy doesn't read it.
#[test]
fn a_chat_marked_unread_stays_marked() {
    let (mut e, _s) = engine();
    let ada = aci(1);
    let dm = dm_group(&ada).unwrap();
    e.handle(says(&ada, dm, 500, "one", None));
    e.mark_read(&dm);
    assert!(e.mark_unread_from(&MessageRef { group: dm, author: ada.clone(), sent_at: 500 }));
    history(&mut e, dm, vec![item(&ada, 400, "zero"), item(&ada, 500, "one")]);
    assert_eq!(unread(&e, &dm), 1);
}

#[test]
fn an_older_acceptance_undoes_no_block() {
    let (mut e, _s) = engine();
    let bo = aci(2);
    let dm = dm_group(&bo).unwrap();
    e.handle(says(&bo, dm, 500, "hi", None));
    e.answer_request(&bo, RequestAnswer::Block);
    history(&mut e, dm, vec![item(&aci(0), 100, "hello Bo")]);
    e.handle(BackendEvent::AcceptedBefore { peer: bo.clone() });
    assert!(e.is_blocked(&bo), "blocked since");
}

/// Someone nobody answered here: the phone's answer holds.
#[test]
fn an_older_acceptance_still_accepts() {
    let (mut e, _s) = engine();
    let bo = aci(2);
    let dm = dm_group(&bo).unwrap();
    e.handle(says(&bo, dm, 500, "hi", None));
    assert!(e.is_request(&dm));
    e.handle(BackendEvent::AcceptedBefore { peer: bo });
    assert!(!e.is_request(&dm));
}

/// A chat deleted since stays deleted, over a restart too; what was
/// written after that shows.
#[test]
fn a_deleted_chat_stays_deleted() {
    for restart in [false, true] {
        let (mut e, s) = engine();
        let bo = aci(2);
        let dm = dm_group(&bo).unwrap();
        e.handle(says(&bo, dm, 500, "buy crypto", None));
        e.answer_request(&bo, RequestAnswer::Delete);
        if restart {
            e = reopened(e, &s);
        }
        history(&mut e, dm, vec![item(&bo, 400, "hello"), item(&bo, 500, "buy crypto")]);
        history(&mut e, dm, vec![]);
        e.handle(BackendEvent::AcceptedBefore { peer: bo.clone() });
        assert!(chat(&e, &dm).is_none(), "the chat came back (restart: {restart})");
        let later = now_ms() + 60_000;
        e.handle(says(&bo, dm, later, "still there?", None));
        assert_eq!(bodies(&mut e, &dm), ["still there?"]);
        assert!(e.is_request(&dm), "the answer was to delete it, not to accept");
    }
}

/// Deleted, edited and unpinned by their authors since the phone wrote its
/// copy, and the app closed in between.
#[test]
fn what_changed_since_holds_over_a_restart() {
    let (mut e, s) = engine();
    let ada = aci(1);
    let dm = dm_group(&ada).unwrap();
    e.handle(BackendEvent::HistoryTransfer { status: TransferStatus::Waiting { since: 0 } });
    e.handle(says(&ada, dm, 900, "live", None));
    e.handle(BackendEvent::Delete { group: dm, author: ada.clone(), target_sent_at: 100 });
    e.handle(says(&ada, dm, 910, "fixed", Some(200)));
    let pinned = MessageRef { group: dm, author: ada.clone(), sent_at: 300 };
    e.handle(BackendEvent::Pin { group: dm, author: ada.clone(), target: pinned, pinned: false, until: None });
    let mut e = reopened(e, &s);
    let pin = HistoryItem { pin: Some(HistoryPin { at: 310, until: None }), ..item(&ada, 300, "pinned") };
    history(&mut e, dm, vec![item(&ada, 100, "oops"), item(&ada, 200, "fxed"), pin]);
    assert_eq!(bodies(&mut e, &dm), ["(deleted)", "fixed", "pinned", "live"]);
    e.prepare_view(&dm, 100, None);
    assert!(e.messages_view(&dm, 100, None).iter().all(|m| !m.pinned));
}

/// Messages here already are kept as they are: once each, with their edits,
/// reactions and deletions, from memory and from disk.
#[test]
fn what_is_here_already_is_left_alone() {
    for restart in [false, true] {
        let (mut e, s) = engine();
        let (me, ada) = (aci(0), aci(1));
        let dm = dm_group(&ada).unwrap();
        for (at, body) in [(500, "frist"), (600, "gone"), (700, "last")] {
            e.handle(says(&ada, dm, at, body, None));
        }
        e.handle(says(&ada, dm, 710, "first", Some(500)));
        e.handle(BackendEvent::Delete { group: dm, author: ada.clone(), target_sent_at: 600 });
        let last = MessageRef { group: dm, author: ada.clone(), sent_at: 700 };
        e.handle(BackendEvent::Reaction { group: dm, target: last, author: me.clone(), emoji: "👍".into(), remove: false, at: 720 });
        if restart {
            e = reopened(e, &s);
        }
        let reacted = HistoryItem { reactions: vec![HistoryReaction { author: me.clone(), emoji: "👎".into(), at: 705 }], ..item(&ada, 700, "last") };
        let old = vec![item(&ada, 100, "old"), item(&ada, 500, "frist"), item(&ada, 600, "gone"), reacted];
        history(&mut e, dm, old.clone());
        history(&mut e, dm, old);
        flush(&mut e, &s);
        assert_eq!(bodies(&mut e, &dm), ["old", "first", "(deleted)", "last"]);
        let v = e.messages_view(&dm, 100, None);
        let r = &v.last().unwrap().reactions;
        assert!(r.len() == 1 && r[0].count == 1, "{r:?}");
    }
}
