//! Two mock accounts call each other on this machine through RingRTC, with
//! signaling over the mock network. Neither answers, so no microphone or
//! speaker is used: the call rings, then each side hangs up or declines.

use std::sync::Arc;
use std::time::Duration;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::{until, WAIT};

use guild_calls::{CallControl, CallEvent, CallOptions, CallPhase, Calls};
use guild_core::client::{Client, ClientOptions};
use guild_core::mock::MockNetwork;
use tokio::sync::mpsc;

fn opts() -> CallOptions {
    // No relays on the mock, so straight over this machine; no devices.
    CallOptions { relay_only: false, default_devices: false, ..Default::default() }
}

async fn next_phase(rx: &mut mpsc::UnboundedReceiver<CallEvent>, want: fn(&CallPhase) -> bool) -> (u64, CallPhase) {
    let wait = async {
        loop {
            if let CallEvent::Phase { call, phase, .. } = rx.recv().await.unwrap() {
                eprintln!("phase: {phase:?}");
                if want(&phase) {
                    return (call, phase);
                }
            }
        }
    };
    tokio::time::timeout(WAIT, wait).await.expect("call phase in time")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ring_and_decline() {
    let _ = env_logger::builder().is_test(true).try_init();
    let net = MockNetwork::new();
    let (ada_b, bo_b) = (net.account("Ada"), net.account("Bo"));
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(ada_b), co()).await;
    let bo = Client::start(Arc::new(bo_b), co()).await;
    // Bo has accepted Ada (calls from a message request don't ring).
    let dm = guild_core::ids::dm_group(&ada.me()).unwrap();
    bo.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let ada_calls = Calls::start(ada.clone(), opts()).unwrap();
    let bo_calls = Calls::start(bo.clone(), opts()).unwrap();
    let (mut ada_ev, mut bo_ev) = (ada_calls.events(), bo_calls.events());

    let id = ada_calls.place(&bo.me()).await.unwrap();
    next_phase(&mut ada_ev, |p| matches!(p, CallPhase::Outgoing { video: false })).await;
    let (incoming, _) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Incoming { video: false })).await;
    assert_eq!(incoming, id);
    // ICE and DTLS connect over this machine; nobody has answered.
    next_phase(&mut ada_ev, |p| *p == CallPhase::Ringing).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Ringing).await;

    // Bo declines: both ends finish.
    bo_calls.hangup();
    let (_, ended) = next_phase(&mut ada_ev, |p| matches!(p, CallPhase::Ended(_))).await;
    assert_eq!(ended, CallPhase::Ended("RemoteHangup".into()));
    next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Ended(_))).await;
}

/// Bo's call only rings Ada: calling Cy drops it, and Ada's own goes on
/// (RingRTC, with one 1:1 call at a time, refused hers).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_ring_gives_way_to_a_call_we_place() {
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let bo = Client::start(Arc::new(net.account("Bo")), co()).await;
    let cy = Client::start(Arc::new(net.account("Cy")), co()).await;
    for (whose, caller) in [(&ada, &bo), (&cy, &ada)] {
        let dm = guild_core::ids::dm_group(&caller.me()).unwrap();
        whose.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    }
    let calls = |c: &Client| Calls::start(c.clone(), opts()).unwrap();
    let (ada_calls, bo_calls, cy_calls) = (calls(&ada), calls(&bo), calls(&cy));
    let (mut ada_ev, mut cy_ev) = (ada_calls.events(), cy_calls.events());

    let bos = bo_calls.place(&ada.me()).await.unwrap();
    next_phase(&mut ada_ev, |p| matches!(p, CallPhase::Incoming { .. })).await;
    let adas = ada_calls.place(&cy.me()).await.unwrap();
    assert_eq!(next_phase(&mut ada_ev, |p| matches!(p, CallPhase::Ended(_))).await, (bos, CallPhase::Ended("AppDroppedCall".into())));
    assert_eq!(next_phase(&mut ada_ev, |p| matches!(p, CallPhase::Outgoing { .. })).await.0, adas);
    assert_eq!(next_phase(&mut cy_ev, |p| matches!(p, CallPhase::Incoming { .. })).await.0, adas);
    ada_calls.hangup();
    next_phase(&mut ada_ev, |p| matches!(p, CallPhase::Ended(_))).await;
    bo_calls.hangup();
}

