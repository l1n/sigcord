//! Our own identity on signal-cli, and what hangs on it: a server we make
//! is ours to manage, and a server someone adds us to loads.
//!
//! signal-cli 0.14.11 answers `getUserStatus` on our own number with our
//! PNI (contact discovery names a number's ACI only to someone holding its
//! access key), and the fake does the same. While we took that for our ACI
//! we found ourselves in no group: the bridge's own server was "blocked: we
//! are not a Signal admin", and a server its owner added it to never loaded.
//! The owner here is played from the test, with guild-core's own engine
//! making what his app would send. A start as ourselves, on the state that
//! time saved, says the hello that never went out.

use base64::Engine as _;
use guild_core::control::{self, ControlEvent, Reassembler};
use guild_core::engine::{Command, Engine};
use guild_core::*;
use guild_signalcli::{SignalCliBackend, SignalCliOptions};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::{until, until_async, WAIT};

/// Ours as the fake's store has it, and the PNI its discovery gives.
const ME: &str = "00000000-0000-4000-8000-000000000001";
const ME_PNI: &str = "00000000-0000-4000-8000-0000000000f1";
const OWEN: &str = "00000000-0000-4000-8000-00000000000e";
const BOB: &str = "00000000-0000-4000-8000-00000000000b";

fn opts() -> SignalCliOptions {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_signal_cli.py");
    SignalCliOptions { binary: "python3".into(), prefix_args: vec!["-I".into(), script.into()], timeout: WAIT, ..Default::default() }
}

async fn backend() -> Arc<SignalCliBackend> {
    Arc::new(SignalCliBackend::start(opts()).await.unwrap())
}

