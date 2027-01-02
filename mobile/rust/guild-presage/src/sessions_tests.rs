//! Sessions set aside, with the real sender and reader (our patched
//! libsignal-service, third_party/presage/libsignal-service) on presage's
//! real store, against friends made here and a server of this test's own
//! on this computer. See docs/design/broken-sessions.md, "Sessions set
//! aside".

use crate::sim::{bundle_of, Device};
use bytes::Bytes;
use presage::libsignal_service::cipher::ServiceCipher;
use presage::libsignal_service::configuration::{ServiceConfiguration, SignalServers};
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::grpc::proto::chat::{common::*, keys::*, messages::*};
use presage::libsignal_service::grpc::GrpcChannels;
use presage::libsignal_service::prelude::{ProfileKey, ProtobufMessage as _, Uuid};
use presage::libsignal_service::proto::{envelope, DataMessage, Envelope};
use presage::libsignal_service::protocol::{
    process_prekey_bundle, Aci, CiphertextMessage, CiphertextMessageType, DeviceId, IdentityKey, KeyPair, Pni, PreKeySignalMessage, ProtocolAddress,
    ServiceId, SessionRecord, SessionStore, SessionUsabilityRequirements, SignalMessage,
};
use presage::libsignal_service::provisioning::NewDeviceRegistration;
use presage::libsignal_service::push_service::{HttpAuth, PushService, ServiceIds};
use presage::libsignal_service::sender::MessageSender;
use presage::libsignal_service::websocket::{SignalWebSocket, WebSocketType};
use presage::store::Store as _;
use presage::Manager;
use presage_store_sqlite::{OnNewIdentity, SqliteStore};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::SystemTime;

type Ours = <SqliteStore as presage::store::Store>::AciStore;

const ME: Uuid = Uuid::from_u128(0xa0000000_0000_4000_8000_0000000000a1);
const FRIEND: &str = "f0000000-0000-4000-8000-0000000000f1";
const OUR_REGISTRATION: u32 = 7;

/// Signal, for us and one friend: which devices they have now, and what's
/// come for them. Our phone gets what we sync to it, and no one looks.
struct Server {
    phone: Device,
    devices: BTreeMap<u32, Device>,
    came: Vec<(u32, i32, Vec<u8>)>,
    /// How often we asked for the friend's keys.
    keys_asked: usize,
    /// What happens here while the next message to the friend is on its way.
    meanwhile: Option<futures::future::LocalBoxFuture<'static, ()>>,
}

