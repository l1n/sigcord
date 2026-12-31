//! Mac updates: the checks an update goes through, and the whole join →
//! post → ready → install flow on the mock Signal network, core's watcher
//! and all, with fake apps in temp folders (never /Applications).

use super::bundle::tests::fake_app;
use super::unzip::tests::{make_zip, tmp};
use super::*;
use ed25519_dalek::SigningKey;
use guild_core::Attachment;
use std::time::Duration;
use std::process::Command;

const PUB: &str = "0f9a3b5c-1d2e-4f60-8a7b-9c0d1e2f3a4b";
const OTHER: &str = "7c1d2e3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f";
const ID: &str = "org.signalguilds.desktop";

fn b(s: &str) -> Build {
    Build::parse(s).unwrap()
}

fn signer() -> SigningKey {
    SigningKey::from_bytes(&[9; 32])
}

fn sig_line(data: &[u8]) -> String {
    format!("sig={}", key::encode(&key::sign(&signer(), data)))
}

fn zip_att(id: &str) -> Attachment {
    Attachment { id: id.into(), content_type: "application/zip".into(), file_name: Some("sigcord-mac.zip".into()), size: 5, ..Default::default() }
}

/// `app` zipped the way publish-update.sh does it.
fn ditto_zip(app: &Path) -> Vec<u8> {
    let out = app.with_extension("zip");
    let ok = Command::new("/usr/bin/ditto").args(["-c", "-k", "--norsrc", "--noextattr", "--noacl", "--keepParent"]).arg(app).arg(&out).status().unwrap();
    assert!(ok.success());
    std::fs::read(out).unwrap()
}

// Reading posts and choosing moved to core (guild_core::updates, its tests
// and tests/vectors/update_post.json): here, that what core reads is what
// this app signs and checks.

#[test]
fn a_signed_post_reads_and_its_signature_checks() {
    let body = format!("sigcord update mac 0.1.1 (20261216.0900)\n{}", sig_line(b"zip"));
    let line = shared::mac_line(&body).unwrap();
    assert_eq!((line.name.as_str(), line.build, line.build_text.as_str()), ("0.1.1", b("20261216.0900"), "20261216.0900"));
    let sig = key::decode_sig(line.sig.as_deref().unwrap()).unwrap();
    assert!(key::verify(&signer().verifying_key(), b"zip", &sig).is_ok());
    assert!(key::verify(&signer().verifying_key(), b"zap", &sig).is_err());
}

#[test]
fn the_shipped_config_is_empty_or_fully_on() {
    // Android's file: empty, or fully on.
    let raw: serde_json::Value = serde_json::from_str(EMBEDDED_CONFIG).unwrap();
    let filled = raw["invite_link"].as_str().is_some_and(|s| !s.is_empty()) || raw["publishers"].as_array().is_some_and(|a| !a.is_empty());
    assert_eq!(embedded_config().enabled(), filled, "a filled-in config that doesn't parse would quietly turn updates off");
}

/// A running app at build 1 in `dir/Applications`.
fn installed(dir: &Path) -> Installed {
    let bundle = fake_app(&dir.join("Applications"), "sigcord.app", ID, "0.1.0", "1", "old");
    Installed { info: bundle::read_info(&bundle).unwrap(), bundle }
}

