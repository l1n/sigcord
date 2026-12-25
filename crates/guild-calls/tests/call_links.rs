//! Call links we made, against a call server faked on this machine: what
//! changing and deleting one sends, what comes of each answer, and a call on
//! one: waiting to be let in, and who's asking. (Letting someone in and
//! putting someone out go to the call server over the call's own
//! connection, which this fake doesn't have.)

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::WAIT;

use guild_calls::{CallControl, CallEvent, CallOptions, Calls};
use guild_core::calls::links::{LinkChange, LinkKey, LinkState};
use guild_core::calls::{CallLinkInfo, GroupCallPhase};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::Aci;
use guild_core::mock::MockNetwork;
use serde_json::{json, Value};

/// What the fake call server heard: the request line, the headers
/// (lowercase names), the body as JSON.
type Heard = (String, HashMap<String, String>, Value);
type Answer = Arc<Mutex<Box<dyn FnMut(&str, &Value) -> (u16, String) + Send>>>;

/// A call server on this machine that answers as `answer` says.
fn server(answer: Answer) -> (CallOptions, Receiver<Heard>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut headers = HashMap::new();
            loop {
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                match line.trim_end().split_once(':') {
                    Some((k, v)) => headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string()),
                    None => break,
                };
            }
            let mut body = vec![0; headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0)];
            let _ = reader.read_exact(&mut body);
            let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let (status, said) = (answer.lock().unwrap())(first.trim_end(), &body);
            let _ = tx.send((first.trim_end().to_string(), headers, body));
            let _ = write!(stream, "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{said}", said.len());
        }
    });
    (CallOptions { relay_only: false, default_devices: false, sfu_url: url }, rx)
}

fn answering(f: impl FnMut(&str, &Value) -> (u16, String) + Send + 'static) -> Answer {
    Arc::new(Mutex::new(Box::new(f)))
}

fn link_json(approval: bool) -> String {
    json!({"name": "", "restrictions": if approval { "adminApproval" } else { "none" }, "revoked": false, "expiration": 4_000_000_000u64, "epoch": 7}).to_string()
}

async fn account() -> Client {
    Client::start(Arc::new(MockNetwork::new().account("Ada")), ClientOptions::default()).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn change_and_delete() {
    let ada = account().await;
    let next = Arc::new(Mutex::new((200u16, link_json(true))));
    let n = next.clone();
    let (opts, heard) = server(answering(move |_, _| n.lock().unwrap().clone()));
    let says = |status: u16, body: String| *next.lock().unwrap() = (status, body);
    let hear = || heard.recv_timeout(WAIT).unwrap();
    let calls = Calls::start(ada.clone(), opts).unwrap();

    // Made to be let into one by one, as Signal's apps make them; a name
    // that isn't taken doesn't lose the link.
    let made = calls.create_call_link(" Book  club ").await.unwrap();
    let (line, _, body) = hear();
    assert!(line.starts_with("PUT /v1/call-link"), "{line}");
    assert_eq!(body["restrictions"], "adminApproval");
    let passkey = body["adminPasskey"].clone();
    let (_, headers, named) = hear();
    assert_eq!(named["adminPasskey"], passkey);
    assert!(named["name"].as_str().is_some_and(|n| n.len() > 20) && !named.to_string().contains("Book"), "encrypted: {named}");
    let room = headers["x-room-id"].clone();
    assert_eq!(hex::encode(made.room.0), room);
    let listed = || ada.call_links().unwrap();
    assert_eq!((listed().len(), listed()[0].state), (1, LinkState::Live));

    // Each change alone in its request, for the same room, as its admin.
    for (change, field, want) in [
        (LinkChange::Rename { name: "Chess".into() }, "name", None),
        (LinkChange::Approval { on: false }, "restrictions", Some("none")),
    ] {
        // Only the server's word changes what we show.
        says(200, link_json(change != LinkChange::Approval { on: false }));
        ada.change_call_link(&calls, &made.room, &change).await.unwrap();
        let (line, headers, body) = hear();
        assert!(line.starts_with("PUT /v1/call-link"), "{line}");
        assert!(headers["authorization"].starts_with("Bearer auth."));
        assert_eq!((&headers["x-room-id"], &headers["x-epoch"]), (&room, &"7".to_string()));
        let mut keys: Vec<_> = body.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["adminPasskey".to_string(), field.to_string()]);
        if let Some(want) = want {
            assert_eq!(body[field], want);
        }
    }
    assert!(!listed()[0].approval);
    // Taking a name away sends none at all.
    calls.change_call_link(&made.link, b"passkey", &LinkChange::Rename { name: String::new() }).await.unwrap();
    assert_eq!(hear().2["name"], "");

    // Its call is on: the link and its passkey stay, and it says why.
    says(409, String::new());
    let e = ada.change_call_link(&calls, &made.room, &LinkChange::Delete).await.unwrap_err();
    assert!(e.contains("call is on"), "{e}");
    let (line, _, body) = hear();
    assert!(line.starts_with("DELETE /v1/call-link"), "{line}");
    assert_eq!(body, json!({"adminPasskey": passkey}));
    assert!(ada.link_passkey(&made.room).unwrap().is_some() && listed().len() == 1);
    // The server says yes, with nothing RingRTC can read in it.
    says(200, String::new());
    ada.change_call_link(&calls, &made.room, &LinkChange::Delete).await.unwrap();
    assert!(ada.link_passkey(&made.room).unwrap().is_none() && listed().is_empty());
    ada.shutdown();
}

