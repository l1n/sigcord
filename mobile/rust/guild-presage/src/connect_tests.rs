//! What goes out of itself each time we connect: presage's own receive
//! stream on a linked account, against a server of this test's own. See
//! docs/design/account-settings.md.

use crate::Mgr;
use futures::StreamExt as _;
use presage::libsignal_service::configuration::{ServiceConfiguration, SignalServers};
use presage::libsignal_service::grpc::GrpcChannels;
use presage::libsignal_service::messagepipe::WebSocketMessage;
use presage::libsignal_service::prelude::{ProfileKey, ProtobufMessage as _, Uuid};
use presage::libsignal_service::proto::{web_socket_message, WebSocketResponseMessage};
use presage::libsignal_service::protocol::{DeviceId, IdentityKey, KeyPair};
use presage::libsignal_service::provisioning::NewDeviceRegistration;
use presage::libsignal_service::push_service::{HttpAuth, PushService, ServiceIds};
use presage::libsignal_service::websocket::{SignalWebSocket, WebSocketType};
use presage::Manager;
use presage_store_sqlite::{OnNewIdentity, SqliteStore};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

/// What the server was asked, as "PUT /v1/…", with its body.
type Asked = (String, Vec<u8>);

/// Signal's websocket: says yes to all it's asked.
fn websocket(asked: Sender<Asked>) -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while let Ok((io, _)) = l.accept() {
            let asked = asked.clone();
            std::thread::spawn(move || {
                let mut ws = tungstenite::accept(io).unwrap();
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

/// Signal's gRPC, as far as noticing that it's asked: presage looks after
/// the pre-keys there, once it has said what it says of us.
fn grpc(asked: Sender<Asked>) -> url::Url {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap()).parse().unwrap();
    std::thread::spawn(move || {
        while l.accept().is_ok() {
            let _ = asked.send(("pre-keys".into(), vec![]));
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
async fn linked(dir: &std::path::Path) -> Mgr {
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
        account_entropy_pool: None,
        ephemeral_backup_key: None,
        read_receipts: Some(true),
    };
    Manager::finish_linking(store.clone(), SignalServers::Production, "test".into(), "made up".into(), data, |_| {}).await.unwrap();
    Manager::load_registered(store).await.unwrap()
}

async fn two_connections() {
    let dir = std::env::temp_dir().join(format!("sg-connect-{:x}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut m = linked(&dir).await;
    for _ in 0..2 {
        let (say, asked) = channel();
        let (port, grpc) = (websocket(say.clone()), grpc(say));
        m.use_websockets(connect(port, grpc.clone()).await, connect(port, grpc).await).await;
        let all = tokio::task::spawn_blocking(move || {
            let mut all: Vec<Asked> = vec![];
            while all.last().is_none_or(|(what, _)| what != "pre-keys") {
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
        assert_eq!(what, ["PUT /v1/devices/capabilities", "pre-keys"]);
        let body: serde_json::Value = serde_json::from_slice(&all[0].1).unwrap();
        let ours = serde_json::json!({
            "storage": true, "transfer": false, "attachmentBackfill": false, "spqr": true, "profiles_v2": false, "usernameChangeSyncMessage": true,
        });
        assert_eq!(body, ours);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_connection_says_what_this_device_can_do_and_nothing_of_the_account() {
    // presage's futures are big: as unsaved_tests.rs does.
    let test = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(|| {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(tokio::task::LocalSet::new().run_until(two_connections()));
    });
    test.unwrap().join().unwrap();
}
