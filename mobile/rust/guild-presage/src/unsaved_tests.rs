//! The app killed at each point between a message's decryption and core's
//! save, then opened again (docs/design/broken-sessions.md, "Until core has
//! saved it"). The killed app is this test binary run once more as
//! [`the_app`]: presage's own receive stream, our receive loop and core,
//! with their files, on a websocket to a server of this test's own that
//! delivers again what it wasn't told we have, as Signal does.

use crate::sim::{bundle_of, Device};
use crate::{receive_loop, unsaved, Mgr, State};
use guild_core::backend::{BResult, Backend, BackendError, BackendEvent, Capabilities, Contact, GroupChange, GroupInfo, OutgoingMessage, StickerUpload};
use guild_core::ids::{dm_group, Aci, GroupId, GroupRef, MessageRef, PackRef};
use guild_core_all::{Client, ClientOptions};
use presage::libsignal_service::configuration::{ServiceConfiguration, SignalServers};
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::grpc::GrpcChannels;
use presage::libsignal_service::messagepipe::{WebSocketMessage, WebSocketRequestMessage};
use presage::libsignal_service::prelude::{ProfileKey, ProtobufMessage as _, Uuid};
use presage::libsignal_service::proto::{envelope, sync_message, web_socket_message, DataMessage, Envelope, SyncMessage};
use presage::libsignal_service::protocol::{process_prekey_bundle, CiphertextMessageType, DeviceId, IdentityKey, KeyPair, ProtocolAddress, ServiceId};
use presage::libsignal_service::provisioning::NewDeviceRegistration;
use presage::libsignal_service::push_service::{HttpAuth, PushService, ServiceIds};
use presage::libsignal_service::websocket::{SignalWebSocket, WebSocketType};
use presage::store::Store as _;
use presage::Manager;
use presage_store_sqlite::{OnNewIdentity, SqliteStore};
use std::cell::RefCell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::sync::mpsc;

const ME: Uuid = Uuid::from_u128(0xa0000000_0000_4000_8000_0000000000a1);
const FRIEND: &str = "f0000000-0000-4000-8000-0000000000f1";
const REGISTRATION: u32 = 7;
/// How the app ends when killed, and when it's done.
const KILLED: i32 = 9;
const DONE: i32 = 0;

fn us() -> ProtocolAddress {
    Device::address(ME, 2)
}

fn friends_chat() -> GroupId {
    dm_group(&Aci(FRIEND.into())).unwrap()
}

async fn open(dir: &Path) -> SqliteStore {
    SqliteStore::open(&format!("sqlite://{}", dir.join("presage.db").display()), OnNewIdentity::Trust).await.unwrap()
}

// ---------------------------------------------------------------- the app

/// Ends this process as a kill does: nothing more runs, nothing is flushed.
fn die(code: i32) -> ! {
    extern "C" {
        fn _exit(code: i32) -> !;
    }
    // SAFETY: it takes any number and never comes back.
    unsafe { _exit(code) }
}

/// Dies at the nth thing presage, its database or we log from the first
/// envelope on: each of presage's statements and transactions is one, and
/// each step of core's save.
struct DieAt {
    left: AtomicI64,
    begun: AtomicBool,
    ids: AtomicU64,
}

impl DieAt {
    fn step(&self) {
        if self.begun.load(SeqCst) && self.left.fetch_sub(1, SeqCst) == 1 {
            die(KILLED);
        }
    }
}

