//! signal-cli keeps every file it receives for good; the bridge deletes each
//! once it needs it no longer (`guild_signalcli::received`, later.rs). On a
//! fake signal-cli with a folder as the real one has it.

use super::files::uploader;
use super::signal_files::{Bad, SignalFiles};
use super::support::WAIT;
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use std::path::Path;

pub(super) const ME: &str = "00000000-0000-4000-8000-000000000001";
pub(super) const BOB: &str = "00000000-0000-4000-8000-00000000000b";

/// What's in signal-cli's folder of received files.
fn there(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(dir.join("signal-cli/attachments")).map_or(vec![], |d| d.map(|f| f.unwrap().file_name().into_string().unwrap()).collect());
    all.sort();
    all
}

/// The bridge on signal-cli, as `main` starts it.
pub(super) async fn on_cli(dir: &Path, signal: &SignalFiles) -> (Arc<SignalCliBackend>, Side) {
    let up = uploader(signal, dir, &Aci(ME.into())).unwrap();
    let config = dir.join("signal-cli");
    let received = crate::bridge::later::received(Some(&config), &Store::open(&dir.join("bridge.redb")).unwrap()).await.unwrap();
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let o = SignalCliOptions {
        binary: "env".into(),
        prefix_args: vec![format!("FAKE_SIGNAL_KEEP={}", dir.join("groups.json").display()), "python3".into(), "-I".into(), fake],
        config_dir: Some(config),
        received: Some(received.clone()),
        timeout: WAIT,
        direct: true,
        ..Default::default()
    };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let s = start_tidy(cli.clone(), dir, Some(up), Some(received), |_, _| None).await;
    (cli, s)
}

pub(super) async fn guild(s: &Side) -> (ServerId, GroupId) {
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": 20, "name": "general"}]})).await;
    let sid = ServerId(r["server"].as_str().unwrap().into());
    s.bridge.client.invite(&sid, &Aci(BOB.into()), false).await.unwrap();
    (sid, group_of(&r, "20"))
}

pub(super) fn file(id: &str) -> Value {
    json!({"contentType": "image/jpeg", "filename": null, "id": id, "size": 6, "width": 30, "height": 20, "caption": null, "uploadTimestamp": null, "isVoiceNote": false})
}