fn offer_for(zip: &[u8], name: &str, build: &str) -> OfferView {
    let body = format!("sigcord update mac {name} ({build})\n{}", sig_line(zip));
    shared::Offer { platform: Platform::Mac, line: shared::mac_line(&body).unwrap(), file: Some(zip_att("z")), author: PUB.into(), sent_at: 7 }.view()
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn an_update_is_checked_before_its_offered() {
    let d = tmp("prepare");
    let me = installed(&d);
    let cache = d.join("cache");
    let key = signer().verifying_key();
    let new = ditto_zip(&fake_app(&d.join("src"), "sigcord.app", ID, "0.1.1", "2", "new"));
    let zp = cache.join("u.zip");

    // Its own post time, so the bad tries below unpack elsewhere.
    let mut first = offer_for(&new, "0.1.1", "2");
    first.sent_at = 1;
    let r = prepare_bytes(&new, &first, &key, &me, &cache, &zp).unwrap();
    assert_eq!((r.name.as_str(), r.build, r.blocked.clone()), ("0.1.1", b("2"), None));
    assert_eq!(std::fs::read_to_string(r.staged.join("Contents/Resources/marker")).unwrap(), "new");
    assert_eq!(std::fs::read(&zp).unwrap(), new, "the verified zip is kept, to show in Finder");

    let bad = |bytes: &[u8], o: OfferView, k: &ed25519_dalek::VerifyingKey, why: &str| {
        let zp = cache.join(format!("bad-{}.zip", why.len()));
        match prepare_bytes(bytes, &o, k, &me, &cache, &zp) {
            Err(Prep::Bad(e)) => e,
            other => panic!("{why}: {other:?}"),
        }
    };
    // Signatures: someone else's key, a changed byte, a cut-short download.
    let mut o = offer_for(&new, "0.1.1", "2");
    o.sig = Some(key::encode(&key::sign(&SigningKey::from_bytes(&[1; 32]), &new)));
    bad(&new, o, &key, "signed with another key");
    let mut o = offer_for(&new, "0.1.1", "2");
    o.sig = None;
    assert_eq!(bad(&new, o, &key, "no signature"), "the post has no signature");
    bad(&new, offer_for(&new, "0.1.1", "2"), &SigningKey::from_bytes(&[1; 32]).verifying_key(), "checked against another key");
    let mut flipped = new.clone();
    flipped[new.len() / 2] ^= 1;
    bad(&flipped, offer_for(&new, "0.1.1", "2"), &key, "changed");
    bad(&new[..new.len() - 100], offer_for(&new, "0.1.1", "2"), &key, "truncated");
    assert!(!cache.join("bad-7.zip").exists() && !cache.join("bad-9.zip").exists(), "unverified bytes aren't kept");

    // Signed, but not right inside.
    let other = ditto_zip(&fake_app(&d.join("src-other"), "sigcord.app", "com.example.other", "0.1.1", "2", "x"));
    assert!(bad(&other, offer_for(&other, "0.1.1", "2"), &key, "another app").contains("com.example.other"));
    let old = ditto_zip(&fake_app(&d.join("src-old"), "sigcord.app", ID, "0.0.9", "1", "x"));
    assert!(bad(&old, offer_for(&old, "0.0.9", "1"), &key, "not newer").contains("not newer"));
    assert!(bad(&new, offer_for(&new, "0.1.1", "3"), &key, "not the build posted").contains("as posted"));
    let evil = make_zip(&[("sigcord.app/", 0o040755, b""), ("sigcord.app/../../escape", 0o100644, b"x")], true);
    assert!(bad(&evil, offer_for(&evil, "0.1.1", "2"), &key, "a path out").contains("unsafe path"));
    assert!(!d.join("escape").exists() && !cache.join("escape").exists());
    let link = make_zip(&[("sigcord.app/", 0o040755, b""), ("sigcord.app/l", 0o120755, b"../../..")], true);
    assert!(bad(&link, offer_for(&link, "0.1.1", "2"), &key, "a symlink out").contains("outside"));
    // Nothing half unpacked is left behind.
    let staged: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("staged-")).collect();
    assert_eq!(staged.len(), 1, "only the good one");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn an_unwritable_folder_is_known_up_front() {
    use std::os::unix::fs::PermissionsExt;
    let d = tmp("blocked");
    let me = installed(&d);
    let new = ditto_zip(&fake_app(&d.join("src"), "sigcord.app", ID, "0.1.1", "2", "new"));
    let apps = d.join("Applications");
    std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o555)).unwrap();
    let r = prepare_bytes(&new, &offer_for(&new, "0.1.1", "2"), &signer().verifying_key(), &me, &d.join("cache"), &d.join("cache/u.zip"));
    std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(r.unwrap().blocked, Some(apps));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn old_downloads_are_cleared() {
    // This system's downloads (`sigcord-mac-…`, `sigcord-linux-…`, …).
    let w = super::platform().desktop_word().unwrap();
    let d = tmp("clean");
    std::fs::create_dir_all(d.join("staged-2-7/sigcord.app")).unwrap();
    for f in ["1-5.zip", "2-7.zip", "3-9.zip", "3-9.part"] {
        std::fs::write(d.join(format!("sigcord-{w}-{f}")), b"x").unwrap();
    }
    std::fs::write(d.join("notified"), b"x").unwrap();
    clean_cache(&d, b("2"));
    let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, vec!["notified".to_string(), format!("sigcord-{w}-3-9.zip")]);
    std::fs::remove_dir_all(&d).unwrap();
}

use crate::test_wait::{until, WAIT};

