//! What goes out of itself each time we connect, and what we answer our
//! other devices: presage's own receive stream on a linked account, against
//! a server of this test's own. See docs/design/account-settings.md.

use crate::sim::{bundle_of, Device};
use crate::Mgr;
use futures::StreamExt as _;
use presage::libsignal_service::configuration::{ServiceConfiguration, SignalServers};
use presage::libsignal_service::grpc::GrpcChannels;
use presage::libsignal_service::libsignal_account_keys::AccountEntropyPool;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::messagepipe::{WebSocketMessage, WebSocketRequestMessage};
use presage::libsignal_service::prelude::{ProfileKey, ProtobufMessage as _, Uuid};
use presage::libsignal_service::proto::sync_message::{request, Content as SyncContent, Request};
use presage::libsignal_service::proto::{envelope, web_socket_message, Envelope, SyncMessage, WebSocketResponseMessage};
use presage::libsignal_service::protocol::{process_prekey_bundle, DeviceId, IdentityKey, KeyPair, ServiceId};
use presage::libsignal_service::provisioning::NewDeviceRegistration;
use presage::libsignal_service::push_service::{HttpAuth, PushService, ServiceIds};
use presage::libsignal_service::websocket::{SignalWebSocket, WebSocketType};
use presage::model::messages::Received;
use presage::store::Store as _;
use presage::Manager;
use presage_store_sqlite::{OnNewIdentity, SqliteStore};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, SystemTime};

/// What the server was asked, as "PUT /v1/…", with its body.
type Asked = (String, Vec<u8>);

/// What presage does next once it has said what it says of us: our keys.
const PRE_KEYS: &str = "/org.signal.chat.keys.Keys/SetEcSignedPreKey";
const CAPABILITIES: &str = "PUT /v1/devices/capabilities";

/// Signal's websocket: brings `come`, then says that's all, and says yes to
/// all it's asked. (Nothing to bring: it doesn't say so either.)
fn websocket(asked: Sender<Asked>, come: Vec<Envelope>) -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while let Ok((io, _)) = l.accept() {
            let (asked, come) = (asked.clone(), come.clone());
            std::thread::spawn(move || {
                let mut ws = tungstenite::accept(io).unwrap();
                let all = come.iter().map(|e| ("/api/v1/message", Some(e.encode_to_vec())));
                for (id, (path, body)) in all.chain((!come.is_empty()).then_some(("/api/v1/queue/empty", None))).enumerate() {
                    let request = WebSocketRequestMessage { verb: Some("PUT".into()), path: Some(path.into()), body, id: Some(id as u64), ..Default::default() };
                    let m = WebSocketMessage { r#type: Some(web_socket_message::Type::Request.into()), request: Some(request), ..Default::default() };
                    ws.send(tungstenite::Message::Binary(m.encode_to_vec().into())).unwrap();
                }
                while let Ok(m) = ws.read() {
                    let Some(r) = WebSocketMessage::decode(&m.into_data()[..]).ok().and_then(|m| m.request) else { continue };
                    let _ = asked.send((format!("{} {}", r.verb(), r.path()), r.body().to_vec()));
                    let yes = WebSocketResponseMessage { id: r.id, status: Some(200), message: Some("OK".into()), body: Some(b"{}".to_vec()), ..Default::default() };
                    let yes = WebSocketMessage { r#type: Some(web_socket_message::Type::Response.into()), response: Some(yes), ..Default::default() };
                    let _ = ws.send(tungstenite::Message::Binary(yes.encode_to_vec().into()));
                }
            });
        }
    });
    port
}

/// Signal's gRPC, as far as noticing what it's asked: it does none of it.
async fn grpc(asked: Sender<Asked>) -> url::Url {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", l.local_addr().unwrap()).parse().unwrap();
    tokio::spawn(async move {
        while let Ok((io, _)) = l.accept().await {
            let asked = asked.clone();
            tokio::spawn(async move {
                let Ok(mut calls) = h2::server::handshake(io).await else { return };
                while let Some(Ok((r, mut reply))) = calls.accept().await {
                    let _ = asked.send((r.uri().path().to_owned(), vec![]));
                    // UNIMPLEMENTED
                    let no = http::Response::builder().header("content-type", "application/grpc").header("grpc-status", 12).body(()).unwrap();
                    let _ = reply.send_response(no, true);
                }
            });
        }
    });
    at
}

async fn connect<C: WebSocketType>(port: u16, grpc: url::Url) -> SignalWebSocket<C> {
    use reqwest_websocket::Upgrade as _;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let ws = client.get(format!("ws://127.0.0.1:{port}")).upgrade().send().await.unwrap().into_websocket().await.unwrap();
    let mut cfg = ServiceConfiguration::from(SignalServers::Production);
    cfg.grpc_url = grpc;
    let auth = HttpAuth { username: "a.2".into(), password: "made up".into() };
    let grpc = GrpcChannels::new(&cfg, Some(&auth), "test").unwrap();
    let (ws, running) = SignalWebSocket::new(ws, grpc, "/v1/keepalive".into(), PushService::new(SignalServers::Production, None, "test"));
    tokio::spawn(running);
    ws
}