/// Bob's message with this file, as signal-cli tells of it. `more` is laid
/// over its `dataMessage`.
fn from_bob(at: u64, group: Option<&GroupId>, body: &str, id: &str, more: Value) -> Value {
    let mut d = json!({"timestamp": at, "message": body, "expiresInSeconds": 0, "isExpirationUpdate": false, "viewOnce": false, "attachments": [file(id)]});
    if let Some(g) = group {
        d["groupInfo"] = json!({"groupId": g.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"});
    }
    d.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    json!({"sourceUuid": BOB, "sourceDevice": 1, "timestamp": at, "dataMessage": d})
}

pub(super) async fn receive(cli: &SignalCliBackend, envelopes: Vec<Value>, files: &[&str]) {
    let files: serde_json::Map<String, Value> = files.iter().map(|id| (id.to_string(), json!(STANDARD.encode(b"a barn")))).collect();
    cli.call("fakeReceive", json!({"envelopes": envelopes, "files": files}), WAIT).await.unwrap();
}

/// How often signal-cli was asked for a file's bytes.
async fn asked(cli: &SignalCliBackend) -> u64 {
    cli.call("fakeCounts", Value::Null, WAIT).await.unwrap()["getAttachment"].as_u64().unwrap_or(0)
}

/// Of Bob's messages, only the one in a bridged channel that's to stay is
/// read. The files of the others (one that disappears, one to be seen once,
/// an edit's, one elsewhere, a 1:1 message's, a story's) go unread, as do the
/// pictures of what the first one quotes and links to. Its own stays while it
/// waits to go up for who joins later, and then goes too.
#[tokio::test]
async fn files_stay_only_while_theyre_needed() {
    let dir = tmp();
    let signal = SignalFiles::start(2, ME).await;
    let (cli, s) = on_cli(&dir, &signal).await;
    let (_, general) = guild(&s).await;
    let other = cli.create_group("elsewhere", "", &[Aci(BOB.into())]).await.unwrap().id;
    signal.state().bad.extend(std::iter::repeat_n(Bad::Form(500, None), 10_000));
    let at = now_ms();
    let quote = json!({"id": 1, "authorUuid": ME, "text": "", "attachments": [{"contentType": "image/jpeg", "filename": null, "thumbnail": file("quoted.jpg")}]});
    let card = json!([{"url": "https://example.org", "title": "x", "description": "", "image": file("card.jpg")}]);
    let envelopes = vec![
        from_bob(at, Some(&general), "a barn", "barn.jpg", json!({"quote": quote, "previews": card})),
        from_bob(at + 1, Some(&general), "for an hour", "soon.jpg", json!({"expiresInSeconds": 3600})),
        from_bob(at + 2, Some(&general), "", "once.jpg", json!({"viewOnce": true})),
        from_bob(at + 3, Some(&other), "not bridged", "other.jpg", json!({})),
        from_bob(at + 4, None, "psst", "direct.jpg", json!({})),
        json!({"sourceUuid": BOB, "timestamp": at + 5, "editMessage": {"targetSentTimestamp": at, "dataMessage": from_bob(at + 5, Some(&general), "a red barn", "edited.jpg", json!({}))["dataMessage"]}}),
        json!({"sourceUuid": BOB, "timestamp": at + 6, "storyMessage": {"allowsReplies": true, "fileAttachment": file("story.jpg")}}),
        from_bob(at + 7, Some(&general), "the last", "never-came.jpg", json!({})),
    ];
    receive(&cli, envelopes, &["barn.jpg", "barn.jpg.preview", "quoted.jpg", "card.jpg", "soon.jpg", "once.jpg", "other.jpg", "direct.jpg", "edited.jpg", "story.jpg"]).await;
    until("the last has been passed on", || s.said("message").len() == 2).await;
    until("only what waits is there", || there(&dir) == ["barn.jpg"]).await;
    let out = s.said("message");
    assert_eq!(std::fs::read(out[0]["files"][0]["path"].as_str().unwrap()).unwrap(), b"a barn");
    assert_eq!((out[1]["content"].as_str(), out[1]["missing"].as_array().unwrap().len()), (Some("the last"), 1));

    // It can go up now.
    signal.state().bad.clear();
    until("it's up", || signal.state().files.len() == 1).await;
    until("nothing is left", || there(&dir).is_empty()).await;
    // Once for Discord and once to go up, or once more while Signal refused
    // it; and the one that never came.
    assert!(asked(&cli).await >= 3);
    assert!(s.said("message").iter().all(|m| !["for an hour", "not bridged", "psst"].contains(&m["content"].as_str().unwrap())));
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// signal-cli fails to give a file twice and then does: it's there until it
/// has been carried. Of one it never gives Discord hears, and it's deleted.
#[tokio::test]
async fn a_file_stays_while_its_tried_again() {
    let dir = tmp();
    let signal = SignalFiles::start(2, ME).await;
    let (cli, s) = on_cli(&dir, &signal).await;
    let (_, general) = guild(&s).await;
    let at = now_ms();
    for (i, n, comes) in [(0, 2, true), (1, 3, false)] {
        cli.call("fakeFail", json!({"method": "getAttachment", "n": n, "error": "An error occurred reading attachment"}), WAIT).await.unwrap();
        let id = format!("barn{i}.jpg");
        receive(&cli, vec![from_bob(at + i, Some(&general), "a barn", &id, json!({}))], &[&id]).await;
        until("it's on Discord", || s.said("message").len() == i as usize + 1).await;
        let m = &s.said("message")[i as usize];
        assert_eq!((m["files"].as_array().unwrap().len(), m["missing"].is_null()), (usize::from(comes), comes));
        until("its file is gone", || there(&dir).is_empty() && s.bridge.store.all_later().unwrap().is_empty()).await;
        assert_eq!(signal.state().files.len(), 1, "the first went up, the second can't");
    }
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// What's deleted waits for nothing, and its file goes with it. Another
/// message's, which came with the same one, keeps it.
#[tokio::test]
async fn a_deleted_messages_file_goes_at_once() {
    let dir = tmp();
    let signal = SignalFiles::start(2, ME).await;
    signal.state().bad.extend(std::iter::repeat_n(Bad::Form(500, None), 10_000));
    let (cli, s) = on_cli(&dir, &signal).await;
    let (_, general) = guild(&s).await;
    let at = now_ms();
    let waits = || s.bridge.store.all_later().unwrap().len();
    for (i, id) in [(0, "barn.jpg"), (1, "owl.jpg"), (2, "owl.jpg")] {
        receive(&cli, vec![from_bob(at + i, Some(&general), "look", id, json!({}))], &[id]).await;
        until("it waits", || waits() == i as usize + 1).await;
    }
    let delete = |i: u64| json!({"sourceUuid": BOB, "timestamp": at + 10 + i, "dataMessage": {"timestamp": at + 10 + i, "groupInfo": {"groupId": general.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"}, "remoteDelete": {"targetTimestamp": at + i, "timestamp": at + i}}});
    for (i, left) in [(1, vec!["barn.jpg", "owl.jpg"]), (0, vec!["owl.jpg"]), (2, vec![])] {
        receive(&cli, vec![delete(i)], &[]).await;
        until("it's deleted on Discord", || s.said("delete").iter().any(|d| d["id"].as_str() == Some(&format!("{}", 9001 + i)))).await;
        assert_eq!((there(&dir), waits()), (left.iter().map(|f| f.to_string()).collect(), left.len()));
    }
    s.stop().await;
    drop(cli);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Killed with a file that waits to go up, and with two that came and were
/// never passed on, one of a disappearing message. At the next start those
/// two go, with whatever else an earlier run left, and the one that waits
/// stays until it's up.
#[tokio::test]
async fn a_start_deletes_all_that_nothing_waits_for() {
    let dir = tmp();
    let signal = SignalFiles::start(2, ME).await;
    signal.state().bad.extend(std::iter::repeat_n(Bad::Form(500, None), 10_000));
    let (cli, s) = on_cli(&dir, &signal).await;
    let (_, general) = guild(&s).await;
    let at = now_ms();
    receive(&cli, vec![from_bob(at, Some(&general), "a barn", "barn.jpg", json!({}))], &["barn.jpg"]).await;
    until("it waits", || s.bridge.store.all_later().unwrap().len() == 1).await;
    // From here on nobody takes the events.
    s.tasks[1].abort();
    until("the bridge has stopped listening", || s.tasks[1].is_finished()).await;
    receive(&cli, vec![from_bob(at + 1, Some(&general), "an owl", "owl.jpg", json!({})), from_bob(at + 2, Some(&general), "a cat", "cat.jpg", json!({"expiresInSeconds": 60}))], &["owl.jpg", "cat.jpg"]).await;
    // (Its answer comes after the envelopes.)
    assert_eq!(there(&dir), ["barn.jpg", "cat.jpg", "owl.jpg"]);
    s.stop().await;
    drop(cli);
    for f in ["from-before.mp4", "half.jpg.9182.tmp", "barn.jpg.preview"] {
        std::fs::write(dir.join("signal-cli/attachments").join(f), b"x").unwrap();
    }

    let (cli, s) = on_cli(&dir, &signal).await;
    assert_eq!(there(&dir), ["barn.jpg"]);
    signal.state().bad.clear();
    until("it's up", || signal.state().files.len() == 1 && there(&dir).is_empty()).await;
    assert!(s.said("message").is_empty(), "nothing is passed on twice");
    s.stop().await;
    drop(cli);
    let _ = std::fs::remove_dir_all(&dir);
}
