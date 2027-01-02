//! The on-disk store with a small in-memory window must be invisible: an
//! engine that keeps a few messages in memory and the rest in redb shows
//! exactly what an engine holding everything in memory shows, through
//! flushes, evictions, scrollback and restarts.

use guild_core::backend::{BackendEvent, GroupInfo, MessageMeta};
use guild_core::engine::{Engine, EngineSnapshot, Limits};
use guild_core::ids::*;
use guild_core::store::{Store, StoreOp};
use proptest::prelude::*;
use std::sync::Arc;

#[derive(Clone, Debug)]
enum Op {
    /// `timer`: a disappearing message.
    Msg { g: u8, who: u8, at: u8, timer: bool },
    Edit { g: u8, who: u8, at: u8 },
    Delete { g: u8, who: u8, at: u8 },
    React { g: u8, who: u8, target_who: u8, at: u8, emoji: u8, remove: bool },
    View { g: u8, limit: u8 },
    Read { g: u8 },
    Flush,
    /// A save starts: what it writes is taken, and lands on disk at the
    /// next save, flush or restart. Meanwhile the engine goes on (the
    /// client writes outside the engine's lock).
    Save,
    Restart,
    /// Every started timer runs out.
    ExpireAll,
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (0..3u8, 0..3u8, 0..40u8, prop::bool::weighted(0.3)).prop_map(|(g, who, at, timer)| Op::Msg { g, who, at, timer }),
        1 => (0..3u8, 0..3u8, 0..40u8).prop_map(|(g, who, at)| Op::Edit { g, who, at }),
        1 => (0..3u8, 0..3u8, 0..40u8).prop_map(|(g, who, at)| Op::Delete { g, who, at }),
        3 => (0..3u8, 0..3u8, 0..3u8, 0..40u8, 0..2u8, any::<bool>())
            .prop_map(|(g, who, target_who, at, emoji, remove)| Op::React { g, who, target_who, at, emoji, remove }),
        2 => (0..3u8, 1..8u8).prop_map(|(g, limit)| Op::View { g, limit }),
        1 => (0..3u8).prop_map(|g| Op::Read { g }),
        3 => Just(Op::Flush),
        2 => Just(Op::Save),
        1 => Just(Op::Restart),
        1 => Just(Op::ExpireAll),
    ]
}

fn gid(g: u8) -> GroupId {
    GroupId([g + 1; 32])
}

fn aci(w: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
}

/// What a person sees in a message (last: its disappearing timer, and
/// whether it has started).
type Seen = (String, u64, String, bool, bool, Vec<(String, u32)>, (Option<u32>, bool));

fn page(e: &mut Engine, g: GroupId, limit: usize, before: Option<u64>) -> Vec<Seen> {
    e.prepare_view(&g, limit, before);
    e.messages_view(&g, limit, before)
        .into_iter()
        .map(|m| {
            let mut r: Vec<(String, u32)> = m.reactions.into_iter().map(|r| (r.label, r.count)).collect();
            r.sort();
            (m.author, m.sent_at, m.body, m.edited, m.deleted, r, (m.expires_in, m.expires_at.is_some()))
        })
        .collect()
}

/// A group's whole history, newest page first, by scrolling back.
fn history(e: &mut Engine, g: GroupId) -> Vec<Seen> {
    let mut all: Vec<Seen> = vec![];
    let mut before = None;
    loop {
        let p = page(e, g, 4, before);
        if p.is_empty() {
            break;
        }
        before = Some(p[0].1);
        let mut p = p;
        p.extend(all);
        all = p;
        if before == Some(0) {
            break;
        }
    }
    e.prepare_view(&g, 4, None);
    all
}

fn flush(e: &mut Engine, store: &Store) {
    let ops = e.take_outbox();
    store.write(&ops, false).unwrap();
    e.trim();
}