/// Nobody answers: it says to check the connection, and nothing is lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline() {
    let ada = account().await;
    let (opts, _heard) = server(answering(|_, _| (200, link_json(true))));
    let calls = Calls::start(ada.clone(), opts).unwrap();
    let made = calls.create_call_link("").await.unwrap();
    // A port nothing listens on.
    let url = format!("http://{}", std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
    let calls = Calls::start(ada.clone(), CallOptions { relay_only: false, default_devices: false, sfu_url: url }).unwrap();
    let e = ada.change_call_link(&calls, &made.room, &LinkChange::Delete).await.unwrap_err();
    assert!(e.contains("connection"), "{e}");
    assert!(ada.link_passkey(&made.room).unwrap().is_some() && ada.call_links().unwrap().len() == 1);
    ada.shutdown();
}

/// How the call server names `who` in a link's call.
fn hidden(link: &CallLinkInfo, who: &Aci) -> String {
    let params = zkgroup::call_links::CallLinkSecretParams::derive_from_root_key(LinkKey::parse(&link.link).unwrap().bytes());
    let aci = libsignal_core::Aci::from(uuid::Uuid::parse_str(&who.0).unwrap());
    hex::encode(zkgroup::serialize(&params.encrypt_uid(aci.into())))
}

/// A call on a link, its fake server saying who's in it and who's waiting.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn waiting_and_asking() {
    let net = MockNetwork::new();
    let secret = zkgroup::ServerSecretParams::generate([9; 32]);
    net.set_endorsement_key(zkgroup::serialize(&secret.get_public_params().get_endorsement_public_key()));
    let (ada, bo) = (net.account("Ada"), net.account("Bo"));
    let ada = Client::start(Arc::new(ada), ClientOptions::default()).await;
    let bo = Client::start(Arc::new(bo), ClientOptions::default()).await;
    // (status Join is answered with, who's in, who's waiting)
    type Room = (&'static str, Vec<(u32, String)>, Vec<(u32, String)>);
    let room: Arc<Mutex<Room>> = Arc::new(Mutex::new(("ACTIVE", vec![], vec![])));
    let r = room.clone();
    let (opts, _heard) = server(answering(move |line, _| {
        let (status, inside, waiting) = r.lock().unwrap().clone();
        let people = |l: &[(u32, String)]| l.iter().map(|(d, u)| json!({"opaqueUserId": u, "demuxId": d})).collect::<Vec<_>>();
        if line.contains("/v1/call-link") {
            (200, link_json(true))
        } else if line.starts_with("PUT") {
            let said = json!({
                "demuxId": 16, "udpAddresses": ["127.0.0.1:9"], "iceUfrag": "ufrag", "icePwd": "a-made-up-ice-password",
                "dhePublicKey": hex::encode([9u8; 32]), "callCreator": "", "conferenceId": "era", "clientStatus": status,
            });
            (200, said.to_string())
        } else {
            (200, json!({"conferenceId": "era", "maxDevices": 8, "participants": people(&inside), "pendingClients": people(&waiting)}).to_string())
        }
    }));
    let on_ada = Calls::start(ada.clone(), opts.clone()).unwrap();
    let link = on_ada.create_call_link("").await.unwrap();
    async fn until<T>(ev: &mut tokio::sync::mpsc::UnboundedReceiver<CallEvent>, mut f: impl FnMut(&CallEvent) -> Option<T>) -> T {
        tokio::time::timeout(WAIT, async {
            loop {
                if let Some(t) = f(&ev.recv().await.unwrap()) {
                    return t;
                }
            }
        })
        .await
        .expect("it never came")
    }
    let phase = |want: GroupCallPhase| {
        move |e: &CallEvent| match e {
            CallEvent::Group { phase, .. } if *phase == want => Some(()),
            CallEvent::Group { phase: GroupCallPhase::Ended(r), .. } => panic!("ended: {r}"),
            _ => None,
        }
    };

    // Its admin goes in, and hears that Bo is asking, once each.
    let (a, b) = (hidden(&link, &ada.me()), hidden(&link, &bo.me()));
    *room.lock().unwrap() = ("ACTIVE", vec![(16, a.clone())], vec![(32, b.clone()), (48, b.clone())]);
    let mut ev = on_ada.events();
    on_ada.join_call_link(&link.link).await.unwrap();
    until(&mut ev, phase(GroupCallPhase::Joined)).await;
    let asking = |who: Vec<Aci>| move |e: &CallEvent| matches!(e, CallEvent::JoinRequests { who: w, .. } if *w == who).then_some(());
    until(&mut ev, asking(vec![bo.me()])).await;
    // He gave up.
    room.lock().unwrap().2.clear();
    until(&mut ev, asking(vec![])).await;
    on_ada.leave_group();
    until(&mut ev, phase(GroupCallPhase::Left)).await;

    // Bo, with the link alone, waits until he's let in, and isn't told who
    // else is asking.
    *room.lock().unwrap() = ("PENDING", vec![(32, a.clone())], vec![(16, b.clone())]);
    let on_bo = Calls::start(bo.clone(), opts).unwrap();
    let mut ev = on_bo.events();
    on_bo.join_call_link(&link.link).await.unwrap();
    let mut told = false;
    until(&mut ev, phase(GroupCallPhase::Waiting)).await;
    *room.lock().unwrap() = ("PENDING", vec![(32, a), (16, b)], vec![]);
    let joined = phase(GroupCallPhase::Joined);
    until(&mut ev, |e| {
        told |= matches!(e, CallEvent::JoinRequests { .. });
        joined(e)
    })
    .await;
    assert!(!told);
    on_bo.leave_group();
    tokio::time::sleep(Duration::from_millis(200)).await;
    ada.shutdown();
    bo.shutdown();
}
