//! The updater on the mock Signal network: the publisher posts from
//! Signal's own app into a plain group; a tester's app joins it through its
//! link, keeps it quiet, reads the post and fetches the file. Then the
//! watcher's policy (src/updates/watcher.rs), the same on every app: when
//! it looks, which offer wins, the stall limit, and failed and refused
//! offers.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::mock::MockNetwork;
use guild_core::views::{NotifyLevel, NotifySetting};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

#[tokio::test]
async fn update_group_join_quiet_and_fetch() {
    let net = MockNetwork::new();
    // The publisher uses Signal's own app: a bare account, no Client.
    let publisher = net.account("Publisher");
    let tester_b = net.account("Tester");
    let tester = Client::start(Arc::new(tester_b.clone()), ClientOptions { data_dir: None, ..Default::default() }).await;
    let g = publisher.create_group("sigcord updates", "", &[]).await.unwrap();
    publisher.update_group(&g.id, GroupChange { invite_link: Some(true), ..Default::default() }).await.unwrap();
    let link = net.group(&g.id).unwrap().invite_link.unwrap().url;

    // The link needs approval: joining is a request, and its preview names
    // the group (the bridge passes its id on, so the app can hide it).
    let p = tester.join_by_link(&link).await.unwrap();
    assert!(p.requested && !p.joined && !p.server, "{p:?}");
    assert_eq!(p.group.id, g.id);
    // Asking again on the next start changes nothing.
    assert!(tester.join_by_link(&link).await.unwrap().requested);
    assert!(net.group(&g.id).unwrap().requesting.contains(&tester.me()));

    // The app quiets it before it's even let in: no notifications, ever.
    let key = g.id.to_base64();
    tester.set_notify(&key, NotifySetting { level: NotifyLevel::Nothing, muted_until: Some(u64::MAX) });
    let mut notes = tester.notifications();

    publisher.update_group(&g.id, GroupChange { add_members: vec![tester.me()], ..Default::default() }).await.unwrap();
    until("the tester is in", || tester.channels(guild_core::HOME).categories.iter().flat_map(|c| &c.channels).any(|c| c.group == key)).await;
    let joined = tester.join_by_link(&link).await.unwrap();
    assert!(joined.joined && joined.group.id == g.id, "{joined:?}");

    // The post: the update line and the APK, from Signal's app. Desktop may
    // label an .apk application/octet-stream, as the mock does: the file
    // name is what the app goes by then.
    let dir = std::env::temp_dir().join(format!("sg-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let apk = dir.join("app-arm64-v8a-release.apk");
    let bytes = b"PK\x03\x04 not really an apk";
    std::fs::write(&apk, bytes).unwrap();
    let body = "sigcord update 1.2.3 (2045)\nFixes the thing.";
    publisher
        .send(&g.id, OutgoingMessage { body: body.into(), attachments: vec![apk.to_string_lossy().into()], ..Default::default() })
        .await
        .unwrap();
    until("the tester has the post", || !tester.messages(&g.id, 50, None).is_empty()).await;
    let m = tester.messages(&g.id, 50, None).pop().unwrap();
    assert_eq!((m.author.as_str(), m.body.as_str()), (publisher.me().0.as_str(), body));
    assert_eq!(m.attachments.len(), 1);
    let a = &m.attachments[0];
    assert_eq!(a.file_name.as_deref(), Some("app-arm64-v8a-release.apk"));
    assert_eq!(a.size, bytes.len() as u64);
    assert_eq!(tester.attachment(&a.id).await.unwrap(), bytes);
    std::fs::remove_dir_all(&dir).unwrap();

    // Quiet: no notification, and Home's badge doesn't count it.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(notes.try_recv().is_err(), "the update group never notifies");
    let home = tester.servers().into_iter().find(|s| s.id == guild_core::HOME).unwrap();
    assert_eq!((home.unread, home.mentions), (0, 0), "{home:?}");
    let ch = tester.channels(guild_core::HOME).categories.into_iter().flat_map(|c| c.channels).find(|c| c.group == key).unwrap();
    assert!(ch.muted);
}

// ------------------------------------------------------------ the watcher

use guild_core::ids::GroupId;
use guild_core::mock::{FilesMode, MockBackend};
use guild_core::updates::{Build, Config, Phase, Platform, Timing, UpdateView, Watch, Watcher};
use std::path::PathBuf;

struct Setup {
    net: MockNetwork,
    publisher: MockBackend,
    tester_b: MockBackend,
    tester: Client,
    g: GroupId,
    config: Config,
    dir: PathBuf,
}

/// The update group, the tester already in it, and the tester's download
/// folder.
async fn setup(name: &str) -> Setup {
    setup_in(name, None).await
}

/// [`setup`], with the tester's data kept in a folder.
async fn setup_in(name: &str, data_dir: Option<PathBuf>) -> Setup {
    let net = MockNetwork::new();
    let publisher = net.account("Publisher");
    let tester_b = net.account("Tester");
    let tester = Client::start(Arc::new(tester_b.clone()), ClientOptions { data_dir, save_interval: Duration::from_millis(50), ..Default::default() }).await;
    let g = publisher.create_group("sigcord updates", "", &[tester.me()]).await.unwrap().id;
    publisher.update_group(&g, GroupChange { invite_link: Some(true), ..Default::default() }).await.unwrap();
    let link = net.group(&g).unwrap().invite_link.unwrap().url;
    let config = Config { link, publishers: [publisher.me().0.to_lowercase()].into() };
    let dir = std::env::temp_dir().join(format!("sg-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Setup { net, publisher, tester_b, tester, g, config, dir }
}

impl Setup {
    fn watch(&self, fetch: bool, timing: Timing) -> Watcher {
        let w = Watch { config: self.config.clone(), platform: Platform::Android, installed: Build::code(2001), dir: Some(self.dir.clone()), fetch };
        Watcher::start(&self.tester, w, timing)
    }

    /// The publisher posts `line` with an APK of `bytes`.
    async fn post(&self, line: &str, bytes: &[u8]) {
        let src = std::env::temp_dir().join(format!("sg-update-src-{}-{}", std::process::id(), uuid_ish()));
        std::fs::create_dir_all(&src).unwrap();
        let apk = src.join("app-arm64-v8a-release.apk");
        std::fs::write(&apk, bytes).unwrap();
        let before = self.tester.messages(&self.g, 50, None).len();
        self.publisher.send(&self.g, OutgoingMessage { body: line.into(), attachments: vec![apk.to_string_lossy().into()], ..Default::default() }).await.unwrap();
        until("the tester has the post", || self.tester.messages(&self.g, 50, None).len() > before).await;
        std::fs::remove_dir_all(&src).unwrap();
    }

    fn fetches(&self) -> usize {
        self.net.fetch_log().iter().filter(|(who, _)| *who == self.tester.me()).count()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A name of its own for each post's folder: tests run at once, and the
/// Mac's clock is too coarse to tell them apart.
fn uuid_ish() -> usize {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Quick, and no look by the clock unless a test asks for one.
fn fast() -> Timing {
    Timing { join_retry: Duration::from_millis(100), settle: Duration::from_millis(20), look_every: Duration::from_secs(3600), download_limit: Duration::from_secs(1800) }
}

async fn reach(w: &Watcher, what: &str, f: impl Fn(&UpdateView) -> bool) -> UpdateView {
    until(what, || f(&w.state())).await;
    w.state()
}

fn build(v: &UpdateView) -> Option<u64> {
    v.offer.as_ref().and_then(|o| o.code)
}

#[tokio::test]
async fn the_newest_offer_is_downloaded_and_kept() {
    let s = setup("newest").await;
    s.post("sigcord update 1.2.0 (2040)", b"PK 2040").await;
    s.post("sigcord update 1.2.3 (2045)", b"PK 2045").await;
    s.post("sigcord update 1.2.1 (2041)", b"PK 2041").await;
    s.post("sigcord update 0.9.0 (1999)", b"PK 1999").await;
    let w = s.watch(true, fast());
    let v = reach(&w, "2045 downloaded", |v| v.phase == Phase::Downloaded).await;
    assert_eq!(build(&v), Some(2045), "{v:?}");
    let path = PathBuf::from(v.path.unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), b"PK 2045");
    let o = v.offer.unwrap();
    assert_eq!(path.file_name().unwrap().to_string_lossy(), format!("signal-guilds-2045-{}.apk", o.sent_at), "as the phone named it");
    assert_eq!(o.key, format!("{}:{}:2045", s.publisher.me().0.to_lowercase(), o.sent_at));

    // Quiet, and the app's own.
    let n = s.tester.notify_setting(&s.g.to_base64());
    assert_eq!((n.level, n.muted_until), (NotifyLevel::Nothing, Some(u64::MAX)));
    assert_eq!(s.tester.app_groups(), [s.g]);
    assert_eq!(v.group, Some(s.g.to_base64()));

    // A newer post: looked at when it arrives, and it wins.
    s.post("sigcord update 1.3.0 (2050)", b"PK 2050").await;
    let v = reach(&w, "2050 downloaded", |v| build(v) == Some(2050) && v.phase == Phase::Downloaded).await;
    assert_eq!(std::fs::read(v.path.unwrap()).unwrap(), b"PK 2050");

    // The next start finds it in the folder: no download again.
    let fetched = s.fetches();
    drop(w);
    let w = s.watch(true, fast());
    reach(&w, "2050 again", |v| build(v) == Some(2050) && v.phase == Phase::Downloaded).await;
    assert_eq!(s.fetches(), fetched);
}

/// An update is tens of megabytes, and there's one for every release: it's
/// in its folder only, not in the message store as well. What a version
/// from before this left there goes.
#[tokio::test]
async fn an_updates_file_isnt_kept_in_the_store() {
    let data = std::env::temp_dir().join(format!("sg-update-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let s = setup_in("unkept", Some(data.clone())).await;
    s.post("sigcord update 1.2.0 (2040)", b"PK 2040").await;
    s.post("sigcord update 1.2.3 (2045)", b"PK 2045").await;
    let ids: Vec<String> = s.tester.messages(&s.g, 50, None).iter().map(|m| m.attachments[0].id.clone()).collect();
    // As that version fetched one.
    s.tester.attachment(&ids[0]).await.unwrap();
    assert!(s.tester.is_here(&ids[0]));
    let w = s.watch(true, fast());
    let v = reach(&w, "2045 downloaded", |v| v.phase == Phase::Downloaded).await;
    assert_eq!(std::fs::read(v.path.unwrap()).unwrap(), b"PK 2045");
    until("neither's in the store", || !ids.iter().any(|id| s.tester.is_here(id))).await;
    assert_eq!(s.tester.messages(&s.g, 50, None).len(), 2, "their posts stay");
    drop(w);
    s.tester.shutdown();
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn a_stalled_download_gives_up_and_the_clock_tries_again() {
    let s = setup("stall").await;
    s.post("sigcord update 1.2.3 (2045)", b"PK 2045").await;
    s.net.block_files(&s.tester.me(), FilesMode::Hang);
    let w = s.watch(true, Timing { download_limit: Duration::from_secs(1), look_every: Duration::from_millis(1500), ..fast() });
    let v = reach(&w, "the download gives up", |v| v.phase == Phase::Failed).await;
    assert_eq!(v.error.as_deref(), Some("the download took over 1 second"));
    assert_eq!(build(&v), Some(2045), "still the offer");
    // Nothing arrives and nothing reconnects: the clock looks again.
    s.net.block_files(&s.tester.me(), FilesMode::Open);
    reach(&w, "downloaded at a later look", |v| v.phase == Phase::Downloaded).await;
}

#[tokio::test]
async fn a_failed_download_goes_again_on_reconnecting() {
    let s = setup("reconnect").await;
    s.post("sigcord update 1.2.3 (2045)", b"PK 2045").await;
    s.net.block_files(&s.tester.me(), FilesMode::FailAfter(Duration::from_millis(10)));
    let w = s.watch(true, fast());
    reach(&w, "the download fails", |v| v.phase == Phase::Failed).await;
    s.net.block_files(&s.tester.me(), FilesMode::Open);
    s.net.set_connected(&s.tester_b, false);
    s.net.set_connected(&s.tester_b, true);
    reach(&w, "downloaded after reconnecting", |v| v.phase == Phase::Downloaded).await;
}

#[tokio::test]
async fn refused_offers_are_not_offered_again_unless_asked() {
    let s = setup("refuse").await;
    s.post("sigcord update 1.2.1 (2041)", b"PK 2041").await;
    s.post("sigcord update 1.2.3 (2045)", b"PK 2045").await;
    let w = s.watch(true, fast());
    let v = reach(&w, "2045 downloaded", |v| v.phase == Phase::Downloaded).await;
    let k2045 = v.offer.unwrap().key;
    // Its checks refuse it: the next best.
    w.refuse(&k2045, "it isn't signed with this app's key");
    let v = reach(&w, "2041 downloaded", |v| build(v) == Some(2041) && v.phase == Phase::Downloaded).await;
    let k2041 = v.offer.unwrap().key;
    // Refused too, and nothing left: it says why, and stays so at each look.
    w.refuse(&k2041, "the package is wrong");
    let v = reach(&w, "refused", |v| v.phase == Phase::Refused).await;
    assert_eq!((build(&v), v.error.as_deref()), (Some(2041), Some("the package is wrong")));
    let fetched = s.fetches();
    w.look_now();
    s.post("just chatting", b"PK").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.state().phase, Phase::Refused);
    assert_eq!(s.fetches(), fetched, "a refused update isn't downloaded again by itself");
    // The person asks (Try again): it's checked again.
    let path = within("fetched", w.fetch(&k2041)).await.unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"PK 2041");
    assert_eq!(w.state().phase, Phase::Downloaded);
    // The app couldn't check it now: tried again at the next look.
    w.later(&k2041, "no room on the disk");
    let v = reach(&w, "failed", |v| v.phase == Phase::Failed).await;
    assert_eq!(v.error.as_deref(), Some("no room on the disk"));
    w.look_now();
    reach(&w, "downloaded again", |v| v.phase == Phase::Downloaded).await;
    // A newer post wins over the refusals.
    s.post("sigcord update 1.3.0 (2050)", b"PK 2050").await;
    reach(&w, "2050", |v| build(v) == Some(2050) && v.phase == Phase::Downloaded).await;
}

#[tokio::test]
async fn without_installing_by_itself_it_downloads_when_asked() {
    let s = setup("asked").await;
    s.post("sigcord update 1.2.3 (2045)", b"PK 2045").await;
    let w = s.watch(false, fast());
    let v = reach(&w, "the offer", |v| v.offer.is_some()).await;
    assert_eq!(v.phase, Phase::Idle);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.fetches(), 0, "nothing downloaded until asked");
    assert_eq!(within("not offered", w.fetch("someone:1:2")).await, Err("that update isn't offered any more".into()));
    let key = v.offer.unwrap().key;
    let path = within("fetched", w.fetch(&key)).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"PK 2045");
    assert_eq!(within("again", w.fetch(&key)).await.unwrap(), path, "there already");
    assert_eq!(s.fetches(), 1);

    // Installing by itself turned on: a newer one is downloaded as it comes.
    w.set_fetch(true);
    s.post("sigcord update 1.3.0 (2050)", b"PK 2050").await;
    reach(&w, "2050 downloaded", |v| build(v) == Some(2050) && v.phase == Phase::Downloaded).await;
}

#[tokio::test]
async fn ios_offers_its_page_and_a_bad_link_hides_nothing() {
    let s = setup("ios").await;
    s.publisher.send(&s.g, OutgoingMessage { body: "sigcord update ios 1.2.3 (101)\nhttps://example.org/sigcord/".into(), ..Default::default() }).await.unwrap();
    let w = Watcher::start(&s.tester, Watch { config: s.config.clone(), platform: Platform::Ios, installed: Build::code(100), dir: None, fetch: false }, fast());
    let v = reach(&w, "the offer", |v| v.offer.is_some()).await;
    let o = v.offer.unwrap();
    assert_eq!((o.code, o.link.as_deref(), v.phase), (Some(101), Some("https://example.org/sigcord/"), Phase::Idle));
    assert!(within("nothing to fetch", w.fetch(&o.key)).await.is_err());
    drop(w);

    // A link that's been turned off: no group, nothing hidden, no offer.
    let other = setup("badlink").await;
    let config = Config { link: "https://signal.group/#gone".into(), ..other.config.clone() };
    let w = Watcher::start(&other.tester, Watch { config, platform: Platform::Android, installed: Build::code(1), dir: None, fetch: true }, fast());
    other.post("sigcord update 1.2.3 (2045)", b"PK").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.state(), UpdateView::default());
    assert!(other.tester.app_groups().is_empty());
}