impl tracing::Subscriber for DieAt {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        ["presage", "libsignal_service", "guild_", "sqlx"].iter().any(|t| m.target().starts_with(t))
    }
    fn new_span(&self, s: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        if s.metadata().name() == "open_envelope" {
            self.begun.store(true, SeqCst);
        }
        self.step();
        tracing::span::Id::from_u64(self.ids.fetch_add(1, SeqCst) + 1)
    }
    fn event(&self, _: &tracing::Event<'_>) {
        self.step();
    }
    fn try_close(&self, _: tracing::span::Id) -> bool {
        self.step();
        true
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// presage's side as core sees it, with nothing but receiving.
struct Receiving {
    events: tokio::sync::Mutex<mpsc::UnboundedReceiver<BackendEvent>>,
    saved: mpsc::UnboundedSender<u64>,
    connected: Arc<AtomicBool>,
    /// A message with this text ends the app: core gets no further, and
    /// soon it's closed.
    poison: Option<String>,
}

fn no<T>() -> BResult<T> {
    Err(BackendError::Other("only receiving here".into()))
}

#[async_trait::async_trait]
impl Backend for Receiving {
    fn me(&self) -> Aci {
        Aci(ME.to_string())
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn next_event(&self) -> Option<BackendEvent> {
        let ev = self.events.lock().await.recv().await?;
        match &ev {
            BackendEvent::Connection { connected } => self.connected.store(*connected, SeqCst),
            BackendEvent::Kept { events, .. } if events.iter().any(|e| matches!(e, BackendEvent::Message { body, .. } if Some(body) == self.poison.as_ref())) => {
                // Not at once: those after it come in too.
                std::thread::sleep(Duration::from_millis(300));
                die(KILLED);
            }
            _ => {}
        }
        Some(ev)
    }
    fn saved(&self, up_to: u64) {
        let _ = self.saved.send(up_to);
    }
    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        Ok(vec![])
    }
    async fn contacts(&self) -> BResult<Vec<Contact>> {
        Ok(vec![])
    }
    async fn send(&self, _: &GroupId, _: OutgoingMessage) -> BResult<u64> {
        no()
    }
    async fn react(&self, _: &GroupId, _: &MessageRef, _: &str, _: bool) -> BResult<u64> {
        no()
    }
    async fn delete(&self, _: &GroupId, _: u64) -> BResult<()> {
        no()
    }
    async fn create_group(&self, _: &str, _: &str, _: &[Aci]) -> BResult<GroupRef> {
        no()
    }
    async fn update_group(&self, _: &GroupId, _: GroupChange) -> BResult<()> {
        no()
    }
    async fn leave_group(&self, _: &GroupId) -> BResult<()> {
        no()
    }
    async fn upload_sticker_pack(&self, _: StickerUpload) -> BResult<PackRef> {
        no()
    }
    async fn sticker_image(&self, _: &PackRef, _: u32) -> BResult<Vec<u8>> {
        no()
    }
    async fn attachment(&self, _: &str) -> BResult<Vec<u8>> {
        no()
    }
}

/// What the app shows once it has taken everything in: the messages'
/// texts, and how many are unread.
type Shown = (Vec<String>, u32);

/// How the test runs the app.
#[derive(Default)]
struct How {
    dir: PathBuf,
    port: u16,
    kill_at: Option<i64>,
    poison: Option<String>,
    /// The chat is open, so what comes is read.
    reading: bool,
}

impl How {
    fn to_text(&self) -> String {
        serde_json::json!([self.dir, self.port, self.kill_at, self.poison, self.reading]).to_string()
    }

    fn from_text(text: &str) -> Self {
        let (dir, port, kill_at, poison, reading) = serde_json::from_str(text).unwrap();
        How { dir, port, kill_at, poison, reading }
    }
}

async fn connect<C: WebSocketType>(port: u16, path: &str) -> SignalWebSocket<C> {
    use reqwest_websocket::Upgrade as _;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let ws = client.get(format!("ws://127.0.0.1:{port}/{path}")).upgrade().send().await.unwrap().into_websocket().await.unwrap();
    // Nothing listens there: it isn't to be asked anything.
    let mut cfg = ServiceConfiguration::from(SignalServers::Production);
    cfg.grpc_url = "http://127.0.0.1:1".parse().unwrap();
    let auth = HttpAuth { username: format!("{ME}.2"), password: "made up".into() };
    let grpc = GrpcChannels::new(&cfg, Some(&auth), "test").unwrap();
    let (ws, running) = SignalWebSocket::new(ws, grpc, "/v1/keepalive".into(), PushService::new(SignalServers::Production, None, "test"));
    tokio::spawn(running);
    ws
}

/// Not a test by itself: the app, for the tests here to run and kill.
#[test]
fn the_app() {
    let Ok(how) = std::env::var("SG_UNSAVED_APP") else { return };
    let how = How::from_text(&how);
    if let Some(n) = how.kill_at {
        tracing::subscriber::set_global_default(DieAt { left: n.into(), begun: false.into(), ids: 0.into() }).unwrap();
    }
    // presage's futures are big: the app gives its thread more than a test's.
    let app = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(tokio::task::LocalSet::new().run_until(run_app(how)));
    });
    app.unwrap().join().unwrap();
}