async fn remote_audio(rx: &mut mpsc::UnboundedReceiver<CallEvent>) -> bool {
    let wait = async {
        loop {
            if let CallEvent::RemoteAudio { on, .. } = rx.recv().await.unwrap() {
                return on;
            }
        }
    };
    tokio::time::timeout(WAIT, wait).await.expect("remote audio state in time")
}

/// Muted as the call is being placed: they're told as it connects. The next
/// call starts with the microphone on: the first they hear of it is that.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn muted_while_placing_holds_and_ends_with_the_call() {
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let bo = Client::start(Arc::new(net.account("Bo")), co()).await;
    let dm = guild_core::ids::dm_group(&ada.me()).unwrap();
    bo.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let ada_calls = Calls::start(ada.clone(), opts()).unwrap();
    let bo_calls = Calls::start(bo.clone(), opts()).unwrap();
    for mute_early in [true, false] {
        let (mut ada_ev, mut bo_ev, mut bo_heard) = (ada_calls.events(), bo_calls.events(), bo_calls.events());
        ada_calls.begin(false);
        if mute_early {
            ada_calls.set_muted(true);
        }
        ada_calls.place(&bo.me()).await.unwrap();
        let (id, _) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Incoming { .. })).await;
        bo_calls.begin(false);
        bo_calls.accept(id);
        next_phase(&mut ada_ev, |p| *p == CallPhase::Connected).await;
        next_phase(&mut bo_ev, |p| *p == CallPhase::Connected).await;
        if !mute_early {
            ada_calls.set_muted(false);
        }
        assert_eq!(remote_audio(&mut bo_heard).await, !mute_early);
        ada_calls.hangup();
        next_phase(&mut ada_ev, |p| *p == CallPhase::Concluded).await;
        next_phase(&mut bo_ev, |p| *p == CallPhase::Concluded).await;
    }
}

/// Answered: both sides connect; muting is passed on; hanging up ends it.
/// (No devices are picked, so RingRTC opens no microphone or speaker.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn answer_mute_and_hang_up() {
    let _ = env_logger::builder().is_test(true).try_init();
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let bo = Client::start(Arc::new(net.account("Bo")), co()).await;
    // Bo has accepted Ada (calls from a message request don't ring).
    let dm = guild_core::ids::dm_group(&ada.me()).unwrap();
    bo.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let ada_calls = Calls::start(ada.clone(), opts()).unwrap();
    let bo_calls = Calls::start(bo.clone(), opts()).unwrap();
    let (mut ada_ev, mut bo_ev) = (ada_calls.events(), bo_calls.events());

    ada_calls.place(&bo.me()).await.unwrap();
    let (id, _) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Incoming { .. })).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Ringing).await;
    bo_calls.accept(id);
    next_phase(&mut ada_ev, |p| *p == CallPhase::Connected).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Connected).await;

    let mut ada_all = ada_calls.events();
    bo_calls.set_muted(true);
    assert!(!remote_audio(&mut ada_all).await);
    bo_calls.set_muted(false);
    assert!(remote_audio(&mut ada_all).await);

    ada_calls.hangup();
    let (_, ended) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Ended(_))).await;
    assert_eq!(ended, CallPhase::Ended("RemoteHangup".into()));

    // Each side's chat has the call, answered.
    for (c, peer, outgoing) in [(&ada, bo.me(), true), (&bo, ada.me(), false)] {
        let dm = guild_core::ids::dm_group(&peer).unwrap();
        let line = || c.messages(&dm, 10, None).into_iter().find_map(|m| m.call);
        until("a call line", || line().is_some()).await;
        let line = line().unwrap();
        assert_eq!((line.state.as_str(), line.outgoing, line.video), ("answered", outgoing, false));
    }
}

