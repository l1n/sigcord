//! A server made under our PNI, while we took that for ourselves (see
//! DESIGN.md, Deleting a server, Made under our PNI). Its manifest names
//! the PNI as owner and only member; on Signal its groups hold our ACI
//! alone. We learn the PNI as signal-cli gives it (contact discovery on
//! our own number, as the fake answers too), and delete the server by
//! leaving its groups, with nothing sent: the PNI can't sign a deletion,
//! and nobody is there to read one. Not while anyone else is there.

use guild_core::control::{ControlEvent, Reassembler};
use guild_core::engine::Engine;
use guild_core::*;
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::{until, WAIT};

/// Ours as the fake's store has it, and the PNI its discovery gives.
const ME: &str = "00000000-0000-4000-8000-000000000001";
const ME_PNI: &str = "00000000-0000-4000-8000-0000000000f1";
const BOB: &str = "00000000-0000-4000-8000-00000000000b";

fn opts() -> SignalCliOptions {
    let script = format!("{}/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    SignalCliOptions { binary: "python3".into(), prefix_args: vec!["-I".into(), script.into()], timeout: WAIT, ..Default::default() }
}

/// The Spire as the run that took our PNI for us saved it, made by that
/// run with #general, and its groups on Signal (the fake) as that left
/// them: ours alone, or with Bob in #general too.
struct Spire {
    dir: PathBuf,
    sid: ServerId,
    control: GroupId,
    groups: Vec<GroupId>,
}

async fn saved_by_the_pni_run(b: &SignalCliBackend, bob: bool) -> Spire {
    let (control, general) = (GroupId([0x51; 32]), GroupId([0x52; 32]));
    let pni = Aci(ME_PNI.into());
    let mut m = Manifest::new("The Spire", pni.clone(), GroupRef { id: control, master_key: None });
    let channel = json!({"id": "general", "group": GroupRef { id: general, master_key: None }, "name": "general", "position": 0});
    m.channels.push_back(serde_json::from_value(channel).unwrap());
    let sid = m.server_id.clone();
    let mut old = Engine::new(pni);
    old.publish(m.clone()).unwrap();
    let in_general: &[&str] = if bob { &[ME, BOB] } else { &[ME] };
    for (g, name, description, members) in [(control, "The Spire", planner::control_description(&m), &[ME][..]), (general, "general", String::new(), in_general)] {
        let p = json!({"id": g.to_base64(), "name": name, "description": description, "members": members, "admins": [ME], "by": ME, "quiet": true});
        b.call("fakeGroup", p, WAIT).await.unwrap();
    }
    let dir = std::env::temp_dir().join(format!("sg-pni-server-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("guild-state.json"), serde_json::to_vec(&old.snapshot()).unwrap()).unwrap();
    Spire { dir, sid, control, groups: vec![control, general] }
}

async fn start_in(b: &Arc<SignalCliBackend>, dir: &std::path::Path) -> Client {
    Client::start(b.clone(), ClientOptions { data_dir: Some(dir.to_path_buf()), admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await
}

async fn count(b: &SignalCliBackend, method: &str) -> u64 {
    b.call("fakeCounts", Value::Null, WAIT).await.unwrap()[method].as_u64().unwrap_or(0)
}

/// The control events we've sent to a group.
async fn sent_to(b: &SignalCliBackend, g: &GroupId) -> Vec<ControlEvent> {
    let all = b.call("fakeSent", Value::Null, WAIT).await.unwrap();
    let mut r = Reassembler::default();
    all.as_array()
        .unwrap()
        .iter()
        .filter(|s| s["to"] == g.to_base64())
        .filter_map(|s| r.push(&Aci(ME.into()), s["message"].as_str()?, now_ms()).ok().flatten())
        .collect()
}

#[tokio::test]
async fn a_server_made_under_our_pni_is_left_with_nothing_sent() {
    let b = Arc::new(SignalCliBackend::start(opts()).await.unwrap());
    let spire = saved_by_the_pni_run(&b, false).await;
    let client = start_in(&b, &spire.dir).await;
    let me = client.me();
    assert_eq!(me.0, ME);
    until("The Spire, and us alone in its groups", || {
        client.manifest(&spire.sid).is_some() && spire.groups.iter().all(|g| client.group_info(g).is_some_and(|i| i.members == [me.clone()].into()))
    })
    .await;
    assert_eq!(client.own_pni().await, Some(Aci(ME_PNI.into())));
    assert!(client.delete_server(&spire.sid).await.is_err(), "not ours to delete as ourselves");
    assert_eq!(client.pni_server_refusal(&spire.sid, &Aci(ME_PNI.into())), None);

    assert!(client.delete_pni_server(&spire.sid).await.unwrap(), "finished");
    assert_eq!(count(&b, "quitGroup").await, 2, "left both groups");
    assert_eq!(count(&b, "getUserStatus").await, 1, "our PNI asked for once");
    for g in &spire.groups {
        let v = b.call("listGroups", json!({"groupId": [g.to_base64()]}), WAIT).await.unwrap();
        assert_eq!(v[0]["isMember"], false, "{v}");
    }
    let said = sent_to(&b, &spire.control).await;
    assert!(!said.iter().any(|e| matches!(e, ControlEvent::Delta { .. } | ControlEvent::Manifest { .. })), "no deletion: {said:?}");
    assert!(client.manifest(&spire.sid).is_none());
    assert!(client.deleted_server(&spire.sid).is_some_and(|d| d.owner.0 == ME_PNI && d.finishing.is_none()));
    client.shutdown();
    let _ = std::fs::remove_dir_all(&spire.dir);
}

#[tokio::test]
async fn not_while_anyone_else_is_there() {
    let b = Arc::new(SignalCliBackend::start(opts()).await.unwrap());
    let spire = saved_by_the_pni_run(&b, true).await;
    let client = start_in(&b, &spire.dir).await;
    until("The Spire, and its groups", || client.manifest(&spire.sid).is_some() && spire.groups.iter().all(|g| client.group_info(g).is_some())).await;
    let e = client.delete_pni_server(&spire.sid).await.unwrap_err().to_string();
    assert_eq!(e, "The Spire: the Signal group of #general has 1 other in it (members, invited or asking to join).");
    assert_eq!(count(&b, "quitGroup").await, 0);
    assert!(client.manifest(&spire.sid).is_some() && client.deleted_server(&spire.sid).is_none());
    client.shutdown();
    let _ = std::fs::remove_dir_all(&spire.dir);
}