async fn run_app(how: How) {
    let store = open(&how.dir).await;
    let m: Mgr = Manager::load_registered(store).await.unwrap();
    m.use_websockets(connect(how.port, "identified").await, connect(how.port, "unidentified").await).await;
    let (ev, events) = mpsc::unbounded_channel();
    let (saved, mut to_let_go) = mpsc::unbounded_channel();
    let connected = Arc::new(AtomicBool::new(false));
    let backend = Receiving { events: tokio::sync::Mutex::new(events), saved, connected: connected.clone(), poison: how.poison.clone() };
    let opts = ClientOptions { data_dir: Some(how.dir.join("core")), save_interval: Duration::from_millis(40), ..Default::default() };
    let client = Client::start(Arc::new(backend), opts).await;
    let mut notes = client.notifications();
    let to = how.dir.join("notified");
    std::thread::spawn(move || loop {
        match notes.blocking_recv() {
            Ok(n) if n.read.is_none() => {
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&to).unwrap();
                f.write_all(format!("{}\n", n.body).as_bytes()).unwrap();
            }
            Ok(_) => {}
            Err(_) => return,
        }
    });
    if how.reading {
        let (c, mut changes, to) = (client.clone(), client.subscribe(), how.dir.join("read"));
        tokio::spawn(async move {
            // As the apps do for the chat on screen; what was there by then
            // is read once that's done.
            while changes.recv().await.is_ok() {
                let (there, unread) = shown(&c);
                if unread > 0 {
                    c.mark_read_reported(&friends_chat()).await;
                    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&to).unwrap();
                    f.write_all(format!("{}\n", there.len()).as_bytes()).unwrap();
                }
            }
        });
    }
    let letting_go = m.clone();
    tokio::task::spawn_local(async move {
        while let Some(up_to) = to_let_go.recv().await {
            unsaved::let_go(letting_go.clone(), up_to).await;
        }
    });
    tokio::task::spawn_local(receive_loop(Rc::new(RefCell::new(m)), ev, Rc::new(State::default()), Aci(ME.to_string())));
    while !connected.load(SeqCst) || waiting(&how.dir).await > 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The last acknowledgements go out.
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::write(how.dir.join("shown"), serde_json::to_vec(&shown(&client)).unwrap()).unwrap();
    die(DONE);
}

fn shown(client: &Client) -> Shown {
    let g = friends_chat();
    let unread = client.home("", true, None).chats.iter().find(|c| c.group == g.to_base64()).map_or(0, |c| c.unread);
    (client.messages(&g, 100, None).into_iter().map(|m| m.body).collect(), unread)
}

/// How many are in presage's journal, and not left out.
async fn waiting(dir: &Path) -> i64 {
    use sqlx::Connection as _;
    let mut db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("presage.db").display())).await.unwrap();
    let n = sqlx::query_scalar("SELECT count(*) FROM sigcord_unsaved WHERE aside_at IS NULL").fetch_one(&mut db).await.unwrap();
    db.close().await.unwrap();
    n
}

// --------------------------------------------------------------- the test

