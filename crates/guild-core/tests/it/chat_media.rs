//! A chat's photos, files and links (docs/design/chat-media.md): the list
//! is always what the chat's messages have, however much of the chat is in
//! memory, on disk or on its way there; and what must not be in it isn't.

use guild_core::backend::{Attachment, Backend, BackendEvent, GroupInfo, LinkPreview, MessageMeta, OutgoingMessage};
use guild_core::chat_media::{Page, Tab};
use guild_core::client::{Client, ClientOptions};
use guild_core::engine::{Engine, Limits, StoredMessage};
use guild_core::ids::*;
use guild_core::mock::MockNetwork;
use guild_core::rich::{BodyRange, RangeKind};
use guild_core::store::{Store, StoreOp};
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::support::*;

fn aci(w: u8) -> Aci {
    Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
}

const G: GroupId = GroupId([1; 32]);

fn engine(store: Arc<Store>, limits: Limits) -> Engine {
    let mut e = Engine::new(aci(0));
    e.attach_store(store, limits);
    let info = GroupInfo {
        group: GroupRef { id: G, master_key: None },
        title: "g".into(),
        description: String::new(),
        members: [aci(0), aci(1), aci(2)].into(),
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
    e.handle(BackendEvent::GroupUpdated { info });
    e
}

/// What someone sends: its text and its files' types.
const KINDS: [(&str, &[&str]); 6] = [
    ("hi", &[]),
    ("see https://example.org/a and https://example.org/b.", &[]),
    ("", &["image/png", "video/mp4"]),
    ("https://example.org/a", &["application/pdf", "image/jpeg"]),
    ("", &["audio/mpeg"]),
    // In code: words, not a link.
    ("https://code.example", &[]),
];

fn msg(who: u8, sent_at: u64, kind: usize, mut meta: MessageMeta) -> BackendEvent {
    let (body, types) = KINDS[kind];
    if kind == 5 {
        meta.ranges = vec![BodyRange { start: 0, length: body.len() as u32, kind: RangeKind::Monospace }];
    }
    let attachments = types.iter().enumerate().map(|(i, t)| Attachment { id: format!("{who}-{sent_at}-{i}"), content_type: t.to_string(), ..Default::default() }).collect();
    BackendEvent::Message { group: G, author: aci(who), sent_at, body: body.into(), quote: None, sticker: None, attachments, edit_of: None, meta }
}

/// An item, as the tests name one: when, whose, which file or link.
type Shown = (u64, String, String);

fn shown(p: &Page) -> Vec<Shown> {
    p.items.iter().map(|i| (i.sent_at, i.author.clone(), i.attachment.as_ref().map(|a| a.id.clone()).or(i.link.as_ref().map(|l| l.url.clone())).unwrap())).collect()
}

/// All of a list, a page at a time, as the apps scroll it.
fn all(ask: impl Fn(Option<&guild_core::chat_media::Cursor>) -> Page) -> Vec<Shown> {
    let (mut out, mut at) = (vec![], None);
    loop {
        let p = ask(at.as_ref());
        out.extend(shown(&p));
        match p.next {
            Some(n) => at = Some(n),
            None => return out,
        }
    }
}

/// What a message of `kind` has for `tab`, in order.
fn items(who: u8, sent_at: u64, kind: usize, tab: Tab) -> Vec<Shown> {
    let (_, types) = KINDS[kind];
    let one = |x: String| (sent_at, aci(who).0, x);
    if tab == Tab::Links {
        let links: &[&str] = match kind {
            1 => &["https://example.org/a", "https://example.org/b"],
            3 => &["https://example.org/a"],
            _ => &[],
        };
        return links.iter().map(|l| one(l.to_string())).collect();
    }
    let is = |t: &str| match t {
        "application/pdf" => Tab::Files,
        "audio/mpeg" => Tab::Audio,
        _ => Tab::Media,
    };
    types.iter().enumerate().filter(|(_, t)| is(t) == tab).map(|(i, _)| one(format!("{who}-{sent_at}-{i}"))).collect()
}

/// Each is hundreds of readings; PROPTEST_CASES asks for more.
fn cases() -> u32 {
    std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(64)
}

#[derive(Clone, Debug)]
enum Step {
    Message { who: u8, at: u64, kind: usize, timer: bool },
    Edit { nth: usize, kind: usize },
    Delete { nth: usize },
    Block { who: u8, on: bool },
    Expire,
    /// The save tick, and what's not looked at leaves memory.
    Flush,
    /// The write begins, and lands only some steps on.
    WriteSlowly,
    /// Look at the chat, some way back.
    View { limit: usize },
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => (0u8..3, 1u64..400, 0usize..6, prop::bool::weighted(0.2)).prop_map(|(who, at, kind, timer)| Step::Message { who, at, kind, timer }),
        2 => (0usize..100, 0usize..2).prop_map(|(nth, kind)| Step::Edit { nth, kind }),
        2 => (0usize..100).prop_map(|nth| Step::Delete { nth }),
        1 => (1u8..3, prop::bool::ANY).prop_map(|(who, on)| Step::Block { who, on }),
        1 => Just(Step::Expire),
        3 => Just(Step::Flush),
        1 => Just(Step::WriteSlowly),
        1 => (1usize..60).prop_map(|limit| Step::View { limit }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..Default::default() })]

    /// Whatever came, changed, was deleted or ran out, and whatever of it
    /// is in memory, being written or on disk: each list is what the
    /// messages left have, newest first, however it's paged.
    #[test]
    fn each_list_is_what_the_messages_have(steps in prop::collection::vec(step(), 1..80), page in 1usize..9) {
        let store = Arc::new(Store::in_memory().unwrap());
        let mut e = engine(store.clone(), Limits { window: 5, budget: 5 });
        // Later than any message here has a timer for.
        let base = 1_700_000_000_000u64;
        let mut model: BTreeMap<(u64, u8), (usize, bool)> = BTreeMap::new();
        let mut gone: Vec<(u64, u8)> = vec![];
        let mut blocked = [false; 3];
        let mut writing: Option<Vec<StoreOp>> = None;
        let land = |e: &mut Engine, w: &mut Option<Vec<StoreOp>>| {
            if let Some(ops) = w.take() {
                store.write(&ops, false).unwrap();
                e.written(&ops);
            }
        };
        for s in steps {
            match s {
                Step::Message { who, at, kind, timer } => {
                    let key = (base + at, who);
                    if model.contains_key(&key) || gone.contains(&key) || blocked[who as usize] {
                        continue;
                    }
                    e.handle(msg(who, base + at, kind, MessageMeta { expire_timer: timer.then_some(60), ..Default::default() }));
                    model.insert(key, (kind, timer));
                }
                Step::Edit { nth, kind } => {
                    let Some((&(at, who), &(was, _))) = model.iter().nth(nth) else { continue };
                    if blocked[who as usize] || !KINDS[was].1.is_empty() {
                        continue;
                    }
                    e.handle(BackendEvent::Message { group: G, author: aci(who), sent_at: at + 1_000_000, body: KINDS[kind].0.into(), quote: None, sticker: None, attachments: vec![], edit_of: Some(at), meta: Default::default() });
                    model.get_mut(&(at, who)).unwrap().0 = kind;
                }
                Step::Delete { nth } => {
                    let Some(&(at, who)) = model.keys().nth(nth) else { continue };
                    if blocked[who as usize] {
                        continue;
                    }
                    e.handle(BackendEvent::Delete { group: G, author: aci(who), target_sent_at: at });
                    model.remove(&(at, who));
                    gone.push((at, who));
                }
                Step::Block { who, on } => {
                    e.set_blocked(&aci(who), on);
                    blocked[who as usize] = on;
                }
                Step::Expire => {
                    e.mark_read(&G);
                    // A year on: every timer that has started is up.
                    e.expire(guild_core::now_ms() + 365 * 24 * 3_600_000);
                    model.retain(|k, (_, timer)| {
                        if *timer {
                            gone.push(*k);
                        }
                        !*timer
                    });
                }
                Step::Flush => {
                    land(&mut e, &mut writing);
                    store.write(&e.take_outbox(), false).unwrap();
                    e.trim();
                }
                Step::WriteSlowly => {
                    land(&mut e, &mut writing);
                    writing = Some(e.outbox());
                }
                Step::View { limit } => {
                    e.prepare_view(&G, limit, None);
                }
            }
            for tab in Tab::ALL {
                let want: Vec<Shown> = model.iter().rev().filter(|((_, who), _)| !blocked[*who as usize]).flat_map(|((at, who), (kind, _))| items(*who, *at, *kind, tab)).collect();
                prop_assert_eq!(all(|at| e.chat_media(&G, None, tab, at, page)), want, "{:?}", tab);
            }
        }
    }
}

