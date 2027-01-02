//! The bridge on the mock Signal network, driven as Fletcher drives it,
//! with a fake Fletcher answering its requests.
//!
//! Cast: the bridge's own account; `ada` runs sigcord; `linus` has only
//! Signal's app (we read his raw events).

use super::*;
use guild_core::above::Above;
use guild_core::backend::{Backend, BackendEvent};
use guild_core::client::ClientOptions;
use guild_core::control::ReactionEmoji;
use guild_core::mock::{MockBackend, MockNetwork};
use std::sync::{Arc, Weak};
use tokio::task::JoinHandle;

#[path = "../../../guild-core/tests/support/mod.rs"]
mod support;
use support::until;
#[allow(dead_code)]
#[path = "../../../guild-signalcli/tests/support/signal_files.rs"]
pub(crate) mod signal_files;
mod cards;
mod exchange;
mod cli_files;
mod cli_shapes;
mod files;
mod guests;
mod later;
mod links;
mod member;
mod quiet;
mod reactions;
mod refused;
mod roles;
mod stickers;
mod styles;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), group_retry: Duration::from_millis(50), history_spread: Duration::ZERO, ..Default::default() }
}

fn tmp() -> PathBuf {
    std::env::temp_dir().join(format!("sg-bridge-side-{}", uuid::Uuid::new_v4().simple()))
}

type Lines = Arc<Mutex<Vec<(String, Value)>>>;

/// The bridge as `run` sets it up, minus stdin and stdout: what it says
/// is kept in `lines`, and its `message` requests are answered with
/// Discord ids from 9001 on.
struct Side {
    bridge: Arc<Bridge>,
    lines: Lines,
    tasks: Vec<JoinHandle<()>>,
}

async fn start(backend: MockBackend, dir: &std::path::Path) -> Side {
    start_on(Arc::new(backend), dir).await
}

async fn start_on(backend: Arc<dyn Backend>, dir: &std::path::Path) -> Side {
    start_with(backend, dir, None::<Uploader>, |_, _| None).await
}

/// `uploads`: to Signal's stand-in. `fetch` answers what the bridge asks
/// Fletcher to fetch again, given the outbox: the path of the file.
async fn start_with(backend: Arc<dyn Backend>, dir: &std::path::Path, uploads: Option<impl Into<Arc<Uploader>>>, fetch: fn(&std::path::Path, &Value) -> Option<PathBuf>) -> Side {
    start_tidy(backend, dir, uploads, None, fetch).await
}

/// `received`: the files of the signal-cli behind `backend`.
async fn start_tidy(backend: Arc<dyn Backend>, dir: &std::path::Path, uploads: Option<impl Into<Arc<Uploader>>>, received: Option<Arc<Received>>, fetch: fn(&std::path::Path, &Value) -> Option<PathBuf>) -> Side {
    let (tap_tx, tap_rx) = mpsc::unbounded_channel();
    let o = ClientOptions { data_dir: Some(dir.to_path_buf()), save_interval: Duration::from_millis(50), ..opts() };
    let client = Client::start(Arc::new(tap::Tap::new(backend, tap_tx)), o).await;
    let store = Store::open(&dir.join("bridge.redb")).unwrap();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    let bridge = Arc::new(Bridge::new(client, store, out_tx, dir.join("outbox"), uploads.map(Into::into), received).unwrap());
    bridge.give_files();
    let lines: Lines = Default::default();
    let (l, weak): (Lines, Weak<Bridge>) = (lines.clone(), Arc::downgrade(&bridge));
    let outbox = dir.join("outbox");
    let fletcher = tokio::spawn(async move {
        let mut next = 9000;
        while let Some(line) = out_rx.recv().await {
            let Ok(Line::Request { id, op, data }) = parse_line(&line) else { panic!("bad line {line}") };
            if let (Some(id), "message", Some(b)) = (id, op.as_str(), weak.upgrade()) {
                next += 1;
                // Each file's id there says which message it's on.
                let files: Vec<String> = (0..data["files"].as_array().unwrap().len()).map(|i| format!("{next}0{i}")).collect();
                b.answered(id, Ok(json!({"id": next.to_string(), "files": files})));
            }
            if let (Some(id), "fetch", Some(b)) = (id, op.as_str(), weak.upgrade()) {
                b.answered(id, fetch(&outbox, &data).map(|p| json!({"path": p})).ok_or_else(|| "it's gone".into()));
            }
            l.lock().unwrap().push((op, data));
        }
    });
    let b = bridge.clone();
    let events = tokio::spawn(async move { b.events(tap_rx).await });
    let b = bridge.clone();
    let linked = tokio::spawn(async move { b.watch_linked().await });
    let b = bridge.clone();
    let later = tokio::spawn(async move { b.upload_later().await });
    let b = bridge.clone();
    let swaps = tokio::spawn(async move { b.swaps().await });
    Side { bridge, lines, tasks: vec![fletcher, events, linked, later, swaps] }
}

impl Side {
    async fn call(&self, op: &str, data: Value) -> Value {
        // Fletcher gives each 120 s: one that takes longer is a fault.
        let answer = tokio::time::timeout(Duration::from_secs(120), self.bridge.handle(op, data)).await;
        answer.unwrap_or_else(|_| panic!("{op}: no answer in 120 s")).unwrap_or_else(|e| panic!("{op}: {e}"))
    }

    fn said(&self, op: &str) -> Vec<Value> {
        self.lines.lock().unwrap().iter().filter(|(o, _)| o == op).map(|(_, d)| d.clone()).collect()
    }