/// The whole flow on the mock network: the Mac joins the update group by
/// its link (asking, as its link needs approval) and quiets it; the
/// publisher lets it in and posts, from Signal's own app; the Mac skips
/// what it mustn't install, gets the right one ready, and installs it over
/// a fake running app in a temp folder.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
async fn joins_finds_checks_and_installs_on_the_mock_network() {
    use guild_core::mock::MockNetwork;
    use guild_core::views::{NotifyLevel, NotifySetting};
    use guild_core::{Aci, Backend as _, GroupChange, OutgoingMessage};
    let d = tmp("flow");
    let net = MockNetwork::new();
    // The publisher uses Signal's own app: a bare account, no Client.
    let publisher = net.account_with_aci("Publisher", Aci(PUB.into()));
    let stranger = net.account_with_aci("Stranger", Aci(OTHER.into()));
    let mac = Client::start(std::sync::Arc::new(net.account("Mac")), guild_core::ClientOptions { data_dir: None, ..Default::default() }).await;
    let g = publisher.create_group("sigcord updates", "", &[stranger.me()]).await.unwrap();
    publisher.update_group(&g.id, GroupChange { invite_link: Some(true), ..Default::default() }).await.unwrap();
    let link = net.group(&g.id).unwrap().invite_link.unwrap().url;

    let me = installed(&d);
    let cache = d.join("cache");
    let w = Watcher { client: mac.clone(), cfg: Config { link: link.clone(), publishers: [PUB.to_string()].into() }, key: signer().verifying_key(), me: me.clone(), cache: cache.clone() };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let task = tokio::spawn(w.run(tx));

    // It asks to join, and quiets the group before it's even in.
    until("the Mac asks to join", || net.group(&g.id).unwrap().requesting.contains(&mac.me())).await;
    let key = g.id.to_base64();
    until("the group is quiet", || mac.notify_setting(&key) == NotifySetting { level: NotifyLevel::Nothing, muted_until: Some(u64::MAX) }).await;
    publisher.update_group(&g.id, GroupChange { add_members: vec![mac.me()], ..Default::default() }).await.unwrap();
    until("the Mac is in", || mac.group_info(&g.id).is_some_and(|i| i.members.contains(&mac.me()))).await;
    // The app's own group: not in Home, as on the phone.
    assert_eq!(mac.app_groups(), [g.id]);
    assert!(!mac.channels(guild_core::HOME).categories.iter().flat_map(|c| &c.channels).any(|c| c.group == key));

    // The posts, files from disk as Signal's app sends them.
    let files = d.join("files");
    std::fs::create_dir_all(&files).unwrap();
    let send = |who: &guild_core::mock::MockBackend, body: String, file: Option<(&str, &[u8])>| {
        let attachments = file
            .map(|(name, bytes)| {
                let p = files.join(name);
                std::fs::write(&p, bytes).unwrap();
                vec![p.to_string_lossy().into_owned()]
            })
            .unwrap_or_default();
        let (who, gid) = (who.clone(), g.id.clone());
        async move {
            who.send(&gid, OutgoingMessage { body, attachments, ..Default::default() }).await.unwrap();
        }
    };
    let good = ditto_zip(&fake_app(&d.join("src"), "sigcord.app", ID, "0.1.1", "2", "new"));
    let s = key::sign(&signer(), &good);
    // Android's post: not for us.
    send(&publisher, format!("sigcord update 1.2.3 (2045)\nsig={}", key::encode(&s)), Some(("app-arm64-v8a-release.apk", b"PK\x03\x04 apk"))).await;
    // Higher, from the publisher, but its signature is for other bytes:
    // refused, and the next best is tried.
    let other = ditto_zip(&fake_app(&d.join("src-3"), "sigcord.app", ID, "0.1.2", "3", "unsigned"));
    send(&publisher, format!("sigcord update mac 0.1.2 (3)\nsig={}", key::encode(&s)), Some(("sigcord-mac-0.1.2.zip", &other))).await;
    // Higher still, but from someone who isn't a publisher.
    send(&stranger, format!("sigcord update mac 9.9.9 (99)\nsig={}", key::encode(&s)), Some(("sigcord-mac-9.9.9.zip", &good))).await;
    // The good one.
    send(&publisher, format!("sigcord update mac 0.1.1 (2)\nsig={}\nFixes things.", key::encode(&s)), Some(("sigcord-mac-0.1.1.zip", &good))).await;

    let ready = tokio::time::timeout(WAIT, rx.recv()).await.expect("an update gets ready").expect("watcher stopped");
    assert_eq!(ready.build, b("2"), "only the good one is ever offered");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rx.try_recv().is_err(), "and nothing else after it");
    assert_eq!((ready.name.as_str(), ready.blocked.clone()), ("0.1.1", None));
    assert_eq!(std::fs::read(&ready.zip).unwrap(), good);

    // Quiet all along: Home's badge doesn't count the posts.
    let home = mac.servers().into_iter().find(|s| s.id == guild_core::HOME).unwrap();
    assert_eq!((home.unread, home.mentions), (0, 0), "{home:?}");

    // The click: the fake running app is replaced, the old one kept aside
    // until the next start.
    bundle::install(&ready.staged, &me.bundle).unwrap();
    assert_eq!(std::fs::read_to_string(me.bundle.join("Contents/Resources/marker")).unwrap(), "new");
    assert_eq!(bundle::read_info(&me.bundle).unwrap().build, b("2"));
    assert!(bundle::backup_of(&me.bundle).exists());
    bundle::after_start(&me.bundle);
    assert!(!bundle::backup_of(&me.bundle).exists());

    task.abort();
    std::fs::remove_dir_all(&d).unwrap();
}