/// On the network, with a restart: a server's channel and its thread, each
/// with its own; what an item says; and nothing of what mustn't be there.
#[tokio::test]
async fn a_channel_and_its_thread_have_their_own() {
    let dir = std::env::temp_dir().join(format!("sg-chat-media-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let opts = |d: Option<&std::path::Path>| ClientOptions { data_dir: d.map(Into::into), ..Default::default() };
    let you = Client::start(Arc::new(you_b.clone()), opts(Some(&dir))).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts(None)).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    let general = you.manifest(&sid).unwrap().channels[0].group.id;
    you.invite(&sid, &ada.me(), true).await.unwrap();
    until("Ada's in #general", || ada.group_info(&general).is_some_and(|i| i.members.contains(&ada.me())) && ada.manifest(&sid).is_some()).await;

    let file = |name: &str| {
        let p = dir.join(name);
        std::fs::write(&p, name).unwrap();
        p.to_string_lossy().into_owned()
    };
    let link = "https://example.org/owls";
    let picture = net.put_attachment(vec![7; 40], "image/png");
    let card = LinkPreview { url: link.into(), title: "Owls".into(), description: String::new(), image: Some(picture.clone()) };
    let hidden = "https://spoiler.example";
    let spoiler = BodyRange { start: link.len() as u32 + 1, length: hidden.len() as u32, kind: RangeKind::Spoiler };
    let first = ada_b.send(&general, OutgoingMessage { body: format!("{link} {hidden}"), ranges: vec![spoiler], previews: vec![card], ..Default::default() }).await.unwrap();
    ada_b.send(&general, OutgoingMessage { attachments: vec![file("owl.png"), file("notes.pdf")], ..Default::default() }).await.unwrap();
    ada_b.send(&general, OutgoingMessage { view_once: true, attachments: vec![file("secret.png")], ..Default::default() }).await.unwrap();
    until("they come", || you.messages(&general, 9, None).iter().any(|m| m.view_once)).await;
    let root = MessageRef { group: general, author: ada.me(), sent_at: first };
    let id = you.create_thread(&root, "Owls").await.unwrap();
    until("the thread", || ada.manifest(&sid).is_some_and(|m| m.threads.contains_key(&id))).await;
    let thread_photo = file("in-thread.png");
    you.start_attachment_in_thread(&sid, &id, &thread_photo, "", None).await.unwrap();
    until("it's gone", || you.thread_messages(&sid, &id).iter().any(|m| !m.attachments.is_empty() && m.sending.is_none())).await;

    let list = |you: &Client, thread: Option<&str>, tab| {
        let you = you.clone();
        let thread = thread.map(String::from);
        let pages = all(|at| you.chat_media(&general, thread.as_deref(), tab, at, 2));
        pages.len()
    };
    let check = |you: &Client| {
        let one = |thread: Option<&str>, tab| you.chat_media(&general, thread, tab, None, 9).items;
        let names = |thread, tab| one(thread, tab).iter().map(|i| i.attachment.as_ref().unwrap().file_name.clone().unwrap()).collect::<Vec<_>>();
        assert_eq!(names(None, Tab::Media), ["owl.png"], "neither view-once nor the thread's");
        assert_eq!(names(None, Tab::Files), ["notes.pdf"]);
        assert_eq!(names(Some(&id), Tab::Media), ["in-thread.png"]);
        assert_eq!(list(you, Some(&id), Tab::Files), 0);
        assert!(you.chat_media(&general, Some("gone"), Tab::Media, None, 9).items.is_empty(), "no such thread");
        for links in [one(None, Tab::Links), one(Some(&id), Tab::Links)] {
            let l = links[0].link.clone().unwrap();
            assert_eq!((links.len(), l.url.as_str(), l.title.as_str(), l.host.as_str(), l.image.map(|i| i.id)), (1, link, "Owls", "example.org", Some(picture.id.clone())), "the root is in both");
        }
        let i = &one(None, Tab::Files)[0];
        assert_eq!((i.author_name.as_str(), i.is_me, i.place, i.can_forward, i.thread.clone()), ("Ada", false, 1, true, None));
    };
    check(&you);
    you.shutdown();
    let you = Client::start(Arc::new(net.link_device(&you_b)), opts(Some(&dir))).await;
    // Straight from disk, before the chat's opened.
    check(&you);

    // Deleted while it's open.
    let mut heard = you.subscribe();
    let owl = you.chat_media(&general, None, Tab::Media, None, 9).items[0].sent_at;
    ada.delete_message(&general, owl).await.unwrap();
    within("word of it", async {
        while !(matches!(heard.recv().await, Ok(guild_core::Change::Messages { group }) if group == general) && you.chat_media(&general, None, Tab::Media, None, 9).items.is_empty()) {}
    })
    .await;
    assert_eq!(list(&you, None, Tab::Files), 0, "all of the message");
    you.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// `PAGES=1 cargo test --release … -- --ignored --nocapture`: how long a
/// chat of 100,000 messages takes. Not a check: machines differ.
#[test]
#[ignore = "a measurement, not a check"]
fn a_hundred_thousand_messages() {
    let dir = std::env::temp_dir().join(format!("sg-chat-media-load-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("messages.redb");
    let n = 100_000u64;
    let time = |what: &str, f: &mut dyn FnMut() -> usize| {
        let t = std::time::Instant::now();
        let got = f();
        println!("{what}: {:.2} ms ({got})", t.elapsed().as_secs_f64() * 1000.);
    };
    let stored = |i: u64| -> StoredMessage {
        // Mostly talk; a photo in 20, a link in 25, a file in 500; and one
        // recording, the oldest message of all.
        let kind = if i == 0 { 4 } else if i % 500 == 0 { 3 } else if i % 25 == 0 { 1 } else if i % 20 == 0 { 2 } else { 0 };
        let (body, types) = KINDS[kind];
        let pad = "some words as people write them, a line or so of it ".repeat((i % 3) as usize);
        let files: Vec<_> = types.iter().map(|t| serde_json::json!({"id": format!("{i:0100}"), "content_type": t, "size": 50_000, "width": 800, "height": 600})).collect();
        serde_json::from_value(serde_json::json!({"author": aci((i % 3) as u8).0, "sent_at": 1_700_000_000_000 + i * 60_000, "received_at": 1, "body": format!("{pad}{body}"), "attachments": files})).unwrap()
    };
    let store = Arc::new(Store::open(&path).unwrap());
    time("storing them, 1000 a write", &mut || {
        for c in (0..n).collect::<Vec<_>>().chunks(1000) {
            store.write(&c.iter().map(|i| StoreOp::Message { group: G, msg: stored(*i) }).collect::<Vec<_>>(), false).unwrap();
        }
        store.write(&[], true).unwrap();
        n as usize
    });
    let e = engine(store.clone(), Limits::default());
    for tab in Tab::ALL {
        time(&format!("{tab:?}, the first page"), &mut || e.chat_media(&G, None, tab, None, 60).items.len());
        time(&format!("{tab:?}, every page"), &mut || all(|at| e.chat_media(&G, None, tab, at, 60)).len());
    }
    drop(e);
    drop(store);
    // The same without its index: what an upgrade finds.
    let plain = dir.join("copy.redb");
    Store::open(&path).unwrap().copy_to(&plain, &guild_core::at_rest::Vault::plain()).unwrap();
    let store = Arc::new(Store::open(&plain).unwrap());
    let e = engine(store.clone(), Limits::default());
    time("Media, the first page, not indexed", &mut || e.chat_media(&G, None, Tab::Media, None, 60).items.len());
    time("Audio, one call of several, not indexed", &mut || e.chat_media(&G, None, Tab::Audio, None, 60).items.len());
    time("Audio, all of them, not indexed", &mut || all(|at| e.chat_media(&G, None, Tab::Audio, at, 60)).len());
    let mut longest = 0f64;
    time("making the index, 2000 a write", &mut || {
        let mut writes = 0;
        loop {
            let t = std::time::Instant::now();
            let more = store.index_media(2000).unwrap();
            longest = longest.max(t.elapsed().as_secs_f64() * 1000.);
            writes += 1;
            if !more {
                return writes;
            }
        }
    });
    println!("its longest write: {longest:.2} ms");
    drop(e);
    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}
