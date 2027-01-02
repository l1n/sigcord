//! Made-up accounts in temporary folders, with key stores of their own.

use super::pages::{self, Sealed};
use super::*;
use crate::ids::{Aci, GroupId, MessageRef};
use proptest::prelude::*;
use redb::{BackendError, Database, Durability, ReadableDatabase, ReadableTable, StorageBackend, TableDefinition};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

mod messages;
use messages::{Store, StoreOp, StoredMessage};

const SECRET: &str = "the owls meet at the lighthouse at nine";

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        let d = std::env::temp_dir().join(format!("sg-at-rest-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A key store in memory, that can be made to refuse.
#[derive(Default)]
struct Keys {
    kept: Mutex<HashMap<String, Vec<u8>>>,
    trouble: Mutex<Option<Trouble>>,
    /// Fails this many times, then works.
    hiccups: AtomicUsize,
    /// How it fails then: it finds no key.
    lost_for_a_moment: std::sync::atomic::AtomicBool,
}
impl Keys {
    fn say(&self, t: Option<Trouble>) {
        *self.trouble.lock().unwrap() = t;
    }
    fn ok(&self) -> Result<(), Trouble> {
        self.trouble.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}
impl KeyStore for Keys {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
        self.ok()?;
        if self.hiccups.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            return if self.lost_for_a_moment.load(Ordering::SeqCst) { Ok(None) } else { Err(Trouble::Failed("busy".into())) };
        }
        Ok(self.kept.lock().unwrap().get(name).cloned())
    }
    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
        self.ok()?;
        self.kept.lock().unwrap().insert(name.into(), secret.into());
        Ok(())
    }
    fn remove(&self, name: &str) -> Result<(), Trouble> {
        self.kept.lock().unwrap().remove(name);
        Ok(())
    }
}

/// Stands in for presage's SQLCipher (guild-presage tests the real one):
/// "encrypts" by turning every byte round.
struct Db;
impl SignalDb for Db {
    fn seal(&self, from: &Path, to: &Path, _: &str, said: &dyn Fn(u64)) -> anyhow::Result<()> {
        let b: Vec<u8> = std::fs::read(from)?.iter().map(|b| b ^ 0x5a).collect();
        std::fs::write(to, &b[..b.len() / 2])?;
        kill_point("half")?;
        said(b.len() as u64);
        Ok(std::fs::write(to, b)?)
    }
}

thread_local! {
    /// The step to die at, counted down.
    static KILL: Cell<Option<usize>> = const { Cell::new(None) };
    /// Fail at that step rather than die: a full disk, a file held open.
    static FAIL: Cell<bool> = const { Cell::new(false) };
    /// As on Android, whose apps may not give a file a second name.
    static NO_LINKS: Cell<bool> = const { Cell::new(false) };
    /// Not a byte left.
    static NO_ROOM: Cell<bool> = const { Cell::new(false) };
}
pub(super) fn room_left() -> io::Result<()> {
    if NO_ROOM.get() { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) }
}
pub(super) fn no_links() -> bool {
    NO_LINKS.get()
}
pub(super) fn kill_point(_: &str) -> io::Result<()> {
    match KILL.get() {
        Some(0) => {
            KILL.set(None);
            if FAIL.get() {
                return Err(io::ErrorKind::StorageFull.into());
            }
            std::panic::resume_unwind(Box::new("killed"))
        }
        Some(n) => KILL.set(Some(n - 1)),
        None => {}
    }
    Ok(())
}

fn msg(sent_at: u64, body: &str) -> StoredMessage {
    serde_json::from_value(serde_json::json!({ "author": "00000000-0000-4000-8000-000000000001", "sent_at": sent_at, "received_at": sent_at, "body": body })).unwrap()
}
const G: GroupId = GroupId([7; 32]);

/// A plain account, laid out as the phones' (core's folder inside
/// presage's) or the desktop's (one folder).
fn account(dir: &Path, phone: bool) -> Place {
    account_of(dir, phone, SECRET)
}
fn account_of(dir: &Path, phone: bool, text: &str) -> Place {
    let p = Place { db: dir.join("store.db"), data: if phone { dir.join("guild") } else { dir.into() } };
    std::fs::create_dir_all(p.data.join("outbox/5-0")).unwrap();
    std::fs::create_dir_all(p.data.join("gifs")).unwrap();
    let v = Vault::plain();
    std::fs::write(&p.db, [b"SQLite format 3\0", text.as_bytes()].concat()).unwrap();
    let s = Store::open(&p.data.join("messages.redb")).unwrap();
    s.write(&(0..300).map(|i| StoreOp::Message { group: G, msg: msg(i + 1, &format!("{text} {i}")) }).collect::<Vec<_>>(), true).unwrap();
    s.put_blob("a:1", text.as_bytes(), 1 << 20).unwrap();
    drop(s);
    v.write(p.data.join("guild-state.json.z"), text.as_bytes()).unwrap();
    v.write(p.data.join("stickers.json"), text.as_bytes()).unwrap();
    v.write(p.data.join("picker.json"), text.as_bytes()).unwrap();
    v.write(p.data.join("outbox/5-0/plan.part"), text.as_bytes()).unwrap();
    v.write(p.data.join("gifs/a.gif"), &text.repeat(5000).into_bytes()).unwrap();
    v.log_add(&p.db.with_file_name("send-log.jsonl"), &[text.into(), b"two".to_vec()], true).unwrap();
    p
}

/// What an account holds, read through `v`.
fn holds(p: &Place, v: &Vault) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let raw = std::fs::read(&p.db).unwrap();
    out.insert("db".into(), if raw.starts_with(b"SQLite") { raw } else { raw.iter().map(|b| b ^ 0x5a).collect() });
    for f in ["guild-state.json.z", "stickers.json", "picker.json", "outbox/5-0/plan.part", "gifs/a.gif"] {
        out.insert(f.into(), v.read(p.data.join(f)).unwrap());
    }
    out.insert("log".into(), v.log_read(&p.db.with_file_name("send-log.jsonl")).unwrap().join(&b'|'));
    let s = Store::open_in(&p.data.join("messages.redb"), v).unwrap();
    out.insert("messages".into(), serde_json::to_vec(&s.all(&G)).unwrap());
    out.insert("blob".into(), s.blob("a:1").unwrap());
    out
}

