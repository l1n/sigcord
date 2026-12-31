//! A transfer the phone offered survives whatever happens to the app while
//! it's under way. All of it but Signal itself: linking from where Signal
//! has registered the device (offline.rs), presage's store, the files, and
//! a server of our own for the long poll and the CDN.
use super::tests::seal;
use super::*;
use crate::offline::{self, Offline};
use crate::PresageBackend;
use guild_core::at_rest::Vault;
use guild_core::linking::{Fresh, Registered, Waiting};
use guild_core::Backend;
use guild_core_all::{Client, ClientOptions};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const KEY: [u8; 32] = [7; 32];
const FRAMES: &[u8] = include_bytes!("../../tests/res/transfer-frames.bin");
/// Messages in it that are kept.
const MESSAGES: usize = 32;

#[derive(Default)]
struct Phone {
    /// The long poll's answer, once there is one.
    answer: Option<String>,
    archive: Vec<u8>,
    /// Hang up on the next download after so many bytes.
    cut: Option<usize>,
    /// Signal can't be reached.
    down: bool,
    /// The CDN doesn't do ranges.
    whole_only: bool,
    /// The CDN doesn't say how long it is.
    unsized_: bool,
    /// What was asked for: the path, and any range.
    asked: Vec<String>,
}

type Server = Arc<Mutex<Phone>>;

fn serve() -> (String, Server) {
    let phone = Server::default();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let p = phone.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let p = p.clone();
            std::thread::spawn(move || answer(c, &p));
        }
    });
    (url, phone)
}

