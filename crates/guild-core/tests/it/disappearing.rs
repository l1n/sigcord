//! Disappearing and view-once messages: what Signal promised the sender
//! must hold here too. A disappearing message's timer starts when we send
//! it or first see it; when it runs out the message, its reactions and its
//! cached attachments are gone from memory and disk. View-once media keeps
//! only its pointer, until it's opened once or 30 days pass.

use guild_core::backend::{Attachment, BackendEvent, GroupInfo, MessageMeta};
use guild_core::engine::view_once::{OnceRefusal, MAX_LIFESPAN_MS};
use guild_core::engine::{Engine, Limits};
use guild_core::views::{OnceState, OnceView};
use guild_core::ids::*;
use guild_core::store::{MessageSource, Store};
use std::sync::Arc;

fn gid(g: u8) -> GroupId {
    GroupId([g + 1; 32])
}

fn aci(w: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
}

fn me() -> Aci {
    aci(0)
}

fn engine(store: Option<Arc<Store>>, limits: Limits) -> Engine {
    let mut e = Engine::new(me());
    if let Some(s) = store {
        e.attach_store(s, limits);
    }
    let info = GroupInfo {
        group: GroupRef { id: gid(0), master_key: None },
        title: "g".into(),
        description: String::new(),
        members: [me(), aci(1)].into(),
        admins: Default::default(),
        announcement_only: false,
        pending: Default::default(),
        requesting: Default::default(),
        invite_link: None,
        disappearing_timer: Some(60),
        access: Default::default(),
        avatar: String::new(),
        ended: false,
    };
    e.handle(BackendEvent::GroupUpdated { info });
    e
}

fn msg(author: Aci, sent_at: u64, timer: Option<u32>, view_once: bool) -> BackendEvent {
    BackendEvent::Message {
        group: gid(0),
        author,
        sent_at,
        body: format!("m{sent_at}"),
        quote: None,
        sticker: None,
        attachments: vec![Attachment {
            id: format!("att{sent_at}"),
            content_type: "image/png".into(),
            file_name: None,
            size: 3,
            ..Default::default()
        }],
        edit_of: None,
        meta: MessageMeta { expire_timer: timer, view_once, ..Default::default() },
    }
}

fn flush(e: &mut Engine, store: &Store) {
    store.write(&e.take_outbox(), true).unwrap();
    e.trim();
}

fn shown(e: &mut Engine) -> Vec<u64> {
    e.prepare_view(&gid(0), 100, None);
    e.messages_view(&gid(0), 100, None).into_iter().map(|m| m.sent_at).collect()
}

fn r(author: Aci, sent_at: u64) -> MessageRef {
    MessageRef { group: gid(0), author, sent_at }
}

const MIN: u64 = 60_000;

#[test]
fn unseen_messages_wait_seen_ones_expire() {
    let mut e = engine(None, Limits::default());
    e.handle(msg(aci(1), 1000, Some(60), false));
    e.handle(msg(aci(1), 2000, None, false));
    // Not seen yet: however late it gets, it stays (Signal starts the
    // timer on reading).
    e.expire(now_ms() + 365 * 24 * 3600 * 1000);
    assert_eq!(shown(&mut e), vec![1000, 2000]);
    let view = e.messages_view(&gid(0), 10, None);
    assert_eq!(view[0].expires_in, Some(60));
    assert_eq!(view[0].expires_at, None);

    e.mark_read(&gid(0));
    let at = e.messages_view(&gid(0), 10, None)[0].expires_at.expect("timer started on reading");
    // The engine's clock steps 1 ms per event to keep order, so it may run a
    // little ahead of the wall clock.
    assert!(at >= now_ms() + MIN - 5_000 && at <= now_ms() + MIN + 1_000);
    e.expire(at - 1);
    assert_eq!(shown(&mut e), vec![1000, 2000], "not yet");
    let changed = e.expire(at);
    assert!(!changed.is_empty());
    assert_eq!(shown(&mut e), vec![2000], "gone on time; the one without a timer stays");
}

#[test]
fn our_own_messages_start_when_sent() {
    let mut e = engine(None, Limits::default());
    let sent = now_ms();
    e.handle(msg(me(), sent, Some(60), false));
    assert_eq!(e.messages_view(&gid(0), 10, None)[0].expires_at, Some(sent + MIN));
    e.expire(sent + MIN);
    assert!(shown(&mut e).is_empty());
}

#[test]
fn a_timer_of_zero_is_no_timer() {
    let mut e = engine(None, Limits::default());
    e.handle(msg(aci(1), 1000, Some(0), false));
    e.mark_read(&gid(0));
    e.expire(u64::MAX);
    assert_eq!(shown(&mut e), vec![1000]);
}

#[test]
fn view_once_keeps_only_its_pointer_until_opened_once() {
    let mut e = engine(None, Limits::default());
    e.handle(msg(aci(1), 1000, None, true));
    let v = &e.messages_view(&gid(0), 10, None)[0];
    assert!(v.view_once && v.attachments.is_empty() && v.body.is_empty(), "nothing of it shows: {v:?}");
    assert_eq!(v.once, Some(OnceView::new(false, OnceState::Unopened)));
    let one = r(aci(1), 1000);
    assert_eq!(e.once_begin(&one).unwrap().media.unwrap().id, "att1000", "its pointer is kept to open");
    assert_eq!(e.once_begin(&one), Err(OnceRefusal::Opening), "a second tap waits");
    e.once_not_opened(&one);
    e.once_begin(&one).expect("a failed download can be tried again");
    assert!(!e.once_opened(&one).is_empty());
    assert_eq!(e.messages_view(&gid(0), 10, None)[0].once, Some(OnceView::new(false, OnceState::Viewed)));
    assert_eq!(e.once_begin(&one), Err(OnceRefusal::Viewed));
    // Edits can't give it text.
    e.handle(BackendEvent::Message {
        group: gid(0),
        author: aci(1),
        sent_at: 1001,
        body: "caption after all".into(),
        quote: None,
        sticker: None,
        attachments: vec![],
        edit_of: Some(1000),
        meta: Default::default(),
    });
    assert!(e.messages_view(&gid(0), 10, None)[0].body.is_empty());
}