fn all_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.extend(all_files(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

/// The files whose bytes have `text`, whole or in base64.
fn with_text(dir: &Path, text: &str) -> Vec<PathBuf> {
    all_files(dir).into_iter().filter(|f| std::fs::read(f).unwrap().windows(text.len()).any(|w| w == text.as_bytes())).collect()
}

fn start<'a>(place: &'a Place, keys: &'a Keys) -> Start<'a> {
    Start { place, keys, db: &Db, back: None, free: None }
}

/// The user decided it, for every build people run. Turning it off stops
/// moving accounts and starts new ones plain: a release that does so on
/// purpose changes this too.
#[test]
fn on_in_every_build_people_run() {
    assert!(ENCRYPT_STORES, "what people keep on a device would go on being plain");
}

#[test]
fn off_nothing_is_made_or_moved() {
    let t = Tmp::new();
    let p = account(&t.0, true);
    let (before, keys) = (all_files(&t.0), Keys::default());
    let o = open_with(false, &start(&p, &keys), &|_, _| {}).unwrap();
    assert!(!o.vault.encrypts() && o.state == State::Off);
    assert!(!more_after_with(false, &p, "1"), "nothing to wait for");
    after_with(false, Ran::Minute, &p, &keys, "1");
    assert_eq!(all_files(&t.0), before);
    assert!(keys.kept.lock().unwrap().is_empty());
}

#[test]
fn a_plain_account_moves_over_once_its_build_has_proved_itself() {
    for phone in [true, false] {
        let t = Tmp::new();
        let p = account(&t.0, phone);
        let was = holds(&p, &Vault::plain());
        let keys = Keys::default();
        let s = start(&p, &keys);
        let go = |run| open_as(true, &s, run, &|_, _| {}).unwrap();
        // Its first start only waits; a minute later the key is made.
        assert_eq!(go("a").state, State::Waiting);
        assert!(more_after_with(true, &p, "7"));
        after_with(true, Ran::Minute, &p, &keys, "7");
        assert_eq!(keys.kept.lock().unwrap().len(), 1);
        let made = Cell::new((0, 0));
        // A start in the run that made the key would prove nothing.
        assert_eq!(open_with(true, &s, &|_, _| {}).unwrap().state, State::Waiting);
        // An update's first minute, whose old build can't open them.
        let risky = Start { back: Some("6".into()), ..start(&p, &keys) };
        assert_eq!(open_as(true, &risky, "b", &|_, _| {}).unwrap().state, State::Waiting);
        // Too little room.
        let tight = Start { free: Some(1000), ..start(&p, &keys) };
        assert!(matches!(open_as(true, &tight, "b", &|_, _| {}).unwrap().state, State::NoRoom(n) if n > 1000));
        assert_eq!(holds(&p, &Vault::plain()), was);

        let o = open_as(true, &s, "b", &|a, b| {
            assert!(a <= b && a >= made.get().0, "progress only goes up");
            made.set((a, b));
        })
        .unwrap();
        assert!(o.state == State::Encrypted && o.vault.encrypts());
        assert!(made.get().0 == made.get().1 && made.get().1 > 0);
        assert_eq!(holds(&p, &o.vault), was);
        // What's deleted while the plain copy is there stays deleted.
        std::fs::remove_file(p.data.join("outbox/5-0/plan.part")).unwrap();
        go("b2");
        assert!(!p.data.join("outbox/5-0/plan.part").exists());
        o.vault.write(p.data.join("outbox/5-0/plan.part"), SECRET.as_bytes()).unwrap();
        // The plain copy stays through one good run and goes at the next.
        assert!(with_text(&t.0, SECRET).iter().all(|f| f.starts_with(t.0.join("before-encryption"))));
        assert!(!with_text(&t.0, SECRET).is_empty());
        after_with(true, Ran::Minute, &p, &keys, "7");
        assert!(t.0.join("before-encryption").exists());
        let again = go("c");
        assert_eq!(holds(&p, &again.vault), was);
        after_with(true, Ran::Minute, &p, &keys, "7");
        assert_eq!(with_text(&t.0, SECRET), Vec::<PathBuf>::new());
        assert_eq!(with_text(&t.0, "owls meet"), Vec::<PathBuf>::new());
        assert!(!t.0.join("before-encryption").exists());
        assert!(!more_after_with(true, &p, "7") && more_after_with(true, &p, "8"));
        // One moved later (written by an older build) has its own two runs
        // to wait, whatever ran before.
        std::fs::remove_file(p.data.join("stickers.json")).unwrap();
        Vault::plain().write(p.data.join("stickers.json"), SECRET.as_bytes()).unwrap();
        assert_eq!(holds(&p, &go("c2").vault), was);
        assert!(more_after_with(true, &p, "7"));
        after_with(true, Ran::Minute, &p, &keys, "7");
        assert_eq!(with_text(&t.0, SECRET), [t.0.join("before-encryption").join(p.data.strip_prefix(&t.0).unwrap()).join("stickers.json")]);
        after_with(true, Ran::Minute, &p, &keys, "7");
        assert!(!t.0.join("before-encryption").exists());
        // Off again: it still opens.
        assert_eq!(holds(&p, &open_with(false, &s, &|_, _| {}).unwrap().vault), was);
        // The journal lost: the files name their key.
        std::fs::remove_file(t.0.join("at-rest.json")).unwrap();
        assert_eq!(holds(&p, &go("d").vault), was);
    }
}

/// Stopped at each step in turn, by a kill or by that step failing, and
/// started again: nothing is lost, and it ends up encrypted. The same with
/// a plain copy of every file left from an earlier move (that account's
/// files deleted since, and a new one made by an older build). A test
/// each, to run side by side: hundreds of moves in all.
macro_rules! stopped_at_any_step {
    ($($name:ident: $no_links:literal, $fail:literal, $stale:literal;)*) => {$(
        #[test]
        fn $name() {
            NO_LINKS.set($no_links);
            FAIL.set($fail);
            stop_at_each_step($stale);
        }
    )*};
}
stopped_at_any_step! {
    killed_at_any_step: false, false, false;
    killed_at_any_step_with_an_old_copy: false, false, true;
    killed_at_any_step_without_links: true, false, false;
    killed_at_any_step_without_links_with_an_old_copy: true, false, true;
    failed_at_any_step: false, true, false;
    failed_at_any_step_with_an_old_copy: false, true, true;
    failed_at_any_step_without_links: true, true, false;
    failed_at_any_step_without_links_with_an_old_copy: true, true, true;
}

/// A program we start holds a copy of every open file until it's running,
/// the lock's too: letting go of the lock doesn't wait for it.
#[test]
fn a_starting_program_keeps_no_lock() {
    let t = Tmp::new();
    let p = Place { db: t.0.join("store.db"), data: t.0.join("guild") };
    let held = super::moving::lock(&p).unwrap().unwrap();
    let theirs = held.0.try_clone().unwrap();
    assert!(super::moving::lock(&p).unwrap().is_none(), "one at a time");
    drop(held);
    assert!(super::moving::lock(&p).unwrap().is_some(), "let go");
    drop(theirs);
}

/// What differs, by name (not a megabyte of bytes).
fn differ(a: &BTreeMap<String, Vec<u8>>, b: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).cloned().collect()
}

fn copy_all(from: &Path, to: &Path) {
    for f in all_files(from) {
        let t = to.join(f.strip_prefix(from).unwrap());
        std::fs::create_dir_all(t.parent().unwrap()).unwrap();
        std::fs::copy(f, t).unwrap();
    }
}

fn stop_at_each_step(stale: bool) {
    // Made once, copied for each step.
    let (first, keys) = (Tmp::new(), Keys::default());
    let mut p = account_of(&first.0, true, if stale { "an earlier account's" } else { SECRET });
    after_with(true, Ran::Minute, &p, &keys, "1");
    if stale {
        assert_eq!(open_as(true, &start(&p, &keys), "a", &|_, _| {}).unwrap().state, State::Encrypted);
        std::fs::remove_dir_all(&p.data).unwrap();
        std::fs::remove_file(&p.db).unwrap();
        std::fs::remove_file(p.db.with_file_name("send-log.jsonl")).unwrap();
        assert_eq!(all_files(&first.0.join("before-encryption")).len(), 8);
        p = account(&first.0, true);
    }
    let was = holds(&p, &Vault::plain());
    let mut steps = 0;
    loop {
        let how = format!("stopped at step {steps}");
        let t = Tmp::new();
        copy_all(&first.0, &t.0);
        let p = Place { db: t.0.join("store.db"), data: t.0.join("guild") };
        KILL.set(Some(steps));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open_as(true, &start(&p, &keys), "b", &|_, _| {})));
        let stopped = KILL.replace(None).is_none();
        assert!(account_here(&p.db), "{how}: a phone would think nothing is linked");
        if let Ok(o) = r {
            assert_eq!(differ(&holds(&p, &o.unwrap().vault), &was), [""; 0], "{how}, the same start");
        }
        // The very next look, even by a build with this off.
        for on in [false, true] {
            let o = open_as(on, &start(&p, &keys), "c", &|_, _| {}).unwrap();
            assert_eq!(differ(&holds(&p, &o.vault), &was), [""; 0], "{how}, on: {on}");
        }
        assert!(!all_files(&t.0).iter().any(|f| f.to_string_lossy().contains(".sigcord-") || f.to_string_lossy().contains(".other-")), "{how}");
        if !stopped {
            break;
        }
        let o = open_as(true, &start(&p, &keys), "d", &|_, _| {}).unwrap();
        assert_eq!(o.state, State::Encrypted, "{how}");
        steps += 1;
    }
    // Eight files, each half sealed (the big one more than once), sealed,
    // and taken through the swap.
    assert!(steps >= 8 * 6, "{steps} steps");
}

