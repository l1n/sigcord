//! History from our phone when linking (Signal's "Transfer message
//! history"): it lands as our own Signal history, already read, in order,
//! on disk, once. Disappearing messages keep their timers; what the live
//! path shows as a placeholder (deleted, view-once) shows so here too.

use guild_core::backend::{Attachment, BackendEvent, CallInfo, GroupInfo, TransferStatus};
use guild_core::engine::{Change, Engine, Limits, Poll};
use guild_core::history::HistoryItem;
use guild_core::ids::*;
use guild_core::store::{MessageSource, Store};
use std::sync::Arc;

fn aci(w: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
}

fn item(author: &Aci, sent_at: u64, body: &str) -> HistoryItem {
    HistoryItem { author: author.clone(), sent_at, body: body.into(), ..Default::default() }
}

fn flush(e: &mut Engine, store: &Store) {
    store.write(&e.take_outbox(), true).unwrap();
    e.trim();
}

fn chat(e: &Engine, g: &GroupId) -> Option<guild_core::views::ChannelView> {
    e.channels_view(guild_core::HOME).categories.into_iter().flat_map(|k| k.channels).find(|c| c.group == g.to_base64())
}

#[test]
fn transferred_history_is_ours_read_and_kept() {
    let (me, ada, bo) = (aci(0), aci(1), aci(2));
    let store = Arc::new(Store::in_memory().unwrap());
    let mut e = Engine::new(me.clone());
    e.attach_store(store.clone(), Limits { window: 2, budget: 4 });
    let dm = dm_group(&ada).unwrap();
    // A message after linking, then the history from before.
    e.handle(BackendEvent::Message {
        group: dm,
        author: ada.clone(),
        sent_at: 500,
        body: "live".into(),
        quote: None,
        sticker: None,
        attachments: vec![],
        edit_of: None,
        meta: Default::default(),
    });
    flush(&mut e, &store);
    let old = vec![item(&ada, 100, "hi"), item(&me, 200, "hey"), item(&ada, 300, "how are you")];
    // What our app acted on and never kept, live: not shown now either.
    let hidden = vec![
        item(&ada, 110, &format!("{}abc", guild_core::control::PREFIX)),
        item(&ada, 120, &format!("{}Night Owls #general\nsecret", guild_core::EPHEMERAL_HEAD)),
        item(&ada, 130, &guild_core::invite_code::claim_text("ABCDEFGH")),
    ];
    e.handle(BackendEvent::History { group: dm, items: hidden });
    let (changes, _) = e.handle(BackendEvent::History { group: dm, items: old.clone() });
    assert!(changes.contains(&Change::Messages { group: dm }), "{changes:?}");
    flush(&mut e, &store);

    e.prepare_view(&dm, 100, None);
    let shown = e.messages_view(&dm, 100, None);
    assert_eq!(shown.iter().map(|m| (m.sent_at, m.body.as_str())).collect::<Vec<_>>(), [(100, "hi"), (200, "hey"), (300, "how are you"), (500, "live")]);
    assert!(shown.iter().all(|m| !m.imported), "Signal's own history, not someone's shared copy");
    let c = chat(&e, &dm).expect("the 1:1 shows");
    assert_eq!(c.unread, 1, "only the live message is new");
    assert!(!c.request, "we wrote to Ada on the phone, so it's no request");

    // Again (say, after a restart mid-way): nothing twice, even from disk.
    let (changes, _) = e.handle(BackendEvent::History { group: dm, items: old });
    assert!(changes.is_empty(), "{changes:?}");

    // Only they wrote, and they're no contact: still a request, as on Signal.
    let dm_bo = dm_group(&bo).unwrap();
    e.handle(BackendEvent::History { group: dm_bo, items: vec![item(&bo, 150, "buy crypto")] });
    let c = chat(&e, &dm_bo).expect("their 1:1 shows");
    assert!(c.request && c.unread == 0, "{c:?}");

    let (changes, _) = e.handle(BackendEvent::HistoryTransfer { status: TransferStatus::Done { messages: 4 } });
    assert_eq!(changes, [Change::Notice { text: "Your message history is here: 4 messages.".into() }]);
}