/// What's on its way to us, each until we've said we have it.
type Queue = Arc<Mutex<Vec<(Vec<u8>, bool)>>>;

/// Signal's websocket, as far as receiving goes. It answers nothing it's
/// asked, so presage waits with the rest of what it does on connecting.
fn serve(queue: Queue) -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while let Ok((io, _)) = l.accept() {
            let queue = queue.clone();
            std::thread::spawn(move || {
                let mut identified = false;
                let look = |r: &tungstenite::handshake::server::Request, reply| {
                    identified = r.uri().path() == "/identified";
                    Ok(reply)
                };
                #[allow(clippy::result_large_err)] // tungstenite's own
                let Ok(mut ws) = tungstenite::accept_hdr(io, look) else { return };
                let put = |id: usize, path: &str, body: Option<Vec<u8>>| {
                    let request = WebSocketRequestMessage { verb: Some("PUT".into()), path: Some(path.into()), body, id: Some(id as u64), ..Default::default() };
                    let m = WebSocketMessage { r#type: Some(web_socket_message::Type::Request.into()), request: Some(request), ..Default::default() };
                    tungstenite::Message::Binary(m.encode_to_vec().into())
                };
                if identified {
                    let waiting: Vec<_> = queue.lock().unwrap().iter().enumerate().filter(|(_, (_, had))| !had).map(|(i, (e, _))| (i, e.clone())).collect();
                    for (i, e) in waiting {
                        let _ = ws.write(put(i, "/api/v1/message", Some(e)));
                    }
                    let _ = ws.write(put(1_000_000, "/api/v1/queue/empty", None));
                    let _ = ws.flush();
                }
                while let Ok(m) = ws.read() {
                    let Ok(m) = WebSocketMessage::decode(&m.into_data()[..]) else { continue };
                    if let Some(r) = m.response.filter(|r| r.status == Some(200)) {
                        if let Some(e) = queue.lock().unwrap().get_mut(r.id() as usize) {
                            e.1 = true;
                        }
                    }
                }
            });
        }
    });
    port
}

struct World {
    dir: PathBuf,
    port: u16,
    queue: Queue,
    friend: Device,
    phone: Device,
    at: u64,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    /// An account linked, and a friend and our phone each with a session.
    async fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sg-unsaved-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = open(&dir).await;
        let mut rng = rand::rng();
        let (a, p) = (KeyPair::generate(&mut rng), KeyPair::generate(&mut rng));
        let data = NewDeviceRegistration {
            phone_number: "+12025550123".parse().unwrap(),
            device_id: DeviceId::new(2).unwrap(),
            registration_id: REGISTRATION,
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
        let (friend, phone) = (Device::new(FRIEND, 1), Device::new(&ME.to_string(), 1));
        for d in [&friend, &phone] {
            let ours = bundle_of(&store.aci_protocol_store(), REGISTRATION, us().device_id()).await;
            process_prekey_bundle(&us(), &d.addr, &mut d.store.clone(), &mut d.store.clone(), &ours, SystemTime::now(), &mut rand::rng()).await.unwrap();
        }
        store.close().await.unwrap();
        let queue = Queue::default();
        World { port: serve(queue.clone()), dir, queue, friend, phone, at: guild_core::ids::now_ms() - 60_000 }
    }

    async fn comes(&mut self, from: &Device, body: impl Into<ContentBody>) -> u64 {
        self.at += 10;
        let content = body.into().into_proto().encode_to_vec();
        let m = from.encrypt(&us(), &crate::stories::pad(4, &content)).await.unwrap();
        let kind = if m.message_type() == CiphertextMessageType::PreKey { envelope::Type::PrekeyMessage } else { envelope::Type::DoubleRatchet };
        let e = Envelope {
            r#type: Some(kind.into()),
            source_service_id: Some(from.service_id().service_id_string()),
            source_device_id: Some(from.device()),
            destination_service_id: Some(ServiceId::Aci(ME.into()).service_id_string()),
            client_timestamp: Some(self.at),
            server_timestamp: Some(self.at),
            content: Some(m.serialize().to_vec()),
            ..Default::default()
        };
        self.queue.lock().unwrap().push((e.encode_to_vec(), false));
        self.at
    }