/// How a release stops all this (the design note, If it goes wrong for
/// people): with the switch off again, an account not moved yet stays as it
/// is, key made or not; one that's moved, or stopped half way, opens, is
/// written to encrypted and loses its plain copy as before. On once more,
/// the rest are moved.
#[test]
fn switched_off_again_moves_no_one_and_leaves_the_moved() {
    // Nothing yet, a key made, and moves stopped early and late.
    for stop in [None, Some(None), Some(Some(2)), Some(Some(30)), Some(Some(1000))] {
        let t = Tmp::new();
        let (p, keys) = (account(&t.0, true), Keys::default());
        let was = holds(&p, &Vault::plain());
        if let Some(at) = stop {
            after_with(true, Ran::Minute, &p, &keys, "1");
            if at.is_some() {
                KILL.set(at);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open_as(true, &start(&p, &keys), "a", &|_, _| {}).unwrap()));
                KILL.set(None);
            }
        }
        let moved = stop.flatten().is_some_and(|n| n >= 30);
        for run in ["b", "c", "d"] {
            let o = open_as(false, &start(&p, &keys), run, &|_, _| {}).unwrap();
            assert_eq!((differ(&holds(&p, &o.vault), &was), o.vault.encrypts()), (vec![], moved), "{stop:?}");
            o.vault.write(p.data.join("stickers.json"), SECRET.as_bytes()).unwrap();
            assert_eq!(is_sealed(&p.data.join("stickers.json")), moved, "{stop:?}");
            after_with(false, Ran::Minute, &p, &keys, "2");
        }
        assert_eq!(any_sealed_now(&t.0), moved, "{stop:?}");
        assert_eq!(t.0.join("before-encryption").exists(), stop == Some(Some(30)), "{stop:?}: only a whole one lets its copy go");
        after_with(true, Ran::Minute, &p, &keys, "3");
        let o = open_as(true, &start(&p, &keys), "e", &|_, _| {}).unwrap();
        assert_eq!((differ(&holds(&p, &o.vault), &was), o.state), (vec![], State::Encrypted), "{stop:?}");
        assert!(with_text(&t.0, SECRET).iter().all(|f| f.starts_with(t.0.join("before-encryption"))), "{stop:?}");
    }
}

