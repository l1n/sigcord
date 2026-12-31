//! Backups made here, as Signal writes them, for accounts that don't exist.

use super::super::tests::seal;
use super::*;
use crate::offline::{self, Offline};
use crate::PresageBackend;
use guild_core::at_rest::Vault;
use guild_core::backup_import::DiskFolder;
use guild_core::linking::Registered;
use guild_core_all::{Client, ClientOptions};
use std::time::{Duration, Instant};

const NEW: &str = "signal-backup-2026-12-20-08-00-00";
const OLD: &str = "signal-backup-2026-12-01-08-00-00";
const ME: Uuid = Uuid::from_u128(0x4000_8000_0000_0000_0000);
const ADA: Uuid = Uuid::from_u128(0x4000_8000_0000_0000_0001);

fn pool(c: &str) -> String {
    c.repeat(64)
}

fn key(pool: &str) -> BackupKey {
    BackupKey::derive_from_account_entropy_pool(&pool.parse().unwrap())
}

struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A photo as the backup has it: its bytes, and what its pointer says.
fn photo(bytes: &[u8]) -> pb::FilePointer {
    let l = pb::LocatorInfo { size: bytes.len() as u32, plaintext_hash: Some(Sha256::digest(bytes).to_vec()), local_key: Some([bytes[0]; 64].to_vec()), ..Default::default() };
    pb::FilePointer { content_type: Some("image/png".into()), locator_info: Some(l), ..Default::default() }
}

fn chat_frames(items: Vec<pb::ChatItem>) -> Vec<u8> {
    let recipient = |r| pb::Frame { recipient: Some(r), ..Default::default() };
    let ada = pb::Contact { aci: Some(ADA.as_bytes().to_vec()), profile_sharing: true, system_given_name: "Ada".into(), ..Default::default() };
    let mut out = vec![
        // In BackupInfo's place, which isn't read.
        pb::Frame::default(),
        recipient(pb::Recipient { id: 1, myself: Some(pb::Empty {}), ..Default::default() }),
        recipient(pb::Recipient { id: 2, contact: Some(ada), ..Default::default() }),
        pb::Frame { chat: Some(pb::Chat { id: 1, recipient_id: 2, expiration_timer_ms: Some(0), ..Default::default() }), ..Default::default() },
    ];
    out.extend(items.into_iter().map(|i| pb::Frame { chat_item: Some(i), ..Default::default() }));
    out.iter().flat_map(|f| f.encode_length_delimited_to_vec()).collect()
}

fn says(at: u64, text: &str, photos: &[&[u8]]) -> pb::ChatItem {
    let attachments = photos.iter().map(|b| pb::MessageAttachment { pointer: Some(photo(b)), ..Default::default() }).collect();
    let text = Some(pb::Text { body: text.into(), ..Default::default() });
    let m = pb::StandardMessage { text, attachments, ..Default::default() };
    pb::ChatItem { chat_id: 1, author_id: 2, date_sent: at, incoming: Some(pb::Incoming { read: true, ..Default::default() }), standard_message: Some(m), ..Default::default() }
}

impl Made {
    fn new() -> Made {
        let d = std::env::temp_dir().join(format!("sg-backup-{}", rand::random::<u64>()));
        std::fs::create_dir_all(d.join("SignalBackups/files")).unwrap();
        Made(d)
    }

    fn at(&self, p: &str) -> PathBuf {
        self.0.join("SignalBackups").join(p)
    }

    fn snapshot(&self, name: &str, pool: &str, aci: Uuid, frames: &[u8]) -> &Self {
        self.with_version(name, pool, aci, frames, 1)
    }

    fn with_version(&self, name: &str, pool: &str, aci: Uuid, frames: &[u8], version: u32) -> &Self {
        let k = key(pool);
        let id = k.derive_backup_id(&LAci::from(aci)).0;
        std::fs::create_dir_all(self.at(name)).unwrap();
        std::fs::write(self.at(&format!("{name}/main")), seal(frames, &ArchiveKeys::new(k.0, aci), [3; 16])).unwrap();
        let id = EncryptedBackupId { iv: vec![9; 12], encrypted_id: id_cipher(&k, [9; 12], id).to_vec() };
        std::fs::write(self.at(&format!("{name}/metadata")), Metadata { version, backup_id: Some(id) }.encode_to_vec()).unwrap();
        self
    }

