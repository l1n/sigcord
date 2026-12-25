//! Signal's call server (SFU), faked on this machine: what a peek and a
//! join send it, and what happens when it turns a join away. The fake
//! answers every request with an HTTP error, so RingRTC never gets as far
//! as media, and no devices are picked.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::WAIT;

use base64::Engine as _;
use guild_calls::{CallControl, CallEvent, CallOptions, Calls};
use guild_core::calls::{Around, CallAction, CallInput, GroupCallPhase, GroupCallState};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::GroupId;
use guild_core::mock::MockNetwork;

fn opts(sfu_url: String) -> CallOptions {
    CallOptions { relay_only: false, default_devices: false, sfu_url }
}

/// Everything logged (RingRTC's and ours), to look for what mustn't be.
fn logs() -> Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| {
        struct Keep(Arc<Mutex<Vec<u8>>>);
        impl Write for Keep {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let kept = Arc::new(Mutex::new(Vec::new()));
        env_logger::Builder::new().parse_filters("info,ringrtc::core::group_call=debug").target(env_logger::Target::Pipe(Box::new(Keep(kept.clone())))).init();
        kept
    })
    .clone()
}

fn logged() -> String {
    String::from_utf8_lossy(&logs().lock().unwrap()).into_owned()
}

/// What the fake call server heard: the request line, the headers
/// (lowercase names), the body.
type Heard = (String, HashMap<String, String>, Vec<u8>);

/// A call server answering every request with `status` (an empty answer,
/// as Signal's 400s are).
fn fake_sfu(status: &'static str) -> (String, Receiver<Heard>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut headers = HashMap::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let l = line.trim_end();
                if l.is_empty() {
                    break;
                }
                if let Some((k, v)) = l.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let len = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0usize);
            let mut body = vec![0; len];
            let _ = reader.read_exact(&mut body);
            let _ = tx.send((first.trim_end().to_string(), headers, body));
            let _ = stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes());
        }
    });
    (url, rx)
}

/// Every request the call server has had, once it's had a moment.
fn all_heard(heard: &Receiver<Heard>) -> Vec<Heard> {
    std::iter::from_fn(|| heard.recv_timeout(Duration::from_millis(500)).ok()).collect()
}

/// A server of Ada's, and its voice channel's group.
async fn ada_and_a_voice_channel(net: &MockNetwork) -> (Client, GroupId) {
    let co = ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co).await;
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    let group = ada.manifest(&sid).unwrap().channels[0].group.id;
    (ada, group)
}