fn with_store(me: &Aci) -> (Engine, Arc<Store>) {
    let store = Arc::new(Store::in_memory().unwrap());
    let mut e = Engine::new(me.clone());
    e.attach_store(store.clone(), Limits { window: 2, budget: 4 });
    (e, store)
}

fn shown(e: &mut Engine, g: &GroupId) -> Vec<guild_core::views::MessageView> {
    e.prepare_view(g, 100, None);
    e.messages_view(g, 100, None)
}

fn times(v: &[guild_core::views::MessageView]) -> Vec<u64> {
    v.iter().map(|m| m.sent_at).collect()
}

/// The phone's disappearing messages keep their timers: each goes when it
/// would have there, from memory and disk. One whose time is already up
/// never shows; one unread on the phone starts when it's seen here.
#[test]
fn transferred_disappearing_messages_go_on_time() {
    let (me, ada) = (aci(0), aci(1));
    let (mut e, store) = with_store(&me);
    let dm = dm_group(&ada).unwrap();
    let now = now_ms();
    let timed = |sent_at, start: Option<u64>| HistoryItem { expires_in: Some(60), expire_start: start, ..item(&ada, sent_at, "secret") };
    let items = vec![timed(100, Some(now - 120_000)), timed(200, Some(now - 30_000)), timed(300, None), item(&ada, 400, "stays")];
    e.handle(BackendEvent::History { group: dm, items });
    flush(&mut e, &store);
    let v = shown(&mut e, &dm);
    assert_eq!(times(&v), [200, 300, 400], "the one already gone never shows");
    assert_eq!((v[0].expires_in, v[0].expires_at), (Some(60), Some(now + 30_000)));
    assert_eq!((v[1].expires_in, v[1].expires_at), (Some(60), None), "unread on the phone: not started");
    assert!(store.get(&MessageRef { group: dm, author: ada.clone(), sent_at: 100 }).is_none(), "nor is it written");

    e.expire(now + 30_000);
    flush(&mut e, &store);
    assert_eq!(times(&shown(&mut e, &dm)), [300, 400]);
    assert!(store.get(&MessageRef { group: dm, author: ada.clone(), sent_at: 200 }).is_none(), "gone from disk too");

    e.mark_read(&dm);
    let at = shown(&mut e, &dm)[0].expires_at.expect("seen here: its timer starts");
    assert!(at >= now + 60_000, "{at}");
    // Again (a restart mid-way): the one gone on the phone stays gone.
    e.handle(BackendEvent::History { group: dm, items: vec![timed(100, Some(now - 120_000))] });
    flush(&mut e, &store);
    assert_eq!(times(&shown(&mut e, &dm)), [300, 400]);
}

/// An ordinary Signal group, no server's. Its history can come before the
/// group list does: it waits on disk, and the group shows under Home with
/// it (already read) once we know the group.
#[test]
fn history_for_a_group_not_known_yet_waits_for_it() {
    let (me, ada) = (aci(0), aci(1));
    let (mut e, store) = with_store(&me);
    let g = GroupId([9; 32]);
    e.handle(BackendEvent::History { group: g, items: vec![item(&ada, 100, "before"), item(&me, 200, "us")] });
    flush(&mut e, &store);
    assert!(chat(&e, &g).is_none(), "not listed before we know the group");

    let info = GroupInfo {
        group: GroupRef { id: g, master_key: None },
        title: "Book club".into(),
        description: String::new(),
        members: [me.clone(), ada.clone()].into(),
        admins: Default::default(),
        announcement_only: false,
        pending: Default::default(),
        requesting: Default::default(),
        invite_link: None,
        disappearing_timer: None,
    };
    e.handle(BackendEvent::GroupUpdated { info });
    let c = chat(&e, &g).expect("listed under Home");
    assert_eq!((c.kind.as_str(), c.name.as_str(), c.unread), ("group", "Book club", 0));
    assert_eq!(times(&shown(&mut e, &g)), [100, 200]);
}