    /// Its file: named and encrypted as Signal does, padded to a size that
    /// hides its own.
    fn file(&self, bytes: &[u8]) -> PathBuf {
        let l = photo(bytes).locator_info.unwrap();
        let local: [u8; 64] = l.local_key.unwrap().try_into().unwrap();
        let mut plain = bytes.to_vec();
        plain.resize(541, 0);
        let mut sealed = plain;
        presage::libsignal_service::attachment_cipher::encrypt_in_place([4; 16], local, &mut sealed);
        let name = hex::encode(Sha256::digest([l.plaintext_hash.unwrap().as_slice(), &local].concat()));
        let dir = self.at(&format!("files/{}", &name[..2]));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(&name), sealed).unwrap();
        dir.join(name)
    }

    fn choose(&self, pool: &str, typed: bool) -> Result<String, Refusal> {
        choose(&DiskFolder::new(&self.0), &key(pool), typed, ME, &Stop::default()).map(|(s, _)| format!("{s:?}"))
    }
}

#[test]
fn picks_the_newest_that_fits_and_says_why_none_does() {
    let one = chat_frames(vec![says(1000, "hi", &[])]);
    let wrong = Refusal::NeedsKey { wrong: true };
    let m = Made::new();
    assert_eq!(m.choose(&pool("a"), true), Err(Refusal::NotABackup));
    m.snapshot(OLD, &pool("a"), ME, &one).snapshot(NEW, &pool("a"), ME, &one);
    assert!(m.choose(&pool("a"), false).unwrap().contains(NEW));
    assert_eq!(m.choose(&pool("b"), true), Err(wrong.clone()));
    assert_eq!(m.choose(&pool("b"), false), Err(Refusal::NeedsKey { wrong: false }), "the one from linking");

    // The newest damaged: the one before it is still good.
    let main = m.at(&format!("{NEW}/main"));
    let good = std::fs::read(&main).unwrap();
    let mut bad = good.clone();
    bad[40] ^= 1;
    for damaged in [&bad[..], &good[..good.len() - 7], &[1; 5], &[0; 200]] {
        std::fs::write(&main, damaged).unwrap();
        assert!(m.choose(&pool("a"), false).unwrap().contains(OLD));
    }
    for junk in [&b""[..], b"junk", &[0xff; 5000]] {
        std::fs::write(m.at(&format!("{OLD}/metadata")), junk).unwrap();
        assert_eq!(m.choose(&pool("a"), true), Err(Refusal::Damaged));
    }
    // The key was changed between the two.
    m.snapshot(NEW, &pool("b"), ME, &one).snapshot(OLD, &pool("a"), ME, &one);
    assert_eq!(m.choose(&pool("a"), false), Err(Refusal::NeedsKey { wrong: false }), "not quietly the older one");
    assert!(m.choose(&pool("a"), true).unwrap().contains(OLD));
    assert!(m.choose(&pool("b"), true).unwrap().contains(NEW));

    let other = Made::new();
    other.snapshot(NEW, &pool("a"), ADA, &one);
    assert_eq!(other.choose(&pool("a"), true), Err(Refusal::OtherAccount));
    assert_eq!(other.choose(&pool("b"), true), Err(wrong));
    let newer = Made::new();
    newer.with_version(NEW, &pool("a"), ME, &one, 2);
    assert_eq!(newer.choose(&pool("a"), true), Err(Refusal::Newer));
    let stop = Stop::default();
    stop.now();
    let f = DiskFolder::new(&m.0);
    assert_eq!(choose(&f, &key(&pool("b")), true, ME, &stop).err(), Some(Refusal::Cancelled));
}

/// libsignal's own test backup as `main`, read as one of Signal's.
#[test]
fn reads_libsignals_test_backup_in_a_folder() {
    let m = Made::new();
    let aci = Uuid::from_bytes([0x11; 16]);
    m.snapshot(NEW, &pool("m"), aci, b"");
    std::fs::write(m.at(&format!("{NEW}/main")), include_bytes!("../../tests/res/legacy-account.binproto.encrypted")).unwrap();
    let f = DiskFolder::new(&m.0);
    let (s, keys) = choose(&f, &key(&pool("m")), false, aci, &Stop::default()).unwrap();
    let r = Rechecked { r: s.open_main(&f).unwrap(), left: s.main - MAC_LEN, mac: Some(<Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&keys.mac).unwrap()) };
    let mut frames = frames(r, s.main, &keys).unwrap();
    assert_eq!(std::iter::from_fn(|| frames.next_bytes().unwrap()).count(), 4);
}

struct Rig {
    made: Made,
    db: PathBuf,
}