async fn client(b: &Arc<SignalCliBackend>) -> Client {
    Client::start(b.clone(), ClientOptions { data_dir: None, admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await
}

/// Owen's server as his app holds it, and what his app sends us.
struct Owner {
    engine: Engine,
    sid: ServerId,
    control: GroupId,
}

impl Owner {
    fn new(name: &str) -> Owner {
        let mut engine = Engine::new(Aci(OWEN.into()));
        let control = GroupId([0x5a; 32]);
        let m = Manifest::new(name, Aci(OWEN.into()), GroupRef { id: control, master_key: None });
        let sid = m.server_id.clone();
        engine.publish(m).unwrap();
        Owner { engine, sid, control }
    }

    fn manifest(&self) -> Manifest {
        self.engine.manifest(&self.sid).unwrap().clone()
    }

    /// An edit of his, and the delta his app sends for it.
    fn edit(&mut self, f: impl FnOnce(&mut Manifest)) -> ControlEvent {
        let mut next = self.engine.begin_edit(&self.sid).unwrap();
        f(&mut next);
        let cmds = self.engine.publish(next).unwrap();
        cmds.into_iter()
            .find_map(|c| match c {
                Command::SendControl { event: e @ ControlEvent::Delta { .. }, .. } => Some(e),
                _ => None,
            })
            .expect("an edit goes out as a delta")
    }

    /// Him putting us (and whoever else) in the control group on Signal.
    async fn add_us(&self, b: &SignalCliBackend, members: &[&str], admins: &[&str], quiet: bool) {
        let p = json!({
            "id": self.control.to_base64(), "name": self.manifest().name, "by": OWEN, "quiet": quiet,
            "description": guild_core::planner::control_description(&self.manifest()),
            "members": members, "admins": admins,
        });
        b.call("fakeGroup", p, WAIT).await.unwrap();
    }

    /// One control event from him, as the messages it takes.
    async fn says(&self, b: &SignalCliBackend, ev: &ControlEvent) {
        let envelopes: Vec<Value> = control::encode(ev).iter().map(|body| from_owen(&self.control, body, None)).collect();
        b.call("fakeReceive", json!({"envelopes": envelopes}), WAIT).await.unwrap();
    }

    /// His whole server as a file, as his app answers when it's big.
    async fn sends_snapshot_file(&self, b: &SignalCliBackend) {
        let m = self.manifest();
        let full = ControlEvent::Manifest { manifest: m.clone() };
        let packed = control::deflate_event(&full);
        let size = serde_json::to_vec(&full).unwrap().len() as u64;
        let head = ControlEvent::SnapshotRef { server_id: m.server_id, version: m.version, id: m.id, size, sha256: control::sha256_hex(&packed) };
        let body = control::encode(&head).remove(0);
        let env = from_owen(&self.control, &body, Some(("SNAP1", packed.len())));
        let files = json!({"SNAP1": base64::engine::general_purpose::STANDARD.encode(&packed)});
        b.call("fakeReceive", json!({"envelopes": [env], "files": files}), WAIT).await.unwrap();
    }
}

/// A group message from Owen as signal-cli gives it.
fn from_owen(group: &GroupId, body: &str, file: Option<(&str, usize)>) -> Value {
    let at = now_ms();
    let files: Vec<Value> = file.map(|(id, size)| json!({"contentType": "application/octet-stream", "id": id, "size": size})).into_iter().collect();
    json!({"sourceUuid": OWEN, "sourceDevice": 1, "timestamp": at, "dataMessage": {
        "timestamp": at, "message": body, "attachments": files,
        "groupInfo": {"groupId": group.to_base64(), "groupName": "", "revision": 2, "type": "DELIVER"}}})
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

async fn asked_for_it(b: &SignalCliBackend, g: &GroupId) -> bool {
    sent_to(b, g).await.iter().any(|e| matches!(e, ControlEvent::SyncRequest { .. }))
}

async fn said_hello(b: &SignalCliBackend, g: &GroupId, sid: &ServerId) -> bool {
    sent_to(b, g).await.iter().any(|e| matches!(e, ControlEvent::Hello { server_id, .. } if server_id == sid))
}

/// A server we make: we're its owner and a Signal admin of every group of
/// it, so reconciling it isn't blocked.
#[tokio::test]
async fn a_server_we_make_is_ours_to_manage() {
    let b = backend().await;
    let client = client(&b).await;
    let sid = client.create_server("The Owlery", None).await.unwrap();
    let m = client.manifest(&sid).unwrap();
    // What the bridge's sweep said of its own server every five minutes.
    let plan = client.reconcile(&sid).await.unwrap();
    assert!(plan.blocked.is_empty(), "{:?}", plan.blocked);
    let me = client.me();
    for g in std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)) {
        assert!(client.group_info(&g).unwrap().admins.contains(&me), "not an admin of a group we made");
    }
    assert_eq!(me.0, ME, "our ACI, not the PNI contact discovery gives for our own number");
    assert_eq!(m.owner, me);
}

/// What happened live: the owner gives us a role and adds us to the control
/// group, his app sends that edit as a delta (no use to us yet), and on our
/// ask answers with the whole server as a file. We load it and say hello.
#[tokio::test]
async fn added_to_a_server_we_load_it() {
    let b = backend().await;
    let client = client(&b).await;
    let mut owen = Owner::new("Spire Guild");
    let us = Aci(ME.into());
    let role = Role {
        id: RoleId::random(),
        name: "Bridge".into(),
        color: 0,
        emoji: None,
        position: 1,
        permissions: Permissions::MANAGE_WEBHOOKS.union(Permissions::MANAGE_CHANNELS),
        hoist: false,
        mentionable: false,
    };
    let made = owen.edit(|m| m.roles.push(role.clone()));
    let given = owen.edit(|m| {
        m.members.insert(us.clone(), Member { roles: [role.id.clone()].into(), sync: true, ..Default::default() });
    });
    owen.add_us(&b, &[OWEN, ME], &[OWEN], false).await;
    // In the control group of a server we don't know: we ask for it.
    until_async("a sync request once we're in its control group", || asked_for_it(&b, &owen.control)).await;
    owen.says(&b, &made).await;
    owen.says(&b, &given).await;
    owen.sends_snapshot_file(&b).await;
    until("the server loaded, with us in it", || client.manifest(&owen.sid).is_some_and(|m| m.is_member(&us) && m.roles.len() == 1)).await;
    until_async("our hello, so his app knows we run sigcord", || said_hello(&b, &owen.control, &owen.sid)).await;
    assert!(client.servers().iter().any(|s| s.name == "Spire Guild"));
}

/// Added while we were away (or while we had our identity wrong): at start
/// we find ourselves in a control group of a server we don't know and ask
/// for it at once. Its owner answers inline (a small server's way).
#[tokio::test]
async fn added_while_away_we_ask_on_start() {
    let b = backend().await;
    let mut owen = Owner::new("Spire Guild");
    let us = Aci(ME.into());
    owen.edit(|m| {
        m.members.insert(us.clone(), Member { sync: true, ..Default::default() });
    });
    owen.add_us(&b, &[OWEN, ME], &[OWEN], true).await;
    let client = client(&b).await;
    until_async("a sync request at start", || asked_for_it(&b, &owen.control)).await;
    owen.says(&b, &ControlEvent::Manifest { manifest: owen.manifest() }).await;
    until("the server loaded, with us in it", || client.manifest(&owen.sid).is_some_and(|m| m.is_member(&us))).await;
    until_async("our hello", || said_hello(&b, &owen.control, &owen.sid)).await;
}

/// A server that names neither us its owner nor us a manager isn't ours to
/// carry out, though we're a Signal admin of its groups. (The bridge's own
/// server, made while it took its PNI for itself, names that PNI as owner:
/// reconciling it would add that id to its groups as if it were an ACI.)
#[tokio::test]
async fn a_server_that_doesnt_make_us_a_manager_is_left_alone() {
    let b = backend().await;
    let mut owen = Owner::new("Spire Guild");
    let (us, bob) = (Aci(ME.into()), Aci(BOB.into()));
    owen.edit(|m| {
        m.members.insert(us.clone(), Member { sync: true, ..Default::default() });
        m.members.insert(bob.clone(), Member { sync: true, ..Default::default() });
    });
    // On Signal we're an admin of its control group, and Bob isn't in it.
    owen.add_us(&b, &[OWEN, ME], &[OWEN, ME], true).await;
    let client = client(&b).await;
    owen.says(&b, &ControlEvent::Manifest { manifest: owen.manifest() }).await;
    until("the server loaded", || client.manifest(&owen.sid).is_some()).await;
    let changes = async || b.call("fakeCounts", Value::Null, WAIT).await.unwrap()["updateGroup"].as_u64().unwrap_or(0);
    let before = changes().await;
    let plan = client.reconcile(&owen.sid).await.unwrap();
    assert!(plan.ops.is_empty() && plan.blocked.is_empty(), "{plan:?}");
    assert_eq!(changes().await, before, "no group changes");
    assert!(!client.group_info(&owen.control).unwrap().members.contains(&bob));
}

/// Our saved state as the run that took our PNI for us left it: it took in
/// Owen's server on his word (he owns it), but never saw us in it, so never
/// said hello. Whether it kept the control group depends on how it met it:
/// a start's read of all our groups keeps one (listing our ACI, which that
/// run didn't take for ours); a change to it is "left" and keeps nothing.
async fn saved_by_the_pni_run(b: &SignalCliBackend, owen: &Owner, kept_the_group: bool) -> std::path::PathBuf {
    let mut old = Engine::new(Aci(ME_PNI.into()));
    old.snapshot_arrived(owen.control, &Aci(OWEN.into()), owen.manifest());
    assert!(old.manifest(&owen.sid).is_some(), "taken in on its owner's word");
    if kept_the_group {
        let info = b.groups().await.unwrap().into_iter().find(|g| g.group.id == owen.control).unwrap();
        old.handle(BackendEvent::GroupUpdated { info });
    }
    let dir = std::env::temp_dir().join(format!("sg-joining-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("guild-state.json"), serde_json::to_vec(&old.snapshot()).unwrap()).unwrap();
    dir
}

/// Owen's server with us in it, and us in its control group on Signal.
async fn owen_with_us(b: &SignalCliBackend) -> Owner {
    let mut owen = Owner::new("Spire Guild");
    owen.edit(|m| {
        m.members.insert(Aci(ME.into()), Member { sync: true, ..Default::default() });
    });
    owen.add_us(b, &[OWEN, ME], &[OWEN], true).await;
    owen
}

async fn start_in(b: &Arc<SignalCliBackend>, dir: &std::path::Path) -> Client {
    Client::start(b.clone(), ClientOptions { data_dir: Some(dir.to_path_buf()), admin_reconcile_delay: Duration::ZERO, ..Default::default() }).await
}

/// The bridge's state when it got its own ACI back, if its control group
/// was kept: no news to joining (we're in it as saved), so joining's hello
/// never came. The start looks for servers that never had our hello.
#[tokio::test]
async fn a_server_that_never_had_our_hello_gets_it_at_start() {
    let b = backend().await;
    let owen = owen_with_us(&b).await;
    let dir = saved_by_the_pni_run(&b, &owen, true).await;
    let client = start_in(&b, &dir).await;
    until_async("our hello", || said_hello(&b, &owen.control, &owen.sid)).await;
    until_async("asking for anything newer", || asked_for_it(&b, &owen.control)).await;
    client.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same, if the group wasn't kept (the bridge's case, as no read of
/// all groups came between its joining and the restart): the start's read
/// brings the group as new, and joining says hello.
#[tokio::test]
async fn a_server_whose_control_group_comes_as_new_gets_our_hello_at_start() {
    let b = backend().await;
    let owen = owen_with_us(&b).await;
    let dir = saved_by_the_pni_run(&b, &owen, false).await;
    let client = start_in(&b, &dir).await;
    until_async("our hello", || said_hello(&b, &owen.control, &owen.sid)).await;
    until_async("asking for anything newer", || asked_for_it(&b, &owen.control)).await;
    client.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// signal-cli failing the start's read of our groups, having added us to a
/// server while we were away: nothing else would bring its control group.
/// The read is tried again, and the server asked for.
#[tokio::test]
async fn a_failed_read_of_our_groups_is_tried_again() {
    let b = backend().await;
    let owen = owen_with_us(&b).await;
    b.call("fakeFail", json!({"method": "listGroups", "n": 1}), WAIT).await.unwrap();
    let opts = ClientOptions { data_dir: None, admin_reconcile_delay: Duration::ZERO, save_interval: Duration::from_millis(50), ..Default::default() };
    let _client = Client::start(b.clone(), opts).await;
    until_async("a sync request once our groups are read", || asked_for_it(&b, &owen.control)).await;
}