/// Kinds the phone sends that the live path shows its own way show the
/// same way here.
#[test]
fn transferred_kinds_show_as_live_ones() {
    let (me, ada) = (aci(0), aci(1));
    let (mut e, store) = with_store(&me);
    let dm = dm_group(&ada).unwrap();
    let photo = Attachment { id: "x".into(), content_type: "image/jpeg".into(), ..Default::default() };
    let poll = Poll { question: "Lunch?".into(), options: vec!["pizza".into(), "soup".into()], ..Default::default() };
    let call = CallInfo { id: 7, outgoing: true, state: "unanswered".into(), ..Default::default() };
    let items = vec![
        HistoryItem { deleted: true, ..item(&ada, 100, "") },
        HistoryItem { view_once: true, attachments: vec![photo], ..item(&ada, 200, "") },
        HistoryItem { poll: Some(poll), ..item(&ada, 300, "") },
        HistoryItem { call: Some(call), ..item(&me, 400, "") },
    ];
    e.handle(BackendEvent::History { group: dm, items });
    flush(&mut e, &store);
    let v = shown(&mut e, &dm);
    assert_eq!(times(&v), [100, 200, 300, 400]);
    assert!(v[0].deleted);
    assert!(v[1].view_once && v[1].attachments.is_empty(), "view-once media is never kept");
    assert_eq!(v[2].poll.as_ref().map(|p| p.question.as_str()), Some("Lunch?"));
    assert_eq!(v[3].call.as_ref().map(|c| c.state.as_str()), Some("unanswered"));
}

/// Someone's shared history never has deleted, view-once or call lines, or
/// polls (we never share them): a share that does doesn't get them in.
#[test]
fn shared_history_never_carries_what_only_the_phone_sends() {
    let (me, ada) = (aci(0), aci(1));
    let mut e = Engine::new(me.clone());
    let g = GroupId([7; 32]);
    let items = vec![
        HistoryItem { deleted: true, ..item(&ada, 100, "") },
        HistoryItem { view_once: true, ..item(&ada, 200, "") },
        HistoryItem { call: Some(CallInfo { id: 1, state: "missed".into(), ..Default::default() }), ..item(&ada, 300, "") },
        HistoryItem { poll: Some(Poll { question: "q".into(), options: vec!["a".into(), "b".into()], ..Default::default() }), ..item(&ada, 400, "a poll") },
    ];
    e.history_arrived(g, &ada, items);
    let v = shown(&mut e, &g);
    assert_eq!(times(&v), [400]);
    assert!(v[0].poll.is_none() && v[0].imported);
}

/// The phone packs its history when we link, and it lands minutes later:
/// a delete or edit that came live in between still holds for its
/// message.
#[test]
fn live_deletes_and_edits_hold_for_messages_the_phone_brings_later() {
    let (me, ada) = (aci(0), aci(1));
    let (mut e, store) = with_store(&me);
    let dm = dm_group(&ada).unwrap();
    e.handle(BackendEvent::Delete { group: dm, author: ada.clone(), target_sent_at: 100 });
    let edit = |sent_at, body: &str| BackendEvent::Message {
        group: dm,
        author: ada.clone(),
        sent_at,
        body: body.into(),
        quote: None,
        sticker: None,
        attachments: vec![],
        edit_of: Some(200),
        meta: Default::default(),
    };
    e.handle(edit(250, "fixed"));
    e.handle(edit(260, "fixed again"));
    e.handle(BackendEvent::History { group: dm, items: vec![item(&ada, 100, "regret"), item(&ada, 200, "typo"), item(&ada, 300, "as is")] });
    flush(&mut e, &store);
    let v = shown(&mut e, &dm);
    assert_eq!(times(&v), [100, 200, 300]);
    assert!(v[0].deleted && v[0].body.is_empty(), "{:?}", v[0]);
    assert_eq!((v[1].body.as_str(), v[1].edited), ("fixed again", true));
    assert_eq!((v[2].body.as_str(), v[2].edited), ("as is", false));
}

fn reacts(v: &guild_core::views::MessageView) -> Vec<(String, u32, bool)> {
    v.reactions.iter().map(|r| (r.label.clone(), r.count, r.me)).collect()
}

