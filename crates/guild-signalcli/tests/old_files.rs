//! An old file's whole way on signal-cli's own JSON: onto Signal's servers
//! (a stand-in, support/signal_files.rs) with signal-cli's login, into a copied
//! message, and to a member who asks for the history in a message as
//! signal-cli receives it. The mock network can't show this: its
//! attachments' ids open for everyone, and signal-cli's only for itself.

use base64::Engine as _;
use guild_core::client::{Client, ClientOptions};
use guild_core::control::{self, ControlEvent, Reassembler};
use guild_core::history::HistoryItem;
use guild_core::*;
use guild_signalcli::uploads::{Pace, Uploader, What};
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[path = "support/signal_files.rs"]
#[allow(dead_code)]
mod signal_files;
#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use signal_files::{signal_cli_folder, SignalFiles};
use support::{until, until_async, WAIT};

const ME: &str = "00000000-0000-4000-8000-000000000001";
const BOB: &str = "00000000-0000-4000-8000-00000000000b";

/// A group message from Bob as signal-cli gives it.
fn from_bob(group: &GroupId, body: &str) -> Value {
    let at = now_ms();
    json!({"sourceUuid": BOB, "sourceDevice": 1, "timestamp": at, "dataMessage": {
        "timestamp": at, "message": body, "expiresInSeconds": 0, "viewOnce": false,
        "groupInfo": {"groupId": group.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"}}})
}

#[tokio::test]
async fn a_member_gets_an_old_file_through_signal_cli() {
    let dir = std::env::temp_dir().join(format!("sg-old-files-{}", uuid::Uuid::new_v4().simple()));
    signal_cli_folder(&dir, ME);
    let signal = SignalFiles::start(3, ME).await;
    let pace = Pace { gap: Duration::from_millis(1), bytes: 1 << 40, waits: vec![] };
    let up = Uploader::new(signal.servers(), Some(dir.clone()), Aci(ME.into()), pace).unwrap();
    let script = format!("{}/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let opts = SignalCliOptions { binary: "python3".into(), prefix_args: vec!["-I".into(), script.into()], timeout: WAIT, ..Default::default() };
    let b = Arc::new(SignalCliBackend::start(opts).await.unwrap());
    let c = Client::start(b.clone(), ClientOptions { data_dir: Some(dir.join("ours")), admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await;
    let sid = c.create_server("Mirrored Guild", None).await.unwrap();
    c.ensure_bridge(&sid, "Discord").await.unwrap();
    let m = c.manifest(&sid).unwrap();
    let (control, general) = (m.control_group.id, m.channels[0].group.id);
    let bob = Aci(BOB.into());
    c.invite(&sid, &bob, true).await.unwrap();
    until("Bob is in both groups", || [control, general].iter().all(|g| c.group_info(g).is_some_and(|i| i.members.contains(&bob)))).await;

    // The copy: one old message, with a photo.
    let photo = guild_core::png::draw_emoji(64, 0x3D5AFE, guild_core::png::Face::Smile);
    let what = What { content_type: "image/png".into(), dimensions: Some((64, 64)), ..Default::default() };
    let a = up.upload(&what, photo.clone()).await.unwrap().attachment;
    let old = HistoryItem { author: c.me(), sent_at: now_ms() - 86_400_000, body: guild_core::bridge::body("Dee", "an owl"), attachments: vec![a.clone()], ..Default::default() };
    assert_eq!(c.bridge_import(&general, vec![old.clone()]).unwrap(), 1);

    // Bob's app asks, and is answered with a file only he can read.
    let (secret, key) = guild_core::history::new_key().unwrap();
    let ask = ControlEvent::HistoryRequest { groups: vec![general], id: "from-bob".into(), key, before: u64::MAX };
    let envelopes: Vec<Value> = control::encode(&ask).iter().map(|body| from_bob(&control, body)).collect();
    b.call("fakeReceive", json!({"envelopes": envelopes}), WAIT).await.unwrap();
    let answer = || async {
        let all = b.call("fakeSent", Value::Null, WAIT).await.unwrap();
        let mut r = Reassembler::default();
        all.as_array().unwrap().iter().find_map(|s| match r.push(&Aci(ME.into()), s["message"].as_str()?, now_ms()) {
            Ok(Some(ControlEvent::HistoryRef { id, key, .. })) if id == "from-bob" => Some((key, s["files"][0].as_str()?.to_string())),
            _ => None,
        })
    };
    until_async("Bob is answered", || async { answer().await.is_some() }).await;
    let (key, file) = answer().await.unwrap();
    let file = base64::engine::general_purpose::STANDARD.decode(file).unwrap();
    let got = guild_core::history::open(&secret, &key, "from-bob", &file).unwrap();
    let item = got.iter().find(|h| h.group == general).unwrap().items.iter().find(|i| i.sent_at == old.sent_at).expect("the old message");
    assert_eq!(item.attachments, vec![a], "the pointer as it was made");
    assert_eq!(up.download(&item.attachments[0].id).await.unwrap(), photo, "which opens");
    assert_eq!(signal.state().wrong, Vec::<String>::new());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}