/// What publish-update.sh made, checked as a Mac would before posting it
/// (the committed key, a fake installed app at build 1, temp folders):
///
/// ```text
/// SIGCORD_UPDATE_ZIP=path.zip SIGCORD_UPDATE_POST=post.txt cargo test -- --ignored a_real_published_zip
/// ```
#[test]
#[ignore]
fn a_real_published_zip() {
    let zip = std::fs::read(std::env::var("SIGCORD_UPDATE_ZIP").expect("SIGCORD_UPDATE_ZIP")).unwrap();
    let text = std::fs::read_to_string(std::env::var("SIGCORD_UPDATE_POST").expect("SIGCORD_UPDATE_POST")).unwrap();
    let line = shared::mac_line(&text).expect("the post's lines");
    let key = key::embedded().unwrap().expect("update-key.pub has a key");
    let d = tmp("real");
    let me = installed(&d);
    let o = shared::Offer { platform: Platform::Mac, line, file: Some(zip_att("z")), author: PUB.into(), sent_at: 1 }.view();
    let t = std::time::Instant::now();
    let r = prepare_bytes(&zip, &o, &key, &me, &d.join("cache"), &d.join("cache/u.zip")).unwrap();
    eprintln!("ready: {} ({}) in {:?}", r.name, r.build_text, t.elapsed());
    std::fs::remove_dir_all(&d).unwrap();
}

// ------------------------------------------------- installing by itself

use guild_core::updates::desktop::AWAY_AFTER;
use super::auto::{may_install, may_restart_now, Activity, Hold};
use super::guard::{at_start, open_flags, quit_cleanly, ran_a_minute, Frame, FrameState, How, Outcome, Resume, Shown};

fn ready_at(staged: PathBuf, build: &str) -> Ready {
    Ready { name: "0.1.1".into(), build: b(build), build_text: build.into(), zip: staged.with_extension("zip"), staged, blocked: None }
}

#[test]
fn installs_itself_only_when_on_writable_and_untried() {
    let r = ready_at(PathBuf::from("/tmp/x/sigcord.app"), "2");
    assert_eq!(may_install(true, &r, None), Ok(()));
    assert_eq!(may_install(true, &r, Some(b("1"))), Ok(()), "an older build's try doesn't count");
    assert_eq!(may_install(false, &r, None), Err(Hold::Off), "the setting off: only offered");
    assert_eq!(may_install(true, &r, Some(b("2"))), Err(Hold::Tried), "once per build");
    let blocked = Ready { blocked: Some(PathBuf::from("/Applications")), ..r };
    assert_eq!(may_install(true, &blocked, None), Err(Hold::Blocked));
}