impl Server {
    async fn answer(this: &RefCell<Self>, path: &str, body: &[u8]) -> Vec<u8> {
        match path {
            "/org.signal.chat.keys.Keys/GetPreKeys" => {
                let r = GetPreKeysRequest::decode(body).unwrap();
                let one = r.device_id;
                let ours = r.target_identifier.unwrap().uuid == ME.as_bytes();
                this.borrow_mut().keys_asked += usize::from(!ours);
                let all = if ours { [(1, this.borrow().phone.clone())].into() } else { this.borrow().devices.clone() };
                let asked: Vec<Device> = all.iter().filter(|(d, _)| one.is_none_or(|o| o == **d)).map(|(_, d)| d.clone()).collect();
                let mut found = AccountPreKeyBundles::default();
                for d in asked {
                    let b = d.bundle().await;
                    found.identity_key = b.identity_key().unwrap().serialize().to_vec();
                    let id = |n: u32| n as i32;
                    let device = DevicePreKeyBundle {
                        ec_signed_pre_key: Some(EcSignedPreKey {
                            key_id: id(b.signed_pre_key_id().unwrap().into()),
                            public_key: b.signed_pre_key_public().unwrap().serialize().to_vec(),
                            signature: b.signed_pre_key_signature().unwrap().to_vec(),
                        }),
                        ec_one_time_pre_key: Some(EcPreKey { key_id: id(b.pre_key_id().unwrap().unwrap().into()), public_key: b.pre_key_public().unwrap().unwrap().serialize().to_vec() }),
                        kem_one_time_pre_key: Some(KemSignedPreKey {
                            key_id: id(b.kyber_pre_key_id().unwrap().into()),
                            public_key: b.kyber_pre_key_public().unwrap().serialize().to_vec(),
                            signature: b.kyber_pre_key_signature().unwrap().to_vec(),
                        }),
                        registration_id: d.registration_id(),
                    };
                    found.device_pre_keys.insert(d.device(), device);
                }
                let response = if found.device_pre_keys.is_empty() {
                    get_pre_keys_response::Response::TargetNotFound(Default::default())
                } else {
                    get_pre_keys_response::Response::PreKeys(found)
                };
                GetPreKeysResponse { response: Some(response) }.encode_to_vec()
            }
            "/org.signal.chat.messages.Messages/SendMessage" => {
                use send_message_authenticated_sender_response::Response;
                let r = SendAuthenticatedSenderMessageRequest::decode(body).unwrap();
                let sent = r.messages.unwrap().messages;
                let meanwhile = this.borrow_mut().meanwhile.take();
                if let Some(meanwhile) = meanwhile {
                    meanwhile.await;
                }
                let mut s = this.borrow_mut();
                let named: BTreeSet<u32> = sent.keys().copied().collect();
                let have: BTreeSet<u32> = s.devices.keys().copied().collect();
                let wrong = MismatchedDevices {
                    service_identifier: r.destination,
                    missing_devices: have.difference(&named).copied().collect(),
                    extra_devices: named.difference(&have).copied().collect(),
                    stale_devices: sent.iter().filter(|(d, m)| s.devices.get(d).is_some_and(|x| x.registration_id() != m.registration_id)).map(|(d, _)| *d).collect(),
                };
                let ok = wrong.missing_devices.is_empty() && wrong.extra_devices.is_empty() && wrong.stale_devices.is_empty();
                if ok {
                    s.came.extend(sent.into_iter().map(|(d, m)| (d, m.r#type, m.payload)));
                }
                SendMessageAuthenticatedSenderResponse { response: Some(if ok { Response::Success(()) } else { Response::MismatchedDevices(wrong) }) }.encode_to_vec()
            }
            "/org.signal.chat.messages.Messages/SendSyncMessage" => {
                use send_message_authenticated_sender_response::Response;
                SendMessageAuthenticatedSenderResponse { response: Some(Response::Success(())) }.encode_to_vec()
            }
            other => panic!("{other} isn't known here"),
        }
    }

    /// Answers on a port of this computer, for as long as the test runs.
    async fn start(this: Rc<RefCell<Self>>) -> url::Url {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", l.local_addr().unwrap()).parse().unwrap();
        tokio::task::spawn_local(async move {
            while let Ok((io, _)) = l.accept().await {
                let this = this.clone();
                tokio::task::spawn_local(async move {
                    let mut calls = h2::server::handshake(io).await.unwrap();
                    while let Some(Ok((r, mut reply))) = calls.accept().await {
                        let this = this.clone();
                        tokio::task::spawn_local(async move {
                            let path = r.uri().path().to_owned();
                            let (mut from, mut body) = (r.into_body(), vec![]);
                            while let Some(part) = from.data().await {
                                body.extend_from_slice(&part.unwrap());
                            }
                            // gRPC puts five bytes before a message: not
                            // compressed, and its length.
                            let answer = Self::answer(&this, &path, &body[5..]).await;
                            let mut framed = vec![0];
                            framed.extend((answer.len() as u32).to_be_bytes());
                            framed.extend(answer);
                            let head = http::Response::builder().header("content-type", "application/grpc").body(()).unwrap();
                            let mut out = reply.send_response(head, false).unwrap();
                            out.send_data(Bytes::from(framed), false).unwrap();
                            out.send_trailers(http::HeaderMap::from_iter([(http::HeaderName::from_static("grpc-status"), 0.into())])).unwrap();
                        });
                    }
                });
            }
        });
        at
    }
}

/// A websocket nothing is said on: the sender asks for one, and says all it
/// says here by gRPC.
async fn quiet<C: WebSocketType>(cfg: &ServiceConfiguration, push: &PushService) -> SignalWebSocket<C> {
    use reqwest_websocket::Upgrade as _;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("ws://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut ws = tungstenite::accept(l.accept().unwrap().0).unwrap();
        while ws.read().is_ok() {}
    });
    let ws = reqwest::Client::new().get(at).upgrade().send().await.unwrap().into_websocket().await.unwrap();
    let auth = HttpAuth { username: format!("{ME}.2"), password: "made up".into() };
    let grpc = GrpcChannels::new(cfg, Some(&auth), "test").unwrap();
    SignalWebSocket::new(ws, grpc, "/v1/keepalive".into(), push.clone()).0
}

/// Us: an account on presage's store, and a friend with some devices.
struct World {
    server: Rc<RefCell<Server>>,
    store: Ours,
    cipher: ServiceCipher<Ours>,
    sender: MessageSender<Ours>,
    friend: Device,
    dir: std::path::PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn me() -> ProtocolAddress {
    Device::address(ME, 2)
}

impl World {
    async fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sg-sessions-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap();
        let mut rng = rand::rng();
        let (a, p) = (KeyPair::generate(&mut rng), KeyPair::generate(&mut rng));
        let data = NewDeviceRegistration {
            phone_number: "+12025550123".parse().unwrap(),
            device_id: DeviceId::new(2).unwrap(),
            registration_id: OUR_REGISTRATION,
            pni_registration_id: 8,
            service_ids: ServiceIds { aci: ME, pni: Uuid::from_u128(9) },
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
        let store = store.aci_protocol_store();
        let friend = Device::new(FRIEND, 1);
        let server = Rc::new(RefCell::new(Server { phone: Device::new(&ME.to_string(), 1), devices: [(1, friend.clone())].into(), came: vec![], keys_asked: 0, meanwhile: None }));
        // Nothing here asks Signal: `push` is only for files, and there are none.
        let push = PushService::new(SignalServers::Production, None, "test");
        let mut cfg = ServiceConfiguration::from(SignalServers::Production);
        cfg.grpc_url = Server::start(server.clone()).await;
        let cipher = ServiceCipher::new(store.clone(), vec![], me());
        let ids = presage::libsignal_service::protocol::IdentityKeyStore::get_identity_key_pair(&store).await.unwrap();
        let sender = MessageSender::new(
            quiet(&cfg, &push).await,
            quiet(&cfg, &push).await,
            push,
            cipher.clone(),
            store.clone(),
            Aci::from(ME),
            Pni::from(Uuid::from_u128(9)),
            ids,
            None,
            DeviceId::new(2).unwrap(),
        );
        World { server, store, cipher, sender, friend, dir }
    }

    /// Gives the friend another device, which the server knows.
    fn another(&self, device: u8) -> Device {
        let d = self.friend.sibling(device);
        self.server.borrow_mut().devices.insert(device.into(), d.clone());
        d
    }

    /// One of the friend's devices starts a session with us.
    async fn they_start(&self, d: &Device) {
        let ours = bundle_of(&self.store, OUR_REGISTRATION, me().device_id()).await;
        process_prekey_bundle(&me(), &d.addr, &mut d.store.clone(), &mut d.store.clone(), &ours, SystemTime::now(), &mut rand::rng()).await.unwrap();
    }

    /// We start one with it.
    async fn we_start(&self, d: &Device) {
        let theirs = d.bundle().await;
        process_prekey_bundle(&d.addr, &me(), &mut self.store.clone(), &mut self.store.clone(), &theirs, SystemTime::now(), &mut rand::rng()).await.unwrap();
    }

    /// It writes to us in the open; the message is on its way.
    async fn they_write(&self, d: &Device, text: &str) -> CiphertextMessage {
        self.they_send(d, &ContentBody::DataMessage(DataMessage { body: Some(text.into()), ..Default::default() }).into_proto().encode_to_vec()).await
    }

    async fn they_send(&self, d: &Device, content: &[u8]) -> CiphertextMessage {
        d.encrypt(&me(), &crate::stories::pad(4, content)).await.unwrap()
    }

    /// It arrives: what the app gets.
    async fn arrives(&mut self, d: &Device, m: &CiphertextMessage) -> Result<String, String> {
        match self.opens(d, m).await? {
            ContentBody::DataMessage(d) => Ok(d.body.unwrap()),
            other => Err(format!("{other:?}")),
        }
    }

    async fn opens(&mut self, d: &Device, m: &CiphertextMessage) -> Result<ContentBody, String> {
        open(&mut self.cipher, d, m).await
    }

    /// We write to the friend.
    async fn we_write(&mut self, text: &str) -> Result<Vec<u32>, String> {
        let m = DataMessage { body: Some(text.into()), ..Default::default() };
        let mut to: Vec<u32> =
            self.sender.send_message(&self.friend.service_id(), None, m, 1_797_000_000_000, false, false).await.map_err(|e| e.to_string())?.devices.into_iter().map(u32::from).collect();
        to.sort_unstable();
        Ok(to)
    }

    /// What came for the friend's devices and hasn't been read, opened there.
    async fn they_read(&self) -> Vec<(u32, String)> {
        let came = std::mem::take(&mut self.server.borrow_mut().came);
        let mut read = vec![];
        for (device, kind, bytes) in came {
            let d = self.server.borrow().devices[&device].clone();
            let m = if kind == SendMessageType::PrekeyMessage as i32 {
                CiphertextMessage::PreKeySignalMessage(PreKeySignalMessage::try_from(&bytes[..]).unwrap())
            } else {
                CiphertextMessage::SignalMessage(SignalMessage::try_from(&bytes[..]).unwrap())
            };
            let mut open = d.decrypt(&me(), &m).await.unwrap();
            open.truncate(open.iter().rposition(|b| *b == 0x80).unwrap());
            let c = presage::libsignal_service::proto::Content::decode(&open[..]).unwrap();
            let Some(presage::libsignal_service::proto::content::Content::DataMessage(m)) = c.content else { panic!("not a message: {c:?}") };
            read.push((device, m.body.unwrap()));
        }
        read.sort();
        read
    }

    async fn record(&self, d: &Device) -> Option<SessionRecord> {
        self.store.load_session(&d.addr).await.unwrap()
    }

    async fn active(&self, d: &Device) -> bool {
        self.record(d).await.is_some_and(|r| r.has_usable_sender_chain(SystemTime::now(), SessionUsabilityRequirements::NotStale).unwrap())
    }

    async fn set_aside(&self, d: &Device) {
        let mut r = self.record(d).await.unwrap();
        r.archive_current_state().unwrap();
        self.store.clone().store_session(&d.addr, &r).await.unwrap();
    }

    /// Both have started a session, and each keeps to its own: the
    /// friend's messages, all written before they hear from us, cross ours
    /// until libsignal sets our session aside. `known`: whether the friend
    /// had heard from us on theirs before (so it writes ordinary messages,
    /// not ones that start a session). How many of them crossed.
    async fn cross(&mut self, known: bool) -> usize {
        let friend = self.friend.clone();
        self.they_start(&friend).await;
        let first = self.they_write(&friend, "first").await;
        assert_eq!(self.arrives(&friend, &first).await.unwrap(), "first");
        if known {
            self.we_write("heard you").await.unwrap();
            assert_eq!(self.they_read().await, [(1, "heard you".to_owned())]);
        }
        self.we_start(&friend).await;
        let mut on_their_way = vec![];
        for i in 0..20 {
            on_their_way.push(self.they_write(&friend, &format!("crossing {i}")).await);
        }
        let kind = if known { CiphertextMessageType::Whisper } else { CiphertextMessageType::PreKey };
        assert!(on_their_way.iter().all(|m| m.message_type() == kind));
        for (i, m) in on_their_way.iter().enumerate() {
            self.we_write(&format!("ours {i}")).await.unwrap();
            assert_eq!(self.arrives(&friend, m).await, Ok(format!("crossing {i}")));
            if !self.active(&friend).await {
                return i + 1;
            }
        }
        panic!("libsignal never set our session aside");
    }
}

/// What we get when `m` comes from `d`.
async fn open(cipher: &mut ServiceCipher<Ours>, d: &Device, m: &CiphertextMessage) -> Result<ContentBody, String> {
    let kind = match m.message_type() {
        CiphertextMessageType::PreKey => envelope::Type::PrekeyMessage,
        _ => envelope::Type::DoubleRatchet,
    };
    let e = Envelope {
        r#type: Some(kind.into()),
        source_service_id: Some(d.service_id().service_id_string()),
        source_device_id: Some(d.device()),
        destination_service_id: Some(ServiceId::Aci(ME.into()).service_id_string()),
        client_timestamp: Some(1_797_000_000_000),
        server_timestamp: Some(1_797_000_000_000),
        content: Some(m.serialize().to_vec()),
        ..Default::default()
    };
    Ok(cipher.open_envelope(e, &mut rand::rng()).await.map_err(|e| e.to_string())?.unwrap().body)
}

/// A test's body, on one thread with what it spawns.
fn run(f: impl std::future::Future<Output = ()>) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    tokio::task::LocalSet::new().block_on(&rt, f);
}

/// A message in the open that opens on an archived session is one the app
/// gets, the one that has libsignal set our own aside included, and those
/// after it.
#[test]
fn what_opens_on_an_archived_session_is_kept() {
    run(async {
        for known in [true, false] {
            let mut w = World::new(&format!("kept-{known}")).await;
            let friend = w.friend.clone();
            // More than five changes of direction: tahini.rs in libsignal.
            assert_eq!(w.cross(known).await, 4, "known: {known}");
            for i in 0..3 {
                let m = w.they_write(&friend, &format!("after {i}")).await;
                assert_eq!(w.arrives(&friend, &m).await, Ok(format!("after {i}")), "known: {known}");
            }
        }
    });
}

/// Writing when our session has been set aside starts a new one beside it:
/// the friend reads it, and what they'd sent on the old one still opens.
#[test]
fn a_new_session_keeps_the_archived_ones() {
    run(async {
        let mut w = World::new("beside").await;
        let friend = w.friend.clone();
        w.they_start(&friend).await;
        let m = w.they_write(&friend, "first").await;
        w.arrives(&friend, &m).await.unwrap();
        w.we_write("heard you").await.unwrap();
        w.they_read().await;
        let on_its_way = w.they_write(&friend, "on its way").await;
        w.set_aside(&friend).await;
        assert!(!w.active(&friend).await);

        assert_eq!(w.we_write("on a new one").await, Ok(vec![1]));
        assert_eq!(w.they_read().await, [(1, "on a new one".to_owned())]);
        assert_eq!(w.arrives(&friend, &on_its_way).await, Ok("on its way".into()));
        assert!(w.active(&friend).await);
    });
}

/// A linked device whose session was set aside, then unlinked: no send asks
/// for its keys (there are none, which failed the send). One that's still
/// there gets a new session, as the server says it's missing.
#[test]
fn a_linked_device_with_no_active_session_waits_for_the_server_to_name_it() {
    run(async {
        let mut w = World::new("linked").await;
        let (gone, here) = (w.another(2), w.another(3));
        assert_eq!(w.we_write("to all").await, Ok(vec![1, 2, 3]));
        w.they_read().await;
        // The one that's there has something on its way to us.
        let on_its_way = w.they_write(&here, "on its way").await;
        for d in [&gone, &here] {
            w.set_aside(d).await;
        }
        w.server.borrow_mut().devices.remove(&2);

        for text in ["one", "two"] {
            assert_eq!(w.we_write(text).await, Ok(vec![1, 3]));
            assert_eq!(w.they_read().await, [(1, text.to_owned()), (3, text.to_owned())]);
        }
        assert_eq!(w.arrives(&here, &on_its_way).await, Ok("on its way".into()));
    });
}

/// A device the server calls registered again, or gone, keeps what opens
/// what it had sent before.
#[test]
fn what_a_replaced_or_gone_device_had_sent_still_opens() {
    run(async {
        let mut w = World::new("replaced").await;
        let (old, gone) = (w.another(2), w.another(3));
        assert_eq!(w.we_write("to all").await, Ok(vec![1, 2, 3]));
        w.they_read().await;
        let from_old = w.they_write(&old, "from the old one").await;
        let from_gone = w.they_write(&gone, "before it was unlinked").await;
        // Linked again under the same number: another registration.
        let new = old.sibling(2);
        assert_ne!(new.registration_id(), old.registration_id());
        w.server.borrow_mut().devices.insert(2, new);
        w.server.borrow_mut().devices.remove(&3);

        assert_eq!(w.we_write("again").await, Ok(vec![1, 2]));
        assert_eq!(w.they_read().await, [(1, "again".to_owned()), (2, "again".to_owned())]);
        assert_eq!(w.arrives(&old, &from_old).await, Ok("from the old one".into()));
        assert_eq!(w.arrives(&gone, &from_gone).await, Ok("before it was unlinked".into()));
        assert_eq!(w.we_write("and again").await, Ok(vec![1, 2]));
    });
}

/// A device linked again writes to us while our message to the one before
/// it is on its way. By the time the server calls that one stale, the
/// session is the new one's: it's kept, and the message goes again on it.
///
/// If the one before never answered, libsignal takes it for two sessions
/// started at once, and keeps the one with the larger id, by chance ours to
/// the old device (`tahini.rs`). That one is set aside, a new one is
/// started, and the message arrives all the same.
#[test]
fn a_session_replaced_while_we_sent_isnt_taken_for_the_stale_one() {
    run(async {
        for answered in [true, false] {
            let mut w = World::new(&format!("since-{answered}")).await;
            let old = w.another(2);
            assert_eq!(w.we_write("to both").await, Ok(vec![1, 2]));
            w.they_read().await;
            if answered {
                let m = w.they_write(&old, "got it").await;
                assert_eq!(w.arrives(&old, &m).await, Ok("got it".into()));
            }
            let new = old.sibling(2);
            w.they_start(&new).await;
            let hello = w.they_write(&new, "linked again").await;
            let later = w.they_write(&new, "and more").await;
            let mut cipher = w.cipher.clone();
            let from = new.clone();
            {
                let mut s = w.server.borrow_mut();
                s.devices.insert(2, new.clone());
                s.keys_asked = 0;
                s.meanwhile = Some(Box::pin(async move {
                    let ContentBody::DataMessage(m) = open(&mut cipher, &from, &hello).await.unwrap() else { panic!("not a message") };
                    assert_eq!(m.body.as_deref(), Some("linked again"));
                }));
            }

            assert_eq!(w.we_write("again").await, Ok(vec![1, 2]), "{answered}");
            assert_eq!(w.they_read().await, [(1, "again".to_owned()), (2, "again".to_owned())], "{answered}");
            assert_eq!(w.arrives(&new, &later).await, Ok("and more".into()), "{answered}");
            let s = w.server.borrow();
            assert!(s.meanwhile.is_none());
            if answered {
                assert_eq!(s.keys_asked, 0, "the new session was set aside");
            }
        }
    });
}

/// We write as a message comes in, over and over. Loading a session, moving
/// it on and storing it is one step, libsignal-service's lock sees to that,
/// with ours around it or not (session_lock.rs): neither loses the other's,
/// and neither waits for the other for good.
#[test]
fn writing_and_reading_at_once_keep_the_session() {
    run(async {
        for ours_too in [false, true] {
            let mut w = World::new(&format!("at-once-{ours_too}")).await;
            let friend = w.friend.clone();
            w.they_start(&friend).await;
            let m = w.they_write(&friend, "first").await;
            w.arrives(&friend, &m).await.unwrap();
            w.we_write("heard you").await.unwrap();
            w.they_read().await;
            let mut cipher = w.cipher.clone();
            for i in 0..25 {
                let m = w.they_write(&friend, &format!("theirs {i}")).await;
                let text = format!("ours {i}");
                let sends = async {
                    let _turn = if ours_too { Some(crate::session_lock::hold().await) } else { None };
                    w.we_write(&text).await
                };
                let opens = async {
                    let _turn = if ours_too { Some(crate::session_lock::hold().await) } else { None };
                    open(&mut cipher, &friend, &m).await
                };
                let both = tokio::time::timeout(std::time::Duration::from_secs(60), futures::future::join(sends, opens));
                let (sent, came) = both.await.expect("they wait for each other");
                assert_eq!(sent, Ok(vec![1]), "{i}, {ours_too}");
                let Ok(ContentBody::DataMessage(came)) = came else { panic!("{i}, {ours_too}: {came:?}") };
                assert_eq!(came.body, Some(format!("theirs {i}")));
                assert_eq!(w.they_read().await, [(1, text)], "{i}, {ours_too}");
            }
        }
    });
}

/// A damaged session, one libsignal can read but not write with, doesn't
/// stop a send, now or later: a new one takes its place.
#[test]
fn a_damaged_session_is_replaced() {
    run(async {
        let mut w = World::new("damaged").await;
        let friend = w.friend.clone();
        // A record whose active session is empty: no keys to write with.
        let damaged = SessionRecord::deserialize(&[0x0a, 0]).unwrap();
        assert!(damaged.session_version().is_ok(), "it has an active session");
        w.store.clone().store_session(&friend.addr, &damaged).await.unwrap();
        assert!(!w.active(&friend).await);

        for text in ["one", "two"] {
            assert_eq!(w.we_write(text).await, Ok(vec![1]));
            assert_eq!(w.they_read().await, [(1, text.to_owned())]);
        }
        assert!(w.active(&friend).await, "the damaged one is still in use");
        // Both ways: what's left of it doesn't get in the way of reading.
        let m = w.they_write(&friend, "back").await;
        assert_eq!(w.arrives(&friend, &m).await, Ok("back".into()));
        w.set_aside(&friend).await;
        let m = w.they_write(&friend, "on the one set aside").await;
        assert_eq!(w.arrives(&friend, &m).await, Ok("on the one set aside".into()));
    });
}

/// A record libsignal can't read at all is no session: we write, and read
/// what they start, as if we'd never met. It failed both for good.
#[test]
fn an_unreadable_session_is_replaced() {
    run(async {
        for we_first in [true, false] {
            let mut w = World::new(&format!("unreadable-{we_first}")).await;
            let friend = w.friend.clone();
            w.we_write("before").await.unwrap();
            w.they_read().await;
            let file = format!("sqlite://{}", w.dir.join("store.db").display());
            let db = sqlx::SqlitePool::connect(&file).await.unwrap();
            let broke = sqlx::query("UPDATE sessions SET record = x'ffff' WHERE address = ?").bind(friend.addr.name()).execute(&db).await.unwrap();
            assert_eq!(broke.rows_affected(), 1);
            db.close().await;
            assert!(w.record(&friend).await.is_none());

            if !we_first {
                w.they_start(&friend).await;
                let m = w.they_write(&friend, "hello again").await;
                assert_eq!(w.arrives(&friend, &m).await, Ok("hello again".into()));
            }
            assert_eq!(w.we_write("after").await, Ok(vec![1]));
            assert_eq!(w.they_read().await, [(1, "after".to_owned())]);
            assert!(w.active(&friend).await);
        }
    });
}

/// A block list from our phone, as its bytes come: one that's empty says
/// nobody is blocked, and one with nothing we know in it says nothing (see
/// docs/design/block-lists.md).
#[test]
fn a_block_list_in_a_newer_format_isnt_taken_for_an_empty_one() {
    use presage::proto::sync_message::{blocked::BlockedGroup, Blocked, Content as SyncContent};
    fn field(tag: u8, bytes: &[u8]) -> Vec<u8> {
        [&[tag << 3 | 2, bytes.len().try_into().unwrap()], bytes].concat()
    }
    run(async {
        let mut w = World::new("block-list").await;
        let phone = Device::new(&ME.to_string(), 1);
        w.they_start(&phone).await;
        let someone = [0xad; 16];
        let (newer, group) = (field(8, &field(1, &someone)), Blocked { blocked_groups: vec![BlockedGroup { group_id: Some(vec![7; 32]), timestamp: Some(0) }], ..Default::default() });
        let named = Blocked { acis_binary: vec![someone.to_vec()], ..Default::default() };
        for (list, want) in [
            (vec![], Some(Blocked::default())),
            (newer.clone(), None),
            (group.encode_to_vec(), Some(group.clone())),
            ([group.encode_to_vec(), newer.clone()].concat(), None),
            // Somebody's named: it's read, whatever else there is.
            ([named.encode_to_vec(), newer].concat(), Some(named)),
        ] {
            // Content, its SyncMessage, and the list in that.
            let m = w.they_send(&phone, &field(2, &field(6, &list))).await;
            let ContentBody::SynchronizeMessage(s) = w.opens(&phone, &m).await.unwrap() else { panic!("not a sync message") };
            assert_eq!(s.content, want.map(SyncContent::Blocked), "{list:?}");
        }
    });
}