/// A file an older build made anew, in the moment its own was away, isn't
/// the one we checked: both are kept.
#[test]
fn a_file_made_in_the_middle_of_a_swap_is_set_aside() {
    let t = Tmp::new();
    let (p, keys) = (account(&t.0, true), Keys::default());
    after_with(true, Ran::Minute, &p, &keys, "1");
    open_as(true, &start(&p, &keys), "b", &|_, _| {}).unwrap();
    let f = p.data.join("stickers.json");
    std::fs::rename(&f, p.data.join("stickers.json.sigcord-checked")).unwrap();
    std::fs::write(&f, b"an older build's").unwrap();
    let o = open_as(false, &start(&p, &keys), "c", &|_, _| {}).unwrap();
    assert_eq!(o.vault.read(&f).unwrap(), SECRET.as_bytes());
    let aside = all_files(&t.0).into_iter().find(|f| f.to_string_lossy().contains("stickers.json.other-")).unwrap();
    assert_eq!(std::fs::read(aside).unwrap(), b"an older build's");
}

#[test]
fn a_full_disk_changes_nothing() {
    struct Full;
    impl SignalDb for Full {
        fn seal(&self, _: &Path, to: &Path, _: &str, _: &dyn Fn(u64)) -> anyhow::Result<()> {
            std::fs::write(to, b"half")?;
            Err(io::Error::from(io::ErrorKind::StorageFull).into())
        }
    }
    let t = Tmp::new();
    let p = account(&t.0, true);
    let (was, keys) = (holds(&p, &Vault::plain()), Keys::default());
    after_with(true, Ran::Minute, &p, &keys, "1");
    let o = open_as(true, &Start { db: &Full, ..start(&p, &keys) }, "b", &|_, _| {}).unwrap();
    assert!(matches!(o.state, State::Failed(_)) && !o.vault.encrypts());
    assert_eq!(holds(&p, &o.vault), was);
    assert!(!t.0.join("store.db.sigcord-sealing").exists());
}

/// With nothing left at all SQLite can't open what's there, and says only
/// "disk I/O error": said here instead, and open again once there's room.
#[test]
fn no_room_at_all_is_said_before_a_database_fails() {
    for plain in [true, false] {
        let t = Tmp::new();
        let p = account(&t.0, true);
        let keys = Keys::default();
        after_with(true, Ran::Minute, &p, &keys, "1");
        if !plain {
            open_as(true, &start(&p, &keys), "b", &|_, _| {}).unwrap();
        }
        let was = all_files(&t.0);
        NO_ROOM.set(true);
        let e = open_as(true, &start(&p, &keys), "c", &|_, _| {}).unwrap_err();
        assert_eq!(e, Stopped::new(Trouble::Full));
        assert_eq!(all_files(&t.0), was);
        assert!(is_full("error returned from database: (code: 4618) disk I/O error", Some(&t.0)));
        NO_ROOM.set(false);
        assert!(open_as(true, &start(&p, &keys), "c", &|_, _| {}).unwrap().vault.encrypts());
        assert!(!is_full("error returned from database: (code: 4618) disk I/O error", Some(&t.0)), "something else, then");
        assert_eq!(all_files(&t.0).iter().filter(|f| f.ends_with(".sigcord-room")).count(), 0);
    }
    let t = Tmp::new();
    NO_ROOM.set(true);
    let p = Place { db: t.0.join("signal/presage.db"), data: t.0.join("signal/guild") };
    assert_eq!(open_as(true, &start(&p, &Keys::default()), "a", &|_, _| {}).unwrap_err(), Stopped { fresh: true, ..Stopped::new(Trouble::Full) });
    NO_ROOM.set(false);
}

/// By its own words alone.
#[test]
fn what_says_the_storage_is_full() {
    let os = io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 });
    assert_eq!(os.kind(), io::ErrorKind::StorageFull);
    assert!(is_full(&os.to_string(), None));
    assert!(is_full("error returned from database: (code: 13) database or disk is full", None));
    for other in ["error returned from database: (code: 4618) disk I/O error", "(code: 14) unable to open database file", "No such file or directory (os error 2)", "(os error 280)"] {
        assert!(!is_full(other, None), "{other}");
    }
}

#[test]
fn without_the_key_nothing_opens_and_nothing_changes() {
    let t = Tmp::new();
    let p = account(&t.0, true);
    let keys = Keys::default();
    after_with(true, Ran::Minute, &p, &keys, "1");
    let was = holds(&p, &Vault::plain());
    open_as(true, &start(&p, &keys), "b", &|_, _| {}).unwrap();
    // All but our own note of how often it was so.
    let files = || all_files(&t.0).into_iter().filter(|f| !f.ends_with("at-rest.json")).map(|f| (f.clone(), std::fs::read(f).unwrap())).collect::<Vec<_>>();
    let bytes = files();
    for on in [true, false] {
        for t in [Trouble::NoKeyStore, Trouble::Locked, Trouble::Refused, Trouble::Failed("x".into())] {
            keys.say(Some(t.clone()));
            let e = open_as(on, &start(&p, &keys), "c", &|_, _| {}).unwrap_err();
            assert_eq!((e.trouble, e.fresh), (t, false));
        }
        keys.say(None);
        let kept = std::mem::take(&mut *keys.kept.lock().unwrap());
        assert_eq!(open_as(on, &start(&p, &keys), "c", &|_, _| {}).unwrap_err().trouble, Trouble::Missing);
        for wrong in [vec![9u8; 32], vec![1]] {
            *keys.kept.lock().unwrap() = kept.keys().map(|k| (k.clone(), wrong.clone())).collect();
            assert_eq!(open_as(on, &start(&p, &keys), "c", &|_, _| {}).unwrap_err().trouble, Trouble::WrongKey);
        }
        *keys.kept.lock().unwrap() = kept;
    }
    assert!(files() == bytes, "something was changed");
    // Nor does a build that has no key write over them.
    assert!(Vault::plain().write(p.data.join("guild-state.json.z"), b"empty").is_err());
    assert!(Vault::plain().read(p.data.join("guild-state.json.z")).is_err());
    assert!(Store::open(&p.data.join("messages.redb")).is_err());
    assert!(files() == bytes);

    // Its key gone for good: set aside whole, core's plain copies back,
    // presage's not (its sessions are old).
    let kept = std::mem::take(&mut *keys.kept.lock().unwrap());
    let aside = start_over(&p).unwrap();
    let o = open_as(true, &start(&p, &keys), "d", &|_, _| {}).unwrap();
    assert!(!o.vault.encrypts());
    assert_eq!(Store::open(&p.data.join("messages.redb")).unwrap().all(&G).len(), 300);
    assert!(!p.db.exists() && !p.db.with_file_name("send-log.jsonl").exists());
    // The key turned up: what was set aside opens with it.
    *keys.kept.lock().unwrap() = kept;
    let q = Place { db: aside.join("store.db"), data: aside.join("guild") };
    assert_eq!(holds(&q, &open_as(false, &start(&q, &keys), "e", &|_, _| {}).unwrap().vault), was);
}