impl Rig {
    /// Linked, with no history from the phone.
    async fn new(pool: Option<String>) -> (Rig, PresageBackend) {
        let made = Made::new();
        let db = made.0.join("app/store.db");
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        let scanned = Arc::new(tokio::sync::Notify::new());
        offline::put(&db, Offline { server: "http://127.0.0.1:9".into(), scanned: scanned.clone(), aci: ME, key: None, pool });
        scanned.notify_one();
        let b = PresageBackend::link_in(&db, &Vault::plain(), "test", &Registered::default(), &Default::default(), |_| {}).await.unwrap();
        (Rig { made, db }, b)
    }

    async fn client(&self, b: PresageBackend) -> Client {
        Client::start(Arc::new(b), ClientOptions { data_dir: Some(self.db.with_file_name("guild")), ..Default::default() }).await
    }

    async fn import(&self, c: &Client, key: Option<&str>) -> Result<String, Refusal> {
        c.dismiss_history_card();
        c.import_backup(Arc::new(DiskFolder::new(&self.made.0)), key, |_| None).await?;
        let t = Instant::now();
        loop {
            match c.history_card() {
                Some(card) if !card.busy && card.fraction.is_none() => return Ok(format!("{}. {}", card.title, card.detail)),
                _ if t.elapsed() > Duration::from_secs(60) => panic!("it never ends"),
                _ => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    }
}

fn tree(p: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = vec![];
    for e in std::fs::read_dir(p).unwrap().flatten() {
        let m = e.metadata().unwrap();
        out.push((e.path(), m.len(), m.modified().unwrap()));
        if m.is_dir() {
            out.extend(tree(&e.path()));
        }
    }
    out.sort();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn imports_messages_and_files_with_the_key_from_linking() {
    let (r, b) = Rig::new(Some(pool("a"))).await;
    let c = r.client(b).await;
    r.made.snapshot(NEW, &pool("a"), ME, &chat_frames(vec![says(1000, "hi", &[]), says(2000, "", &[b"one", b"two"]), says(3000, "", &[b"xyz", b"lost"])]));
    r.made.file(b"one");
    r.made.file(b"two");
    // Not what its name says it is.
    std::fs::write(r.made.file(b"xyz"), [7; 700]).unwrap();
    let before = tree(&r.made.at(""));
    assert_eq!(r.import(&c, None).await.unwrap(), "Your Signal backup is imported. 3 messages and 2 photos and files were added. 2 files weren’t in the backup folder, or couldn’t be read.");
    let dm = dm_group(&mapping::aci_of(ADA)).unwrap();
    let msgs = c.messages(&dm, 10, None);
    assert_eq!(msgs.iter().map(|m| m.sent_at).collect::<Vec<_>>(), [1000, 2000, 3000]);
    let ids: Vec<String> = msgs.iter().flat_map(|m| &m.attachments).map(|a| a.id.clone()).collect();
    assert_eq!(c.attachment(&ids[0]).await.unwrap(), b"one");
    assert_eq!(c.attachment(&ids[1]).await.unwrap(), b"two");
    let e = c.attachment(&ids[2]).await.unwrap_err().to_string();
    assert!(e.contains("wasn't in your Signal backup"), "{e}");
    // Found since: only the one that was missing is added.
    r.made.file(b"lost");
    assert!(r.import(&c, None).await.unwrap().contains("1 photo or file was added."));
    assert_eq!(c.attachment(&ids[3]).await.unwrap(), b"lost");
    assert_eq!(c.messages(&dm, 10, None).len(), 3, "each once");
    let after = tree(&r.made.at(""));
    assert!(before.iter().filter(|(p, ..)| p.is_file()).all(|f| after.contains(f)), "the backup is only read");
    c.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn asks_for_the_key_when_linking_gave_none() {
    let (r, b) = Rig::new(None).await;
    let c = r.client(b).await;
    assert_eq!(r.import(&c, None).await, Err(Refusal::NotABackup), "before asking for its key");
    // The transfer's own fixture: all it has comes the same way.
    r.made.snapshot(NEW, &pool("0"), ME, include_bytes!("../../tests/res/transfer-frames.bin"));
    assert_eq!(r.import(&c, None).await, Err(Refusal::NeedsKey { wrong: false }));
    assert_eq!(r.import(&c, Some(&pool("b"))).await, Err(Refusal::NeedsKey { wrong: true }));
    let shown = vec!["===="; 16].join(" ");
    assert!(r.import(&c, Some(&shown)).await.unwrap().contains("32 messages"));
    c.shutdown();
}