    /// As the process ends: everything closed, so it can start again on
    /// the same folder.
    async fn stop(self) {
        self.bridge.client.save_now();
        self.bridge.client.shutdown();
        for t in self.tasks {
            t.abort();
            let _ = t.await;
        }
        assert_eq!(Arc::strong_count(&self.bridge), 1);
        drop(self.bridge);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn group_of(mirrored: &Value, channel: &str) -> GroupId {
    GroupId::from_base64(mirrored["channels"][channel]["group"].as_str().unwrap()).unwrap()
}

/// A guild is mirrored (the new server's own category and channel taken
/// over, voice skipped), Discord posts show as their authors, and
/// edits, deletes, reactions, replies, pictures and threads follow them.
/// What Ada does comes back as events, and none of the bridge's own posts
/// do.
#[tokio::test]
async fn mirrors_and_bridges_both_ways() {
    let dir = tmp();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let me = s.bridge.client.me();

    let layout = |name: &str| {
        json!({
            "guild": {"id": "1", "name": name, "description": "A guild"},
            "categories": [{"id": 10, "name": "Text"}],
            "channels": [
                {"id": 20, "name": "general", "category": 10, "topic": "chat"},
                {"id": 21, "name": "staff", "category": 10, "private": true, "position": 1},
                {"id": 22, "name": "Lounge", "kind": "voice"},
                {"id": 23, "name": "ideas", "kind": "forum", "position": 2},
            ],
            "invite": true,
        })
    };
    let r = s.call("mirror", layout("Guild")).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    assert!(r["invite"].as_str().is_some_and(|u| !u.is_empty()), "an invite link: {r}");
    assert_eq!(r["channels"].as_object().unwrap().len(), 3, "voice isn't mirrored");
    let names = |s: &Side| {
        let m = s.bridge.client.manifest(&sid).unwrap();
        let mut c: Vec<String> = m.channels.iter().map(|c| c.name.clone()).collect();
        c.sort();
        (m.name.clone(), m.categories.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), c, m.bridges.len())
    };
    assert_eq!(names(&s), ("Guild".into(), vec!["Text".into()], vec!["general".into(), "ideas".into(), "staff".into()], 1));
    assert!(r["channels"]["20"]["since"].as_u64().is_some_and(|t| t <= now_ms()));
    let again = s.call("mirror", layout("Guild, renamed")).await;
    assert_eq!((again["server"].clone(), again["channels"].clone()), (r["server"].clone(), r["channels"].clone()), "mirroring again makes nothing new");
    assert_eq!(names(&s).0, "Guild, renamed");
    let general = group_of(&r, "20");

    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let linus = net.account("Linus");
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in #general", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    let ada_sees = |sent_at: u64| ada.messages(&general, 50, None).into_iter().find(|m| m.sent_at == sent_at);

    // Discord → sigcord, once per Discord id.
    let post = json!({"channel": 20, "id": "100", "author": {"id": 5, "name": "Dee", "avatar": "h1"}, "content": "hello"});
    let p = s.call("post", post.clone()).await;
    let at = p["sent_at"].as_u64().unwrap();
    assert_eq!(p["need_avatar"], true);
    until("Ada sees it as Dee", || ada_sees(at).is_some_and(|m| m.webhook.as_deref() == Some("Dee") && m.body == "hello")).await;
    assert!(linus.drain().iter().any(|e| matches!(e, BackendEvent::Message { body, .. } if body == "🪝 Dee\nhello")));
    assert_eq!(s.call("post", post).await["again"], true, "a retried post isn't posted twice");

    let pic = dir.join("dee.png");
    std::fs::write(&pic, guild_core::png::encode_rgba(2, 2, &[255; 16])).unwrap();
    s.call("persona", json!({"guild": 1, "author": {"name": "Dee", "avatar": "h1"}, "path": pic})).await;
    let p = s.call("post", json!({"channel": 20, "id": 101, "author": {"name": "Dee", "avatar": "h1"}, "content": "with a face", "reply_to": 100})).await;
    assert_eq!(p["need_avatar"], false, "the picture is sent once");
    let at2 = p["sent_at"].as_u64().unwrap();
    until("Ada sees Dee's picture, and the reply", || ada_sees(at2).is_some_and(|m| m.webhook_avatar.is_some() && m.quote.as_ref().is_some_and(|q| q.sent_at == at))).await;

    s.call("edit", json!({"id": 100, "author": {"name": "Dee"}, "content": "hello!"})).await;
    until("the edit lands", || ada_sees(at).is_some_and(|m| m.body == "hello!" && m.edited && m.webhook.as_deref() == Some("Dee"))).await;
    // Two Discord users react; it's one reaction until both take it back.
    let thumbs = |m: &guild_core::views::MessageView| m.reactions.iter().any(|r| r.label == "👍");
    s.call("react", json!({"id": 100, "emoji": "👍", "user": 7})).await;
    s.call("react", json!({"id": 100, "emoji": "👍", "user": 8})).await;
    until("the reaction lands", || ada_sees(at).is_some_and(|m| thumbs(&m))).await;
    s.call("react", json!({"id": 100, "emoji": "👍", "user": 7, "remove": true})).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(ada_sees(at).is_some_and(|m| thumbs(&m)), "one of them still has it");
    s.call("react", json!({"id": 100, "emoji": "👍", "user": 8, "remove": true})).await;
    until("and then it's gone", || ada_sees(at).is_some_and(|m| !thumbs(&m))).await;

    // sigcord → Discord: Ada replies, edits, reacts, deletes.
    let dee = MessageRef { group: general, author: me.clone(), sent_at: at };
    let hers = ada.send_text(&general, "hi @Dee", Some(&dee)).await.unwrap();
    until("Fletcher is asked to post it", || !s.said("message").is_empty()).await;
    let m = &s.said("message")[0];
    assert_eq!((m["guild"].as_str(), m["channel"].as_str(), m["reply_to"].as_str()), (Some("1"), Some("20"), Some("100")));
    assert_eq!((m["author"]["name"].as_str(), m["content"].as_str(), m["thread"].is_null()), (Some("Ada"), Some("hi @Dee"), true));
    assert_eq!(m["author"]["aci"].as_str(), Some(ada.me().0.as_str()));
    until("its Discord id is kept", || s.bridge.store.discord_of(&general, hers, Some(&ada.me())).unwrap() == Some(9001)).await;
    ada.edit_message(&general, hers, "hi Dee!").await.unwrap();
    until("the edit goes out", || s.said("edit").iter().any(|e| e["id"] == "9001" && e["content"] == "hi Dee!")).await;
    ada.react(&dee, ReactionEmoji::Unicode("🎉".into()), true).await.unwrap();
    until("her reaction goes out", || s.said("reaction").iter().any(|e| e["id"] == "100" && e["emoji"] == "🎉" && e["remove"] == false)).await;
    // Ours keep more than one each, as Discord does.
    ada.react(&dee, ReactionEmoji::Unicode("👀".into()), true).await.unwrap();
    until("a second one goes out too", || s.said("reaction").iter().any(|e| e["emoji"] == "👀" && e["remove"] == false)).await;
    ada.react(&dee, ReactionEmoji::Unicode("🎉".into()), false).await.unwrap();
    until("and one taken back", || s.said("reaction").iter().any(|e| e["emoji"] == "🎉" && e["remove"] == true)).await;
    assert!(!s.said("reaction").iter().any(|e| e["emoji"] == "👀" && e["remove"] == true), "the other stays");
    // Official Signal keeps one each: a new one replaces the old.
    linus.react(&general, &dee, "🔥", false).await.unwrap();
    until("his goes out", || s.said("reaction").iter().any(|e| e["emoji"] == "🔥" && e["remove"] == false)).await;
    linus.react(&general, &dee, "💯", false).await.unwrap();
    until("his old one is taken back", || s.said("reaction").iter().any(|e| e["emoji"] == "🔥" && e["remove"] == true)).await;
    until("and the new one goes out", || s.said("reaction").iter().any(|e| e["emoji"] == "💯" && e["remove"] == false)).await;
    ada.delete_message(&general, hers).await.unwrap();
    until("her delete goes out", || s.said("delete").iter().any(|e| e["id"] == "9001")).await;

    let file = dir.join("ada.txt");
    std::fs::write(&file, b"notes").unwrap();
    ada.send_attachment(&general, file.to_str().unwrap(), "my notes").await.unwrap();
    until("her file goes out", || s.said("message").iter().any(|m| m["content"] == "my notes")).await;
    let m = s.said("message").into_iter().find(|m| m["content"] == "my notes").unwrap();
    assert_eq!(std::fs::read(m["files"][0]["path"].as_str().unwrap()).unwrap(), b"notes", "written for Fletcher to upload");
    // (The bridge hears of a message before its client has it.)
    let hers = || s.bridge.client.messages(&general, 50, None).into_iter().find(|m| m.body == "my notes");
    until("the client has it", || hers().is_some()).await;
    assert!(!s.bridge.client.is_here(&hers().unwrap().attachments[0].id), "and not kept on the server for ever");

    // A Discord thread: its first post makes it (no starter message here,
    // so a line names it), and Ada's posts in it say which it is.
    let p = s.call("post", json!({"channel": 20, "thread": {"id": 300, "name": "Plans"}, "id": 301, "author": {"name": "Eve"}, "content": "in plans"})).await;
    let tid = s.bridge.state().guilds[&1].threads[&300].id.clone();
    until("Ada has the thread", || ada.thread_messages(&sid, &tid).iter().any(|m| m.sent_at == p["sent_at"].as_u64().unwrap())).await;
    assert_eq!(ada.manifest(&sid).unwrap().threads[&tid].name, "Plans");
    s.call("post", json!({"channel": 20, "thread": {"id": 300, "name": "Plans"}, "id": 302, "author": {"name": "Eve"}, "content": "more"})).await;
    assert_eq!(s.bridge.state().guilds[&1].threads.len(), 1, "one thread");
    let mine = ada.send_in_thread(&sid, &tid, "me too", None).await.unwrap();
    until("hers goes to the thread", || s.said("message").iter().any(|m| m["content"] == "me too" && m["thread"] == "300" && m["reply_to"].is_null())).await;
    ada.edit_message(&general, mine, "me too!").await.unwrap();
    until("its edit says which thread", || s.said("edit").iter().any(|e| e["content"] == "me too!" && e["thread"] == "300")).await;

    // A forum post's first message is its thread's root.
    let p = s.call("post", json!({"channel": 23, "thread": {"id": 400, "name": "Idea"}, "id": 400, "author": {"name": "Eve"}, "content": "my idea"})).await;
    let ts = s.bridge.state().guilds[&1].threads[&400].clone();
    assert_eq!((ts.root, ts.channel), (p["sent_at"].as_u64().unwrap(), 23));

    s.call("delete", json!({"id": 100})).await;
    until("a Discord delete lands", || ada_sees(at).is_some_and(|m| m.deleted)).await;

    // Nothing the bridge posted came back.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let out = s.said("message");
    assert_eq!(out.len(), 3, "only Ada's: {out:?}");
    assert!(out.iter().all(|m| m["author"]["aci"] == ada.me().0.as_str()));
    assert!(s.said("edit").len() == 2 && s.said("delete").len() == 1);

    assert!(s.bridge.handle("nope", json!({})).await.is_err());
    assert!(s.bridge.handle("post", json!({"channel": 20})).await.unwrap_err().starts_with("bad request"));
    assert!(s.bridge.handle("post", json!({"channel": 99, "id": 5, "author": {"name": "x"}})).await.is_err(), "not a bridged channel");
    let st = s.call("status", json!({})).await;
    assert_eq!((st["guilds"][0]["guild"].as_str(), st["guilds"][0]["channels"].as_u64()), (Some("1"), Some(3)));

    // Unbridging a channel: what's said there stays there.
    s.call("unmirror", json!({"guild": 1, "channels": [20]})).await;
    ada.send_text(&general, "anyone?", None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.said("message").iter().all(|m| m["content"] != "anyone?"));
    // Bridged again: the same channel, carrying on.
    let back = s.call("mirror", layout("Guild, renamed")).await;
    assert_eq!(back["channels"]["20"]["group"], r["channels"]["20"]["group"]);
    assert!(back["channels"]["20"]["since"].as_u64() > r["channels"]["20"]["since"].as_u64(), "what was said meanwhile can be copied");
    ada.send_text(&general, "back?", None).await.unwrap();
    until("bridged again", || s.said("message").iter().any(|m| m["content"] == "back?")).await;
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A channel's past comes in oldest first, in batches, across a restart,
/// with retries: nothing twice, nothing as a Signal message, and members
/// get it all in place with original times once the copy is done.
#[tokio::test]
async fn copies_history_in_order_across_restarts() {
    let dir = tmp();
    let net = MockNetwork::new();
    let bot_b = net.account("Bridge");
    let s = start(bot_b.clone(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let general = group_of(&r, "20");
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let linus = net.account("Linus");
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    let live = s.call("post", json!({"channel": 20, "id": 5000, "author": {"name": "Dee"}, "content": "live"})).await["sent_at"].as_u64().unwrap();
    until("Ada has the live post", || ada.messages(&general, 10, None).iter().any(|m| m.sent_at == live)).await;
    linus.drain();

    let t0 = now_ms() - 30 * 86_400_000;
    // A minute apart, but 65 and 66 were posted in the same millisecond.
    let at = |i: u64| t0 + if i == 66 { 65 } else { i } * 60_000;
    let item = |i: u64| json!({"id": 1000 + i, "author": {"id": 5 + i % 2, "name": if i.is_multiple_of(2) { "Dee" } else { "Eve" }}, "content": format!("old {i}"), "at": at(i)});
    let batch = |r: std::ops::Range<u64>, done: bool| json!({"channel": 20, "items": r.map(item).collect::<Vec<_>>(), "done": done});

    let r = s.call("history", batch(0..40, false)).await;
    assert_eq!((r["added"].as_u64(), r["skipped"].as_u64()), (Some(40), Some(0)));
    let mut b = batch(30..60, false);
    b["items"][20]["reply_to"] = json!(1010); // old 50 answers old 10
    let r = s.call("history", b).await;
    assert_eq!((r["added"].as_u64(), r["skipped"].as_u64()), (Some(20), Some(10)), "a retried batch's messages are skipped");
    // A thread from that time, started on old 3.
    let r = s.call("history", json!({"channel": 20, "thread": {"id": 1003, "name": "Old plans"}, "items": [{"id": 2001, "author": {"name": "Eve"}, "content": "thread reply", "at": at(3) + 1000}]})).await;
    assert_eq!(r["added"], 1);
    let old = |c: &Client| c.messages(&general, 500, None).into_iter().filter(|m| m.body.starts_with("old ")).collect::<Vec<_>>();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(old(&ada).is_empty(), "nothing shared before the copy is done");

    // The bridge restarts (Fletcher too, from a cursor a batch behind).
    s.stop().await;
    let s = start(net.link_device(&bot_b), &dir).await;
    until("the bridge is back", || s.bridge.client.manifest(&sid).is_some()).await;
    let r = s.call("history", batch(50..60, false)).await;
    assert_eq!((r["added"].as_u64(), r["skipped"].as_u64()), (Some(0), Some(10)), "nothing twice after a restart");
    let r = s.call("history", batch(60..70, true)).await;
    assert_eq!(r["added"], 10);
    let st = s.call("status", json!({})).await;
    assert_eq!((st["guilds"][0]["copied"].as_u64(), st["guilds"][0]["copying"].as_array().map(Vec::len)), (Some(71), Some(0)));

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !linus.drain().iter().any(|e| matches!(e, BackendEvent::Message { body, .. } if body.contains("old ") || body.contains("thread reply"))),
        "no Signal message for the copy"
    );
    // Ada was there all along: told the copy is done, she asks for it.
    until("Ada gets the copy", || old(&ada).len() == 70).await;
    let zed = Client::start(Arc::new(net.account("Zed")), opts()).await;
    s.bridge.client.invite(&sid, &zed.me(), true).await.unwrap();
    until("so does Zed, who joins now", || old(&zed).len() == 70).await;
    for c in [&ada, &zed] {
        let got = old(c);
        let bodies: Vec<String> = got.iter().map(|m| m.body.clone()).collect();
        assert_eq!(bodies, (0..70).map(|i| format!("old {i}")).collect::<Vec<_>>(), "in order");
        assert!(got.windows(2).all(|p| p[0].sent_at < p[1].sent_at));
        assert_eq!(got[5].sent_at, t0 + 5 * 60_000, "original times");
        assert_eq!(got[66].sent_at, got[65].sent_at + 1, "same millisecond, still in order");
        assert!(got.iter().all(|m| m.imported && m.webhook.as_deref() == Some(if m.body.trim_start_matches("old ").parse::<u64>().unwrap().is_multiple_of(2) { "Dee" } else { "Eve" })));
        assert_eq!(got[50].quote.as_ref().map(|q| q.sent_at), Some(t0 + 10 * 60_000), "replies point at what they answered");
        assert!(got.last().unwrap().sent_at < live);
    }
    let tid = s.bridge.state().guilds[&1].threads[&1003].id.clone();
    until("Ada has the old thread", || ada.thread_messages(&sid, &tid).iter().any(|m| m.body == "thread reply")).await;
    assert_eq!(ada.manifest(&sid).unwrap().threads[&tid].name, "Old plans");
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A picture for an emoji, as Fletcher writes one.
fn emoji_png(dir: &std::path::Path, id: u64, color: u32) -> String {
    let path = dir.join(format!("emoji-{id}.png"));
    std::fs::write(&path, guild_core::png::draw_emoji(32, color, guild_core::png::Face::Smile)).unwrap();
    path.to_string_lossy().into_owned()
}

/// A guild's emoji and stickers become the server's: named as ours (one
/// clashing with the server's own), with fallbacks official Signal shows,
/// one that moves still moving. They cross both ways in messages and
/// reactions, and the server's own fall back as before.
#[tokio::test]
async fn guild_emoji_become_the_servers() {
    use base64::Engine as _;
    use guild_core::client::NewEmoji;
    use guild_core::emoji::Segment;
    use guild_core::png::{bouncing_emoji, draw_emoji, Face};
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let me = s.bridge.client.me();
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let general = group_of(&r, "20");
    // One of the server's own, made on sigcord.
    s.bridge.client.upload_emoji(&sid, vec![NewEmoji { name: "owl".into(), image: draw_emoji(32, 0x8E6E53, Face::Eyes), fallback: "🦉".into() }]).await.unwrap();
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let linus = net.account("Linus");
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;

    let dance = bouncing_emoji(48, 0xFF6B6B, Face::Smile, 4);
    let a = s
        .call(
            "emoji_sync",
            json!({"guild": 1,
                "emoji": [
                    {"id": "501", "name": "PogChamp", "path": emoji_png(&dir, 501, 0x3D5AFE)},
                    {"id": "502", "name": "dance", "animated": true, "image": base64::engine::general_purpose::STANDARD.encode(&dance)},
                    {"id": "503", "name": "pepe_heart", "path": emoji_png(&dir, 503, 0xFF0000)},
                    {"id": "504", "name": "Owl", "path": emoji_png(&dir, 504, 0x00FF00)},
                    {"id": "505", "name": "locked", "available": false, "path": emoji_png(&dir, 505, 0)},
                ],
                "stickers": [
                    {"id": "601", "name": "Wave", "emoji": "wave", "format": "png", "path": emoji_png(&dir, 601, 0x123456)},
                    {"id": "602", "name": "Spinner", "format": "lottie"},
                ]}),
        )
        .await;
    assert_eq!((a["emoji"].as_u64(), a["stickers"].as_u64(), a["packs"].as_u64(), a["uploaded"].as_u64()), (Some(4), Some(1), Some(2), Some(2)), "{a}");
    assert_eq!(a["names"], json!({"501": "pogchamp", "502": "dance", "503": "pepe_heart", "504": "owl_2"}));
    assert_eq!(a["failed"][0]["id"], "602", "a Lottie sticker can't be had");
    until("Ada has them", || ada.manifest(&sid).is_some_and(|m| m.emoji.len() == 5)).await;
    let m = ada.manifest(&sid).unwrap();
    let e = |n: &str| m.emoji_named(n).unwrap().clone();
    assert_eq!([e("pepe_heart").fallback, e("pogchamp").fallback, e("owl_2").fallback, e("owl").fallback], ["❤️", "🙂", "🦉", "🦉"]);
    assert!(e("dance").animated && !e("pogchamp").animated, "it still moves");
    assert_eq!(e("pogchamp").pack, e("dance").pack, "one pack of emoji");
    assert_eq!(m.sticker_packs.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Guild emoji", "Guild stickers", "Guild emoji"], "the guild's first");
    let pog = e("pogchamp");
    assert_eq!(ada.backend().sticker_image(&pog.pack, pog.sticker_id).await.unwrap(), std::fs::read(dir.join("emoji-501.png")).unwrap());
    let wave = m.sticker_packs[1].pack.clone();
    assert_eq!(ada.backend().sticker_pack(&wave).await.unwrap().stickers[0].emoji, "👋", "a sticker stands for its emoji");

    // Discord → sigcord: the guild's emoji are ours; another guild's is its name.
    let p = s.call("post", json!({"channel": 20, "id": 100, "author": {"name": "Dee"}, "content": "gg <:PogChamp:501> <a:dance:502> <:elsewhere:999>"})).await;
    let at = p["sent_at"].as_u64().unwrap();
    let ada_sees = |sent_at: u64| ada.messages(&general, 50, None).into_iter().find(|m| m.sent_at == sent_at);
    let customs = |m: &guild_core::views::MessageView| m.segments.iter().filter(|g| matches!(g, Segment::Custom { .. })).count();
    until("Ada sees the guild's emoji", || ada_sees(at).is_some_and(|m| m.body == "gg :pogchamp: :dance: :elsewhere:" && customs(&m) == 2)).await;
    assert!(
        linus.drain().iter().any(|e| matches!(e, BackendEvent::Message { body, .. } if body == "🪝 Dee\ngg :pogchamp: :dance: :elsewhere:")),
        "official Signal shows their names"
    );
    s.call("edit", json!({"id": 100, "author": {"name": "Dee"}, "content": "gg <:pepe_heart:503>"})).await;
    until("and in an edit", || ada_sees(at).is_some_and(|m| m.body == "gg :pepe_heart:" && customs(&m) == 1)).await;

    let heart = |m: &guild_core::views::MessageView| m.reactions.iter().any(|r| r.emoji == ReactionEmoji::Custom("pepe_heart".into()));
    s.call("react", json!({"id": 100, "emoji": "<:pepe_heart:503>", "user": 7})).await;
    until("a Discord reaction with one is ours", || ada_sees(at).is_some_and(|m| heart(&m))).await;
    until("official Signal sees its fallback", || linus.drain().iter().any(|e| matches!(e, BackendEvent::Reaction { emoji, remove: false, .. } if emoji == "❤️"))).await;
    assert_eq!(s.call("react", json!({"id": 100, "emoji": "<:elsewhere:999>", "user": 7})).await["skipped"], "not an emoji Signal takes");
    s.call("react", json!({"id": 100, "emoji": "pepe_heart:503", "user": 7, "remove": true})).await;
    until("and taken back", || ada_sees(at).is_some_and(|m| !heart(&m))).await;

    // sigcord → Discord: the guild's as Discord's markup, the server's
    // own as before (text as it is, a reaction as its fallback).
    let dee = MessageRef { group: general, author: me.clone(), sent_at: at };
    ada.react(&dee, ReactionEmoji::Custom("dance".into()), true).await.unwrap();
    until("Discord gets the real one", || {
        s.said("reaction").iter().any(|e| e["emoji"] == "<a:dance:502>" && e["remove"] == false && e["custom"] == json!({"id": "502", "name": "dance", "animated": true}))
    })
    .await;
    ada.react(&dee, ReactionEmoji::Custom("owl".into()), true).await.unwrap();
    until("the server's own goes as its fallback", || s.said("reaction").iter().any(|e| e["emoji"] == "🦉" && e["remove"] == false)).await;
    ada.react(&dee, ReactionEmoji::Custom("dance".into()), false).await.unwrap();
    until("taking one back goes too", || s.said("reaction").iter().any(|e| e["emoji"] == "<a:dance:502>" && e["remove"] == true)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let sent: Vec<String> = s.said("reaction").iter().map(|e| e["emoji"].as_str().unwrap().to_string()).collect();
    assert!(sent.iter().all(|e| e == "<a:dance:502>" || e == "🦉"), "never the fallback Signal carries beside it: {sent:?}");

    ada.send_text(&general, "nice :dance: and :owl:", None).await.unwrap();
    until("Discord gets its markup", || s.said("message").iter().any(|m| m["content"] == "nice <a:dance:502> and :owl:")).await;
    let pog_sticker = guild_core::backend::Sticker { pack: pog.pack.clone(), sticker_id: pog.sticker_id, emoji: pog.fallback.clone() };
    ada.send_sticker(&general, pog_sticker).await.unwrap();
    until("an emoji sent as a sticker is the emoji", || s.said("message").iter().any(|m| m["content"] == "<:PogChamp:501>" && m["sticker"].is_null())).await;
    ada.send_sticker(&general, guild_core::backend::Sticker { pack: wave, sticker_id: 0, emoji: "👋".into() }).await.unwrap();
    until("a sticker of the guild's says which", || s.said("message").iter().any(|m| m["content"] == "[sticker Wave]" && m["sticker"] == json!({"id": "601", "name": "Wave"}))).await;
    let st = s.call("status", json!({})).await;
    assert_eq!(st["guilds"][0]["emoji"], json!({"emoji": 4, "stickers": 1, "packs": 2}));
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Emoji follow Discord's changes in as few uploads as can be: a rename
/// is only the manifest, a removal makes its pack again, new ones fill
/// the last pack, more than a pack holds take more packs, and the same
/// set again (even after a restart) uploads nothing.
#[tokio::test]
async fn emoji_follow_discord_in_few_uploads() {
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let bot_b = net.account("Bridge");
    let s = start(bot_b.clone(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let pic = emoji_png(&dir, 0, 0x3D5AFE);
    let one = |i: u64, name: &str| json!({"id": i, "name": name, "path": pic});
    let named = |i: u64| one(i, &format!("e{i}"));
    let sync = |emoji: Vec<Value>| json!({"guild": 1, "emoji": emoji});
    // The manifest's emoji packs, in order, with how many each holds.
    let packs = |s: &Side| {
        let m = s.bridge.client.manifest(&sid).unwrap();
        m.sticker_packs.iter().map(|p| (p.pack.pack_id.clone(), m.emoji.iter().filter(|e| e.pack == p.pack).count())).collect::<Vec<_>>()
    };
    let sizes = |s: &Side| packs(s).into_iter().map(|(_, n)| n).collect::<Vec<_>>();
    let uploads = |a: &Value| a["uploaded"].as_u64().unwrap();

    // 450: more than a pack holds (the mock refuses over 200, as Signal does).
    let all: Vec<Value> = (1000..1450).map(named).collect();
    let a = s.call("emoji_sync", sync(all.clone())).await;
    assert_eq!((uploads(&a), sizes(&s)), (3, vec![200, 200, 50]), "{a}");
    assert_eq!(net.sticker_packs_uploaded(), 3);
    let m = s.bridge.client.manifest(&sid).unwrap();
    assert!((1000..1450).all(|i| m.emoji_named(&format!("e{i}")).is_some()));
    let before = packs(&s);

    let a = s.call("emoji_sync", sync(all.clone())).await;
    assert_eq!((a["unchanged"].as_bool(), uploads(&a), net.sticker_packs_uploaded()), (Some(true), 0, 3), "the same set uploads nothing");

    // Renamed on Discord: the same sticker, under its new name.
    let mut renamed = all.clone();
    renamed[0] = one(1000, "Renamed");
    let was = s.bridge.client.manifest(&sid).unwrap().emoji_named("e1000").cloned().unwrap();
    let a = s.call("emoji_sync", sync(renamed.clone())).await;
    assert_eq!((uploads(&a), net.sticker_packs_uploaded(), packs(&s)), (0, 3, before.clone()), "a rename is only the manifest");
    let m = s.bridge.client.manifest(&sid).unwrap();
    let now = m.emoji_named("renamed").unwrap();
    assert_eq!((&now.pack, now.sticker_id, m.emoji_named("e1000").is_none()), (&was.pack, was.sticker_id, true));

    // Removed: its pack is made again without it; the others stay.
    let mut fewer = renamed.clone();
    fewer.remove(1);
    let a = s.call("emoji_sync", sync(fewer.clone())).await;
    assert_eq!((uploads(&a), sizes(&s)), (1, vec![200, 50, 199]));
    let kept: Vec<String> = packs(&s).into_iter().map(|(id, _)| id).collect();
    assert_eq!(kept[..2], [before[1].0.clone(), before[2].0.clone()]);
    assert!(s.bridge.client.manifest(&sid).unwrap().emoji_named("e1001").is_none());

    // Two more fill the small pack rather than start one.
    let mut more = fewer.clone();
    more.extend([named(1450), named(1451)]);
    let a = s.call("emoji_sync", sync(more.clone())).await;
    assert_eq!((uploads(&a), sizes(&s), net.sticker_packs_uploaded()), (1, vec![200, 199, 52], 5));

    // One sent without its picture waits for it.
    let mut nopic = more.clone();
    nopic.push(json!({"id": 2000, "name": "later"}));
    let a = s.call("emoji_sync", sync(nopic.clone())).await;
    assert_eq!((a["need"].clone(), uploads(&a)), (json!(["2000"]), 0));
    assert!(s.bridge.client.manifest(&sid).unwrap().emoji_named("later").is_none());
    *nopic.last_mut().unwrap() = one(2000, "later");
    let a = s.call("emoji_sync", sync(nopic.clone())).await;
    assert_eq!((uploads(&a), sizes(&s)), (1, vec![200, 199, 53]));

    // What was made is remembered across a restart.
    s.stop().await;
    let s = start(net.link_device(&bot_b), &dir).await;
    until("the bridge is back", || s.bridge.client.manifest(&sid).is_some()).await;
    let a = s.call("emoji_sync", sync(nopic)).await;
    assert_eq!((a["unchanged"].as_bool(), net.sticker_packs_uploaded()), (Some(true), 6));
    let p = s.call("post", json!({"channel": 20, "id": 100, "author": {"name": "Dee"}, "content": "<:later:2000>"})).await;
    let at = p["sent_at"].as_u64().unwrap();
    let general = group_of(&r, "20");
    until("still ours", || s.bridge.client.messages(&general, 10, None).iter().any(|m| m.sent_at == at && m.body == ":later:")).await;
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The codes, on signal-cli's own JSON rather than the mock network, which
/// hands over 1:1 messages whatever a backend would do with them.
#[tokio::test]
async fn takes_a_code_that_signal_cli_brings() {
    use guild_core::ids::dm_group;
    use guild_core::manifest::Permissions;
    use guild_signalcli::{SignalCliBackend, SignalCliOptions};
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let sent = dir.join("sent.jsonl");
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let o = SignalCliOptions {
        binary: "env".into(),
        prefix_args: vec![format!("FAKE_SIGNAL_SENT={}", sent.display()), "python3".into(), "-I".into(), fake],
        timeout: support::WAIT,
        direct: true,
        ..Default::default()
    };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let s = start_on(cli.clone(), &dir).await;
    let (bob, carol) = (Aci("00000000-0000-4000-8000-00000000000b".into()), Aci("00000000-0000-4000-8000-00000000000c".into()));
    let hall = s.bridge.client.create_server("Lantern Hall", None).await.unwrap();
    for who in [&bob, &carol] {
        s.bridge.client.invite(&hall, who, true).await.unwrap();
    }
    let role = s.bridge.client.create_role(&hall, "Keeper", 0, Permissions::MANAGE_SERVER, false).await.unwrap();
    s.bridge.client.set_role(&hall, &bob, &role, true).await.unwrap();

    let p = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}], "attach": "Lantern Hall"})).await;
    let code = p["pending"]["code"].as_str().unwrap().to_string();
    let say = |who: &Aci, at: u64, text: String| {
        let env = json!({"sourceUuid": who.0, "sourceDevice": 1, "timestamp": at, "dataMessage": {"timestamp": at, "message": text, "expiresInSeconds": 0, "viewOnce": false}});
        cli.call("fakeReceive", json!({"envelopes": [env]}), support::WAIT)
    };
    let told = |who: &Aci, what: &str| {
        let all = std::fs::read_to_string(&sent).unwrap_or_default();
        all.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).any(|m| m["to"] == who.0.as_str() && m["message"].as_str().is_some_and(|t| t.contains(what)))
    };
    say(&carol, 5, "hello there".into()).await.unwrap();
    say(&carol, 6, code.clone()).await.unwrap();
    until("Carol, who doesn't manage it, is told so", || told(&carol, "Only someone who can manage Lantern Hall")).await;
    assert!(s.bridge.attach_ok.lock().unwrap().is_empty());
    say(&bob, 7, code.to_lowercase()).await.unwrap();
    until("Bob's agreement is taken", || told(&bob, "may bridge into Lantern Hall now")).await;
    assert_eq!(s.bridge.attach_ok.lock().unwrap().get(&1), Some(&hall));
    for who in [&bob, &carol] {
        assert!(s.bridge.client.messages(&dm_group(who).unwrap(), 20, None).iter().all(|m| m.is_me), "what people write to the bridge isn't kept");
    }
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A guild bridged into a server that was there already (Lantern Hall,
/// Owen's), once Owen has let the bridge's account in with the rights it
/// needs and agreed by sending it a code: Discord's channels go to Lantern's
/// own of the same name (or the one named for them), the missing ones are
/// made, and nothing Lantern had is renamed, moved or re-permissioned. Nobody
/// else can agree for Lantern, one Lantern takes one guild, and unbridging
/// detaches it without deleting anything.
#[tokio::test]
async fn attaches_to_a_server_its_admins_let_it_into() {
    use guild_core::manifest::{ChannelKind, InviteMode, Permissions, Visibility};
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let s = start(account.clone(), &dir).await;
    let me = s.bridge.client.me();
    let owen = Client::start(Arc::new(net.account("Owen")), opts()).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let hall = owen.create_server("Lantern Hall", None).await.unwrap();
    let chat = owen.create_category(&hall, "Chat").await.unwrap();
    let town = owen.create_channel(&hall, "town-square", Some(chat.clone()), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let mods_role = owen.create_role(&hall, "Mods", 0, Permissions::KICK_MEMBERS, false).await.unwrap();
    owen.create_channel(&hall, "mods", Some(chat), ChannelKind::Text, Visibility::Roles([mods_role].into())).await.unwrap();
    owen.invite(&hall, &ada.me(), true).await.unwrap();
    let hall_before = owen.manifest(&hall).unwrap();
    let general = hall_before.channels.iter().find(|c| c.name == "general").unwrap().group.id;
    let town_group = hall_before.channel(&town).unwrap().group.id;

    let guild = |id: u64, name: &str| {
        json!({
            "guild": {"id": id, "name": name, "description": "Not Lantern's"},
            "categories": [{"id": 10, "name": "Text Channels"}, {"id": 11, "name": "Info", "position": 1}],
            "channels": [
                {"id": 20, "name": "general", "category": 10},
                {"id": 21, "name": "announcements", "kind": "news", "category": 11},
                {"id": 22, "name": "Lobby", "category": 10, "target": "Town-Square"},
                {"id": 23, "name": "staff", "category": 10, "private": true},
                {"id": 24, "name": "Voice", "kind": "voice"},
                {"id": 25, "name": "mods", "category": 10},
            ],
            "invite": true,
        })
    };
    let attach = |id: u64, name: &str, to: &str| {
        let mut g = guild(id, name);
        g["attach"] = json!(to);
        g
    };
    let err = |r: Result<Value, String>| r.unwrap_err();

    // Not in it yet; then in it, without the rights it needs.
    assert!(err(s.bridge.handle("mirror", attach(1, "Discord Guild", "Lantern Hall")).await).contains("isn't in a sigcord server called"));
    owen.invite(&hall, &me, true).await.unwrap();
    until("the bridge has Lantern", || s.bridge.client.manifest(&hall).is_some_and(|m| m.is_member(&me))).await;
    assert!(err(s.bridge.handle("mirror", attach(1, "Discord Guild", "Lantern Hall")).await).contains("Manage webhooks"));
    let role = owen.create_role(&hall, "Bridge", 0, Permissions(Permissions::MANAGE_WEBHOOKS.0 | Permissions::MANAGE_CHANNELS.0), false).await.unwrap();
    owen.set_role(&hall, &me, &role, true).await.unwrap();
    until("the bridge may make channels there, and is in them as a Signal admin", || {
        s.bridge.client.manifest(&hall).is_some_and(|m| m.permissions_of(&me).contains(Permissions::MANAGE_CHANNELS))
            && [general, town_group].iter().all(|g| net.group(g).is_some_and(|g| g.admins.contains(&me)))
    })
    .await;
    let hall_before = owen.manifest(&hall).unwrap();

    // Lantern's admins have to agree: a code, for someone who manages Lantern.
    let p = s.call("mirror", attach(1, "Discord Guild", "lantern hall")).await;
    let code = p["pending"]["code"].as_str().unwrap().to_string();
    assert_eq!((p["pending"]["server"].as_str(), p["pending"]["name"].as_str(), p["missing"].clone()), (Some(hall.0.as_str()), Some("Lantern Hall"), json!(["manage_roles", "manage_emoji"])));
    assert!(p.get("channels").is_none(), "nothing bridged yet");
    let other = s.call("mirror", attach(2, "Another Guild", "Lantern Hall")).await["pending"]["code"].as_str().unwrap().to_string();
    let dm = |c: &Client| guild_core::ids::dm_group(&me).map(|g| c.messages(&g, 20, None)).unwrap_or_default();
    let said_to = |c: &Client, what: &str| dm(c).iter().any(|m| !m.is_me && m.body.contains(what));
    ada.send_text(&guild_core::ids::dm_group(&me).unwrap(), &format!("sigcord attach {code}"), None).await.unwrap();
    until("Ada, who doesn't manage Lantern, is told so", || said_to(&ada, "Only someone who can manage Lantern Hall")).await;
    assert!(s.call("mirror", guild(1, "Discord Guild")).await["server"] != json!(hall.0), "still not attached: without attach, a server of its own");
    let own = s.bridge.state().guilds[&1].server.clone();
    s.call("unmirror", json!({"guild": 1})).await;
    owen.send_text(&guild_core::ids::dm_group(&me).unwrap(), &code.to_lowercase(), None).await.unwrap();
    until("Owen's agreement is taken", || said_to(&owen, "may bridge into Lantern Hall now")).await;
    // Agreed, but only a request to attach goes there.
    assert_eq!(s.call("mirror", guild(1, "Discord Guild")).await["server"], json!(own.0));
    s.call("unmirror", json!({"guild": 1})).await;

    // Attached: Lantern's channels by name, or as named; the rest made.
    let r = s.call("mirror", attach(1, "Discord Guild", "Lantern Hall")).await;
    assert_eq!((r["server"].as_str(), r["attached"].as_bool(), r["invite"].clone()), (Some(hall.0.as_str()), Some(true), Value::Null), "{r}");
    let ch = |k: &str| r["channels"][k].clone();
    assert_eq!((ch("20")["group"].as_str(), ch("20")["made"].as_bool()), (Some(general.to_base64().as_str()), Some(false)), "Lantern's #general");
    assert_eq!((ch("22")["channel"].as_str(), ch("22")["made"].as_bool()), (Some(town.0.as_str()), Some(false)), "#town-square, as named");
    assert_eq!(ch("21")["made"].as_bool(), Some(true), "#announcements is new");
    assert!(ch("23").is_null() && ch("24").is_null() && ch("25").is_null());
    let skipped: Vec<(String, String)> = r["skipped"].as_array().unwrap().iter().map(|x| (x["id"].as_str().unwrap().into(), x["why"].as_str().unwrap().into())).collect();
    assert!(skipped.iter().any(|(id, why)| id == "23" && why.contains("private")), "{skipped:?}");
    assert!(r["skipped"].as_array().unwrap().iter().any(|x| x["id"] == "23" && x["needs"] == "manage_roles"), "with what it takes, as it can't read a private one it makes");
    assert!(skipped.iter().any(|(id, why)| id == "25" && why.contains("can't post")), "{skipped:?}");
    until("Owen has the bridge's changes", || owen.manifest(&hall).is_some_and(|m| m.channels.iter().any(|c| c.name == "announcements") && m.bridges.iter().any(|b| b.host == me))).await;
    let after = owen.manifest(&hall).unwrap();
    for c in hall_before.channels.iter() {
        assert_eq!(after.channel(&c.id), Some(c), "#{} is as Lantern left it", c.name);
    }
    for c in &hall_before.categories {
        assert!(after.categories.contains(c), "category {} is as Lantern left it", c.name);
    }
    assert_eq!((after.name.as_str(), after.description.as_str(), after.invites), ("Lantern Hall", "", InviteMode::Off), "never renamed, link left alone");
    let news = after.channels.iter().find(|c| c.name == "announcements").unwrap();
    assert_eq!((news.kind, after.categories.iter().find(|k| Some(&k.id) == news.category.as_ref()).map(|k| k.name.as_str())), (ChannelKind::Announcement, Some("Info")));
    assert!(after.bridges.iter().any(|b| b.host == me));
    let gs = s.bridge.state().guilds[&1].clone();
    assert!(gs.attached && gs.channels[&20].attached && !gs.channels[&21].attached && gs.made_categories.contains(&11) && !gs.made_categories.contains(&10));
    let st = s.call("status", json!({})).await["guilds"].as_array().unwrap().iter().find(|g| g["guild"] == "1").cloned().unwrap();
    assert_eq!((st["attached"].as_bool(), st["invite"].clone()), (Some(true), Value::Null), "Lantern's link is Lantern's: off here");

    // Without Manage emoji, Lantern's emoji stay Lantern's alone.
    let e = err(s.bridge.handle("emoji_sync", json!({"guild": 1, "emoji": []})).await);
    assert!(e.contains("Manage emoji"), "{e}");

    // It bridges both ways there.
    until("Ada is in #general", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()))).await;
    let at = s.call("post", json!({"channel": 20, "id": 100, "author": {"name": "Dee"}, "content": "hi Lantern"})).await["sent_at"].as_u64().unwrap();
    until("Ada sees it as Dee", || ada.messages(&general, 50, None).iter().any(|m| m.sent_at == at && m.webhook.as_deref() == Some("Dee"))).await;
    let hers = ada.send_text(&general, "hi Discord", None).await.unwrap();
    until("hers goes to Discord", || s.said("message").iter().any(|m| m["content"] == "hi Discord" && m["channel"] == "20")).await;
    // Where its own channel begins the bridge knows; in #general people may
    // have written before it came.
    let news_group = news.group.id;
    let begins = async |who: &str| {
        let c = Client::start(Arc::new(net.account(who)), opts()).await;
        owen.invite(&hall, &c.me(), true).await.unwrap();
        // The Signal groups come before the server: until then a channel is a
        // group like any other, with nothing to ask for.
        until("they have the server", || c.manifest(&hall).is_some()).await;
        for (g, above) in [(news_group, Above::Start), (general, Above::More)] {
            until("they're in the channel", || c.group_info(&g).is_some_and(|i| i.members.contains(&c.me()))).await;
            c.open_chat(&g);
            until("they have the bridge's answer", || c.above(&g) != Above::Asking).await;
            assert_eq!(c.above(&g), above, "{who}");
        }
    };
    begins("Zed").await;
    // A Discord moderator doesn't take a Lantern member's message down.
    until("its Discord id is kept", || s.bridge.store.discord_of(&general, hers, Some(&ada.me())).unwrap().is_some()).await;
    let id = s.bridge.store.discord_of(&general, hers, Some(&ada.me())).unwrap().unwrap();
    assert!(s.call("delete", json!({"id": id})).await["skipped"].is_string());
    // Mirrored again (the guild renamed): still nothing of Lantern's changed.
    s.call("mirror", guild(1, "Renamed Guild")).await;
    assert_eq!(owen.manifest(&hall).unwrap().name, "Lantern Hall");

    // One guild per server; an attached guild stays where it is.
    owen.send_text(&guild_core::ids::dm_group(&me).unwrap(), &other, None).await.unwrap();
    until("the second guild is turned away", || said_to(&owen, "bridged to another Discord server already")).await;
    assert!(err(s.bridge.handle("mirror", attach(1, "Discord Guild", &own.0)).await).contains("already"));
    // It knows so of a server that an earlier version bridged into, which
    // didn't say which channels were there.
    s.bridge.client.set_there_before(Default::default());
    s.stop().await;
    let s = start(account, &dir).await;
    begins("Yan").await;

    // Unbridged: detached, nothing deleted; what the bridge made is named.
    let u = s.call("unmirror", json!({"guild": 1})).await;
    assert_eq!((u["detached"].as_bool(), u["made"].clone()), (Some(true), json!(["announcements"])));
    assert!(!s.bridge.state().guilds.contains_key(&1));
    let left = owen.manifest(&hall).unwrap();
    assert!(left.channels.iter().any(|c| c.name == "announcements") && left.channel(&town).is_some() && net.group(&general).is_some());
    until("each channel is told", || ada.messages(&general, 50, None).iter().any(|m| m.body.contains("no longer bridged"))).await;
    // Attaching again asks Lantern again.
    assert!(s.call("mirror", attach(1, "Discord Guild", "Lantern Hall")).await.get("pending").is_some());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bridge's own servers (`own.rs`): listed with what deleting each
/// would say, and deleted only once the bridge made it, nothing bridges
/// into it and nobody else is in it (or `force`). Its records go with it,
/// so the guild mirrored again makes a new server.
#[tokio::test]
async fn deletes_only_its_own_servers_it_is_done_with() {
    let dir = tmp();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let me = s.bridge.client.me();
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let owen = Client::start(Arc::new(net.account("Owen")), opts()).await;
    let guild = |id: u64, name: &str| json!({"guild": {"id": id, "name": name}, "channels": [{"id": id * 10, "name": "general"}], "invite": true});
    let one = ServerId(s.call("mirror", guild(1, "Guild")).await["server"].as_str().unwrap().into());
    let two = ServerId(s.call("mirror", guild(2, "Quiet Guild")).await["server"].as_str().unwrap().into());
    s.bridge.client.invite(&one, &ada.me(), true).await.unwrap();
    until("Ada is in Guild", || ada.manifest(&one).is_some()).await;
    // Owen's server, handed to the bridge: owned, never made.
    let hall = owen.create_server("Lantern Hall", None).await.unwrap();
    owen.invite(&hall, &me, true).await.unwrap();
    until("the bridge is in Lantern", || s.bridge.client.manifest(&hall).is_some_and(|m| m.is_member(&me))).await;
    owen.transfer_ownership(&hall, &me).await.unwrap();
    until("the bridge owns Lantern", || s.bridge.client.manifest(&hall).is_some_and(|m| m.owner == me)).await;
    // Ada's, which the bridge is only in.
    let ada_s = ada.create_server("Ada's", None).await.unwrap();
    ada.invite(&ada_s, &me, true).await.unwrap();
    until("the bridge is in Ada's", || s.bridge.client.manifest(&ada_s).is_some()).await;

    let listed = s.bridge.own_servers().await.unwrap();
    let entry = |sid: &ServerId| listed["servers"].as_array().unwrap().iter().find(|e| e["server"] == sid.0.as_str()).cloned();
    assert!(entry(&ada_s).is_none(), "not the bridge's: {listed}");
    let e1 = entry(&one).unwrap();
    assert_eq!((e1["name"].as_str(), e1["members"].as_u64(), e1["channels"].as_u64()), (Some("Guild"), Some(1), Some(1)), "{e1}");
    assert_eq!((e1["guilds"].clone(), e1["made"].as_bool(), e1["live"].as_u64(), e1["pni"].as_bool()), (json!(["1"]), Some(true), Some(1), Some(false)));
    assert!(e1["refusal"].as_str().unwrap().contains("still bridges 1 channel into Guild"), "{e1}");
    let e2 = entry(&two).unwrap();
    assert_eq!((e2["members"].as_u64(), e2["guilds"].clone()), (Some(0), json!(["2"])));
    let eh = entry(&hall).unwrap();
    assert_eq!((eh["made"].as_bool(), eh["guilds"].clone()), (Some(false), json!([])));
    assert!(eh["refusal"].as_str().unwrap().contains("no record of making Lantern Hall"), "{eh}");

    let refused = |r: Result<Value, String>| r.unwrap_err();
    assert!(refused(s.bridge.delete_own_server(&ada_s.0, true).await).contains("doesn't own Ada's"));
    assert!(refused(s.bridge.delete_own_server("no-such-server", true).await).contains("isn't in a server with that id"));
    assert!(refused(s.bridge.delete_own_server(&hall.0, true).await).contains("no record"));
    assert!(refused(s.bridge.delete_own_server(&one.0, true).await).contains("stop bridging it first"), "force doesn't skip that");
    // A guild attached to a server the bridge came to own: still not its.
    let mut st = s.bridge.state();
    let mut rec = st.guilds[&2].clone();
    rec.server = hall.clone();
    rec.attached = true;
    rec.channels.values_mut().for_each(|c| c.off = true);
    st.guilds.insert(3, rec);
    s.bridge.save(st).unwrap();
    assert!(refused(s.bridge.delete_own_server(&hall.0, true).await).contains("was there before the bridge"));
    assert!(s.bridge.client.manifest(&hall).is_some() && net.group(&s.bridge.client.manifest(&hall).unwrap().control_group.id).is_some_and(|g| g.members.contains(&owen.me())));

    // Unbridged, but Ada's still there: only with force.
    s.call("unmirror", json!({"guild": 1})).await;
    let e = refused(s.bridge.delete_own_server(&one.0, false).await);
    assert!(e.contains("Guild has 1 other member") && e.contains("force"), "{e}");
    let mut saw = ada.subscribe();
    let d = s.bridge.delete_own_server(&one.0, true).await.unwrap();
    assert_eq!(d, json!({"deleted": one.0, "name": "Guild", "finished": true, "forgot": ["1"]}));
    assert!(s.bridge.client.manifest(&one).is_none() && !s.bridge.state().guilds.contains_key(&1));
    until("Ada sees it go", || ada.manifest(&one).is_none()).await;
    let mut told = vec![];
    while let Ok(c) = saw.try_recv() {
        if let guild_core::Change::Notice { text } = c {
            told.push(text);
        }
    }
    assert!(told.iter().any(|t| t.ends_with(" deleted Guild.")), "{told:?}");
    assert!(refused(s.bridge.delete_own_server(&one.0, true).await).contains("deleted already"));

    // Alone in it, unbridged: no force needed. Its attach agreement goes too.
    s.call("unmirror", json!({"guild": 2})).await;
    s.bridge.attach_ok.lock().unwrap().insert(9, two.clone());
    assert_eq!(s.bridge.delete_own_server(&two.0, false).await.unwrap()["forgot"], json!(["2"]));
    assert!(s.bridge.attach_ok.lock().unwrap().is_empty() && s.bridge.store.attach_ok().unwrap().is_empty());
    let left = s.bridge.own_servers().await.unwrap();
    assert_eq!(left["servers"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect::<Vec<_>>(), vec!["Lantern Hall"]);

    // Mirrored again: a new server, not an error about the old one.
    let again = s.call("mirror", guild(1, "Guild")).await;
    assert!(again["server"] != json!(one.0) && s.bridge.client.manifest(&ServerId(again["server"].as_str().unwrap().into())).is_some());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The server the bridge made while it took its PNI for itself (see
/// DESIGN.md, Deleting a server, Made under our PNI), played by an
/// account standing for that PNI: it mirrors a guild, then puts the
/// bridge's ACI in the server's groups as their only member and admin,
/// as Signal had them, and goes. The bridge, itself again and knowing
/// its PNI, lists the server as its own, and deletes it once nothing
/// bridges into it and nobody else is in it: no deletion sent (nobody
/// is there), its groups left and its records forgotten. Its own
/// servers are as before.
#[tokio::test]
async fn deletes_a_server_it_made_under_its_pni() {
    let dir = tmp();
    let net = MockNetwork::new();
    let as_pni = net.account("Bridge");
    let pni = as_pni.me();
    let account = net.account("Bridge").with_pni(pni.clone());
    let me = account.me();
    let old = start(as_pni.clone(), &dir).await;
    let channels = json!([{"id": 70, "name": "general"}, {"id": 71, "name": "lore"}]);
    let made = old.call("mirror", json!({"guild": {"id": 7, "name": "The Spire"}, "channels": channels, "invite": true})).await;
    let spire = ServerId(made["server"].as_str().unwrap().into());
    let lore = group_of(&made, "71");
    let m = old.bridge.client.manifest(&spire).unwrap();
    assert_eq!((m.owner.clone(), m.members.keys().cloned().collect::<Vec<_>>()), (pni.clone(), vec![pni.clone()]));
    let control = m.control_group.id;
    let groups: Vec<GroupId> = std::iter::once(control).chain(m.channels.iter().map(|c| c.group.id)).collect();
    assert_eq!(groups.len(), 3);
    old.stop().await;
    for g in &groups {
        let change = guild_core::backend::GroupChange { add_members: vec![me.clone()], make_admin: vec![me.clone()], ..Default::default() };
        as_pni.update_group(g, change).await.unwrap();
        as_pni.leave_group(g).await.unwrap();
    }
    assert!(net.group(&control).is_some_and(|g| g.invite_link.is_some()), "its link is on");

    let s = start(account.clone(), &dir).await;
    let alone = |s: &Side| groups.iter().all(|g| s.bridge.client.group_info(g).is_some_and(|i| i.members == [me.clone()].into()));
    until("the bridge finds itself alone in The Spire's groups", || alone(&s)).await;
    let ours = ServerId(s.call("mirror", json!({"guild": {"id": 8, "name": "Guild"}, "channels": [{"id": 80, "name": "general"}]})).await["server"].as_str().unwrap().into());
    let listed = s.bridge.own_servers().await.unwrap();
    let entry = |listed: &Value, sid: &ServerId| listed["servers"].as_array().unwrap().iter().find(|e| e["server"] == sid.0.as_str()).cloned().unwrap();
    let e = entry(&listed, &spire);
    assert_eq!((e["name"].as_str(), e["pni"].as_bool(), e["members"].as_u64(), e["channels"].as_u64()), (Some("The Spire"), Some(true), Some(0), Some(2)), "{e}");
    assert_eq!((e["guilds"].clone(), e["made"].as_bool(), e["live"].as_u64()), (json!(["7"]), Some(true), Some(2)));
    assert!(e["refusal"].as_str().unwrap().contains("still bridges 2 channels into The Spire"), "{e}");
    let o = entry(&listed, &ours);
    assert_eq!((o["pni"].as_bool(), o["members"].as_u64()), (Some(false), Some(0)), "{o}");
    assert!(o["refusal"].as_str().unwrap().contains("still bridges 1 channel into Guild"), "{o}");
    let refused = |r: Result<Value, String>| r.unwrap_err();
    assert!(refused(s.bridge.delete_own_server(&spire.0, true).await).contains("stop bridging it first"));

    // Unbridged, but Ada's invited to #lore: not even with force.
    s.call("unmirror", json!({"guild": 7})).await;
    let ada = net.account("Ada");
    net.invite_pending(&lore, &ada.me());
    until("the bridge sees Ada invited", || s.bridge.client.group_info(&lore).is_some_and(|i| i.pending.contains(&ada.me()))).await;
    let why = "The Spire: the Signal group of #lore has 1 other in it (members, invited or asking to join).";
    assert_eq!(entry(&s.bridge.own_servers().await.unwrap(), &spire)["refusal"], why);
    for force in [false, true] {
        assert_eq!(refused(s.bridge.delete_own_server(&spire.0, force).await), why);
    }
    assert!(s.bridge.client.manifest(&spire).is_some() && net.group(&lore).is_some_and(|g| g.members.contains(&me)));

    // Nobody else: deleted.
    account.update_group(&lore, guild_core::backend::GroupChange { remove_members: vec![ada.me()], ..Default::default() }).await.unwrap();
    until("the bridge sees her gone", || s.bridge.client.group_info(&lore).is_some_and(|i| i.pending.is_empty())).await;
    let d = s.bridge.delete_own_server(&spire.0, false).await.unwrap();
    assert_eq!(d, json!({"deleted": spire.0, "name": "The Spire", "finished": true, "forgot": ["7"]}));
    for g in &groups {
        let g = net.group(g).unwrap();
        assert!(g.members.is_empty() && g.pending.is_empty() && g.invite_link.is_none(), "left, its link off: {g:?}");
    }
    let mut r = control::Reassembler::default();
    let said: Vec<control::ControlEvent> =
        net.log().into_iter().filter(|(g, a, _)| g == &control && a == &me).filter_map(|(_, a, body)| r.push(&a, &body, now_ms()).ok().flatten()).collect();
    assert!(!said.iter().any(|e| matches!(e, control::ControlEvent::Delta { .. } | control::ControlEvent::Manifest { .. })), "no deletion went out: {said:?}");
    assert!(s.bridge.client.manifest(&spire).is_none() && !s.bridge.state().guilds.contains_key(&7));
    assert_eq!(s.bridge.client.deleted_server(&spire).map(|d| (d.owner, d.finishing.is_none())), Some((pni.clone(), true)));
    let left = s.bridge.own_servers().await.unwrap();
    assert_eq!(left["servers"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect::<Vec<_>>(), vec!["Guild"]);
    assert!(refused(s.bridge.delete_own_server(&spire.0, false).await).contains("deleted already"));
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bridge says which channels it carries (`channels.rs`), so our apps
/// can mark them: when a guild is mirrored, attached or unbridged, and at
/// the start for one bridged before it said. One edit when that changes,
/// none when it doesn't.
#[tokio::test]
async fn says_which_channels_are_bridged() {
    let dir = tmp();
    let net = MockNetwork::new();
    let s = start(net.account("Bridge"), &dir).await;
    let me = s.bridge.client.me();
    let guild = json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}, {"id": 21, "name": "ideas", "kind": "forum"}, {"id": 22, "name": "Lounge", "kind": "voice"}]});
    let r = s.call("mirror", guild.clone()).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    let said = |c: &Client, sid: &ServerId| {
        let m = c.manifest(sid).unwrap();
        let list = m.bridges.iter().find(|b| b.host == me)?.channels.clone()?;
        let mut names: Vec<String> = list.iter().map(|c| m.channel(c).unwrap().name.clone()).collect();
        names.sort();
        Some(names)
    };
    let version = || s.bridge.client.manifest(&sid).unwrap().version;
    let all = Some(vec!["general".to_string(), "ideas".into()]);
    assert_eq!(said(&s.bridge.client, &sid), all);

    let v = version();
    s.bridge.say_all_channels().await;
    assert_eq!(version(), v, "nothing to say at a start when it's said");
    s.call("unmirror", json!({"guild": 1, "channels": [20]})).await;
    assert_eq!((said(&s.bridge.client, &sid), version()), (Some(vec!["ideas".into()]), v + 1));
    s.call("unmirror", json!({"guild": 1, "channels": [20]})).await;
    assert_eq!(version(), v + 1);
    s.call("unmirror", json!({"guild": 1})).await;
    assert_eq!(said(&s.bridge.client, &sid), Some(vec![]), "nothing bridged, and it says that");
    s.call("mirror", guild).await;
    assert_eq!(said(&s.bridge.client, &sid), all);

    // As a bridge from before this left it.
    s.bridge.client.edit(&sid, |m| {
        m.bridges[0].channels = None;
        Ok(())
    })
    .await
    .unwrap();
    let v = version();
    s.bridge.say_all_channels().await;
    assert_eq!((said(&s.bridge.client, &sid), version()), (all, v + 1), "said at the start, in one edit");

    // In a server of someone else's: what's bridged there, and not what it
    // has besides. Detached, nothing.
    let owen = Client::start(Arc::new(net.account("Owen")), opts()).await;
    let hall = owen.create_server("Lantern Hall", None).await.unwrap();
    owen.create_channel(&hall, "lounge", None, ChannelKind::Text, guild_core::manifest::Visibility::Everyone).await.unwrap();
    owen.invite(&hall, &me, true).await.unwrap();
    let role = owen.create_role(&hall, "Bridge", 0, Permissions(Permissions::MANAGE_WEBHOOKS.0 | Permissions::MANAGE_CHANNELS.0), false).await.unwrap();
    owen.set_role(&hall, &me, &role, true).await.unwrap();
    let general = owen.manifest(&hall).unwrap().channels.iter().find(|c| c.name == "general").unwrap().group.id;
    until("the bridge may bridge there", || {
        s.bridge.client.manifest(&hall).is_some_and(|m| m.permissions_of(&me).contains(Permissions::MANAGE_CHANNELS)) && net.group(&general).is_some_and(|g| g.admins.contains(&me))
    })
    .await;
    s.bridge.attach_ok.lock().unwrap().insert(2, hall.clone());
    s.call("mirror", json!({"guild": {"id": 2, "name": "Another"}, "attach": "Lantern Hall", "channels": [{"id": 30, "name": "general"}, {"id": 31, "name": "news"}]})).await;
    until("Owen's app knows", || said(&owen, &hall) == Some(vec!["general".into(), "news".into()])).await;
    s.call("unmirror", json!({"guild": 2})).await;
    until("and that it's over", || said(&owen, &hall) == Some(vec![])).await;
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