/// The phone's reactions and link previews land on their own messages,
/// from memory and disk: ours too. None go to a message that isn't kept
/// (deleted, or already gone), and someone's reaction that came live
/// first is newer, so it stays.
#[test]
fn transferred_reactions_and_previews_land_on_their_messages() {
    use guild_core::backend::LinkPreview;
    use guild_core::history::HistoryReaction;
    let (me, ada) = (aci(0), aci(1));
    let (mut e, store) = with_store(&me);
    let dm = dm_group(&ada).unwrap();
    let now = now_ms();
    let react = |who: &Aci, emoji: &str, at| HistoryReaction { author: who.clone(), emoji: emoji.into(), at };
    // Ada changed her mind after linking, live.
    e.handle(BackendEvent::Reaction {
        group: dm,
        author: ada.clone(),
        target: MessageRef { group: dm, author: me.clone(), sent_at: 300 },
        emoji: "😮".into(),
        remove: false,
        at: now,
    });
    let image = Attachment { id: "img".into(), content_type: "image/jpeg".into(), ..Default::default() };
    let preview = LinkPreview { url: "https://example.org/a".into(), title: "A page".into(), description: "About it".into(), image: Some(image) };
    let items = vec![
        HistoryItem {
            reactions: vec![react(&ada, "👍", 150), react(&me, "❤️", 160), react(&ada, "not an emoji", 170)],
            previews: vec![preview.clone()],
            ..item(&ada, 100, "see https://example.org/a")
        },
        HistoryItem { deleted: true, reactions: vec![react(&me, "👍", 210)], ..item(&ada, 200, "") },
        HistoryItem { reactions: vec![react(&ada, "👍", 310)], ..item(&me, 300, "mine") },
        HistoryItem { expires_in: Some(60), expire_start: Some(now - 120_000), reactions: vec![react(&me, "😂", 410)], ..item(&ada, 400, "gone") },
    ];
    e.handle(BackendEvent::History { group: dm, items: items.clone() });
    flush(&mut e, &store);
    let check = |e: &mut Engine| {
        let v = shown(e, &dm);
        assert_eq!(times(&v), [100, 200, 300]);
        assert_eq!(reacts(&v[0]), [("👍".to_string(), 1, false), ("❤️".to_string(), 1, true)]);
        assert_eq!(v[0].previews, [preview.clone()]);
        assert!(v[1].deleted && v[1].reactions.is_empty(), "{:?}", v[1].reactions);
        assert_eq!(reacts(&v[2]), [("😮".to_string(), 1, false)], "the live one is newer");
    };
    check(&mut e);
    let gone = MessageRef { group: dm, author: ada.clone(), sent_at: 400 };
    assert!(store.reactions(std::slice::from_ref(&gone)).is_empty(), "nothing kept for a message that isn't");

    // Again (a restart mid-way): nothing twice, nothing changed.
    let (changes, _) = e.handle(BackendEvent::History { group: dm, items });
    assert!(changes.is_empty(), "{changes:?}");
    flush(&mut e, &store);
    // From disk alone.
    let mut e2 = Engine::new(me.clone());
    e2.attach_store(store.clone(), Limits { window: 2, budget: 4 });
    check(&mut e2);
}

/// Nor does someone's shared history carry reactions or previews: we never
/// share them, and a share's reactions would speak for others.
#[test]
fn shared_history_never_carries_reactions_or_previews() {
    use guild_core::backend::LinkPreview;
    use guild_core::history::HistoryReaction;
    let (me, ada, bo) = (aci(0), aci(1), aci(2));
    let mut e = Engine::new(me.clone());
    let g = GroupId([7; 32]);
    let it = HistoryItem {
        reactions: vec![HistoryReaction { author: bo, emoji: "👍".into(), at: 150 }],
        previews: vec![LinkPreview { url: "https://example.org".into(), ..Default::default() }],
        ..item(&ada, 100, "https://example.org")
    };
    e.history_arrived(g, &ada, vec![it]);
    let v = shown(&mut e, &g);
    assert_eq!(times(&v), [100]);
    assert!(v[0].reactions.is_empty() && v[0].previews.is_empty(), "{v:?}");
}