/// Deafen through our RingRTC: before they answer (RingRTC makes the call a
/// moment after `place`) and mid-call, then undeafened. Nothing plays here
/// either way (no speaker is picked), so this checks the call carries on:
/// the sim tests in third_party/ringrtc check playout itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deafen_and_undeafen() {
    let _ = env_logger::builder().is_test(true).try_init();
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let bo = Client::start(Arc::new(net.account("Bo")), co()).await;
    let dm = guild_core::ids::dm_group(&ada.me()).unwrap();
    bo.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let ada_calls = Calls::start(ada.clone(), opts()).unwrap();
    let bo_calls = Calls::start(bo.clone(), opts()).unwrap();
    assert!(ada_calls.can_deafen());
    let (mut ada_ev, mut bo_ev) = (ada_calls.events(), bo_calls.events());

    ada_calls.place(&bo.me()).await.unwrap();
    ada_calls.set_deafened(true);
    let (id, _) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Incoming { .. })).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Ringing).await;
    bo_calls.accept(id);
    next_phase(&mut ada_ev, |p| *p == CallPhase::Connected).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Connected).await;

    bo_calls.set_deafened(true);
    ada_calls.set_deafened(false);
    bo_calls.set_deafened(false);
    // Still connected: muting still reaches the other side.
    let mut ada_all = ada_calls.events();
    bo_calls.set_muted(true);
    assert!(!remote_audio(&mut ada_all).await);

    ada_calls.hangup();
    let (_, ended) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Ended(_))).await;
    assert_eq!(ended, CallPhase::Ended("RemoteHangup".into()));
}

/// A call through this computer's default microphone and speaker, which
/// must not be a person's: Bo is muted, so what the speaker plays is what
/// Ada's microphone heard, through RingRTC and back. `./dev windows test
/// --calls` runs it on a sound server of its own, with beeps for a
/// microphone, and listens (tests/call-sound.sh).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "uses the default microphone and speaker; tests/call-sound.sh runs it"]
async fn a_call_carries_sound() {
    let _ = env_logger::builder().is_test(true).try_init();
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let bo = Client::start(Arc::new(net.account("Bo")), co()).await;
    let dm = guild_core::ids::dm_group(&ada.me()).unwrap();
    bo.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let with_devices = || CallOptions { default_devices: true, ..opts() };
    let ada_calls = Calls::start(ada.clone(), with_devices()).unwrap();
    let bo_calls = Calls::start(bo.clone(), with_devices()).unwrap();
    let (mut ada_ev, mut bo_ev) = (ada_calls.events(), bo_calls.events());

    // Nothing may play yet.
    tokio::time::sleep(Duration::from_secs(2)).await;
    ada_calls.place(&bo.me()).await.unwrap();
    let (id, _) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Incoming { .. })).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Ringing).await;
    bo_calls.accept(id);
    next_phase(&mut ada_ev, |p| *p == CallPhase::Connected).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Connected).await;
    bo_calls.set_muted(true);
    // Long enough for some beeps, then for the quiet after a hang-up.
    tokio::time::sleep(Duration::from_secs(6)).await;
    ada_calls.hangup();
    next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Ended(_))).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
}

/// A stand-in for Signal's call server: notes each request's first line and
/// Authorization header, and turns every one away.
fn fake_sfu() -> (String, std::sync::mpsc::Receiver<(String, String)>) {
    fake_sfu_saying("403 Forbidden")
}

fn fake_sfu_saying(status: &'static str) -> (String, std::sync::mpsc::Receiver<(String, String)>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let (mut auth, mut len) = (String::new(), 0usize);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let l = line.trim_end();
                if l.is_empty() {
                    break;
                }
                let lower = l.to_ascii_lowercase();
                if lower.starts_with("authorization:") {
                    auth = l["authorization:".len()..].trim().to_string();
                }
                if let Some(v) = lower.strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; len];
            let _ = reader.read_exact(&mut body);
            let _ = tx.send((first.trim_end().to_string(), auth));
            let reply = format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (url, rx)
}