    async fn friend_says(&mut self, text: &str) -> u64 {
        let friend = self.friend.clone();
        let at = self.at + 10;
        self.comes(&friend, DataMessage { body: Some(text.into()), timestamp: Some(at), ..Default::default() }).await
    }

    /// The message sent at `at` was read on our phone.
    async fn read_on_the_phone(&mut self, at: u64) {
        let phone = self.phone.clone();
        let read = sync_message::Read { sender_aci: Some(FRIEND.into()), timestamp: Some(at), ..Default::default() };
        self.comes(&phone, SyncMessage { read: vec![read], ..Default::default() }).await;
    }

    /// Runs the app until it's killed or done. Whether it was done.
    fn app(&self, how: How) -> bool {
        let how = How { dir: self.dir.clone(), port: self.port, ..how };
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["unsaved_tests::the_app", "--exact", "--nocapture"])
            .env("SG_UNSAVED_APP", how.to_text())
            // Nothing here asks Signal; what did by mistake wouldn't get there.
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .env("ALL_PROXY", "http://127.0.0.1:1")
            .output()
            .unwrap();
        match out.status.code() {
            Some(DONE) => true,
            Some(KILLED) => false,
            other => panic!("the app ended by itself ({other:?}): {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        }
    }

    fn shown(&self) -> Shown {
        serde_json::from_slice(&std::fs::read(self.dir.join("shown")).unwrap()).unwrap()
    }

    fn notified(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("notified")).unwrap_or_default().lines().map(String::from).collect()
    }

    /// Opened again with nothing to stop it, it shows `want`, still does
    /// the time after, and has told of nothing twice.
    fn all_there(&self, want: &Shown, when: &str) {
        for run in ["opened again", "and once more"] {
            assert!(self.app(How::default()), "{when}");
            assert_eq!(self.shown(), *want, "{when}, {run}");
        }
        let mut told = self.notified();
        told.sort();
        let all = told.len();
        told.dedup();
        assert_eq!(told.len(), all, "{when}: notified twice of something: {:?}", self.notified());
        assert!(self.queue.lock().unwrap().iter().all(|(_, had)| *had), "{when}: something was never acknowledged");
    }
}

/// A burst: three messages, the first then read on our phone, and two more.
async fn burst(w: &mut World) -> Shown {
    let one = w.friend_says("one").await;
    w.friend_says("two").await;
    w.read_on_the_phone(one).await;
    for text in ["three", "four"] {
        w.friend_says(text).await;
    }
    (["one", "two", "three", "four"].map(String::from).into(), 3)
}

/// Kill points tried: all of them with SG_UNSAVED_ALL set.
fn step() -> i64 {
    if std::env::var_os("SG_UNSAVED_ALL").is_some() { 1 } else { 23 }
}

#[tokio::test]
async fn killed_anywhere_every_message_is_there_once() {
    let mut at = 1;
    loop {
        let mut w = World::new().await;
        let want = burst(&mut w).await;
        let done = w.app(How { kill_at: Some(at), ..Default::default() });
        // Every other time, killed again as it catches up.
        let again = (at / step()) % 2 == 1 && !w.app(How { kill_at: Some(1 + at * 7 % 90), ..Default::default() });
        w.all_there(&want, &format!("killed at {at}, again: {again}"));
        if done {
            assert_eq!(w.notified().len(), 4, "never killed, it notified of each: {:?}", w.notified());
            eprintln!("{at} points");
            return;
        }
        at += step();
    }
}

