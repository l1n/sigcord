//! SQLCipher in presage's store, as each platform builds it: Apple's
//! CommonCrypto on macOS and iOS, the system's OpenSSL on Linux, our own
//! OpenSSL on Android and Windows (Cargo.toml). A store with a key is
//! encrypted on disk, opens again with that key, and only with it.
//! `./dev windows test --presage` runs these under Wine.
//!
//! An account from before encryption has a store without a key, a plain
//! SQLite file; one test says so. The rest move one over with core's own
//! steps.

use presage::libsignal_service::groups_v2::{AccessControl, AccessRequired, Group, Member, Role};
use presage::libsignal_service::prelude::{ProfileKey, Uuid};
use presage::libsignal_service::protocol::Aci;
use presage::store::{ContentsStore, Store};
use presage_store_sqlite::{OnNewIdentity, SqliteStore, SqliteStoreError};
use std::path::{Path, PathBuf};

/// A plain SQLite file's first 16 bytes. SQLCipher's are the key's salt.
const PLAIN: &[u8] = b"SQLite format 3\0";
/// Kept as it is in a plain file.
const TITLE: &str = "Night owls of the lighthouse";
const KEY: &str = "the owl's right key";
const MASTER: [u8; 32] = [3; 32];

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("guild-encrypted-store-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn open(dir: &Path, key: Option<&str>) -> Result<SqliteStore, SqliteStoreError> {
    SqliteStore::open_with_passphrase(&format!("sqlite://{}", dir.join("store.db").display()), key, OnNewIdentity::Trust).await
}

fn group() -> Group {
    Group {
        title: TITLE.into(),
        avatar: String::new(),
        disappearing_messages_timer: None,
        access_control: Some(AccessControl {
            attributes: AccessRequired::Member,
            members: AccessRequired::Member,
            add_from_invite_link: AccessRequired::Unsatisfiable,
            member_label: AccessRequired::Member,
        }),
        version: 1,
        members: vec![Member {
            aci: Aci::from(Uuid::from_bytes([1; 16])),
            role: Role::Default,
            profile_key: ProfileKey::create([2; 32]),
            joined_at_version: 0,
            label: None,
            label_emoji: None,
        }],
        members_pending_profile_key: vec![],
        members_pending_admin_approval: vec![],
        invite_link_password: vec![],
        description_text: None,
        announcements_only: false,
        members_banned: vec![],
        terminated: false,
    }
}

/// Every file the store left in `dir`: the database, and its journal if
/// one stays.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    std::fs::read_dir(dir).unwrap().map(|f| f.unwrap()).map(|f| (f.file_name().to_string_lossy().into_owned(), std::fs::read(f.path()).unwrap())).collect()
}

