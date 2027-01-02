//! Copied messages' files, against a stand-in for Signal's servers
//! (guild-signalcli's tests/support/signal_files.rs): what members get are
//! attachments they can open, though no message was ever sent.

use super::signal_files::{signal_cli_folder, Bad, SignalFiles};
use super::*;
use guild_core::backend::Attachment;
use guild_core::png::{draw_emoji, Face};
use guild_signalcli::uploads::{seal, Pace, Pointer};
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use std::path::Path;

/// Where a photo was taken, as it's written into one.
pub(super) const PLACE: &[u8] = b"+00.1234+000.5678+010.000/";

pub(super) fn photo() -> Vec<u8> {
    draw_emoji(64, 0x3D5AFE, Face::Smile)
}

/// The photo as it came from a camera.
pub(super) fn with_place() -> Vec<u8> {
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
    assert_eq!(s.bridge.hello().await, json!({"aci": account.me().0, "max_file": seal::max_len(), "roles": true, "links": true, "cards": true, "reactions": true, "guests": true, "files": {"gap": 0.001, "rate": 1u64 << 40}}));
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
    assert_eq!(s.bridge.hello().await.as_object().unwrap().keys().collect::<Vec<_>>(), ["aci", "cards", "guests", "links", "max_file", "reactions", "roles"]);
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

/// The account of the fake signal-cli.
const CLI: &str = "00000000-0000-4000-8000-000000000001";

/// The bridge as `main` starts it: on signal-cli (a fake one), which can
/// put files up again with the bridge's own uploader.
async fn on_signal_cli(dir: &Path, signal: &SignalFiles, fetch: fn(&Path, &Value) -> Option<PathBuf>) -> (Arc<SignalCliBackend>, Side) {
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let o = SignalCliOptions { binary: "python3".into(), prefix_args: vec!["-I".into(), fake], timeout: support::WAIT, ..Default::default() };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let me = Aci(CLI.into());
    let up = Arc::new(uploader(signal, dir, &me).unwrap().beside(cli.room()));
    cli.upload_with(up.clone());
    let s = start_with(cli.clone(), dir, Some(up), fetch).await;
    (cli, s)
}

/// A member's app asks in the control group for a copied photo that Signal
/// has deleted, and gets it, all on signal-cli's own JSON and Signal's own
/// pointers: the mock network's ids open for anyone, whatever a backend
/// leaves out.
#[tokio::test]
async fn a_member_asks_for_a_deleted_file_through_signal_cli() {
    use guild_core::control::{self, ControlEvent, Reassembler};
    use guild_core::files_again;
    let dir = tmp();
    let (me, bob) = (Aci(CLI.into()), Aci("00000000-0000-4000-8000-00000000000b".into()));
    let signal = SignalFiles::start(3, CLI).await;
    let fetch = |outbox: &Path, _: &Value| {
        let path = outbox.join("fl-again");
        std::fs::write(&path, with_place()).unwrap();
        Some(path)
    };
    let (cli, s) = on_signal_cli(&dir, &signal, fetch).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let c = &s.bridge.client;
    c.invite(&sid, &bob, true).await.unwrap();
    let control = c.manifest(&sid).unwrap().control_group.id;
    until("Bob is in both groups", || [control, general].iter().all(|g| c.group_info(g).is_some_and(|i| i.members.contains(&bob)))).await;
    s.call("file", json!({"id": 71, "message": 1001, "filename": "IMG_0001.png", "path": written(&dir, "IMG_0001.png", &with_place())})).await;
    s.call("history", json!({"channel": 20, "items": [{"id": 1001, "author": {"name": "Dee"}, "files": [on(71, "IMG_0001.png")]}], "done": true})).await;
    let a = c.messages(&general, 5, None).remove(0).attachments.remove(0);

    signal.state().files.clear();
    let mark = Pointer::of(&a.id).unwrap().digest.unwrap().try_into().unwrap();
    let (secret, key) = guild_core::history::new_key().unwrap();
    let ask = |id: &str| {
        let e = ControlEvent::FilesWanted { id: id.into(), key: key.clone(), at: now_ms(), files: vec![files_again::name(id, &mark)], except: vec![] };
        let envelope = |body: &String| {
            let at = now_ms();
            json!({"sourceUuid": bob.0, "sourceDevice": 1, "timestamp": at, "dataMessage": {"timestamp": at, "message": body, "expiresInSeconds": 0, "viewOnce": false,
                "groupInfo": {"groupId": control.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"}}})
        };
        let envelopes: Vec<Value> = control::encode(&e).iter().map(envelope).collect();
        cli.call("fakeReceive", json!({"envelopes": envelopes}), support::WAIT)
    };
    // (id, key, files, data) of each.
    let answers = || async {
        let all = cli.call("fakeSent", Value::Null, support::WAIT).await.unwrap();
        let mut r = Reassembler::default();
        let read = |m: &Value| match r.push(&me, m["message"].as_str()?, now_ms()) {
            Ok(Some(ControlEvent::FilesAgain { id, key, files, data, .. })) if !files.is_empty() => Some((id, key, files, data)),
            _ => None,
        };
        all.as_array().unwrap().iter().filter_map(read).collect::<Vec<_>>()
    };
    ask("from-bob").await.unwrap();
    support::until_async("Bob is answered", || async { !answers().await.is_empty() }).await;
    let all = answers().await;
    let [(id, key, files, data)] = &all[..] else { panic!("one answer") };
    assert_eq!((id.as_str(), &files[..]), ("from-bob", &[0][..]));
    let found = files_again::open(&secret, key, "from-bob", data).unwrap();
    // As Bob's app does: his own pointer, at the place he's told.
    let there = Pointer::of(&a.id).unwrap().at(files_again::Place::read(&found[0].place).unwrap()).attachment();
    assert!(s.bridge.uploads.as_ref().unwrap().download(&there.id).await.unwrap() == photo(), "the photo that was sent");
    let went = cli.room().so_far().unwrap();
    assert!(went.contains(" 2 old files"), "the copy's and this one, behind live messages: {went}");
    assert_eq!(signal.state().wrong, Vec::<String>::new());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// What was copied before core took seals can be given too: they go to it at
/// the first start, and at no other.
#[tokio::test]
async fn files_copied_before_can_be_given() {
    let dir = tmp();
    let signal = SignalFiles::start(3, CLI).await;
    let (_cli, s) = on_signal_cli(&dir, &signal, |_, _| None).await;
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let group = group_of(&r, "20");
    assert!(s.bridge.store.seals_to_give().unwrap().is_none(), "none at the first start");
    // As the version before this one copied them, and left its data.
    let mut ids = vec![];
    for id in [1001u64, 1002] {
        s.call("file", json!({"id": 71, "message": id, "filename": "owl.png", "path": written(&dir, "owl.png", &photo())})).await;
        let on = s.bridge.store.files(id).unwrap();
        let at = now_ms() - id;
        let item = guild_core::history::HistoryItem { author: Aci(CLI.into()), sent_at: at, body: "an owl".into(), attachments: vec![on[0].attachment.clone()], ..Default::default() };
        assert_eq!(s.bridge.client.bridge_import(&group, vec![item]).unwrap(), 1);
        ids.push(on[0].attachment.id.clone());
        s.bridge.store.put(&[(id, Placed { group, author: None, sent_at: at, channel: 20, thread: None, copied: true, deleted: id == 1002, instead: None, words: None })]).unwrap();
    }
    s.bridge.store.as_before_seals();
    let gives = || ids.iter().map(|id| s.bridge.client.may_give(id)).collect::<Vec<_>>();
    assert_eq!(gives(), [false, false]);
    s.bridge.give_files();
    assert_eq!(gives(), [true, false], "but for the deleted one");
    assert!(s.bridge.store.seals_to_give().unwrap().is_none(), "and not again");
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
