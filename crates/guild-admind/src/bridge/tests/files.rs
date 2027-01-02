//! Copied messages' files, against a stand-in for Signal's servers
//! (guild-signalcli's tests/support/signal_files.rs): what members get are
//! attachments they can open, though no message was ever sent.

use super::signal_files::{signal_cli_folder, Bad, SignalFiles};
use super::*;
use guild_core::backend::Attachment;
use guild_core::png::{draw_emoji, Face};
use guild_signalcli::uploads::{seal, Pace, Pointer};
use std::path::Path;

/// Where a photo was taken, as it's written into one.
const PLACE: &[u8] = b"+00.1234+000.5678+010.000/";

pub(super) fn photo() -> Vec<u8> {
    draw_emoji(64, 0x3D5AFE, Face::Smile)
}

/// The photo as it came from a camera.
fn with_place() -> Vec<u8> {
    [&photo()[..], PLACE].concat()
}

fn quick() -> Pace {
    Pace { gap: Duration::from_millis(1), bytes: 1 << 40, waits: vec![Duration::from_millis(5)] }
}

pub(super) fn uploader(net: &SignalFiles, dir: &Path, me: &Aci) -> Option<Uploader> {
    signal_cli_folder(&dir.join("signal-cli"), &me.0);
    Some(Uploader::new(net.servers(), Some(dir.join("signal-cli")), me.clone(), quick()).unwrap())
}

/// A file as Fletcher writes one for the bridge.
pub(super) fn written(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let path = dir.join("outbox").join(format!("fl-{}-{name}", uuid::Uuid::new_v4().simple()));
    std::fs::write(&path, bytes).unwrap();
    path.to_string_lossy().into_owned()
}

fn on(id: u64, name: &str) -> Value {
    json!({"id": id.to_string(), "filename": name, "size": 2048, "url": format!("https://discord.example/{id}")})
}

fn digest(a: &Attachment) -> Vec<u8> {
    Pointer::of(&a.id).unwrap().digest.unwrap()
}