/// With the chat open, what's come has been read: it doesn't come back
/// unread.
#[tokio::test]
async fn killed_anywhere_whats_read_stays_read() {
    let mut at = 5;
    loop {
        let mut w = World::new().await;
        let (want, _) = burst(&mut w).await;
        let done = w.app(How { kill_at: Some(at), reading: true, ..Default::default() });
        // Killed between making the file and its first line, it's empty.
        let read: usize = std::fs::read_to_string(w.dir.join("read")).map_or(0, |n| n.lines().last().map_or(0, |n| n.parse().unwrap()));
        assert!(w.app(How::default()));
        let (bodies, unread) = w.shown();
        assert_eq!(bodies, want, "killed at {at}");
        // Whatever our phone read as well, there's no more unread than this.
        assert!(unread as usize <= want.len() - read, "killed at {at}: {read} were read, and {unread} are unread");
        if done {
            assert_eq!(unread, 0);
            return;
        }
        at += 2 * step();
    }
}

/// One message ends the app each time core gets it. The others come all the
/// same, those after it and those sent since, once each.
#[tokio::test]
async fn a_message_that_ends_the_app_is_left_out() {
    let mut w = World::new().await;
    for text in ["one", "bad", "two", "three"] {
        w.friend_says(text).await;
    }
    let bad = || How { poison: Some("bad".into()), ..Default::default() };
    let mut ended = 0;
    while !w.app(bad()) {
        ended += 1;
        assert!(ended < 10, "it never opens");
        if ended == 2 {
            w.friend_says("four").await;
        }
    }
    assert_eq!(ended, 4, "as it came, all at once, and twice alone");
    let others = (["one", "two", "three", "four"].map(String::from).to_vec(), 4);
    assert_eq!(w.shown(), others);
    // Nor does it come back, for a version that could take it either: that
    // would have to ask for it.
    w.all_there(&others, "with the bad one left out");
}