/// An account with us as its second device.
pub(crate) async fn linked(dir: &std::path::Path) -> Mgr {
    let store = SqliteStore::open(&format!("sqlite://{}", dir.join("presage.db").display()), OnNewIdentity::Trust).await.unwrap();
    let mut rng = rand::rng();
    let (a, p) = (KeyPair::generate(&mut rng), KeyPair::generate(&mut rng));
    let data = NewDeviceRegistration {
        phone_number: "+12025550123".parse().unwrap(),
        device_id: DeviceId::new(2).unwrap(),
        registration_id: 7,
        pni_registration_id: 8,
        service_ids: ServiceIds { aci: Uuid::from_u128(10), pni: Uuid::from_u128(9) },
        aci_private_key: a.private_key,
        aci_public_key: IdentityKey::new(a.public_key),
        pni_private_key: p.private_key,
        pni_public_key: IdentityKey::new(p.public_key),
        profile_key: ProfileKey::create([5; 32]),
        account_entropy_pool: Some(AccountEntropyPool::generate(&mut rng)),
        ephemeral_backup_key: None,
        read_receipts: Some(true),
    };
    Manager::finish_linking(store.clone(), SignalServers::Production, "test".into(), "made up".into(), data, |_| {}).await.unwrap();
    Manager::load_registered(store).await.unwrap()
}

pub(crate) fn a_folder() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sg-connect-{:x}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn two_connections() {
    let dir = a_folder();
    let mut m = linked(&dir).await;
    for _ in 0..2 {
        let (say, asked) = channel();
        let (port, grpc) = (websocket(say.clone(), vec![]), grpc(say).await);
        m.use_websockets(connect(port, grpc.clone()).await, connect(port, grpc).await).await;
        let all = tokio::task::spawn_blocking(move || {
            let mut all: Vec<Asked> = vec![];
            while all.last().is_none_or(|(what, _)| what != PRE_KEYS) {
                all.push(asked.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| panic!("no pre-keys after {all:?}")));
            }
            all
        });
        let mut stream = std::pin::pin!(m.receive_messages().await.unwrap());
        let all = tokio::select! {
            all = all => all.unwrap(),
            _ = async { while stream.next().await.is_some() {} } => panic!("the stream ended"),
        };
        let what: Vec<&str> = all.iter().map(|(what, _)| what.as_str()).collect();
        // Above all not /v1/accounts/attributes: its registration lock,
        // "findable by number" and access key are the whole account's.
        assert_eq!(what, [CAPABILITIES, PRE_KEYS]);
        let body: serde_json::Value = serde_json::from_slice(&all[0].1).unwrap();
        let ours = serde_json::json!({
            "storage": true, "transfer": false, "attachmentBackfill": false, "spqr": true, "profiles_v2": false, "usernameChangeSyncMessage": true, "replyPrivately": true,
        });
        assert_eq!(body, ours);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Our phone asks for the contacts, the keys and the block list.
async fn asked_by_our_phone() {
    let dir = a_folder();
    let mut m = linked(&dir).await;
    let (us, me) = (Device::address(Uuid::from_u128(10), 2), ServiceId::Aci(Uuid::from_u128(10).into()));
    let phone = Device::new(&me.service_id_string(), 1);
    let ours = bundle_of(&m.store().aci_protocol_store(), 7, us.device_id()).await;
    process_prekey_bundle(&us, &phone.addr, &mut phone.store.clone(), &mut phone.store.clone(), &ours, SystemTime::now(), &mut rand::rng()).await.unwrap();
    let mut come = vec![];
    for (n, what) in [request::Type::Contacts, request::Type::Keys, request::Type::Blocked].into_iter().enumerate() {
        let request = SyncMessage { content: Some(SyncContent::Request(Request { r#type: Some(what.into()) })), ..Default::default() };
        let sealed = phone.encrypt(&us, &crate::stories::pad(4, &ContentBody::from(request).into_proto().encode_to_vec())).await.unwrap();
        let at = guild_core::ids::now_ms() + n as u64;
        come.push(Envelope {
            r#type: Some(envelope::Type::PrekeyMessage.into()),
            source_service_id: Some(me.service_id_string()),
            source_device_id: Some(1),
            destination_service_id: Some(me.service_id_string()),
            client_timestamp: Some(at),
            server_timestamp: Some(at),
            content: Some(sealed.serialize().to_vec()),
            ..Default::default()
        });
    }
    let (say, asked) = channel();
    let (port, grpc) = (websocket(say.clone(), come), grpc(say).await);
    m.use_websockets(connect(port, grpc.clone()).await, connect(port, grpc).await).await;
    // An answer would go out in the background: see all of that end.
    let background = tokio::task::LocalSet::new();
    let came = background.run_until(async {
        let mut stream = std::pin::pin!(m.receive_messages().await.unwrap());
        let mut came = vec![];
        while let Some(Received::Content(c, _)) = stream.next().await {
            came.push(matches!(c.body, ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::Request(_)), .. })));
        }
        came
    });
    assert_eq!(tokio::time::timeout(Duration::from_secs(60), came).await.expect("the queue ends"), [true; 3]);
    tokio::time::timeout(Duration::from_secs(60), background).await.expect("what goes on in the background ends");
    let answers: Vec<String> = asked.try_iter().map(|(what, _)| what).filter(|what| what != CAPABILITIES && what != PRE_KEYS).collect();
    assert_eq!(answers, [""; 0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// presage's futures are big: as unsaved_tests.rs does.
fn run(test: impl AsyncFnOnce() + Send + 'static) {
    let test = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(|| {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(tokio::task::LocalSet::new().run_until(test()));
    });
    test.unwrap().join().unwrap();
}

#[test]
fn a_connection_says_what_this_device_can_do_and_nothing_of_the_account() {
    run(two_connections);
}

/// A list of ours would be taken for the phone's, and a key for the one in
/// use (docs/design/account-settings.md).
#[test]
fn our_phone_asking_gets_no_answer() {
    run(asked_by_our_phone);
}