/// Joining a group's call asks Signal's call server with the group's token
/// (shaped as RingRTC sends it); turned away, the call ends and we can join
/// again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn group_call_asks_the_call_server() {
    use base64::Engine as _;
    use guild_core::calls::GroupCallPhase;
    let _ = env_logger::builder().is_test(true).try_init();
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    let group = ada.manifest(&sid).unwrap().channels[0].group.id;
    let (sfu_url, requests) = fake_sfu();
    let calls = Calls::start(ada.clone(), CallOptions { sfu_url, ..opts() }).unwrap();
    let mut ev = calls.events();

    calls.join_group(&group).await.unwrap();
    assert!(calls.join_group(&group).await.is_err(), "one group call at a time");
    let bo = Client::start(Arc::new(net.account("Bo")), co()).await;
    assert!(calls.place(&bo.me()).await.unwrap_err().contains("already"), "no 1:1 call during a group call");
    let ended = tokio::time::timeout(WAIT, async {
        loop {
            if let CallEvent::Group { group: g, phase } = ev.recv().await.unwrap() {
                eprintln!("group phase: {phase:?}");
                assert_eq!(g, group);
                if let GroupCallPhase::Ended(reason) = phase {
                    return reason;
                }
            }
        }
    })
    .await
    .expect("the call ends");
    assert!(!ended.is_empty());

    let (line, auth) = requests.recv_timeout(WAIT).expect("a request to the call server");
    eprintln!("request: {line}");
    assert!(line.contains("/v2/conference/participants"), "{line}");
    let me = ada.me().0;
    let want = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{me}:{me}:mock-proof")));
    assert_eq!(auth, want);

    // Over, so joining again is allowed.
    tokio::time::sleep(Duration::from_millis(200)).await;
    calls.join_group(&group).await.unwrap();
    calls.leave_group();
}

/// A peek: nobody's in the call (the server's 404), or the server refuses.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn peek_a_group_call() {
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let sid = ada.create_server("Night Owls", None).await.unwrap();
    let group = ada.manifest(&sid).unwrap().channels[0].group.id;
    let (sfu_url, requests) = fake_sfu_saying("404 Not Found");
    let calls = Calls::start(ada.clone(), CallOptions { sfu_url, ..opts() }).unwrap();
    assert_eq!(calls.peek_group(&group).await, Ok(vec![]));
    let (line, _) = requests.recv_timeout(WAIT).unwrap();
    assert!(line.starts_with("GET /v2/conference/participants"), "{line}");

    let (sfu_url, _requests) = fake_sfu_saying("403 Forbidden");
    let calls = Calls::start(ada.clone(), CallOptions { sfu_url, ..opts() }).unwrap();
    assert!(calls.peek_group(&group).await.unwrap_err().contains("403"));
    // Not a group we're in: no token, no request.
    let other = guild_core::ids::GroupId([9; 32]);
    assert!(calls.peek_group(&other).await.is_err());
}