#[test]
fn a_new_account_starts_encrypted_or_asks() {
    let t = Tmp::new();
    let p = Place { db: t.0.join("signal/presage.db"), data: t.0.join("signal/guild") };
    let keys = Keys::default();
    keys.say(Some(Trouble::NoKeyStore));
    let e = open_with(true, &start(&p, &keys), &|_, _| {}).unwrap_err();
    assert_eq!(e, Stopped { trouble: Trouble::NoKeyStore, fresh: true, stuck: false });
    // A full disk isn't the key store's doing, and is said as what it is.
    for full in [io::ErrorKind::StorageFull, io::ErrorKind::QuotaExceeded] {
        keys.say(Some(io::Error::from(full).into()));
        let e = open_with(true, &start(&p, &keys), &|_, _| {}).unwrap_err();
        assert_eq!(e, Stopped { trouble: Trouble::Full, fresh: true, stuck: false });
    }
    keys.say(None);
    let o = open_with(true, &start(&p, &keys), &|_, _| {}).unwrap();
    assert!(o.vault.encrypts() && o.vault.signal_db_key(&p.db).unwrap().unwrap().starts_with("x'"));
    // Started again before anything was written: the same key.
    let again = open_with(true, &start(&p, &keys), &|_, _| {}).unwrap();
    assert_eq!(again.vault.signal_db_key(&p.db).unwrap(), o.vault.signal_db_key(&p.db).unwrap());
    assert_eq!(keys.kept.lock().unwrap().len(), 1);
    // Lost before anything was: another is made.
    keys.kept.lock().unwrap().clear();
    let new = open_with(true, &start(&p, &keys), &|_, _| {}).unwrap();
    assert!(new.vault.signal_db_key(&p.db).unwrap() != o.vault.signal_db_key(&p.db).unwrap());
    assert_eq!(keys.kept.lock().unwrap().len(), 1);
}

/// Gone on plain for want of a keyring, it stays so while there's none,
/// and says it's by choice; with one it's moved over as any other.
#[test]
fn plain_by_choice_lasts_until_there_is_a_keyring() {
    let t = Tmp::new();
    let (p, keys) = (Place { db: t.0.join("store.db"), data: t.0.join("guild") }, Keys::default());
    keys.say(Some(Trouble::NoKeyStore));
    stay_plain(&p).unwrap();
    let go = |run| open_as(true, &start(&p, &keys), run, &|_, _| {}).unwrap();
    assert_eq!(go("a").state, State::Chosen);
    account(&t.0, true);
    let was = holds(&p, &Vault::plain());
    assert!(more_after_with(true, &p, "1"));
    after_with(true, Ran::Minute, &p, &keys, "1");
    assert_eq!(go("b").state, State::Chosen);
    keys.say(None);
    after_with(true, Ran::Minute, &p, &keys, "1");
    let o = go("c");
    assert_eq!((holds(&p, &o.vault), o.state), (was, State::Encrypted));
}

/// An account in plain files whose key store can't be used says so in
/// Privacy & Safety, not that it's about to be done.
#[test]
fn no_key_to_be_had_says_why() {
    let t = Tmp::new();
    let (p, keys) = (account(&t.0, true), Keys::default());
    let go = |run| open_as(true, &start(&p, &keys), run, &|_, _| {}).unwrap().state;
    assert_eq!(go("a"), State::Waiting);
    keys.say(Some(Trouble::NoKeyStore));
    after_with(true, Ran::Minute, &p, &keys, "1");
    assert_eq!(go("b"), State::Trouble(Trouble::NoKeyStore));
    // A reason only a newer build knows is none, and costs nothing else.
    let j = t.0.join("at-rest.json");
    std::fs::write(&j, std::fs::read_to_string(&j).unwrap().replace("no_key_store", "eaten_by_an_owl")).unwrap();
    assert_eq!(go("b"), State::Waiting);
    assert!(!more_after_with(false, &p, "1"), "the builds it knows are still there");
    keys.say(None);
    after_with(true, Ran::Minute, &p, &keys, "1");
    assert_eq!(go("c"), State::Encrypted);
}

/// A key store that fails now and then is asked again; one that says no,
/// or has none, isn't pestered.
#[test]
fn a_key_store_with_the_hiccups() {
    let t = Tmp::new();
    let (p, keys) = (account(&t.0, true), Keys::default());
    after_with(true, Ran::Minute, &p, &keys, "1");
    keys.hiccups.store(2, Ordering::SeqCst);
    assert_eq!(open_as(true, &start(&p, &keys), "b", &|_, _| {}).unwrap().state, State::Encrypted);
    keys.hiccups.store(3, Ordering::SeqCst);
    assert!(matches!(open_as(true, &start(&p, &keys), "c", &|_, _| {}).unwrap_err().trouble, Trouble::Failed(_)));
    assert_eq!(open_as(true, &start(&p, &keys), "d", &|_, _| {}).unwrap().state, State::Encrypted);
    keys.lost_for_a_moment.store(true, Ordering::SeqCst);
    keys.hiccups.store(2, Ordering::SeqCst);
    assert_eq!(open_as(true, &start(&p, &keys), "e", &|_, _| {}).unwrap().state, State::Encrypted);
    keys.hiccups.store(3, Ordering::SeqCst);
    assert_eq!(open_as(true, &start(&p, &keys), "f", &|_, _| {}).unwrap_err().trouble, Trouble::Missing);
}

