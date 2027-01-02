//! Live posts' files for those who join later, against a stand-in for
//! Signal's servers and, end to end, signal-cli's own JSON.

use super::files::{photo, uploader, with_place, written};
use super::signal_files::{Bad, SignalFiles};
use super::support::WAIT;
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use guild_core::backend::{Attachment, OutgoingMessage};
use guild_core::control::{self, ControlEvent, Reassembler};
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use store::Waiting;

/// A file on a live post, as Fletcher gives it.
fn on_post(dir: &std::path::Path, id: u64, name: &str, bytes: &[u8]) -> Value {
    json!({"id": id.to_string(), "filename": name, "path": written(dir, name, bytes)})
}

fn post(id: u64, text: &str, files: Value) -> Value {
    json!({"channel": 20, "id": id, "author": {"id": 5, "name": "Dee"}, "content": text, "files": files})
}

fn guild() -> Value {
    json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})
}

/// Files waiting to go up once more, in the folder and in the list.
fn left(s: &Side, dir: &std::path::Path) -> (usize, usize) {
    (std::fs::read_dir(dir.join("later")).map_or(0, |d| d.count()), s.bridge.store.all_later().unwrap().len())
}

/// The whole way through signal-cli: a photo and a document from Discord, and
/// a photo from Bob, each of which signal-cli sends or receives without saying
/// where it is. Carol, who asks for what was before her, gets them as
/// attachments that open. No file stays on this computer, signal-cli's own
/// copy of Bob's neither, and nothing more is sent to the channel.
#[tokio::test]
async fn who_joins_later_gets_live_files_through_signal_cli() {
    let dir = tmp();
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let me = Aci("00000000-0000-4000-8000-000000000001".into());
    let signal = SignalFiles::start(3, me.as_str()).await;
    let up = uploader(&signal, &dir, &me);
    let config = dir.join("signal-cli");
    let received = crate::bridge::later::received(Some(&config), &Store::open(&dir.join("bridge.redb")).unwrap()).await;
    let o = SignalCliOptions { binary: "python3".into(), prefix_args: vec!["-I".into(), fake], config_dir: Some(config), received: received.clone(), timeout: WAIT, ..Default::default() };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let s = start_tidy(cli.clone(), &dir, up, received, |_, _| None).await;
    let r = s.call("mirror", guild()).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let control = s.bridge.client.manifest(&sid).unwrap().control_group.id;
    let (bob, carol) = (Aci("00000000-0000-4000-8000-00000000000b".into()), Aci("00000000-0000-4000-8000-00000000000c".into()));
    for who in [&bob, &carol] {
        s.bridge.client.invite(&sid, who, false).await.unwrap();
    }
    let from = |who: &Aci, group: &GroupId, body: &str, files: Value| {
        let at = now_ms();
        json!({"sourceUuid": who.0, "sourceDevice": 1, "timestamp": at, "dataMessage": {
            "timestamp": at, "message": body, "expiresInSeconds": 0, "viewOnce": false, "attachments": files,
            "groupInfo": {"groupId": group.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"}}})
    };

    s.call("post", post(1001, "an owl", json!([on_post(&dir, 71, "IMG_0001.png", &with_place()), on_post(&dir, 72, "Minutes of May.pdf", b"%PDF-1.4 owls")]))).await;
    let barn = json!([{"contentType": "image/jpeg", "filename": null, "id": "aB3-_x.jpg", "size": 6, "width": 30, "height": 20}]);
    let files = json!({"aB3-_x.jpg": STANDARD.encode(b"a barn")});
    cli.call("fakeReceive", json!({"envelopes": [from(&bob, &general, "a barn", barn)], "files": files}), WAIT).await.unwrap();
    until("Bob's is on Discord", || !s.said("message").is_empty()).await;
    until("all three are up", || signal.state().files.len() == 3 && left(&s, &dir) == (0, 0)).await;
    assert_eq!(std::fs::read_dir(dir.join("signal-cli/attachments")).unwrap().count(), 0);
    let sent = || async {
        let all = cli.call("fakeSent", Value::Null, WAIT).await.unwrap();
        all.as_array().unwrap().iter().map(|m| (GroupId::from_base64(m["to"].as_str().unwrap()).unwrap(), m.clone())).collect::<Vec<_>>()
    };
    assert_eq!(sent().await.iter().filter(|(to, _)| *to == general).count(), 1, "the post");

    let (secret, key) = guild_core::history::new_key().unwrap();
    let ask = ControlEvent::HistoryRequest { groups: vec![general], id: "from-carol".into(), key, before: u64::MAX };
    let envelopes: Vec<Value> = control::encode(&ask).iter().map(|body| from(&carol, &control, body, json!([]))).collect();
    cli.call("fakeReceive", json!({"envelopes": envelopes}), WAIT).await.unwrap();
    let answer = || async {
        let mut r = Reassembler::default();
        sent().await.iter().find_map(|(_, m)| match r.push(&me, m["message"].as_str()?, now_ms()) {
            Ok(Some(ControlEvent::HistoryRef { id, key, .. })) if id == "from-carol" => Some((key, STANDARD.decode(m["files"][0].as_str()?).unwrap())),
            _ => None,
        })
    };
    support::until_async("Carol is answered", || async { answer().await.is_some() }).await;
    let (key, file) = answer().await.unwrap();
    let got = guild_core::history::open(&secret, &key, "from-carol", &file).unwrap();
    let items = &got.iter().find(|h| h.group == general).unwrap().items;
    let of = |who: &Aci| &items.iter().find(|i| i.author == *who).unwrap().attachments;
    let up = s.bridge.uploads.as_ref().unwrap();
    let look = |a: &Attachment| (a.content_type.clone(), a.file_name.clone(), (a.width, a.height));
    assert_eq!(of(&me).iter().map(look).collect::<Vec<_>>(), [("image/png".into(), None, (64, 64)), ("application/pdf".into(), Some("Minutes of May.pdf".into()), (0, 0))]);
    assert!(up.download(&of(&me)[0].id).await.unwrap() == photo(), "the photo, without its place");
    assert_eq!(up.download(&of(&me)[1].id).await.unwrap(), b"%PDF-1.4 owls");
    assert_eq!(of(&bob).iter().map(look).collect::<Vec<_>>(), [("image/jpeg".into(), None, (30, 20))]);
    assert_eq!(up.download(&of(&bob)[0].id).await.unwrap(), b"a barn");
    let may = |who: &Aci| of(who).iter().map(|a| s.bridge.client.may_give(&a.id)).collect::<Vec<_>>();
    assert_eq!((may(&me), may(&bob)), (vec![true, true], vec![false]), "Discord's can be had again once Signal has deleted them");
    assert_eq!(signal.state().wrong, Vec::<String>::new());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Files that signal-cli failed to fetch are gone for good. Discord hears
/// that they're missing, and those that came go on as ever, however many are
/// missing before them: to Discord, and up again in their own places.
#[tokio::test]
async fn a_members_missing_files_are_said_to_be() {
    let dir = tmp();
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let o = SignalCliOptions { binary: "python3".into(), prefix_args: vec!["-I".into(), fake], timeout: WAIT, ..Default::default() };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let signal = SignalFiles::start(2, cli.me().as_str()).await;
    let s = start_with(cli.clone(), &dir, uploader(&signal, &dir, &cli.me()), |_, _| None).await;
    let r = s.call("mirror", guild()).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    let bob = Aci("00000000-0000-4000-8000-00000000000b".into());
    s.bridge.client.invite(&sid, &bob, false).await.unwrap();
    let file = |id: &str, name: &str| json!({"contentType": "text/plain", "filename": name, "id": id, "size": 6});
    let from_bob = |at: u64, body: &str, files: Value| {
        json!({"sourceUuid": bob.0, "sourceDevice": 1, "timestamp": at, "dataMessage": {
            "timestamp": at, "message": body, "expiresInSeconds": 0, "viewOnce": false, "attachments": files,
            "groupInfo": {"groupId": general.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"}}})
    };
    let at = now_ms();
    let envelopes = [
        from_bob(at, "", json!([file("a.txt", "one.txt"), file("b.txt", "two.txt"), file("c.txt", "three.txt")])),
        from_bob(at + 1, "the last", json!([file("d.txt", "four.txt"), file("e.txt", "five.txt")])),
    ];
    cli.call("fakeReceive", json!({"envelopes": envelopes, "files": {"e.txt": STANDARD.encode(b"a barn")}}), WAIT).await.unwrap();
    until("both are on Discord", || s.said("message").len() == 2).await;
    let said = s.said("message");
    let names = |v: &Value| v.as_array().map_or(vec![], |l| l.iter().map(|f| f["filename"].as_str().or(f.as_str()).unwrap().to_string()).collect::<Vec<_>>());
    assert_eq!((names(&said[0]["files"]), names(&said[0]["missing"])), (vec![], vec!["one.txt".into(), "two.txt".into(), "three.txt".into()]));
    assert_eq!((names(&said[1]["files"]), names(&said[1]["missing"])), (vec!["five.txt".into()], vec!["four.txt".into()]));

    let theirs = MessageRef { group: general, author: bob.clone(), sent_at: at + 1 };
    until("the one that came is up", || signal.state().files.len() == 1 && left(&s, &dir) == (0, 0)).await;
    let files = s.bridge.client.bridged_files(&theirs).unwrap();
    assert_eq!(files[0].id, "d.txt");
    assert_eq!(s.bridge.uploads.as_ref().unwrap().download(&files[1].id).await.unwrap(), b"a barn");
    assert_eq!(s.bridge.store.files(9002).unwrap().iter().map(|k| k.id).collect::<Vec<_>>(), [900200], "by its id on Discord");
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// What had yet to go up goes after a restart, and one that Signal's servers
/// have trouble with goes again after the others. Their seals are kept, so a
/// photo that Signal has deleted is had again from Discord.
#[tokio::test]
async fn files_wait_for_signal_and_over_a_restart() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let ada = net.account("Ada");
    let signal = SignalFiles::start(3, &account.me().0).await;
    let fetch = |outbox: &std::path::Path, ask: &Value| {
        assert_eq!((ask["id"].as_str(), ask["file"].as_str()), (Some("1001"), Some("71")));
        std::fs::write(outbox.join("fl-again"), with_place()).unwrap();
        Some(outbox.join("fl-again"))
    };
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), fetch).await;
    let r = s.call("mirror", guild()).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    s.bridge.client.invite(&sid, &ada.me(), false).await.unwrap();
    until("Ada is in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()))).await;
    // Signal is down until it's stopped.
    signal.state().bad.extend(std::iter::repeat_n(Bad::Form(500, None), 10_000));
    s.call("post", post(1001, "an owl", json!([on_post(&dir, 71, "owl.png", &with_place())]))).await;
    let note = dir.join("note.txt");
    std::fs::write(&note, b"from Ada").unwrap();
    let at = ada.send(&general, OutgoingMessage { body: "a note".into(), attachments: vec![note.to_string_lossy().into_owned()], ..Default::default() }).await.unwrap();
    until("both wait", || left(&s, &dir) == (1, 2)).await;
    let asked = signal.state().asked.len();
    until("they're tried again", || signal.state().asked.len() > asked + 4).await;
    s.stop().await;
    // Nothing lists this one: a crash came in between.
    std::fs::write(dir.join("later/gone.png"), b"x").unwrap();
    assert!(signal.state().files.is_empty());
    signal.state().bad.clear();

    let account = net.link_device(&account);
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), fetch).await;
    until("both are up", || left(&s, &dir) == (0, 0) && signal.state().files.len() == 2).await;
    let up = s.bridge.uploads.as_ref().unwrap();
    let of = |body: &str| s.bridge.client.messages(&general, 9, None).into_iter().find(|m| m.body == body).unwrap();
    assert!(up.download(&of("an owl").attachments[0].id).await.unwrap() == photo());
    assert_eq!(up.download(&of("a note").attachments[0].id).await.unwrap(), b"from Ada");
    let kept = |id: u64| s.bridge.store.files(id).unwrap().iter().map(|k| k.id).collect::<Vec<_>>();
    assert_eq!((kept(1001), kept(9001)), (vec![71], vec![900100]), "by their ids on Discord");
    let owl = MessageRef { group: general, author: account.me(), sent_at: of("an owl").sent_at };
    signal.state().files.clear();
    assert!(s.bridge.file_again(&owl, 0, &of("an owl").attachments[0]).await.unwrap() == photo());
    assert_eq!(of("a note").sent_at, at);
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A post that's deleted before its file has gone up takes the file with it,
/// and in a channel where messages disappear no file is set aside.
#[tokio::test]
async fn files_that_arent_history_dont_go_up() {
    let dir = tmp();
    let net = MockNetwork::new();
    let (account, ada) = (net.account("Bridge"), net.account("Ada"));
    let signal = SignalFiles::start(2, &account.me().0).await;
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), |_, _| None).await;
    let r = s.call("mirror", guild()).await;
    let (sid, general) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "20"));
    s.bridge.client.invite(&sid, &ada.me(), false).await.unwrap();
    until("Ada is in", || net.group(&general).is_some_and(|g| g.members.contains(&ada.me()))).await;
    signal.state().bad.extend(std::iter::repeat_n(Bad::Form(500, None), 10_000));
    s.call("post", post(1001, "an owl", json!([on_post(&dir, 71, "owl.png", &photo())]))).await;
    assert_eq!(left(&s, &dir), (1, 1));
    assert!(matches!(&s.bridge.store.all_later().unwrap()[0].file, Waiting::Ours { here, .. } if !here.contains("owl")), "its name isn't the file's");
    s.call("delete", json!({"id": 1001})).await;
    until("it's gone", || left(&s, &dir) == (0, 0)).await;
    signal.state().bad.clear();

    let note = dir.join("note.txt");
    std::fs::write(&note, b"from Ada").unwrap();
    net.set_disappearing_timer(&general, Some(3600));
    until("messages disappear", || s.bridge.client.group_info(&general).is_some_and(|i| i.disappearing_timer.is_some())).await;
    let msg = OutgoingMessage { body: "a note".into(), attachments: vec![note.to_string_lossy().into_owned()], ..Default::default() };
    ada.send(&general, msg).await.unwrap();
    until("the bridge has Ada's", || s.bridge.client.messages(&general, 9, None).iter().any(|m| m.body == "a note")).await;
    s.call("post", post(1002, "a barn", json!([on_post(&dir, 72, "barn.png", &photo())]))).await;
    assert_eq!(left(&s, &dir), (0, 0));
    assert!(signal.state().files.is_empty());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file that Signal's servers keep refusing isn't tried for ever: once its
/// message is two weeks old, it's given up.
#[tokio::test]
async fn an_old_posts_file_is_given_up() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let signal = SignalFiles::start(2, &account.me().0).await;
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), |_, _| None).await;
    s.call("mirror", guild()).await;
    signal.state().bad.extend(std::iter::repeat_n(Bad::Form(500, None), 10_000));
    // From 2015, by its id, and one of now.
    s.call("history", json!({"channel": 20, "items": [{"id": 1000, "author": {"name": "Dee"}, "content": "an owl"}], "done": true})).await;
    s.call("post", post(1001, "a barn", json!([on_post(&dir, 71, "barn.png", &photo())]))).await;
    std::fs::write(dir.join("later/old.png"), photo()).unwrap();
    let at = s.bridge.store.placed(1000).unwrap().unwrap().target(&account.me());
    assert!(s.bridge.client.bridged_files(&at).is_some(), "it's history");
    let file = Waiting::Ours { here: "old.png".into(), name: "owl.png".into(), voice: false };
    s.bridge.store.add_later(&[store::Later { at, discord: Some(1000), id: 72, file }]).unwrap();
    until("only the new one waits", || left(&s, &dir) == (1, 1)).await;
    assert!(!dir.join("later/old.png").exists());
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fletcher asks for a copied message's file again when it has had no answer
/// for long. The first may still be waiting its turn with Signal, and the file
/// goes up once.
#[tokio::test]
async fn a_file_asked_for_twice_goes_up_once() {
    let dir = tmp();
    let net = MockNetwork::new();
    let account = net.account("Bridge");
    let signal = SignalFiles::start(3, &account.me().0).await;
    let s = start_with(Arc::new(account.clone()), &dir, uploader(&signal, &dir, &account.me()), |_, _| None).await;
    s.call("mirror", guild()).await;
    signal.state().bad.push_back(Bad::Form(429, Some(1)));
    let give = || json!({"id": 71, "message": 1001, "filename": "owl.png", "path": written(&dir, "owl.png", &photo())});
    let (a, b) = tokio::join!(s.call("file", give()), s.call("file", give()));
    assert_eq!((a, b), (json!({}), json!({"again": true})));
    assert_eq!(signal.state().files.len(), 1);
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