fn has(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

/// Write with a key, close, and open it again: with the right key, a wrong
/// one, and none.
#[tokio::test]
async fn a_key_encrypts_the_store_and_only_it_opens_it() {
    let dir = dir("key");
    let s = open(&dir, Some(KEY)).await.unwrap();
    s.save_group(MASTER, group()).await.unwrap();
    // While it's open, too: the journal holds what was just written.
    let live = files(&dir);
    assert!(live.iter().any(|(name, _)| name.ends_with("-wal")), "{:?}", live.iter().map(|f| &f.0).collect::<Vec<_>>());
    s.close().await.unwrap();
    for (name, bytes) in live.into_iter().chain(files(&dir)) {
        assert!(!bytes.starts_with(PLAIN), "{name} is plain SQLite");
        assert!(!has(&bytes, TITLE) && !has(&bytes, "CREATE TABLE"), "{name} can be read without the key");
    }
    let db = std::fs::read(dir.join("store.db")).unwrap();
    assert!(db.len() > 4096, "{} bytes", db.len());

    let again = open(&dir, Some(KEY)).await.unwrap();
    assert_eq!(again.group(MASTER).await.unwrap().unwrap().title, TITLE);
    again.close().await.unwrap();

    for (key, why) in [(Some("some other key"), "not a database"), (None, "not a database"), (Some(""), "requires a key")] {
        let refused = open(&dir, key).await.err().unwrap_or_else(|| panic!("opened with {key:?}"));
        assert!(refused.to_string().contains(why), "{key:?}: {refused}");
    }
    // Trying didn't harm it.
    assert_eq!(std::fs::read(dir.join("store.db")).unwrap(), db);
    let still = open(&dir, Some(KEY)).await.unwrap();
    assert_eq!(still.group(MASTER).await.unwrap().unwrap().title, TITLE);
    still.close().await.unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// No key: the file is plain SQLite. (It also shows that the checks above
/// can fail.)
#[tokio::test]
async fn without_a_key_the_store_is_plain() {
    let dir = dir("plain");
    let s = open(&dir, None).await.unwrap();
    s.save_group(MASTER, group()).await.unwrap();
    s.close().await.unwrap();
    let db = std::fs::read(dir.join("store.db")).unwrap();
    assert!(db.starts_with(PLAIN) && has(&db, TITLE));
    std::fs::remove_dir_all(&dir).unwrap();
}

// ----------------------------------------------- at exit

/// Nothing is freed under a store that's still open when the process ends:
/// SQLCipher's cleanup at exit freed the heap its keys are on, and a
/// connection closing on sqlx's thread then crashed
/// (third_party/libsqlite3-sys/SIGCORD-PATCH.md).
///
/// It runs itself again as a process that exits with the store open. What
/// uses the store there is an exit handler set before SQLCipher could set
/// its own, and so run after it: no race to win.
#[test]
fn exiting_with_the_store_open_is_safe() {
    const AS: &str = "GUILD_EXIT_WITH_STORE";
    static OPEN: std::sync::OnceLock<(tokio::runtime::Runtime, SqliteStore, PathBuf)> = std::sync::OnceLock::new();
    extern "C" {
        fn atexit(f: extern "C" fn()) -> i32;
    }
    extern "C" fn late() {
        // On a thread of its own: this one's thread-locals may be gone.
        let used = std::thread::spawn(|| {
            let (rt, s, dir) = OPEN.get().unwrap();
            rt.block_on(async {
                assert_eq!(s.group(MASTER).await.unwrap().unwrap().title, TITLE);
                s.save_group([4; 32], group()).await.unwrap();
                s.close().await.unwrap();
            });
            std::fs::write(dir.join("used"), "").unwrap();
        });
        let _ = used.join();
    }
    if let Some((how, dir)) = std::env::var(AS).ok().as_deref().and_then(|v| v.split_once(':')) {
        let dir = PathBuf::from(dir);
        // SAFETY: a plain function that unwinds nowhere: the join takes it.
        assert_eq!(unsafe { atexit(late) }, 0);
        let rt = db();
        let s = rt.block_on(async {
            let s = open(&dir, (how == "key").then_some(KEY)).await.unwrap();
            s.save_group(MASTER, group()).await.unwrap();
            s
        });
        let _ = OPEN.set((rt, s, dir));
        std::process::exit(0);
    }
    for how in ["key", "plain"] {
        let dir = dir(&format!("exit-{how}"));
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "exiting_with_the_store_open_is_safe", "--nocapture"])
            .env(AS, format!("{how}:{}", dir.display()))
            .output()
            .unwrap();
        assert!(out.status.success(), "{how}: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
        assert!(dir.join("used").exists(), "{how}: {}", String::from_utf8_lossy(&out.stderr));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

// ----------------------------------------------- moving an account over

use guild_core::at_rest::{after_with, open_with, KeyStore, Place, Ran, SignalDb, Start, State, Trouble};
use guild_presage::at_rest::Sqlite;
use proptest::prelude::*;
use sqlx::{AssertSqlSafe, Connection};
use std::collections::HashMap;
use std::sync::Mutex;

/// A key store in memory.
#[derive(Default)]
struct Keys(Mutex<HashMap<String, Vec<u8>>>);
impl KeyStore for Keys {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
        self.0.lock().unwrap().insert(name.into(), secret.into());
        Ok(())
    }
    fn remove(&self, name: &str) -> Result<(), Trouble> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

const RAW: &str = "x'00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff'";

fn db() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap()
}

/// SQL run on the store as it is, plain or (with a key) not.
async fn sql(file: &Path, key: Option<&str>, what: &str) {
    let mut o = sqlx::sqlite::SqliteConnectOptions::new().filename(file).create_if_missing(true);
    if let Some(k) = key {
        o = o.pragma("key", format!("\"{k}\""));
    }
    let mut c = sqlx::SqliteConnection::connect_with(&o).await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(what.to_string())).execute(&mut c).await.unwrap();
    c.close().await.unwrap();
}

/// A whole account in plain files moves over, through the steps the app
/// takes; the same rows open with the vault's key, and what they said is
/// nowhere in the folder, journals and logs included.
#[test]
fn an_account_moves_over_and_nothing_plain_is_left() {
    let dir = dir("moves");
    let p = Place { db: dir.join("store.db"), data: dir.join("guild") };
    let rt = db();
    rt.block_on(async {
        // As a kill leaves it, or an app that just ends, as the desktop's
        // does: rows still in the write-ahead log, and its index beside it.
        let live = dir.join("live");
        std::fs::create_dir(&live).unwrap();
        let s = open(&live, None).await.unwrap();
        s.save_group(MASTER, group()).await.unwrap();
        for f in ["store.db", "store.db-wal", "store.db-shm"] {
            std::fs::copy(live.join(f), dir.join(f)).unwrap();
        }
        s.close().await.unwrap();
        std::fs::remove_dir_all(&live).unwrap();
    });
    std::fs::write(dir.join("send-log.jsonl"), format!("{{\"at\":1,\"note\":\"{TITLE}\"}}\n")).unwrap();
    let keys = Keys::default();
    let start = || Start { place: &p, keys: &keys, db: &Sqlite, back: None, free: None };
    assert_eq!(open_with(false, &start(), &|_, _| {}).unwrap().state, State::Off);
    after_with(true, Ran::Minute, &p, &keys, "1");
    // The key was made in this run; as a later one would find it.
    let journal = std::fs::read_to_string(dir.join("at-rest.json")).unwrap();
    let mut j: serde_json::Value = serde_json::from_str(&journal).unwrap();
    j["made_in"] = "an earlier run".into();
    std::fs::write(dir.join("at-rest.json"), j.to_string()).unwrap();
    let o = open_with(true, &start(), &|_, _| {}).unwrap();
    assert_eq!(o.state, State::Encrypted);
    let key = o.vault.signal_db_key(&p.db).unwrap().unwrap();
    rt.block_on(async {
        let s = open(&dir, Some(&key)).await.unwrap();
        assert_eq!(s.group(MASTER).await.unwrap().unwrap().title, TITLE);
        for (name, bytes) in files_of(&dir) {
            assert!(!has(&bytes, TITLE), "{name}");
        }
        s.close().await.unwrap();
        // An older build: refused, and nothing harmed by trying.
        let was = std::fs::read(&p.db).unwrap();
        assert!(open(&dir, None).await.is_err());
        assert_eq!(std::fs::read(&p.db).unwrap(), was);
    });
    // The backend opens it with the vault (not linked, but no error).
    assert!(rt.block_on(guild_presage::PresageBackend::open_in(&p.db, &o.vault)).unwrap().is_none());
    assert!(rt.block_on(guild_presage::PresageBackend::open(&p.db)).is_err());
    after_with(true, Ran::Day, &p, &keys, "1");
    assert!(!dir.join("before-encryption").exists(), "the plain copy is gone");
    for (name, bytes) in files_of(&dir) {
        assert!(!has(&bytes, TITLE) && !bytes.starts_with(PLAIN), "{name}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The files right in `dir` (not the plain copy's folder).
fn files_of(dir: &Path) -> Vec<(String, Vec<u8>)> {
    std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().is_file()).map(|f| (f.file_name().to_string_lossy().into_owned(), std::fs::read(f.path()).unwrap())).collect()
}

#[test]
fn a_database_open_elsewhere_isnt_moved() {
    let dir = dir("busy");
    let rt = db();
    let s = rt.block_on(async {
        let s = open(&dir, None).await.unwrap();
        s.save_group(MASTER, group()).await.unwrap();
        s
    });
    let to = dir.join("new.db");
    let e = Sqlite.seal(&dir.join("store.db"), &to, RAW, &|_| {}).unwrap_err();
    assert!(e.to_string().contains("lock") || e.to_string().contains("open"), "{e:#}");
    rt.block_on(s.close()).unwrap();
    let _ = std::fs::remove_file(&to);
    Sqlite.seal(&dir.join("store.db"), &to, RAW, &|_| {}).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[derive(Clone, Debug)]
enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

fn value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<i64>().prop_map(Value::Int),
        (-1e12f64..1e12).prop_map(Value::Real),
        ".{0,40}".prop_map(Value::Text),
        prop::collection::vec(any::<u8>(), 0..6000).prop_map(Value::Blob),
    ]
}

async fn rows(file: &Path, key: Option<&str>) -> Vec<(Option<i64>, String, String)> {
    let mut o = sqlx::sqlite::SqliteConnectOptions::new().filename(file);
    if let Some(k) = key {
        o = o.pragma("key", format!("\"{k}\""));
    }
    let mut c = sqlx::SqliteConnection::connect_with(&o).await.unwrap();
    let r = sqlx::query_as("SELECT id, quote(a), quote(b) FROM t UNION ALL SELECT NULL, k, quote(v) FROM w").fetch_all(&mut c).await.unwrap();
    c.close().await.unwrap();
    r
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..Default::default() })]

    /// Whatever a database holds, deleted rows and all, its encrypted copy
    /// holds just that.
    #[test]
    fn the_encrypted_database_holds_exactly_what_the_plain_one_did(vals in prop::collection::vec((value(), value(), any::<bool>()), 0..40)) {
        let dir = dir("props");
        let (from, to) = (dir.join("a.db"), dir.join("b.db"));
        db().block_on(async {
            sql(&from, None, "PRAGMA journal_mode = WAL; PRAGMA user_version = 7; CREATE TABLE t (id INTEGER PRIMARY KEY, a, b); CREATE TABLE w (k TEXT PRIMARY KEY, v) WITHOUT ROWID; CREATE TABLE n (x); CREATE INDEX i ON t (b); CREATE VIEW s AS SELECT a FROM t;").await;
            let mut c = sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(&from)).await.unwrap();
            for (i, (a, b, gone)) in vals.iter().enumerate() {
                let mut q = sqlx::query("INSERT INTO t (a, b) VALUES (?, ?)");
                for v in [a, b] {
                    q = match v {
                        Value::Null => q.bind(None::<i64>),
                        Value::Int(n) => q.bind(*n),
                        Value::Real(n) => q.bind(*n),
                        Value::Text(s) => q.bind(s.clone()),
                        Value::Blob(x) => q.bind(x.clone()),
                    };
                }
                q.execute(&mut c).await.unwrap();
                sqlx::query("INSERT INTO w VALUES (?, ?)").bind(format!("k{i}")).bind(i as i64).execute(&mut c).await.unwrap();
                sqlx::query("INSERT INTO n VALUES (?)").bind(i as i64).execute(&mut c).await.unwrap();
                if *gone {
                    // Gaps in the hidden row numbers too.
                    sqlx::raw_sql("DELETE FROM t WHERE id = (SELECT max(id) - 1 FROM t); DELETE FROM n WHERE rowid % 3 = 0").execute(&mut c).await.unwrap();
                }
            }
            c.close().await.unwrap();
        });
        Sqlite.seal(&from, &to, RAW, &|_| {}).unwrap();
        let (a, b) = db().block_on(async { (rows(&from, None).await, rows(&to, Some(RAW)).await) });
        prop_assert_eq!(a, b);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