/// A key that can't be had time after time, for whatever reason the system
/// gives: linking again is offered then, and not before; one good start and
/// it's forgotten.
#[test]
fn stuck_only_after_a_few_tries() {
    let t = Tmp::new();
    let (p, keys) = (account(&t.0, true), Keys::default());
    after_with(true, Ran::Minute, &p, &keys, "1");
    let go = || open_as(true, &start(&p, &keys), "b", &|_, _| {}).map(|o| o.state).map_err(|e| e.stuck);
    assert_eq!(go(), Ok(State::Encrypted));
    for _ in 0..2 {
        keys.say(Some(Trouble::Refused));
        assert_eq!([go(), go(), go(), go()], [Err(false), Err(false), Err(true), Err(true)]);
        keys.say(None);
        assert_eq!(go(), Ok(State::Encrypted));
    }
}

/// A move that ends the app each time, or fails each time, doesn't keep the
/// account from opening: after three it opens as it is, and tries once a day.
#[test]
fn a_move_that_never_finishes_lets_the_account_open() {
    for fail in [false, true] {
        let t = Tmp::new();
        let (p, keys) = (account(&t.0, true), Keys::default());
        after_with(true, Ran::Minute, &p, &keys, "1");
        let was = holds(&p, &Vault::plain());
        FAIL.set(fail);
        let go = |run| {
            KILL.set(Some(3));
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open_as(true, &start(&p, &keys), run, &|_, _| {}).unwrap()));
            (KILL.replace(None).is_none(), r.ok().map(|o| o.state))
        };
        for i in 0..3 {
            let (tried, state) = go("b");
            assert!(tried && state.is_some() == fail, "{i}: {state:?}");
        }
        let (tried, state) = go("c");
        assert!(!tried && matches!(state, Some(State::Failed(_))), "{state:?}");
        assert_eq!(holds(&p, &Vault::plain()), was);
        // A day later, and with a clock that went back meanwhile.
        let j = t.0.join("at-rest.json");
        for at in [crate::now_ms() - 25 * 3600 * 1000, crate::now_ms() + 3600 * 1000] {
            let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&j).unwrap()).unwrap();
            v["tried_at"] = at.into();
            std::fs::write(&j, v.to_string()).unwrap();
            assert!(go("d").0);
        }
        // Once it finishes, the next has its three again.
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&j).unwrap()).unwrap();
        v["tried_at"] = 0.into();
        std::fs::write(&j, v.to_string()).unwrap();
        let o = open_as(true, &start(&p, &keys), "e", &|_, _| {}).unwrap();
        assert_eq!((holds(&p, &o.vault), o.state), (was, State::Encrypted));
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&j).unwrap()).unwrap();
        assert_eq!(v["tries"], 0);
    }
}

/// What another account left here, set aside when this one was linked, is
/// moved too, and set aside whole if the key is lost.
#[test]
fn an_account_set_aside_is_encrypted_too() {
    for phone in [true, false] {
        let t = Tmp::new();
        let (p, keys) = (account(&t.0, phone), Keys::default());
        let other = Tmp::new();
        let q = account_of(&other.0, true, "another account's words");
        super::aside::set_aside(&q.data);
        let aside = std::fs::read_dir(&q.data).unwrap().flatten().next().unwrap().path();
        let here = p.data.join(aside.file_name().unwrap());
        copy_all(&aside, &here);
        assert!(with_text(&here, "another account's words").len() >= 5, "messages, state, a file and a GIF");
        after_with(true, Ran::Minute, &p, &keys, "1");
        let o = open_as(true, &start(&p, &keys), "b", &|_, _| {}).unwrap();
        after_with(true, Ran::Day, &p, &keys, "1");
        for text in [SECRET, "another account's words"] {
            assert_eq!(with_text(&t.0, text), Vec::<PathBuf>::new());
        }
        let theirs = Store::open_in(&here.join("messages.redb"), &o.vault).unwrap();
        assert_eq!(theirs.all(&G).len(), 300);
        drop(theirs);
        assert_eq!(open_as(false, &start(&p, &keys), "c", &|_, _| {}).unwrap().state, State::Encrypted);
        // A restore that was ready, and never finished.
        let half = p.data.join(format!("{}1", super::aside::RESTORING));
        std::fs::create_dir_all(&half).unwrap();
        o.vault.write(half.join("messages.redb"), b"a backup's").unwrap();
        keys.kept.lock().unwrap().clear();
        start_over(&p).unwrap();
        assert!(!half.exists(), "it'd go into the account linked next");
        assert!(!all_files(&here).iter().any(is_sealed) && kind(&here.join("messages.redb")).unwrap() == Kind::Absent);
        assert!(open_as(true, &start(&p, &keys), "d", &|_, _| {}).unwrap().vault.encrypts(), "nothing left that needs the old key");
    }
}

#[test]
fn a_key_store_that_forgets_is_never_relied_on() {
    let t = Tmp::new();
    let p = account(&t.0, false);
    let keys = Keys::default();
    after_with(true, Ran::Minute, &p, &keys, "1");
    keys.kept.lock().unwrap().clear();
    assert_eq!(open_as(true, &start(&p, &keys), "b", &|_, _| {}).unwrap().state, State::Trouble(Trouble::Missing));
    assert!(!any_sealed_now(&t.0));
    after_with(true, Ran::Minute, &p, &keys, "1");
    assert_eq!(open_as(true, &start(&p, &keys), "c", &|_, _| {}).unwrap().state, State::Encrypted);
}

fn any_sealed_now(dir: &Path) -> bool {
    all_files(dir).iter().any(is_sealed)
}