/// The user's wish, end to end: an old photo, document and voice message
/// arrive as such with those who were there and who joins later, each in its
/// place on its message, without where the photo was taken. The one that
/// couldn't go is a link, and Signal's own app hears nothing.
#[tokio::test]
async fn old_files_arrive_as_attachments() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let signal = SignalFiles::start(3, &account.me().0).await;
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), |_, _| None).await;
    assert_eq!(s.bridge.hello().await, json!({"aci": account.me().0, "max_file": seal::max_len(), "files": {"gap": 0.001, "rate": 1u64 << 40}}));
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let ada = Client::start(Arc::new(net.account("Ada")), opts()).await;
    let linus = net.account("Linus");
    s.bridge.client.invite(&sid, &ada.me(), true).await.unwrap();
    s.bridge.client.invite(&sid, &linus.me(), false).await.unwrap();
    until("both are in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()) && g.members.contains(&linus.me()))).await;
    linus.drain();

    let give = |id: u64, message: u64, name: &str, bytes: &[u8], voice: bool| json!({"id": id, "message": message, "filename": name, "path": written(&dir, name, bytes), "voice": voice});
    // Not in the order they're on the message.
    s.call("file", give(72, 1001, "Minutes of May.pdf", b"%PDF-1.4 owls", false)).await;
    s.call("file", give(71, 1001, "IMG_0001.png", &with_place(), false)).await;
    signal.state().bad.extend([Bad::Form(500, None), Bad::Form(500, None)]);
    let e = s.bridge.handle("file", give(73, 1001, "barn.zip", b"PK owls", false)).await.unwrap_err();
    assert_eq!(e, "asking to upload: HTTP 500");
    s.call("file", give(74, 1002, "voice-message.ogg", b"hoo, hoo", true)).await;
    let items = json!([
        {"id": 1001, "author": {"name": "Dee"}, "content": "", "files": [on(71, "IMG_0001.png"), on(73, "barn.zip"), on(72, "Minutes of May.pdf")]},
        {"id": 1002, "author": {"name": "Eve"}, "content": "listen", "files": [on(74, "voice-message.ogg")]},
    ]);
    assert_eq!(s.call("history", json!({"channel": 20, "items": items, "done": true})).await["added"], 2);

    let zed = Client::start(Arc::new(net.account("Zed")), opts()).await;
    s.bridge.client.invite(&sid, &zed.me(), true).await.unwrap();
    let old = |c: &Client| c.messages(&general, 50, None).into_iter().filter(|m| m.imported).collect::<Vec<_>>();
    until("Ada has the copy", || old(&ada).len() == 2).await;
    until("so has Zed, who joined later", || old(&zed).len() == 2).await;
    for c in [&ada, &zed] {
        let got = old(c);
        assert_eq!(got[0].body, "📎 barn.zip (2.0 KB): https://discord.example/73", "nothing's said of those that came along");
        let of = |a: &Attachment| (a.content_type.clone(), a.file_name.clone(), a.size, a.width, a.voice);
        assert_eq!(
            got[0].attachments.iter().map(of).collect::<Vec<_>>(),
            [("image/png".into(), None, photo().len() as u64, 64, false), ("application/pdf".into(), Some("Minutes of May.pdf".into()), 13, 0, false)]
        );
        assert_eq!(got[1].body, "listen");
        assert_eq!(got[1].attachments.iter().map(of).collect::<Vec<_>>(), [("audio/ogg".into(), Some("voice-message.ogg".into()), 8, 0, true)]);
        // As their app opens one: through the pointer alone.
        let open = s.bridge.uploads.as_ref().unwrap();
        assert!(open.download(&got[0].attachments[0].id).await.unwrap() == photo(), "the photo, without its place");
        assert_eq!(open.download(&got[0].attachments[1].id).await.unwrap(), b"%PDF-1.4 owls");
    }
    assert!(!linus.drain().iter().any(|e| matches!(e, BackendEvent::Message { .. })), "nothing was sent to the channel");
    assert_eq!(signal.state().wrong, Vec::<String>::new());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A copy that stopped goes on: what's copied or uploaded already is known
/// after a restart, and nothing goes up twice. An edit on Discord keeps the
/// link of a file that couldn't go. What opened a deleted message's files is
/// forgotten.
#[tokio::test]
async fn files_go_up_once() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let signal = SignalFiles::start(2, &account.me().0).await;
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), |_, _| None).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let general = group_of(&r, "20");
    let give = |id: u64, message: u64| json!({"id": id, "message": message, "filename": "owl.png", "path": written(&dir, "owl.png", &photo())});
    let item = |id: u64, files: Value| json!({"channel": 20, "items": [{"id": id, "author": {"name": "Dee"}, "content": "an owl", "files": files}]});
    s.call("file", give(71, 1001)).await;
    s.call("history", item(1001, json!([on(71, "owl.png"), on(72, "barn.zip")]))).await;
    s.call("file", give(73, 1002)).await;
    s.stop().await;

    let s = start_with(Arc::new(net.link_device(&account)), &dir, uploader(&signal, &dir, &account.me()), |_, _| None).await;
    until("the bridge is back", || !s.bridge.client.messages(&general, 5, None).is_empty()).await;
    assert_eq!(s.call("files", json!({"messages": ["1001", "1002", 1003]})).await, json!({"done": ["1001"], "have": ["73"]}));
    for (id, message) in [(73, 1002), (72, 1001)] {
        assert_eq!(s.call("file", give(id, message)).await, json!({"again": true}));
    }
    assert_eq!(signal.state().forms.len(), 2, "one each");
    let old = |id: &str| s.bridge.client.messages(&general, 50, None).into_iter().find(|m| m.body.starts_with(id)).unwrap();
    s.call("edit", json!({"id": 1001, "author": {"name": "Dee"}, "content": "two owls", "files": [on(71, "owl.png"), on(72, "barn.zip")]})).await;
    let m = old("two owls");
    assert_eq!((m.body.as_str(), m.attachments.len()), ("two owls\n📎 barn.zip (2.0 KB): https://discord.example/72", 1));
    assert_eq!(s.bridge.store.files(1001).unwrap().len(), 1);
    s.call("delete", json!({"id": 1001})).await;
    assert!(s.bridge.store.files(1001).unwrap().is_empty());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without signal-cli's account at hand (or from an older Fletcher), old