/// What presage drops is told to Signal too, or it would come again each
/// time we connect: from somebody blocked, with no one it's for, and for our
/// number's identity from nobody.
#[tokio::test]
async fn whats_dropped_is_acknowledged() {
    use presage::libsignal_service::protocol::{Aci, Pni};
    use presage::store::{ContentsStore as _, Thread};
    let mut w = World::new().await;
    let blocked = Device::new("b0000000-0000-4000-8000-0000000000b1", 1);
    {
        let mut store = open(&w.dir).await;
        let ours = bundle_of(&store.aci_protocol_store(), REGISTRATION, us().device_id()).await;
        process_prekey_bundle(&us(), &blocked.addr, &mut blocked.store.clone(), &mut blocked.store.clone(), &ours, SystemTime::now(), &mut rand::rng()).await.unwrap();
        let who = Aci::from(blocked.addr.name().parse::<Uuid>().unwrap());
        store.set_blocked(&Thread::Contact(who.into()), true).await.unwrap();
        store.close().await.unwrap();
    }
    w.comes(&blocked, DataMessage { body: Some("you blocked me".into()), timestamp: Some(1), ..Default::default() }).await;
    let sealed = Some(envelope::Type::UnidentifiedSender.into());
    let to_number = ServiceId::from(Pni::from(Uuid::from_u128(9))).service_id_string();
    for to in [None, Some(to_number)] {
        let e = Envelope { r#type: sealed, destination_service_id: to, client_timestamp: Some(1), server_timestamp: Some(1), content: Some(vec![1]), ..Default::default() };
        w.queue.lock().unwrap().push((e.encode_to_vec(), false));
    }
    w.friend_says("hello").await;
    w.all_there(&(vec!["hello".into()], 1), "with three dropped");
}

/// The chat's disappearing timer goes with each message. One we can't read
/// isn't "off": sent so, it would turn the timer off for both. So the
/// message isn't sent, and says it wasn't.
#[tokio::test]
async fn a_message_whose_timer_cant_be_read_isnt_sent() {
    use sqlx::Connection as _;
    let w = World::new().await;
    let m: Mgr = Manager::load_registered(open(&w.dir).await).await.unwrap();
    m.use_websockets(connect(w.port, "identified").await, connect(w.port, "unidentified").await).await;
    let mut db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", w.dir.join("presage.db").display())).await.unwrap();
    sqlx::raw_sql("ALTER TABLE contacts RENAME TO gone").execute(&mut db).await.unwrap();
    let hello = DataMessage { body: Some("hello".into()), ..Default::default() };
    let mut m = m.clone();
    // Signal answers nothing here, so a send that went on would only wait.
    let sent = tokio::time::timeout(Duration::from_secs(20), Box::pin(m.send_message(w.friend.service_id(), hello, w.at)));
    assert!(matches!(sent.await.expect("it went on without the timer"), Err(presage::Error::Store(_))));
}

/// What's in the journal comes out as it went in, whatever it is: receipts,
/// calls and our own payloads too, which presage's own store doesn't keep.
#[tokio::test]
async fn everything_is_kept_as_it_came() {
    use presage::libsignal_service::content::{Content, Metadata};
    use presage::libsignal_service::proto::{call_message, receipt_message, CallMessage, EditMessage, NullMessage, ReceiptMessage};
    use presage::store::Journal as _;
    let w = World::new().await;
    let store = open(&w.dir).await;
    let millis = |t| chrono::DateTime::from_timestamp_millis(t).unwrap();
    let at = millis(1_797_000_000_123);
    let metadata = |n: u8| Metadata {
        sender: w.friend.service_id(),
        destination: ServiceId::Aci(ME.into()),
        sender_device: DeviceId::new(3).unwrap(),
        pni_verified: (n % 2 == 0).then(|| Uuid::from_u128(77).into()),
        client_timestamp: at,
        server_timestamp: millis(1_797_000_000_456),
        needs_receipt: n % 2 == 0,
        unidentified_sender: n % 2 == 1,
        was_plaintext: false,
        server_guid: (n % 3 != 0).then(|| Uuid::from_u128(n.into())),
    };
    let said = DataMessage { body: Some("hello".into()), timestamp: Some(5), ..Default::default() };
    let bodies: Vec<ContentBody> = vec![
        said.clone().into(),
        ContentBody::EditMessage(EditMessage { target_sent_timestamp: Some(4), data_message: Some(said) }),
        ReceiptMessage { r#type: Some(receipt_message::Type::Read.into()), timestamp: vec![1, 2] }.into(),
        CallMessage { offer: Some(call_message::Offer { id: Some(9), opaque: Some(vec![1, 2, 3]), ..Default::default() }), ..Default::default() }.into(),
        ContentBody::NullMessage(NullMessage { padding: Some(b"a friend's payload".to_vec()) }),
        SyncMessage { padding: Some(b"our own device's".to_vec()), ..Default::default() }.into(),
    ];
    let mut kept = vec![];
    for (n, body) in bodies.into_iter().enumerate() {
        let c = Content { metadata: metadata(n as u8), body };
        let id = store.begin_envelope().await.unwrap().end_envelope(Some(&c)).await.unwrap().unwrap();
        kept.push((id, format!("{c:?}")));
    }
    assert!(kept.is_sorted(), "later ones have higher ids");
    // One begun and dropped, as by a kill, holds nobody up.
    drop(store.begin_envelope().await.unwrap());
    assert_eq!(store.unsaved().await.unwrap(), kept.iter().map(|(id, _)| (*id, 0)).collect::<Vec<_>>());
    for (id, was) in &kept {
        let (c, told) = store.journaled(*id).await.unwrap().unwrap();
        assert_eq!((format!("{c:?}"), told), (was.clone(), false));
    }
    store.saved(kept[3].0).await.unwrap();
    assert_eq!(store.unsaved().await.unwrap().len(), 2);
    // Another account linked here gets none of it.
    presage::store::StateStore::clear_registration(&mut store.clone()).await.unwrap();
    assert!(store.unsaved().await.unwrap().is_empty());
    store.close().await.unwrap();
}