/// Video: Ada turns hers on and sends frames (a screen share, here); Bo
/// hears she's sending and his sink gets them, decoded, the size she sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn video_one_way() {
    use guild_core::calls::{PixelFormat, VideoFrom};
    let _ = env_logger::builder().is_test(true).try_init();
    let net = MockNetwork::new();
    let co = || ClientOptions { data_dir: None, ..Default::default() };
    let ada = Client::start(Arc::new(net.account("Ada")), co()).await;
    let bo = Client::start(Arc::new(net.account("Bo")), co()).await;
    let dm = guild_core::ids::dm_group(&ada.me()).unwrap();
    bo.answer_request(&dm, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    let ada_calls = Calls::start(ada.clone(), opts()).unwrap();
    let bo_calls = Calls::start(bo.clone(), opts()).unwrap();
    let (tx, mut frames) = tokio::sync::mpsc::unbounded_channel();
    bo_calls.set_video_sink(Some(Arc::new(move |from, f: guild_core::calls::VideoFrame| {
        // The middle pixel, to see it's Ada's red.
        let mid = ((f.height / 2 * f.width + f.width / 2) * 4) as usize;
        let _ = tx.send((from, f.width, f.height, f.rgba[mid..mid + 3].to_vec()));
    })));
    let (mut ada_ev, mut bo_ev) = (ada_calls.events(), bo_calls.events());
    ada_calls.place(&bo.me()).await.unwrap();
    let (id, _) = next_phase(&mut bo_ev, |p| matches!(p, CallPhase::Incoming { .. })).await;
    bo_calls.accept(id);
    next_phase(&mut ada_ev, |p| *p == CallPhase::Connected).await;
    next_phase(&mut bo_ev, |p| *p == CallPhase::Connected).await;

    let mut bo_all = bo_calls.events();
    ada_calls.set_video(true, true);
    let (w, h) = (320u32, 180u32);
    // BGRA, as macOS captures: pure red is (0, 0, 255, 255).
    let bgra: Vec<u8> = std::iter::repeat([0u8, 0, 255, 255]).take((w * h) as usize).flatten().collect();
    let pushing = {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop2, calls) = (stop.clone(), Arc::new(ada_calls));
        let c2 = calls.clone();
        let t = tokio::spawn(async move {
            while !stop2.load(std::sync::atomic::Ordering::Relaxed) {
                c2.push_frame(w, h, PixelFormat::Bgra, &bgra);
                tokio::time::sleep(Duration::from_millis(33)).await;
            }
        });
        (stop, t, calls)
    };
    let mut saw = (false, false);
    let got = tokio::time::timeout(WAIT, async {
        loop {
            tokio::select! {
                e = bo_all.recv() => match e.unwrap() {
                    CallEvent::RemoteVideo { on: true, .. } => saw.0 = true,
                    CallEvent::RemoteSharingScreen { on: true, .. } => saw.1 = true,
                    _ => {}
                },
                f = frames.recv() => {
                    let f = f.unwrap();
                    if saw.0 {
                        break f;
                    }
                }
            }
        }
    })
    .await
    .expect("Bo sees Ada's video");
    pushing.0.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = pushing.1.await;
    let (from, fw, fh, mid) = got;
    assert_eq!(from, VideoFrom::Peer(ada.me()));
    assert_eq!((fw, fh), (w, h));
    assert!(mid[0] > 200 && mid[1] < 60 && mid[2] < 60, "red, give or take the codec: {mid:?}");
    assert!(saw.1, "and that it's a screen share");
    pushing.2.hangup();
}

/// What the fake call server heard: the request line, the headers
/// (lowercase names), the body.
type Heard = (String, std::collections::HashMap<String, String>, Vec<u8>);

/// A call server answering every request with `status` and `body`.
fn fake_server(status: &'static str, body: &'static str) -> (String, std::sync::mpsc::Receiver<Heard>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut headers = std::collections::HashMap::new();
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
            let mut got = vec![0; len];
            let _ = reader.read_exact(&mut got);
            let _ = tx.send((first.trim_end().to_string(), headers, got));
            let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (url, rx)
}