/// files are links, and nothing says they could be given.
#[tokio::test]
async fn without_a_login_files_are_links() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let signal = SignalFiles::start(2, &account.me().0).await;
    let up = Uploader::new(signal.servers(), Some(dir.join("nothing-here")), account.me(), quick()).unwrap();
    let s = start_with(Arc::new(account.clone()), &dir, Some(up), |_, _| None).await;
    assert_eq!(s.bridge.hello().await.as_object().unwrap().keys().collect::<Vec<_>>(), ["aci", "max_file"]);
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let general = group_of(&r, "20");
    let items = json!([{"id": 1001, "author": {"name": "Dee"}, "content": "an owl", "links": [on(71, "owl.png")]}, {"id": 1002, "author": {"name": "Dee"}, "content": "two", "files": [on(72, "owl.png")]}]);
    s.call("history", json!({"channel": 20, "items": items})).await;
    let got = s.bridge.client.messages(&general, 5, None);
    let bodies: Vec<&str> = got.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(bodies, ["an owl\n📎 owl.png (2.0 KB): https://discord.example/71", "two\n📎 owl.png (2.0 KB): https://discord.example/72"]);
    assert!(got.iter().all(|m| m.attachments.is_empty()) && signal.state().asked.is_empty());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file Signal has deleted is had again from Discord, as the very bytes