#[test]
fn our_view_once_is_never_openable() {
    let mut e = engine(None, Limits::default());
    e.handle(msg(me(), 1000, None, true));
    assert_eq!(e.messages_view(&gid(0), 10, None)[0].once, Some(OnceView::new(false, OnceState::Sent)));
    assert_eq!(e.once_begin(&r(me(), 1000)), Err(OnceRefusal::Ours));
}

#[test]
fn a_view_once_sync_before_its_message_leaves_it_viewed() {
    let mut e = engine(None, Limits::default());
    e.handle(BackendEvent::ViewOnceOpened { author: aci(1), sent_at: 1000 });
    e.handle(msg(aci(1), 1000, None, true));
    assert_eq!(e.messages_view(&gid(0), 10, None)[0].once.as_ref().map(|o| o.state), Some(OnceState::Viewed));
    assert_eq!(e.once_begin(&r(aci(1), 1000)), Err(OnceRefusal::Viewed));
}

#[test]
fn unopened_view_once_on_disk_goes_after_30_days() {
    let store = Arc::new(Store::in_memory().unwrap());
    let limits = Limits { window: 1, budget: 2 };
    let mut e = engine(Some(store.clone()), limits);
    e.handle(msg(aci(1), 1000, None, true));
    e.handle(msg(aci(1), 2000, None, false));
    e.handle(msg(aci(1), 3000, None, false));
    flush(&mut e, &store);
    let pointer = |s: &Store| s.get(&r(aci(1), 1000)).and_then(|m| m.once).and_then(|o| o.media);
    assert!(pointer(&store).is_some(), "on disk, its pointer kept");
    e.expire(now_ms() + MAX_LIFESPAN_MS - 60_000);
    flush(&mut e, &store);
    assert!(pointer(&store).is_some(), "not yet");
    assert!(!e.expire(now_ms() + MAX_LIFESPAN_MS + 60_000).is_empty());
    flush(&mut e, &store);
    assert!(pointer(&store).is_none(), "gone from disk");
    assert!(store.get(&r(aci(1), 1000)).is_some(), "the message stays, as Viewed");
    assert!(e.expire(u64::MAX).is_empty(), "swept once");
}

#[test]
fn expired_messages_are_erased_from_disk_with_reactions_and_media() {
    let store = Arc::new(Store::in_memory().unwrap());
    // A one-message window, so most of the history lives only on disk.
    let limits = Limits { window: 1, budget: 2 };
    let mut e = engine(Some(store.clone()), limits);
    for t in 1..=5u64 {
        e.handle(msg(aci(1), t * 1000, Some(60), false));
    }
    e.handle(BackendEvent::Reaction {
        group: gid(0),
        author: me(),
        target: r(aci(1), 1000),
        emoji: "👍".into(),
        remove: false,
        at: 1,
    });
    store.put_blob("a:att1000", b"png", 1 << 20).unwrap();
    flush(&mut e, &store);
    assert!(store.get(&r(aci(1), 1000)).is_some());

    // Seen: every timer starts, including messages that are only on disk.
    e.mark_read(&gid(0));
    flush(&mut e, &store);
    let late = now_ms() + MIN + 1_000;
    assert!(store.expired(late).len() == 5, "all five are on the expiry index");
    assert!(store.unstarted(&gid(0)).is_empty());

    e.expire(late);
    flush(&mut e, &store);
    assert!(shown(&mut e).is_empty());
    for t in 1..=5u64 {
        assert!(store.get(&r(aci(1), t * 1000)).is_none(), "message {t} erased from disk");
    }
    assert!(store.reactions(&[r(aci(1), 1000)]).is_empty(), "its reactions too");
    assert!(store.blob("a:att1000").is_none(), "and its cached attachment");
    assert!(store.expired(u64::MAX).is_empty(), "nothing left on the index");
}

#[test]
fn timers_survive_a_restart() {
    let store = Arc::new(Store::in_memory().unwrap());
    let limits = Limits { window: 2, budget: 4 };
    let mut e = engine(Some(store.clone()), limits);
    e.handle(msg(aci(1), 1000, Some(60), false));
    e.handle(msg(aci(1), 2000, Some(60), false));
    flush(&mut e, &store);
    // Unread at shutdown: still unread (and waiting) after.
    drop(e);
    let mut e = engine(Some(store.clone()), limits);
    e.expire(u64::MAX - 1);
    assert_eq!(shown(&mut e), vec![1000, 2000]);
    e.mark_read(&gid(0));
    flush(&mut e, &store);
    drop(e);
    // Read before shutdown: the countdown carries on, and a fresh engine
    // erases them when it runs out.
    let mut e = engine(Some(store.clone()), limits);
    e.expire(now_ms() + MIN + 1_000);
    flush(&mut e, &store);
    assert!(shown(&mut e).is_empty());
    assert!(store.get(&r(aci(1), 1000)).is_none());
}