fn answer(mut c: TcpStream, phone: &Server) {
    let mut head = vec![];
    let mut b = [0u8];
    while !head.ends_with(b"\r\n\r\n") {
        if c.read(&mut b).unwrap_or(0) == 0 {
            return;
        }
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).to_lowercase();
    let path = head.split(' ').nth(1).unwrap_or_default().to_string();
    let range: Option<usize> = head.lines().find_map(|l| l.strip_prefix("range: bytes=")?.strip_suffix('-')?.parse().ok());
    let (status, extra, body, send) = {
        let mut p = phone.lock().unwrap();
        p.asked.push(format!("{path}{}", range.map_or(String::new(), |r| format!(" from {r}"))));
        if p.down {
            return;
        }
        if path.starts_with("/v1/devices/transfer_archive") {
            match p.answer.clone() {
                Some(a) => ("200 OK", String::new(), a.clone().into_bytes(), a.len()),
                None => {
                    drop(p);
                    std::thread::sleep(Duration::from_millis(30));
                    ("204 No Content", String::new(), vec![], 0)
                }
            }
        } else {
            assert_eq!(path, "/attachments/a%2fb");
            let from = range.filter(|_| !p.whole_only).unwrap_or(0);
            let total = p.archive.len();
            let cut = p.cut.take();
            if from >= total {
                ("416 Range Not Satisfiable", format!("Content-Range: bytes */{total}\r\n"), vec![], 0)
            } else {
                let body = p.archive[from..].to_vec();
                let send = cut.map_or(body.len(), |c| c.min(body.len()));
                let ranged = range.is_some() && !p.whole_only;
                let extra = if ranged { format!("Content-Range: bytes {from}-{}/{total}\r\n", total - 1) } else { String::new() };
                (if ranged { "206 Partial Content" } else { "200 OK" }, extra, body, send)
            }
        }
    };
    let length = if phone.lock().unwrap().unsized_ && path.starts_with("/attachments") { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
    let _ = write!(c, "HTTP/1.1 {status}\r\nConnection: close\r\n{length}{extra}\r\n");
    let _ = c.write_all(&body[..send]);
}

struct Rig {
    dir: PathBuf,
    db: PathBuf,
    aci: Uuid,
    phone: Server,
    scanned: Arc<tokio::sync::Notify>,
    vault: Vault,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig() -> Rig {
    let dir = std::env::temp_dir().join(format!("sg-resume-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("store.db");
    let (server, phone) = serve();
    let aci = Uuid::from_u128(0x4000_8000_0000_0000_0000);
    let scanned = Arc::new(tokio::sync::Notify::new());
    offline::put(&db, Offline { server, scanned: scanned.clone(), aci, key: Some(KEY), pool: None });
    phone.lock().unwrap().archive = seal(FRAMES, &ArchiveKeys::new(KEY, aci), [3; 16]);
    Rig { dir, db, aci, phone, scanned, vault: Vault::plain() }
}

impl Rig {
    /// Once whoever had the database has stopped. Opening waits for that
    /// itself, but only a second in tests, and a busy Mac can take longer
    /// to close it.
    async fn let_go(&self) {
        drop(crate::claim::claim(&self.db, Duration::from_secs(60)).await.expect("let go"));
    }

    async fn link(&self) -> PresageBackend {
        self.let_go().await;
        self.scanned.notify_one();
        PresageBackend::link_in(&self.db, &self.vault, "test", &Registered::default(), &Default::default(), |_| {}).await.unwrap()
    }

    async fn open(&self) -> PresageBackend {
        self.let_go().await;
        PresageBackend::open_in(&self.db, &self.vault).await.unwrap().expect("linked")
    }

    /// Linked, and closed while waiting for the phone.
    async fn waiting(&self) {
        let b = self.link().await;
        until(&b, |s| matches!(s, TransferStatus::Waiting { .. })).await;
    }

    fn uploaded(&self) {
        self.phone.lock().unwrap().answer = Some(r#"{"cdn":3,"key":"A/B"}"#.into());
    }

    fn asked(&self, what: &str) -> Vec<String> {
        self.phone.lock().unwrap().asked.iter().filter(|a| a.contains(what)).cloned().collect()
    }

    fn record(&self) -> Option<String> {
        std::fs::read_to_string(self.db.with_extension("history-transfer")).ok()
    }

    fn left(&self) -> Vec<&'static str> {
        ["history-transfer", "history-archive"].into_iter().filter(|e| self.db.with_extension(e).exists()).collect()
    }
}

/// Until the transfer says `want` of it; the messages that came before.
async fn until(b: &PresageBackend, want: impl Fn(&TransferStatus) -> bool) -> (TransferStatus, usize) {
    let mut n = 0;
    loop {
        match tokio::time::timeout(Duration::from_secs(60), b.next_event()).await.expect("the transfer says how it's going").expect("open") {
            BackendEvent::History { items, .. } => n += items.len(),
            BackendEvent::HistoryTransfer { status } if want(&status) => return (status, n),
            BackendEvent::HistoryTransfer { status } if status.ended() => panic!("{status:?}"),
            _ => {}
        }
    }
}

async fn ended(b: &PresageBackend) -> (TransferStatus, usize) {
    until(b, |s| s.ended()).await
}

fn here() -> (TransferStatus, usize) {
    (TransferStatus::Done { messages: MESSAGES as u64 }, MESSAGES)
}

async fn eventually(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "{what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_and_starting_carries_on() {
    let r = rig();
    r.waiting().await;
    r.uploaded();
    let b = r.open().await;
    assert_eq!(ended(&b).await, here());
}

/// Back out of the link screen just as Signal registers the device: it's
/// linked all the same, and the transfer waits for the next start.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_once_registered_loses_nothing() {
    let r = rig();
    r.uploaded();
    let (gate, fresh) = (Registered::default(), Fresh::default());
    let linking = PresageBackend::link_in(&r.db, &r.vault, "test", &gate, &fresh, |_| {});
    r.scanned.notify_one();
    tokio::select! {
        biased;
        _ = eventually("registered", || gate.get()) => {}
        _ = linking => {}
    }
    let b = r.open().await;
    assert_eq!(ended(&b).await, here());
}

/// The first code shown, to `shown`.
fn tell(shown: tokio::sync::oneshot::Sender<String>) -> impl Fn(Waiting) + Send + 'static {
    let shown = std::sync::Mutex::new(Some(shown));
    move |w| {
        if let (Waiting::Code(c), Some(s)) = (w, shown.lock().unwrap().take()) {
            let _ = s.send(c.url);
        }
    }
}

/// Before that, going back stops it: the code is dead, nothing is linked.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_before_that_stops_it() {
    let r = rig();
    let (gate, fresh) = (Registered::default(), Fresh::default());
    let (shown, url) = tokio::sync::oneshot::channel();
    let linking = PresageBackend::link_in(&r.db, &r.vault, "test", &gate, &fresh, tell(shown));
    tokio::select! {
        u = url => assert!(u.unwrap().contains("capabilities=backup5")),
        _ = linking => panic!("linked"),
    }
    // It has stopped once the database can be opened again.
    r.let_go().await;
    assert!(PresageBackend::open_in(&r.db, &r.vault).await.unwrap().is_none());
    r.scanned.notify_one();
    assert!(!gate.get() && r.left().is_empty());
}

/// However a presage thread ends (nothing linked, a code given up on, an
/// account stopped), the database is closed once its claim is let go: no
/// connection is left to write to files being moved, nor a journal of one.
/// But a running account may be stopped as sqlx opens one more connection:
/// that finishes on its own thread, unseen by the pool. It has written
/// nothing, so then an empty journal or its index may be left, no more.
#[tokio::test(flavor = "multi_thread")]
async fn the_database_is_closed_before_its_let_go() {
    use guild_core::at_rest::SignalDb as _;
    let r = rig();
    let closed = async |after: &str, was_running: bool| {
        r.let_go().await;
        // Refused while any connection has it, as when encrypting it.
        let to = r.db.with_extension("sealing");
        crate::at_rest::Sqlite.seal(&r.db, &to, "x'00'", &|_| {}).unwrap_or_else(|e| panic!("{after}: {e:#}"));
        for of in [&r.db, &to] {
            for more in ["-wal", "-shm", "-journal"] {
                let f = PathBuf::from(format!("{}{more}", of.display()));
                let size = std::fs::metadata(&f).ok().map(|m| m.len());
                let harmless = was_running && (more == "-shm" || size == Some(0));
                assert!(size.is_none() || harmless, "{after}: {} is left, {size:?}", f.display());
            }
        }
        std::fs::remove_file(to).unwrap();
    };
    for _ in 0..5 {
        assert!(PresageBackend::open_in(&r.db, &r.vault).await.unwrap().is_none());
        closed("nothing linked", false).await;
        let (shown, url) = tokio::sync::oneshot::channel();
        let (gate, fresh) = (Registered::default(), Default::default());
        tokio::select! {
            _ = url => {}
            _ = PresageBackend::link_in(&r.db, &r.vault, "test", &gate, &fresh, tell(shown)) => panic!("linked"),
        }
        closed("a code given up on", false).await;
    }
    drop(r.link().await);
    closed("linked, then stopped", true).await;
    for _ in 0..5 {
        drop(r.open().await);
        closed("stopped", true).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_off_download_goes_on_from_there() {
    let r = rig();
    r.uploaded();
    r.phone.lock().unwrap().cut = Some(1000);
    let b = r.link().await;
    assert_eq!(ended(&b).await, here());
    assert_eq!(r.asked("/attachments"), ["/attachments/a%2fb", "/attachments/a%2fb from 1000"]);
}

/// The same over a restart, with Signal out of reach for a while.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_off_download_goes_on_after_a_restart() {
    let r = rig();
    r.uploaded();
    r.phone.lock().unwrap().cut = Some(1000);
    let b = r.link().await;
    let part = r.db.with_extension("history-archive");
    until(&b, |s| matches!(s, TransferStatus::Downloading { .. })).await;
    eventually("part of it", || {
        let some = std::fs::metadata(&part).is_ok_and(|m| m.len() > 0);
        r.phone.lock().unwrap().down |= some;
        some
    })
    .await;
    drop(b);
    // Whatever the first try got to, the rest is asked for from there.
    let have = std::fs::metadata(&part).unwrap().len();
    let b = r.open().await;
    let before = r.asked("/attachments").len();
    eventually("asks again", || r.asked("/attachments").len() > before + 1).await;
    r.phone.lock().unwrap().down = false;
    assert_eq!(ended(&b).await, here());
    assert_eq!(r.asked("transfer_archive").len(), 1, "where it is was noted");
    if have < r.phone.lock().unwrap().archive.len() as u64 {
        assert!(r.asked("/attachments").last().unwrap().ends_with(&format!(" from {have}")));
    }
}

/// A CDN that starts over, and a part that turns out damaged.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_that_cant_be_used_is_downloaded_again() {
    for whole_only in [true, false] {
        let r = rig();
        r.phone.lock().unwrap().whole_only = whole_only;
        let b = r.link().await;
        std::fs::write(r.db.with_extension("history-archive"), [9; 500]).unwrap();
        r.uploaded();
        assert_eq!(ended(&b).await, here(), "whole_only: {whole_only}");
    }
}

/// Killed between the last message and core's saving it: read again from
/// the copy here, and only then let go of.
#[tokio::test(flavor = "multi_thread")]
async fn kept_until_core_has_it() {
    let r = rig();
    r.uploaded();
    let b = r.link().await;
    assert_eq!(ended(&b).await, here());
    drop(b);
    r.phone.lock().unwrap().down = true;
    let b = r.open().await;
    assert_eq!(ended(&b).await, here());
    b.history_settled().await;
    eventually("nothing is left", || r.left().is_empty()).await;
}

/// With core on top: the messages in, once each, nothing of the transfer
/// left. Then linked again (as after unlinking in Signal), with the
/// messages from before still here: the history comes over all the same.
#[tokio::test(flavor = "multi_thread")]
async fn core_has_it_once_and_so_after_linking_again() {
    let r = rig();
    r.uploaded();
    let data = r.dir.join("guild");
    let ada = dm_group(&Aci("00000000-0000-4000-8000-000000000001".into())).unwrap();
    let shown = |c: &Client| c.messages(&ada, 100, None).iter().map(|m| m.sent_at).collect::<Vec<_>>();
    let mut first = vec![];
    for round in 0..2 {
        let c = Client::start(Arc::new(r.link().await), ClientOptions { data_dir: Some(data.clone()), ..Default::default() }).await;
        eventually("nothing is left", || r.left().is_empty()).await;
        let times = shown(&c);
        assert!(times.len() > 15 && times.is_sorted_by(|a, b| a < b), "{times:?}");
        // Told once core has it, and still there when opened again.
        let card = c.history_card().expect("a card");
        assert_eq!((card.title.as_str(), card.detail.as_str()), ("Your older messages are here", "32 messages were added."));
        if round == 0 {
            first = times;
        } else {
            assert_eq!(times, first);
        }
        c.shutdown();
        drop(c);
    }
    assert_eq!(r.asked("/attachments").len(), 2, "it came over again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_that_ended_leaves_no_key_and_is_told_until_heard() {
    for (says, want) in [("CONTINUE_WITHOUT_UPLOAD", TransferStatus::Declined), ("RELINK_REQUESTED", TransferStatus::Relink)] {
        let r = rig();
        r.phone.lock().unwrap().answer = Some(format!(r#"{{"error":"{says}"}}"#));
        let b = r.link().await;
        assert!(r.record().unwrap().contains(&key_text()));
        assert_eq!(ended(&b).await.0, want);
        assert!(!r.record().unwrap().contains(&key_text()), "the key goes at once");
        drop(b);
        // Nobody took it in: said again.
        let b = r.open().await;
        assert_eq!(ended(&b).await.0, want);
        b.history_settled().await;
        eventually("nothing is left", || r.left().is_empty()).await;
    }
}

fn key_text() -> String {
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, KEY)
}

/// Kept as versions before this did (when it began, no key), and one the
/// phone never sent.
#[tokio::test(flavor = "multi_thread")]
async fn one_that_cant_go_on_says_so() {
    let r = rig();
    r.waiting().await;
    let mut old: serde_json::Value = serde_json::from_str(&r.record().unwrap()).unwrap();
    old["since"] = (now_ms() - WAIT_MS - 1000).into();
    for kept in [now_ms().to_string(), old.to_string()] {
        std::fs::write(r.db.with_extension("history-transfer"), kept).unwrap();
        let b = r.open().await;
        let (status, _) = ended(&b).await;
        assert!(matches!(status, TransferStatus::Failed { .. }), "{status:?}");
        b.history_settled().await;
        eventually("nothing is left", || r.left().is_empty()).await;
    }
}

/// One of another link's (another account, or this one linked again) never
/// opens with this one's key, and goes.
#[tokio::test(flavor = "multi_thread")]
async fn another_links_transfer_goes() {
    let r = rig();
    r.waiting().await;
    for (field, v) in [("me", serde_json::json!(Uuid::from_u128(77).to_string())), ("device", serde_json::json!(3))] {
        let mut rec: serde_json::Value = serde_json::from_str(&r.record().unwrap()).unwrap();
        let ours = rec.to_string();
        rec[field] = v;
        std::fs::write(r.db.with_extension("history-transfer"), rec.to_string()).unwrap();
        drop(r.open().await);
        eventually("it goes", || r.left().is_empty()).await;
        std::fs::write(r.db.with_extension("history-transfer"), ours).unwrap();
    }
    // Linking anew drops the old one, though the phone offers none now.
    let mut o = offline::at(&r.db).unwrap();
    o.key = None;
    offline::put(&r.db, o);
    drop(r.link().await);
    assert!(r.left().is_empty());
}

/// Only this account can read it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_key_is_kept_private() {
    use std::os::unix::fs::PermissionsExt;
    let r = rig();
    r.uploaded();
    let b = r.link().await;
    assert_eq!(r.aci, b.me().0.parse::<Uuid>().unwrap());
    ended(&b).await;
    for f in r.left() {
        let mode = std::fs::metadata(r.db.with_extension(f)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{f}");
    }
    assert_eq!(r.left().len(), 2);
    drop(b);

    // Encrypted where the account's files are (today nowhere), and still
    // enough to carry on with.
    let mut r = rig();
    r.vault = Vault::made_up();
    r.waiting().await;
    let kept = std::fs::read(r.db.with_extension("history-transfer")).unwrap();
    assert!(!String::from_utf8_lossy(&kept).contains(&key_text()));
    r.uploaded();
    assert_eq!(ended(&r.open().await).await, here());
}

/// What's told on the way: how much of how much, never going back but for
/// a new stage; with no length, how much alone.
#[tokio::test(flavor = "multi_thread")]
async fn says_how_far_it_is() {
    for sized in [true, false] {
        let r = rig();
        r.uploaded();
        {
            let mut p = r.phone.lock().unwrap();
            p.unsized_ = !sized;
            p.cut = Some(1000);
        }
        let b = r.link().await;
        let all = r.phone.lock().unwrap().archive.len() as u64;
        let (mut down, mut add) = (vec![], vec![]);
        loop {
            match b.next_event().await.unwrap() {
                BackendEvent::HistoryTransfer { status: TransferStatus::Downloading { done, total } } => down.push((done, total)),
                BackendEvent::HistoryTransfer { status: TransferStatus::Adding { done, total } } => add.push((done, total)),
                BackendEvent::HistoryTransfer { status: TransferStatus::Done { .. } } => break,
                BackendEvent::HistoryTransfer { status } => assert!(matches!(status, TransferStatus::Waiting { .. }), "{status:?}"),
                _ => {}
            }
        }
        if sized {
            assert_eq!(down, [(0, Some(all)), (1000, Some(all))], "the second goes on from the first");
        } else {
            // A cut can't be told from the end without a length: the MAC
            // does, and it starts over.
            assert!(down.iter().all(|d| d.1.is_none()), "{down:?}");
        }
        assert!(add.len() > 1 && add.is_sorted() && add.iter().all(|(d, t)| d <= t), "{add:?}");
    }
}

/// Link Again: the account isn't opened any more, a code shows, and the
/// data here is still this account's. Another account's starts empty.
#[tokio::test(flavor = "multi_thread")]
async fn linking_again_from_the_app() {
    let r = rig();
    r.phone.lock().unwrap().answer = Some(r#"{"error":"CONTINUE_WITHOUT_UPLOAD"}"#.into());
    let data = r.dir.join("guild");
    let ada = dm_group(&Aci("00000000-0000-4000-8000-000000000001".into())).unwrap();
    let start = |b| Client::start(Arc::new(b), ClientOptions { data_dir: Some(data.clone()), ..Default::default() });
    let c = start(r.link().await).await;
    eventually("declined", || c.history_card().is_some_and(|c| c.failed) && r.left().is_empty()).await;
    c.link_again().await.unwrap();
    c.shutdown();
    drop(c);
    r.let_go().await;
    assert!(PresageBackend::open_in(&r.db, &r.vault).await.unwrap().is_none(), "it asks to be linked");
    r.uploaded();
    let c = start(r.link().await).await;
    eventually("nothing is left", || r.left().is_empty()).await;
    assert!(c.messages(&ada, 100, None).len() > 15);
    c.link_again().await.unwrap();
    c.shutdown();
    drop(c);

    let mut o = offline::at(&r.db).unwrap();
    (o.aci, o.key) = (Uuid::from_u128(5), None);
    offline::put(&r.db, o);
    let c = start(r.link().await).await;
    assert!(c.messages(&ada, 100, None).is_empty() && c.history_card().is_none());
    assert!(std::fs::read_dir(&data).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("other-account-")));
    c.shutdown();
}