/// Two starts at once: one moves the account, the other is told to wait,
/// and the account is whole.
#[test]
fn two_starts_at_once() {
    struct Slow<'a>(&'a AtomicUsize, &'a AtomicUsize);
    impl SignalDb for Slow<'_> {
        fn seal(&self, a: &Path, b: &Path, k: &str, s: &dyn Fn(u64)) -> anyhow::Result<()> {
            assert_eq!(self.0.fetch_add(1, Ordering::SeqCst), 0, "two moving at once");
            // Until the other has been refused: no timing in it.
            while self.1.load(Ordering::SeqCst) == 0 {
                std::thread::yield_now();
            }
            Db.seal(a, b, k, s)?;
            self.0.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        }
    }
    let t = Tmp::new();
    let p = account(&t.0, true);
    let (was, keys) = (holds(&p, &Vault::plain()), Keys::default());
    after_with(true, Ran::Minute, &p, &keys, "1");
    let (moving, refused) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let slow = Slow(&moving, &refused);
    std::thread::scope(|s| {
        let one = s.spawn(|| open_as(true, &Start { db: &slow, ..start(&p, &keys) }, "b", &|_, _| {}).unwrap().state);
        while moving.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        assert_eq!(open_as(true, &start(&p, &keys), "c", &|_, _| {}).unwrap_err().trouble, Trouble::Busy);
        refused.store(1, Ordering::SeqCst);
        assert_eq!(one.join().unwrap(), State::Encrypted);
    });
    assert_eq!(holds(&p, &open_as(true, &start(&p, &keys), "d", &|_, _| {}).unwrap().vault), was);
}

// ---------------------------------------------------------------- formats

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..Default::default() })]

    #[test]
    fn files_come_back_and_changed_ones_dont(len in prop_oneof![0usize..200, 65_000usize..66_100, 131_000usize..131_200], cut in any::<prop::sample::Index>(), flip in any::<prop::sample::Index>()) {
        let t = Tmp::new();
        let (v, f) = (Vault::made_up(), t.0.join("f"));
        let data: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
        v.write(&f, &data).unwrap();
        prop_assert_eq!(v.read(&f).unwrap(), data.clone());
        prop_assert_eq!(super::read(&f).unwrap(), data);
        prop_assert_eq!(file_len(&f).unwrap(), len as u64);
        prop_assert!(Vault::made_up().read(&f).is_err(), "another account's key");
        let whole = std::fs::read(&f).unwrap();
        std::fs::write(&f, &whole[..cut.index(whole.len() - 56) + 56]).unwrap();
        prop_assert!(v.read(&f).is_err(), "cut short");
        let mut bent = whole.clone();
        bent[flip.index(whole.len() - 24) + 24] ^= 1;
        std::fs::write(&f, &bent).unwrap();
        prop_assert!(v.read(&f).is_err(), "changed");
    }

    #[test]
    fn logs_keep_every_whole_record(recs in prop::collection::vec(prop::collection::vec(1u8..9, 1..80), 1..12), cut in any::<prop::sample::Index>()) {
        let t = Tmp::new();
        let (v, f) = (Vault::made_up(), t.0.join("l"));
        // Begun plain, as before a move, then added to with a key.
        Vault::plain().log_add(&f, &recs[..1], true).unwrap();
        for r in &recs[1..] {
            v.log_add(&f, std::slice::from_ref(r), false).unwrap();
        }
        prop_assert_eq!(&v.log_read(&f).unwrap(), &recs);
        if recs.len() > 1 {
            let b = std::fs::read(&f).unwrap();
            std::fs::write(&f, &b[..56 + cut.index(b.len() - 56)]).unwrap();
            let got = v.log_read(&f).unwrap();
            prop_assert!(got.len() < recs.len() && got[..] == recs[..got.len()]);
        }
    }

    /// What a store holds after a move is what the plain one did, row for
    /// row, whatever was done to it before.
    #[test]
    fn a_moved_store_holds_exactly_what_the_plain_one_did(ops in prop::collection::vec((0u8..3, 0u64..40, ".{0,60}"), 1..80)) {
        let t = Tmp::new();
        let (a, b, v) = (t.0.join("a"), t.0.join("b"), Vault::made_up());
        let s = Store::open(&a).unwrap();
        for (what, at, text) in &ops {
            let m = msg(at + 1, text);
            let op = match what { 0 | 1 => StoreOp::Message { group: G, msg: m }, _ => StoreOp::Remove { target: MessageRef { group: G, author: m.author.clone(), sent_at: at + 1 } } };
            s.write(&[op], *what == 1).unwrap();
        }
        drop(s);
        pages::copy_in(std::fs::File::open(&a).unwrap(), std::fs::metadata(&a).unwrap().len(), &b, v.key().unwrap(), &|_| {}).unwrap();
        prop_assert_eq!(std::fs::read(&a).unwrap(), { let mut o = vec![]; io::Read::read_to_end(&mut pages::PlainBytes::open(&b, v.key().unwrap()).unwrap(), &mut o).unwrap(); o });
        let (x, y) = (Store::open(&a).unwrap(), Store::open_in(&b, &v).unwrap());
        prop_assert_eq!(serde_json::to_string(&x.all(&G)).unwrap(), serde_json::to_string(&y.all(&G)).unwrap());
        for at in 1..41 {
            let r = MessageRef { group: G, author: Aci("00000000-0000-4000-8000-000000000001".into()), sent_at: at };
            prop_assert_eq!(x.erased(&r), y.erased(&r));
        }
    }
}

// ------------------------------------------------------------ power cuts

/// A disk that forgets: at a cut, each 512-byte sector written since the
/// last sync is there or not, as `keep` says.
#[derive(Debug, Clone, Default)]
struct Disk(Arc<Mutex<(Vec<u8>, Vec<u8>)>>);

impl Disk {
    fn cut(&self, mut keep: impl FnMut() -> bool) -> Disk {
        let g = self.0.lock().unwrap();
        let (now, synced) = &*g;
        // The length changes whole; the sectors by themselves.
        let mut left = synced.clone();
        if left.len() != now.len() && keep() {
            left.resize(now.len(), 0);
        }
        for i in (0..left.len()).step_by(512) {
            let to = (i + 512).min(left.len());
            if to <= now.len() && left[i..to] != now[i..to] && keep() {
                left[i..to].copy_from_slice(&now[i..to]);
            }
        }
        Disk(Arc::new(Mutex::new((left.clone(), left))))
    }
}

impl StorageBackend for Disk {
    fn len(&self) -> Result<u64, BackendError> {
        Ok(self.0.lock().unwrap().0.len() as u64)
    }
    fn read(&self, at: u64, out: &mut [u8]) -> Result<(), BackendError> {
        let g = self.0.lock().unwrap();
        out.copy_from_slice(g.0.get(at as usize..at as usize + out.len()).ok_or(io::Error::from(io::ErrorKind::UnexpectedEof))?);
        Ok(())
    }
    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        self.0.lock().unwrap().0.resize(len as usize, 0);
        Ok(())
    }
    fn sync_data(&self) -> Result<(), BackendError> {
        let mut g = self.0.lock().unwrap();
        g.1 = g.0.clone();
        Ok(())
    }
    fn write(&self, at: u64, data: &[u8]) -> Result<(), BackendError> {
        self.0.lock().unwrap().0[at as usize..at as usize + data.len()].copy_from_slice(data);
        Ok(())
    }
}