/// Call links: reading one, making one, joining one's call, each asking
/// Signal's call server as RingRTC does, with core's credentials.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn call_links() {
    use base64::Engine as _;
    use guild_core::calls::GroupCallPhase;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let _ = env_logger::builder().is_test(true).try_init();
    let net = MockNetwork::new();
    let dir = std::env::temp_dir().join(format!("sg-call-links-{}", std::process::id()));
    let co = || ClientOptions { data_dir: Some(dir.clone()), ..Default::default() };
    let account = net.account("Ada");
    let ada = Client::start(Arc::new(account.clone()), co()).await;
    let me = ada.me().0;
    let recv = |rx: &std::sync::mpsc::Receiver<Heard>| rx.recv_timeout(WAIT).unwrap();

    // Not a link.
    let calls = Calls::start(ada.clone(), opts()).unwrap();
    assert!(calls.read_call_link("https://example.com/hello").await.unwrap_err().to_string().contains("isn't a Signal call link"));

    // Making one: PUT with the create credential, then the link the server's
    // answer makes (its epoch in the key).
    let (url, heard) = fake_server("200 OK", r#"{"name":"","restrictions":"adminApproval","revoked":false,"expiration":1893456000,"epoch":7}"#);
    let calls = Calls::start(ada.clone(), CallOptions { sfu_url: url, ..opts() }).unwrap();
    let made = calls.create_call_link("").await.unwrap();
    let (line, headers, body) = recv(&heard);
    assert!(line.starts_with("PUT /v1/call-link"), "{line}");
    let create = format!("{me}:link-create:32");
    assert_eq!(headers["authorization"], format!("Bearer create.{}", b64(create.as_bytes())));
    assert_eq!(headers["x-room-id"].len(), 64, "the room, hex");
    let sent: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sent["zkparams"], b64(b"mock-public-params"));
    let passkey = sent["adminPasskey"].as_str().unwrap().to_string();
    assert!(made.link.starts_with(guild_calls::CALL_LINK_PREFIX), "{}", made.link);
    assert!(made.approval && !made.revoked);
    assert_eq!(made.expires_at, 1_893_456_000_000);

    // Its passkey outlives the app: core has it after a restart.
    drop(calls);
    ada.shutdown();
    let ada = Client::start(Arc::new(account), co()).await;
    assert_eq!(ada.link_passkey(&made.room).unwrap().map(|p| b64(&p)).as_ref(), Some(&passkey));

    // Reading it back: GET with the auth credential, for the same room.
    let room = headers["x-room-id"].clone();
    let (url, heard) = fake_server("404 Not Found", "");
    let calls = Calls::start(ada.clone(), CallOptions { sfu_url: url, ..opts() }).unwrap();
    assert!(calls.read_call_link(&made.link).await.unwrap_err().to_string().contains("doesn't exist"));
    let (line, headers, _) = recv(&heard);
    assert!(line.starts_with("GET /v1/call-link"), "{line}");
    assert!(headers["authorization"].starts_with("Bearer auth."));
    assert_eq!(headers["x-room-id"], room);
    assert_eq!(hex::encode(made.room.0), room, "the call's id is its room");

    // Joining its call (a real endorsement key, as Signal's params give):
    // the call server is asked with the link's credential; turned away, the
    // call ends.
    let server = zkgroup::ServerSecretParams::generate([9; 32]);
    net.set_endorsement_key(zkgroup::serialize(&server.get_public_params().get_endorsement_public_key()));
    let (url, heard) = fake_server("403 Forbidden", "");
    let calls = Calls::start(ada.clone(), CallOptions { sfu_url: url, ..opts() }).unwrap();
    let mut ev = calls.events();
    let joined = calls.join_call_link(&made.link).await.unwrap();
    assert_eq!(joined, made.room);
    assert!(calls.join_call_link(&made.link).await.is_err(), "one call at a time");
    let (line, headers, _) = recv(&heard);
    assert!(line.contains("/v2/conference/participants"), "{line}");
    assert!(headers["authorization"].starts_with("Bearer auth."));
    let ended = tokio::time::timeout(WAIT, async {
        loop {
            if let CallEvent::Group { group, phase: GroupCallPhase::Ended(r) } = ev.recv().await.unwrap() {
                assert_eq!(group, made.room);
                break r;
            }
        }
    })
    .await
    .unwrap();
    assert!(!ended.is_empty());
    // The join says we made it, by the passkey core kept over the restart.
    let (_, _, body) = heard.try_iter().find(|(line, _, _)| line.starts_with("PUT /v2/conference/participants")).expect("a join");
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["adminPasskey"], passkey);

    // One whose passkey can't be saved isn't asked for.
    ada.shutdown();
    let (url, heard) = fake_server("200 OK", "{}");
    let calls = Calls::start(ada.clone(), CallOptions { sfu_url: url, ..opts() }).unwrap();
    assert_eq!(calls.create_call_link("").await.unwrap_err(), guild_core::calls::words::LINK_NOT_KEPT.text());
    assert!(heard.try_recv().is_err(), "the call server wasn't asked");
    let _ = std::fs::remove_dir_all(&dir);
}