/// The group call's phases, as the engine says them, up to its end.
async fn phases_to_the_end(ev: &mut tokio::sync::mpsc::UnboundedReceiver<CallEvent>, group: GroupId) -> Vec<GroupCallPhase> {
    let mut seen = vec![];
    tokio::time::timeout(WAIT, async {
        loop {
            if let CallEvent::Group { group: g, phase } = ev.recv().await.unwrap() {
                assert_eq!(g, group);
                let end = matches!(phase, GroupCallPhase::Ended(_));
                seen.push(phase);
                if end {
                    return;
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the call ends: {seen:?}"));
    seen
}

/// A peek and a join ask as Signal's apps do: RingRTC's request, with a
/// User-Agent. Without one, Signal's call server answers 400 to both,
/// whatever the token (tls.rs, live_sfu_takes_our_peek).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_peek_and_a_join_say_who_we_are() {
    logs();
    let net = MockNetwork::new();
    let (ada, group) = ada_and_a_voice_channel(&net).await;
    let me = ada.me().0;
    let token = format!("{me}:mock-proof");
    // RingRTC's Basic auth: the token's first part, then the whole token.
    let basic = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{me}:{token}")));
    let (url, heard) = fake_sfu("400 Bad Request");
    let calls = Calls::start(ada.clone(), opts(url)).unwrap();

    assert_eq!(calls.peek_group(&group).await, Err("Signal's call server said 400.".into()));
    let (line, headers, body) = heard.recv_timeout(WAIT).unwrap();
    assert_eq!(line, "GET /v2/conference/participants HTTP/1.1");
    assert_eq!(headers.get("user-agent").map(String::as_str), Some(guild_calls::USER_AGENT));
    assert_eq!(headers["authorization"], basic);
    assert!(!headers.contains_key("x-room-id"), "a group's call is found by its token, as Signal's apps send it");
    assert!(body.is_empty());

    // Joining: RingRTC looks at who's there as it connects (a GET, as the
    // peek), and joins (a PUT). Both say who we are.
    let mut ev = calls.events();
    calls.join_group(&group).await.unwrap();
    phases_to_the_end(&mut ev, group).await;
    let asked = all_heard(&heard);
    for (line, headers, _) in &asked {
        assert_eq!(headers.get("user-agent").map(String::as_str), Some(guild_calls::USER_AGENT), "{line}");
        assert_eq!(headers["authorization"], basic, "{line}");
        assert!(!headers.contains_key("x-room-id"), "{line}");
    }
    let lines: Vec<_> = asked.iter().map(|(l, _, _)| l.as_str()).collect();
    assert!(lines.iter().all(|l| ["GET /v2/conference/participants HTTP/1.1", "PUT /v2/conference/participants HTTP/1.1"].contains(l)), "{lines:?}");
    let (_, headers, body) = asked.iter().find(|(l, _, _)| l.starts_with("PUT ")).expect("a join");
    assert_eq!(headers["content-type"], "application/json");
    let join: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let mut keys: Vec<_> = join.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["dhePublicKey", "hkdfExtraInfo", "icePwd", "iceUfrag", "requiresSvc"]);
    assert_eq!(join["hkdfExtraInfo"], "", "none, as Signal's apps send for a group");
    assert_eq!(join["dhePublicKey"].as_str().unwrap().len(), 64, "32 bytes, hex");
}

/// The call server turns the join away (400, or 403): the call ends saying
/// so (no Left first, which would lose why), the server isn't asked again,
/// and core's state shows the words and holds Join for a while, so the
/// app makes no new group client meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_join_ends_once_and_says_why() {
    logs();
    for (status, words) in [
        ("400 Bad Request", "Couldn't join: Signal's call server refused the request (400)"),
        ("403 Forbidden", "Couldn't join: Signal's call server didn't let you in (403)"),
    ] {
        let net = MockNetwork::new();
        let (ada, group) = ada_and_a_voice_channel(&net).await;
        let (url, heard) = fake_sfu(status);
        let calls = Calls::start(ada.clone(), opts(url)).unwrap();
        let mut ev = calls.events();
        let mut state = GroupCallState::new(ada.me());
        let around = Around::default();

        // As the app does: core says join, the engine joins, its events go back.
        let out = state.on_input(CallInput::Join { group, stage: None, ring: false }, &around, 1_000);
        assert_eq!(out, vec![CallAction::Join { group, muted: false }]);
        calls.join_group(&group).await.unwrap();
        let phases = phases_to_the_end(&mut ev, group).await;
        let code = &status[..3];
        assert_eq!(phases.last(), Some(&GroupCallPhase::Ended(format!("SfuClientFailedToJoin/{code}"))), "{phases:?}");
        assert!(!phases.contains(&GroupCallPhase::Left), "{phases:?}");
        let mut over = vec![];
        for phase in phases {
            over.extend(state.on_event(&CallEvent::Group { group, phase }, &around, 2_000));
        }
        assert_eq!(over, vec![CallAction::Over { group, words: Some(words.into()) }]);

        // Join pressed again at once: words, nothing for the engine.
        let again = state.on_input(CallInput::Join { group, stage: None, ring: false }, &around, 2_500);
        assert!(matches!(&again[..], [CallAction::Note { text }] if text.starts_with(words)), "{again:?}");

        // One join asked (and RingRTC's one look as it connects), no retry.
        let lines: Vec<_> = all_heard(&heard).into_iter().map(|(l, _, _)| l).collect();
        assert_eq!(lines.iter().filter(|l| l.starts_with("PUT ")).count(), 1, "{lines:?}");
        assert!(lines.iter().filter(|l| l.starts_with("GET ")).count() <= 1, "{lines:?}");
    }
}

/// Muted while Signal's group server is still being asked: RingRTC's client
/// for the call is muted from its start. (Nothing else here mutes one.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn muted_while_joining_starts_muted() {
    logs();
    let net = MockNetwork::new();
    let (ada, group) = ada_and_a_voice_channel(&net).await;
    net.set_call_auth_delay(Duration::from_millis(300));
    let (url, _heard) = fake_sfu("400 Bad Request");
    let calls = Arc::new(Calls::start(ada.clone(), opts(url)).unwrap());
    let mut ev = calls.events();
    calls.begin(false);
    let joining = tokio::spawn({
        let calls = calls.clone();
        async move { calls.join_group(&group).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!joining.is_finished());
    calls.set_muted(true);
    joining.await.unwrap().unwrap();
    phases_to_the_end(&mut ev, group).await;
    let log = logged();
    assert!(log.lines().any(|l| l.contains("(outer)::set_audio_muted") && l.contains("muted: true")));
}

/// RingRTC asks for the group's token and members as it connects and joins;
/// Signal's group server can answer after the call server has already
/// turned the join away. Nothing then reaches the ended client (RingRTC's
/// "Group Client not found", three a try, in the field).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_reaches_an_ended_call() {
    logs();
    let net = MockNetwork::new();
    let (ada, group) = ada_and_a_voice_channel(&net).await;
    net.set_call_auth_delay(Duration::from_millis(300));
    let (url, heard) = fake_sfu("400 Bad Request");
    let calls = Calls::start(ada.clone(), opts(url)).unwrap();
    let mut ev = calls.events();
    calls.join_group(&group).await.unwrap();
    phases_to_the_end(&mut ev, group).await;
    assert!(!all_heard(&heard).is_empty());
    // The app's buttons after the end: nothing to act on.
    calls.set_muted(true);
    calls.react("👍");
    calls.raise_hand(true);
    calls.leave_group();
    // Long enough for any token still on its way.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let log = logged();
    let stray: Vec<_> = log.lines().filter(|l| l.contains("Group Client not found")).collect();
    assert!(stray.is_empty(), "{stray:#?}");
    // And the next join can go ahead (core decides when).
    calls.join_group(&group).await.unwrap();
    phases_to_the_end(&mut ev, group).await;
}
