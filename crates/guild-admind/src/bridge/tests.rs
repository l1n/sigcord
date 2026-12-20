//! The bridge on the mock Signal network, driven as Fletcher drives it,
//! with a fake Fletcher answering its requests.
//!
//! Cast: the bridge's own account; `ada` runs sigcord; `linus` has only
//! Signal's app (we read his raw events).

use super::*;
use guild_core::backend::{Backend, BackendEvent};
use guild_core::client::ClientOptions;
use guild_core::control::ReactionEmoji;
use guild_core::mock::{MockBackend, MockNetwork};
use std::sync::{Arc, Weak};
use tokio::task::JoinHandle;

#[path = "../../../guild-core/tests/support/mod.rs"]
mod support;
use support::until;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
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
    let (tap_tx, tap_rx) = mpsc::unbounded_channel();
    let o = ClientOptions { data_dir: Some(dir.to_path_buf()), save_interval: Duration::from_millis(50), ..opts() };
    let client = Client::start(Arc::new(tap::Tap::new(Arc::new(backend), tap_tx)), o).await;
    let store = Store::open(&dir.join("bridge.redb")).unwrap();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    let bridge = Arc::new(Bridge::new(client, store, out_tx, dir.join("outbox")).unwrap());
    let lines: Lines = Default::default();
    let (l, weak): (Lines, Weak<Bridge>) = (lines.clone(), Arc::downgrade(&bridge));
    let fletcher = tokio::spawn(async move {
        let mut next = 9000;
        while let Some(line) = out_rx.recv().await {
            let Ok(Line::Request { id, op, data }) = parse_line(&line) else { panic!("bad line {line}") };
            if let (Some(id), "message", Some(b)) = (id, op.as_str(), weak.upgrade()) {
                next += 1;
                b.answered(id, Ok(json!({"id": next.to_string()})));
            }
            l.lock().unwrap().push((op, data));
        }
    });
    let b = bridge.clone();
    let events = tokio::spawn(async move { b.events(tap_rx).await });
    Side { bridge, lines, tasks: vec![fletcher, events] }
}

impl Side {
    async fn call(&self, op: &str, data: Value) -> Value {
        self.bridge.handle(op, data).await.unwrap_or_else(|e| panic!("{op}: {e}"))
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