/// that went up: cleaned the same way, so they match the digest in the
/// message. Any other file, one Discord has lost, and one that isn't on that
/// message are nothing.
#[tokio::test]
async fn a_deleted_file_is_had_again() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let signal = SignalFiles::start(3, &account.me().0).await;
    let fetch = |outbox: &Path, ask: &Value| {
        assert_eq!((ask["channel"].as_str(), ask["id"].as_str()), (Some("20"), Some("1001")));
        let bytes = match ask["file"].as_str().unwrap() {
            "71" => with_place(),
            // Discord makes this one anew each time it's asked, say.
            "72" => draw_emoji(64, 0xFF0000, Face::Eyes),
            _ => return None,
        };
        // Under another name than the first time.
        let path = outbox.join("fl-again");
        std::fs::write(&path, bytes).unwrap();
        Some(path)
    };
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), fetch).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let general = group_of(&r, "20");
    for id in [71, 72, 73] {
        s.call("file", json!({"id": id, "message": 1001, "filename": "IMG_0001.png", "path": written(&dir, "IMG_0001.png", &with_place())})).await;
    }
    // The first couldn't go, so what's fourth on Discord is third here.
    let files = json!([on(70, "barn.zip"), on(71, "IMG_0001.png"), on(72, "IMG_0002.png"), on(73, "IMG_0003.png")]);
    s.call("history", json!({"channel": 20, "items": [{"id": 1001, "author": {"name": "Dee"}, "files": files}]})).await;
    let m = s.bridge.client.messages(&general, 5, None).remove(0);
    let at = MessageRef { group: general, author: account.me(), sent_at: m.sent_at };
    signal.state().files.clear();
    let again = s.bridge.file_again(&at, 0, &m.attachments[0]).await.unwrap();
    assert!(again == photo(), "cleaned as it was");
    assert!(!dir.join("outbox/fl-again").exists(), "nothing stays here");
    let kept = &s.bridge.store.files(1001).unwrap()[0];
    let key = Pointer::of(&m.attachments[0].id).unwrap().key.unwrap().try_into().unwrap();
    assert_eq!(seal::digest_again(again, &key, &kept.seal).unwrap().to_vec(), digest(&m.attachments[0]));
    assert!(s.bridge.file_again(&at, 1, &m.attachments[1]).await.is_none(), "Discord has another file now");
    assert!(s.bridge.file_again(&at, 2, &m.attachments[2]).await.is_none(), "Discord has lost it");
    assert!(s.bridge.file_again(&at, 1, &m.attachments[0]).await.is_none(), "that isn't the second");
    assert!(s.bridge.file_again(&at, 3, &m.attachments[0]).await.is_none());
    let other = MessageRef { author: Aci("3f6e0e2c-0000-4000-8000-00000000000c".into()), ..at.clone() };
    assert!(s.bridge.file_again(&other, 0, &m.attachments[0]).await.is_none());
    s.call("delete", json!({"id": 1001})).await;
    assert!(s.bridge.file_again(&at, 0, &m.attachments[0]).await.is_none(), "deleted");
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A guild bridged with --no-history by the version before this one
/// (b1200cdc), and its past copied by this one: what that left opens, and the
/// copy comes with its files and threads. An old thread someone wrote in
/// meanwhile got a line naming it, in place of the message it starts from;
/// the copy still brings that message, and what was said in the thread is in it.
#[tokio::test]
async fn bridged_before_and_copied_now() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let s = start(account.clone(), &dir).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let plans = json!({"id": 300, "name": "Plans"});
    s.call("post", json!({"channel": 20, "thread": plans, "id": 9_000_000_000_000_000_000u64, "author": {"id": 5, "name": "Dee"}, "content": "still on?"})).await;
    let (line, tid) = {
        let st = s.bridge.state();
        let t = &st.guilds[&1].threads[&300];
        (t.root, t.id.clone())
    };
    s.stop().await;
    store::as_before_files(&dir.join("bridge.redb"));

    let signal = SignalFiles::start(3, &account.me().0).await;
    let account = net.link_device(&account);
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), |_, _| None).await;
    until("the bridge is back", || s.bridge.client.manifest(&sid).is_some()).await;
    assert_eq!(s.bridge.state().guilds[&1].channels[&20].group, general);
    let pic = dir.join("outbox/fl-1.png");
    std::fs::create_dir_all(dir.join("outbox")).unwrap();
    std::fs::write(&pic, photo()).unwrap();
    s.call("file", json!({"id": 71, "message": 300, "filename": "owl.png", "path": pic, "voice": false})).await;
    let starter = json!({"id": 300, "author": {"id": 6, "name": "Eve"}, "content": "shall we meet?", "files": [{"id": 71, "filename": "owl.png", "size": 9, "url": "https://discord.com/x"}]});
    for again in [false, true] {
        let r = s.call("history", json!({"channel": 20, "items": [starter]})).await;
        assert_eq!(r["added"], if again { 0 } else { 1 });
    }
    s.call("history", json!({"channel": 20, "thread": plans, "items": [{"id": 301, "author": {"id": 5, "name": "Dee"}, "content": "yes, at noon"}]})).await;
    s.call("history", json!({"channel": 20, "thread": {"id": 400, "name": "Older"}, "items": [{"id": 401, "author": {"id": 5, "name": "Dee"}, "content": "hm"}]})).await;
    s.call("history", json!({"channel": 20, "items": [], "done": true})).await;
    let has = s.bridge.client.messages(&general, 50, None);
    let eve = has.iter().find(|m| m.body.contains("shall we meet?")).expect("the thread's first message");
    assert_eq!(eve.attachments.len(), 1);
    let said = s.bridge.client.thread_messages(&sid, &tid);
    assert!(["yes, at noon", "still on?"].iter().all(|t| said.iter().any(|m| m.body.contains(t))), "in the thread there already");
    let m = s.bridge.client.manifest(&sid).unwrap();
    assert_eq!((m.threads.len(), m.threads[&tid].root_sent_at), (2, line));
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