#[test]
fn restarts_only_when_nobody_needs_it() {
    let away = Activity { idle: AWAY_AFTER, ..Default::default() };
    // In front but nobody there for ten minutes; or in front of nobody.
    assert_eq!(may_restart_now(&Activity { window_key: true, ..away.clone() }), Ok(()));
    assert_eq!(may_restart_now(&Activity { window_key: false, idle: Duration::ZERO, ..Default::default() }), Ok(()), "not key: whatever else they're doing");
    // In front and in use.
    let in_use = Activity { window_key: true, idle: AWAY_AFTER - Duration::from_secs(1), ..Default::default() };
    assert_eq!(may_restart_now(&in_use), Err(Hold::InUse));
    // Each of these holds it, however long nobody's been there.
    for (a, why) in [
        (Activity { call: true, ..away.clone() }, Hold::Call),
        (Activity { transfers: 1, ..away.clone() }, Hold::Transfer),
        (Activity { unsent: true, ..away.clone() }, Hold::Unsent),
        (Activity { call: true, window_key: true, idle: Duration::from_secs(3600), ..Default::default() }, Hold::Call),
    ] {
        assert_eq!(may_restart_now(&a), Err(why), "{a:?}");
    }
    assert_eq!(auto::saving(), 0);
    let s = auto::Saving::start();
    assert_eq!(auto::saving(), 1, "a save in progress counts");
    drop(s);
    assert_eq!(auto::saving(), 0);
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn the_macs_idle_time_reads() {
    // What the decision uses for "away": seconds since the last input.
    let idle = auto::system_idle().expect("CGEventSourceSecondsSinceLastEventType");
    assert!(idle < Duration::from_secs(365 * 24 * 3600), "{idle:?}");
}

#[test]
fn a_try_is_remembered_per_build() {
    let d = tmp("tried");
    assert_eq!(auto::tried(&d), None);
    auto::mark_tried(&d, b("20261216.0900"));
    assert_eq!(auto::tried(&d), Some(b("20261216.0900")), "across restarts");
    auto::mark_tried(&d, b("20261217.0900"));
    assert_eq!(auto::tried(&d), Some(b("20261217.0900")));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn relaunch_flags_follow_the_window() {
    assert_eq!(open_flags(How::Restart, Shown::Front), vec!["-n"], "clicked: in front");
    assert_eq!(open_flags(How::Auto, Shown::Front), vec!["-n"]);
    assert_eq!(open_flags(How::Auto, Shown::Back), vec!["-n", "-g"], "never takes the focus from another app");
    assert_eq!(open_flags(How::Auto, Shown::Hidden), vec!["-n", "-g", "-j"]);
}

fn marker_of(app: &Path) -> String {
    std::fs::read_to_string(app.join("Contents/Resources/marker")).unwrap()
}

/// A fake installed app at build 1, a fake update to build 2 unpacked in
/// the cache, and the cache itself.
fn swap_setup(name: &str) -> (PathBuf, Installed, Ready, PathBuf) {
    let d = tmp(name);
    let me = installed(&d);
    let cache = d.join("cache");
    let staged = fake_app(&cache.join("staged-2-7"), "sigcord.app", ID, "0.1.1", "2", "new");
    (d, me, ready_at(staged, "2"), cache)
}

fn running(bundle: &Path) -> Installed {
    Installed { bundle: bundle.to_path_buf(), info: bundle::read_info(bundle).unwrap() }
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn a_new_build_keeps_the_old_one_for_a_minute() {
    let (d, me, r, cache) = swap_setup("first-minute");
    let resume = Resume {
        shown: Shown::Back,
        frame: Some(Frame { state: FrameState::Windowed, bounds: [40., 60., 1200., 800.] }),
        server: Some("srv".into()),
        group: Some("grp".into()),
        thread: None,
    };
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Auto, Some(resume.clone())).unwrap();
    assert_eq!(marker_of(&me.bundle), "new");
    assert_eq!(marker_of(&bundle::backup_of(&me.bundle)), "old");

    // Its first start: the notice, and where the window was.
    let new = running(&me.bundle);
    assert_eq!(at_start(&new, &cache, 4242), Outcome::Updated { name: "0.1.1".into(), build: b("2"), how: How::Auto, resume: Some(resume) });
    assert_eq!(std::fs::read_to_string(cache.join(guard::PID)).unwrap(), "4242");
    // A clean quit within the minute isn't a crash.
    quit_cleanly(&cache, new.info.build, 4242);
    assert!(!cache.join(guard::PID).exists());
    assert_eq!(at_start(&new, &cache, 4243), Outcome::Again, "no second notice, no rollback");
    assert_eq!(marker_of(&me.bundle), "new");
    assert!(bundle::backup_of(&me.bundle).exists(), "kept through the first minute");

    // A minute's run: the old copy and the record go.
    ran_a_minute(&me.bundle, &cache, new.info.build);
    assert!(!bundle::backup_of(&me.bundle).exists());
    assert!(guard::read(&cache).is_none());
    assert_eq!(at_start(&new, &cache, 4244), Outcome::Normal);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn a_crashed_first_start_puts_the_old_app_back() {
    let (d, me, r, cache) = swap_setup("crash");
    // Installed as the app quit: no window to put back.
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Quit, None).unwrap();
    let new = running(&me.bundle);
    assert!(matches!(at_start(&new, &cache, 100), Outcome::Updated { how: How::Quit, resume: None, .. }));
    // It crashed: no clean quit, no minute. The next start goes back.
    assert_eq!(at_start(&new, &cache, 101), Outcome::RolledBack);
    assert_eq!(marker_of(&me.bundle), "old", "the old app is back in place");
    assert_eq!(marker_of(&bundle::failed_of(&me.bundle)), "new");
    assert!(!bundle::backup_of(&me.bundle).exists());
    assert_eq!(auto::tried(&cache), Some(b("2")), "never installed by itself again");

    // The old build, opened in its place, says so.
    let old = running(&me.bundle);
    assert_eq!(at_start(&old, &cache, 102), Outcome::WentBack { name: "0.1.1".into(), build: b("2"), resume: None });
    assert!(guard::read(&cache).is_none());
    ran_a_minute(&me.bundle, &cache, old.info.build);
    assert!(!bundle::failed_of(&me.bundle).exists(), "the failed copy goes after the old one's minute");
    assert_eq!(marker_of(&me.bundle), "old");
    std::fs::remove_dir_all(&d).unwrap();
}

/// Updates across the day encryption is turned on
/// (docs/design/encryption-at-rest.md, When): build 1 can't read encrypted
/// files, 2 and 3 make them. Whichever build a crash brings back finds
/// files it can open.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn a_build_put_back_can_always_open_the_accounts_files() {
    use guild_core::at_rest::{after_with, open_as, KeyStore, Opened, Place, Ran, SignalDb, Start, State, Trouble, Vault};
    /// Its own tests move presage's (guild-presage's encrypted_store.rs).
    struct NoDb;
    impl SignalDb for NoDb {
        fn seal(&self, _: &Path, _: &Path, _: &str, _: &dyn Fn(u64)) -> anyhow::Result<()> {
            unreachable!("there's none here")
        }
    }
    #[derive(Default)]
    struct Keys(std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>);
    impl KeyStore for Keys {
        fn load(&self, n: &str) -> Result<Option<Vec<u8>>, Trouble> {
            Ok(self.0.lock().unwrap().get(n).cloned())
        }
        fn store(&self, n: &str, b: &[u8]) -> Result<(), Trouble> {
            self.0.lock().unwrap().insert(n.into(), b.into());
            Ok(())
        }
        fn remove(&self, _: &str) -> Result<(), Trouble> {
            Ok(())
        }
    }
    let (d, me, r, cache) = swap_setup("at-rest");
    let (keys, dir) = (Keys::default(), d.join("account"));
    let place = Place { db: dir.join("store.db"), data: dir.clone() };
    std::fs::create_dir_all(&dir).unwrap();
    let files = ["stickers.json", "guild-state.json.z"].map(|n| dir.join(n));
    for f in &files {
        std::fs::write(f, "the owls meet at nine").unwrap();
    }
    // A start of the app that's installed, up to where its account opens.
    let starts = std::cell::Cell::new(0);
    let start = || {
        let me = running(&me.bundle);
        starts.set(starts.get() + 1);
        let found = at_start(&me, &cache, starts.get());
        let back = guard::goes_back_to(&found, &cache);
        let run = starts.get().to_string();
        let opened = (found != Outcome::RolledBack).then(|| open_as(me.info.build != b("1"), &Start { place: &place, keys: &keys, db: &NoDb, back: back.clone(), free: None }, &run, &|_, _| {}).unwrap());
        (found, back, opened)
    };
    let minute = |build: &str| {
        ran_a_minute(&me.bundle, &cache, b(build));
        after_with(build != "1", Ran::Minute, &place, &keys, build);
    };
    let read = |v: &Vault| files.iter().map(|f| v.read(f).unwrap()).collect::<Vec<_>>();
    let was = read(&Vault::plain());
    let state = |o: &Option<Opened>| o.as_ref().map(|o| o.state.clone());

    // 1 -> 2, which dies in its first minute: nothing was moved, and 1 is
    // back with what it left.
    guard::swap(&r, &me.bundle, &cache, b("1"), How::Auto, None).unwrap();
    let (found, back, o) = start();
    assert!(matches!(found, Outcome::Updated { .. }));
    assert_eq!((back.as_deref(), state(&o)), (Some("1"), Some(State::Waiting)));
    assert_eq!(start().0, Outcome::RolledBack);
    assert_eq!(marker_of(&me.bundle), "old");
    let (found, back, o) = start();
    assert!(matches!(found, Outcome::WentBack { .. }) && back.is_none());
    assert_eq!(state(&o), Some(State::Off));
    assert_eq!(read(&Vault::plain()), was);
    assert!(!dir.join("at-rest.json").exists() && keys.0.lock().unwrap().is_empty());
    minute("1");

    // 1 -> 2 again, which gets through its minute: the start after that
    // one moves them, and not before.
    let two = ready_at(fake_app(&cache.join("staged-2-8"), "sigcord.app", ID, "0.1.1", "2", "two"), "2");
    guard::swap(&two, &me.bundle, &cache, b("1"), How::Auto, None).unwrap();
    assert_eq!(state(&start().2), Some(State::Waiting));
    minute("2");
    assert_eq!(read(&Vault::plain()), was, "not in the run that made the key");
    let (found, back, o) = start();
    assert_eq!((found, back, state(&o)), (Outcome::Normal, None, Some(State::Encrypted)));
    assert_eq!(read(&o.unwrap().vault), was);
    assert!(Vault::plain().read(&files[0]).is_err(), "build 1 couldn't");
    minute("2");

    // 2 -> 3: 2 can read them, so 3 needs no minute first, and if it dies
    // half way through moving one, 2 opens what it left.
    std::fs::write(&files[0], &was[0]).unwrap();
    let three = ready_at(fake_app(&cache.join("staged-3"), "sigcord.app", ID, "0.1.2", "3", "three"), "3");
    guard::swap(&three, &me.bundle, &cache, b("2"), How::Quit, None).unwrap();
    let (_, back, o) = start();
    assert_eq!((back.as_deref(), state(&o)), (Some("2"), Some(State::Encrypted)));
    assert!(Vault::plain().read(&files[0]).is_err(), "moved in its first minute");
    assert_eq!(start().0, Outcome::RolledBack);
    let (found, _, o) = start();
    assert!(matches!(found, Outcome::WentBack { .. }));
    assert_eq!((read(&o.as_ref().unwrap().vault), state(&o)), (was, Some(State::Encrypted)));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn with_no_backup_a_crashed_build_carries_on() {
    let (d, me, r, cache) = swap_setup("no-backup");
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Restart, None).unwrap();
    let new = running(&me.bundle);
    assert!(matches!(at_start(&new, &cache, 1), Outcome::Updated { .. }));
    std::fs::remove_dir_all(bundle::backup_of(&me.bundle)).unwrap();
    assert_eq!(at_start(&new, &cache, 2), Outcome::Again, "nothing to go back to");
    assert_eq!(marker_of(&me.bundle), "new");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn the_minute_never_takes_a_backup_just_made() {
    let (d, me, r, cache) = swap_setup("fresh-backup");
    // Build 1 swaps itself for 2 (say a few seconds after it started);
    // then its own minute comes.
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Restart, None).unwrap();
    ran_a_minute(&me.bundle, &cache, me.info.build);
    assert_eq!(marker_of(&bundle::backup_of(&me.bundle)), "old", "it's the new build's way back");
    assert!(guard::read(&cache).is_some());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn other_copies_records_are_dropped() {
    let (d, me, r, cache) = swap_setup("stale");
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Quit, None).unwrap();
    // A copy somewhere else.
    let other = fake_app(&d.join("Elsewhere"), "sigcord.app", ID, "0.1.1", "2", "elsewhere");
    assert_eq!(at_start(&running(&other), &cache, 1), Outcome::Normal);
    assert!(guard::read(&cache).is_none());
    // Installed some other way since (a newer build by hand).
    guard::swap(&ready_at(fake_app(&cache.join("staged-3"), "sigcord.app", ID, "0.1.2", "3", "three"), "3"), &me.bundle, &cache, b("2"), How::Quit, None).unwrap();
    let four = fake_app(&d.join("four"), "sigcord.app", ID, "0.1.3", "4", "four");
    assert_eq!(at_start(&Installed { bundle: me.bundle.clone(), info: bundle::read_info(&four).unwrap() }, &cache, 1), Outcome::Normal);
    assert!(guard::read(&cache).is_none());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_translocated_copy_doesnt_update_itself() {
    let p = Path::new("/private/var/folders/xy/T/AppTranslocation/0A1B2C/d/sigcord.app");
    assert!(bundle::translocated(p));
    assert!(!bundle::translocated(Path::new("/Applications/sigcord.app")));
    assert!(matches!(bundle::install(Path::new("/nonexistent/staged.app"), p), Err(bundle::InstallError::NotWritable(_))));
}

/// A stand-in for `open` that logs each call and acts out `script` (its
/// shell lines, with $N the call's number), for the relaunch's tests.
fn fake_open(dir: &Path, script: &str) -> (PathBuf, PathBuf) {
    let (exe, log) = (dir.join("fake-open"), dir.join("open.log"));
    std::fs::write(&exe, format!("#!/bin/sh\necho \"$*\" >> '{}'\nN=$(wc -l < '{}' | tr -d ' ')\n{script}\n", log.display(), log.display())).unwrap();
    // Its tests run on a Mac only (a shell script can't run on Windows).
    #[cfg(unix)]
    std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    (exe, log)
}

fn calls(log: &Path) -> usize {
    std::fs::read_to_string(log).map(|s| s.lines().count()).unwrap_or(0)
}

/// A process id that has already ended: the app that quit.
fn gone_pid() -> u32 {
    let mut c = Command::new("/usr/bin/true").spawn().unwrap();
    let pid = c.id();
    c.wait().unwrap();
    pid
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn if_macos_wont_open_the_new_build_the_old_one_opens() {
    let (d, me, r, cache) = swap_setup("refused");
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Auto, None).unwrap();
    // The first open fails; the second (of the old app) works.
    let (open, log) = fake_open(&d, r#"[ "$N" = 1 ] && exit 1; exit 0"#);
    let mut w = bundle::watch_after_exit(gone_pid(), &me.bundle, &cache, &[open.as_os_str()], 50).unwrap();
    assert!(w.wait().unwrap().success());
    assert_eq!(calls(&log), 2);
    assert_eq!(marker_of(&me.bundle), "old");
    assert_eq!(marker_of(&bundle::failed_of(&me.bundle)), "new");
    // The old build's start reads the record and says the new one didn't start.
    assert!(matches!(at_start(&running(&me.bundle), &cache, 1), Outcome::WentBack { .. }));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn a_new_build_that_dies_in_its_first_minute_is_opened_once_more() {
    let (d, me, r, cache) = swap_setup("dies");
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Auto, None).unwrap();
    // The first open "starts" an app that dies at once, leaving its pid;
    // the second stands for the start that puts the old one back, which
    // ends the record's watch.
    let pidf = cache.join(guard::PID);
    let swapf = cache.join(guard::SWAP);
    let script = format!("if [ \"$N\" = 1 ]; then sleep 0.3 & echo $! > '{}'; else rm -f '{}'; fi; exit 0", pidf.display(), swapf.display());
    let (open, log) = fake_open(&d, &script);
    let mut w = bundle::watch_after_exit(gone_pid(), &me.bundle, &cache, &[open.as_os_str()], 100).unwrap();
    assert!(w.wait().unwrap().success());
    assert_eq!(calls(&log), 2, "opened again after the crash");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
fn a_healthy_or_cleanly_quit_new_build_is_left_alone() {
    // Healthy: still running when its minute ends the record.
    let (d, me, r, cache) = swap_setup("healthy");
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Auto, None).unwrap();
    let pidf = cache.join(guard::PID);
    let (open, log) = fake_open(&d, &format!("sleep 30 & echo $! > '{}'; exit 0", pidf.display()));
    let mut w = bundle::watch_after_exit(gone_pid(), &me.bundle, &cache, &[open.as_os_str()], 100).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    // Under load the fake app may not have written its pid yet.
    crate::test_wait::until_blocking("the new build's pid file", || pidf.exists());
    let app_pid: i32 = std::fs::read_to_string(&pidf).unwrap().trim().parse().unwrap();
    std::fs::remove_file(cache.join(guard::SWAP)).unwrap();
    assert!(w.wait().unwrap().success());
    assert_eq!(calls(&log), 1);
    let _ = Command::new("/bin/kill").arg(app_pid.to_string()).status();
    std::fs::remove_dir_all(&d).unwrap();

    // Quit cleanly within its minute: the pid file goes before it does.
    let (d, me, r, cache) = swap_setup("clean-quit");
    guard::swap(&r, &me.bundle, &cache, me.info.build, How::Auto, None).unwrap();
    let pidf = cache.join(guard::PID);
    let (open, log) = fake_open(&d, &format!("sh -c 'echo $$ > \"$1\"; sleep 0.3; rm -f \"$1\"' quit '{}' & exit 0", pidf.display()));
    let mut w = bundle::watch_after_exit(gone_pid(), &me.bundle, &cache, &[open.as_os_str()], 20).unwrap();
    assert!(w.wait().unwrap().success());
    assert_eq!(calls(&log), 1, "not opened again");
    assert_eq!(marker_of(&me.bundle), "new");
    std::fs::remove_dir_all(&d).unwrap();
}

/// A notification profile keeps a new version to its banner, as Do Not
/// Disturb does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_notification_profile_keeps_it_to_the_banner() {
    use guild_core::notify_profiles::{How, Op};
    let net = guild_core::mock::MockNetwork::new();
    let mac = Client::start(std::sync::Arc::new(net.account("Mac")), guild_core::ClientOptions { data_dir: None, ..Default::default() }).await;
    assert!(!super::banner::in_the_banner_only(&mac));
    let id = mac.change_notify_profile(&Op::Look { id: None, name: "Work".into(), emoji: "".into(), color: None }).unwrap().unwrap();
    mac.change_notify_profile(&Op::On { id, how: How::Open }).unwrap();
    assert!(super::banner::in_the_banner_only(&mac));
}