/// A save started by [`Op::Save`] reaches the disk.
fn land(e: &mut Engine, store: &Store, saving: &mut Option<Vec<StoreOp>>) {
    if let Some(ops) = saving.take() {
        store.write(&ops, false).unwrap();
        e.written(&ops);
        e.trim();
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn windowed_store_matches_memory(ops in prop::collection::vec(arb_op(), 1..80)) {
        let me = aci(0);
        let limits = Limits { window: 3, budget: 5 };
        // In memory for speed; a restart below rebuilds the engine from its
        // snapshot over the same store, which is what a real restart does
        // (redb's own durability is redb's to test).
        let store = Arc::new(Store::in_memory().unwrap());
        let mut model = Engine::new(me.clone());
        let mut e = Engine::new(me.clone());
        e.attach_store(store.clone(), limits);
        for g in 0..3u8 {
            let info = GroupInfo {
                group: GroupRef { id: gid(g), master_key: None },
                title: format!("g{g}"),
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
            };
            e.handle(BackendEvent::GroupUpdated { info: info.clone() });
            model.handle(BackendEvent::GroupUpdated { info });
        }
        let mut edits = 0;
        let mut saving = None;
        for op in &ops {
            let evs: Vec<BackendEvent> = match op.clone() {
                Op::Msg { g, who, at, timer } => vec![BackendEvent::Message {
                    group: gid(g), author: aci(who), sent_at: at as u64 + 1, body: format!("m{g}-{who}-{at}"),
                    quote: None, sticker: None, attachments: vec![], edit_of: None,
                    meta: MessageMeta { expire_timer: timer.then_some(60), ..Default::default() },
                }],
                Op::Edit { g, who, at } => {
                    edits += 1;
                    vec![BackendEvent::Message {
                        group: gid(g), author: aci(who), sent_at: 1000 + edits, body: format!("edited {edits}"),
                        quote: None, sticker: None, attachments: vec![], edit_of: Some(at as u64 + 1), meta: Default::default(),
                    }]
                }
                Op::Delete { g, who, at } => vec![BackendEvent::Delete { group: gid(g), author: aci(who), target_sent_at: at as u64 + 1 }],
                Op::React { g, who, target_who, at, emoji, remove } => vec![BackendEvent::Reaction {
                    group: gid(g), author: aci(who),
                    target: MessageRef { group: gid(g), author: aci(target_who), sent_at: at as u64 + 1 },
                    emoji: ["👍", "❤️"][emoji as usize].into(), remove, at: 0,
                }],
                Op::View { g, limit } => {
                    let got = page(&mut e, gid(g), limit as usize, None);
                    let want = page(&mut model, gid(g), limit as usize, None);
                    prop_assert_eq!(got, want, "view of group {}", g);
                    vec![]
                }
                Op::Read { g } => {
                    e.mark_read(&gid(g));
                    model.mark_read(&gid(g));
                    vec![]
                }
                Op::Flush => {
                    land(&mut e, &store, &mut saving);
                    flush(&mut e, &store);
                    vec![]
                }
                Op::Save => {
                    land(&mut e, &store, &mut saving);
                    saving = Some(e.outbox());
                    vec![]
                }
                Op::ExpireAll => {
                    e.expire(u64::MAX / 2);
                    model.expire(u64::MAX / 2);
                    vec![]
                }
                Op::Restart => {
                    land(&mut e, &store, &mut saving);
                    flush(&mut e, &store);
                    let snap: EngineSnapshot = serde_json::from_slice(&serde_json::to_vec(&e.snapshot()).unwrap()).unwrap();
                    e.detach_store();
                    drop(e);
                    e = Engine::new(me.clone());
                    e.restore(snap);
                    e.attach_store(store.clone(), limits);
                    vec![]
                }
            };
            for ev in evs {
                e.handle(ev.clone());
                model.handle(ev);
            }
        }
        land(&mut e, &store, &mut saving);
        flush(&mut e, &store);
        for g in 0..3 {
            prop_assert_eq!(history(&mut e, gid(g)), history(&mut model, gid(g)), "history of group {}", g);
        }
        // Unread counts come from activity, kept on disk too.
        let unread = |e: &Engine| -> Vec<(String, u32, u64)> {
            let mut v: Vec<_> = e.channels_view(guild_core::engine::HOME).categories.into_iter()
                .flat_map(|c| c.channels).map(|c| (c.id, c.unread, c.last_activity)).collect();
            v.sort();
            v
        };
        let (got, want) = (unread(&e), unread(&model));
        prop_assert_eq!(got, want);
    }
}