const ROWS: TableDefinition<u64, &[u8]> = TableDefinition::new("rows");

fn rows(db: &Database) -> BTreeMap<u64, Vec<u8>> {
    let r = db.begin_read().unwrap();
    match r.open_table(ROWS) {
        Ok(t) => t.iter().unwrap().map(|e| e.unwrap()).map(|(k, v)| (k.value(), v.value().to_vec())).collect(),
        Err(redb::TableError::TableDoesNotExist(_)) => BTreeMap::new(),
        Err(e) => panic!("{e}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 40, ..Default::default() })]

    /// The power goes at any moment, over and over: the store opens again,
    /// and holds what it held at some commit, no older than the last one
    /// that waited for the disk.
    #[test]
    fn a_power_cut_loses_no_durable_commit(rounds in prop::collection::vec((prop::collection::vec((0u64..60, 0usize..9000, any::<bool>()), 0..12), any::<u64>(), 0usize..3), 1..5)) {
        let key = Key::random().unwrap();
        let mut disk = Disk::default();
        Sealed::create(disk.clone(), &key).unwrap();
        let mut now: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        for (commits, mut seed, open_tx) in rounds {
            let db = pages::database(Sealed::open(disk.clone(), &key).unwrap(), None).unwrap();
            prop_assert_eq!(&rows(&db), &now);
            let mut could = vec![now.clone()];
            for (k, len, durable) in commits {
                let mut w = db.begin_write().unwrap();
                w.set_durability(if durable { Durability::Immediate } else { Durability::None }).unwrap();
                let v = vec![(k + len as u64) as u8; len];
                w.open_table(ROWS).unwrap().insert(k, &v[..]).unwrap();
                w.commit().unwrap();
                now.insert(k, v);
                if durable { could.clear(); }
                could.push(now.clone());
            }
            // Perhaps in the middle of a write that never commits.
            let _w = (open_tx > 0).then(|| { let w = db.begin_write().unwrap(); w.open_table(ROWS).unwrap().insert(99, &[1u8; 5000][..]).unwrap(); w });
            let mut coin = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); seed >> 63 == 1 };
            disk = disk.cut(&mut coin);
            let after = pages::database(Sealed::open(disk.clone(), &key).unwrap(), None).unwrap();
            now = rows(&after);
            prop_assert!(could.contains(&now), "not what any commit left");
        }
    }
}

/// The same with the cut inside a commit: at every write and sync of it.
#[test]
fn a_power_cut_inside_a_commit() {
    #[derive(Debug)]
    struct Cutting(Disk, Arc<Mutex<(Vec<Disk>, u64)>>);
    impl Cutting {
        fn snap(&self) {
            let mut g = self.1.lock().unwrap();
            for _ in 0..3 {
                let mut seed = g.1;
                let d = self.0.cut(|| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); seed >> 63 == 1 });
                g.1 = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
                g.0.push(d);
            }
        }
    }
    impl StorageBackend for Cutting {
        fn len(&self) -> Result<u64, BackendError> { self.0.len() }
        fn read(&self, at: u64, out: &mut [u8]) -> Result<(), BackendError> { self.0.read(at, out) }
        fn set_len(&self, len: u64) -> Result<(), BackendError> { self.0.set_len(len)?; self.snap(); Ok(()) }
        fn sync_data(&self) -> Result<(), BackendError> { self.snap(); self.0.sync_data() }
        fn write(&self, at: u64, d: &[u8]) -> Result<(), BackendError> { self.0.write(at, d)?; self.snap(); Ok(()) }
    }
    let key = Key::random().unwrap();
    let (disk, cuts) = (Disk::default(), Arc::new(Mutex::new((vec![], 1u64))));
    Sealed::create(disk.clone(), &key).unwrap();
    // From the making of it on.
    let db = pages::database(Sealed::open(Cutting(disk.clone(), cuts.clone()), &key).unwrap(), None).unwrap();
    let mut before = BTreeMap::new();
    for i in 0..12u64 {
        let v = vec![i as u8; 3000 * (i as usize % 4 + 1)];
        let w = db.begin_write().unwrap();
        w.open_table(ROWS).unwrap().insert(i % 5, &v[..]).unwrap();
        w.commit().unwrap();
        let mut now = before.clone();
        now.insert(i % 5, v);
        for d in std::mem::take(&mut cuts.lock().unwrap().0) {
            let got = rows(&pages::database(Sealed::open(d, &key).unwrap(), None).unwrap_or_else(|e| panic!("commit {i}: {e}")));
            assert!(got == before || got == now, "commit {i}");
        }
        before = now;
    }
}

#[test]
fn a_damaged_block_is_an_error_not_made_up() {
    let key = Key::random().unwrap();
    let disk = Disk::default();
    Sealed::create(disk.clone(), &key).unwrap();
    let db = pages::database(Sealed::open(disk.clone(), &key).unwrap(), None).unwrap();
    let w = db.begin_write().unwrap();
    for i in 0..200 {
        w.open_table(ROWS).unwrap().insert(i, &[i as u8; 3000][..]).unwrap();
    }
    w.commit().unwrap();
    drop(db);
    assert!(Sealed::open(disk.clone(), &Key::new(key.id, &[1; 32]).unwrap()).is_err(), "the wrong key");
    // One bent: zeros while redb opens (its checksums refuse them), an
    // error after.
    disk.0.lock().unwrap().0[20480 + 4124 * 3 + 2000] ^= 1;
    let b = Sealed::open(disk.clone(), &key).unwrap();
    let mut out = [1u8; 4096];
    b.read(4 * 4096, &mut out).unwrap();
    assert_eq!(out, [0; 4096]);
    b.now_open();
    assert!(b.read(4 * 4096, &mut out).is_err());
    b.read(5 * 4096, &mut out).unwrap();
}
