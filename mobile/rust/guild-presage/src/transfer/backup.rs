//! Signal's own on-device backup (docs/design/signal-backup-import.md): the
//! same archive as a transfer's (transfer.rs), in a folder core has found
//! (guild_core::backup_import), under a key made from the account's entropy
//! pool, with its attachments in files beside it.
//!
//! `metadata` holds the backup id, encrypted under a key from the same
//! pool. The id is made from the pool and the account, so it says at once
//! whether a key fits and the backup is ours. An attachment's file is named
//! by SHA-256(its plaintext's hash ‖ its local key), in hex, and is
//! encrypted under that local key as one on Signal's servers is.

use super::*;
use crate::{Cmd, Mgr};
use aes::cipher::BlockCipherEncrypt as _;
use guild_core::backup_import::{files_of, snapshots, BackupFile, FileMiss, Folder, OpenBackup, RecoveryKey, Refusal, Snapshot, Stop, MAX_FILE, MAX_MAIN};
use presage::libsignal_service::libsignal_account_keys::AccountEntropyPool;
use presage::store::StateStore as _;
use std::sync::Mutex;
use tokio::sync::{mpsc, oneshot};

/// The newest `metadata` we know.
const VERSION: u32 = 1;
const MAX_METADATA: u64 = 4096;

#[derive(Clone, PartialEq, prost::Message)]
struct Metadata {
    #[prost(uint32, tag = "1")]
    version: u32,
    #[prost(message, optional, tag = "2")]
    backup_id: Option<EncryptedBackupId>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct EncryptedBackupId {
    #[prost(bytes = "vec", tag = "1")]
    iv: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    encrypted_id: Vec<u8>,
}

/// AES-256-CTR over the one block an id is; it's its own inverse.
fn id_cipher(key: &BackupKey, iv: [u8; 12], id: [u8; 16]) -> [u8; 16] {
    let aes = <aes::Aes256 as aes::cipher::KeyInit>::new_from_slice(&key.derive_local_backup_metadata_key()).expect("a 32-byte key");
    let mut b = aes::Block::default();
    b[..12].copy_from_slice(&iv);
    aes.encrypt_block(&mut b);
    std::array::from_fn(|i| b[i] ^ id[i])
}

/// What a snapshot's `metadata` says: its encrypted id.
fn read_id(f: &dyn Folder, s: &Snapshot) -> Result<([u8; 12], [u8; 16]), Refusal> {
    let bytes = s.metadata(f, MAX_METADATA).map_err(|e| of_io(&e))?;
    let m = Metadata::decode(bytes.as_slice()).map_err(|_| Refusal::Damaged)?;
    if m.version > VERSION {
        return Err(Refusal::Newer);
    }
    let id = m.backup_id.unwrap_or_default();
    match (id.iv.try_into(), id.encrypted_id.try_into()) {
        (Ok(iv), Ok(id)) => Ok((iv, id)),
        _ => Err(Refusal::Damaged),
    }
}

fn of_io(e: &io::Error) -> Refusal {
    match e.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => Refusal::Damaged,
        _ => Refusal::Unreadable,
    }
}

/// Whether `main` is whole and under these keys.
fn check(f: &dyn Folder, s: &Snapshot, keys: &ArchiveKeys, stop: &Stop) -> Result<bool, Refusal> {
    if s.main > MAX_MAIN {
        return Err(Refusal::Damaged);
    }
    let mut r = BufReader::new(s.open_main(f).map_err(|e| of_io(&e))?);
    match verify(&mut r, s.main, keys, &|| stop.asked()).map_err(|e| of_io(&e))? {
        Verdict::Good => Ok(true),
        Verdict::Bad => Ok(false),
        Verdict::ForwardSecret => Err(Refusal::Newer),
        Verdict::Stopped => Err(Refusal::Cancelled),
    }
}

/// The snapshot to import, and its keys: the newest that the key fits and
/// that's whole. Reads all of `main`, so on a thread that may wait.
fn choose(f: &dyn Folder, key: &BackupKey, typed: bool, me: Uuid, stop: &Stop) -> Result<(Snapshot, ArchiveKeys), Refusal> {
    let ours = key.derive_backup_id(&LAci::from(me)).0;
    let mut first: Option<Refusal> = None;
    let mut other_id = None;
    for s in snapshots(f)? {
        let tried = (|| {
            let (iv, id) = read_id(f, &s)?;
            let id = id_cipher(key, iv, id);
            if id != ours {
                other_id.get_or_insert((s.clone(), id));
                return Err(Refusal::NeedsKey { wrong: typed });
            }
            let keys = ArchiveKeys::of_id(key, &id);
            if check(f, &s, &keys, stop)? { Ok(keys) } else { Err(Refusal::Damaged) }
        })();
        match tried {
            Ok(keys) => return Ok((s, keys)),
            Err(Refusal::Cancelled) => return Err(Refusal::Cancelled),
            // An older one the key from linking fits would leave out all
            // since the key changed: ask for the new one.
            Err(e @ Refusal::NeedsKey { wrong: false }) => return Err(e),
            Err(e) => {
                tracing::info!("signal backup: a snapshot can't be used: {e}");
                first.get_or_insert(e);
            }
        }
    }
    let why = first.unwrap_or(Refusal::Damaged);
    // The typed key opens it, but the id in it isn't ours.
    if let (Refusal::NeedsKey { .. }, Some((s, id))) = (&why, other_id) {
        if check(f, &s, &ArchiveKeys::of_id(key, &id), stop)? {
            return Err(Refusal::OtherAccount);
        }
    }
    Err(why)
}

/// Where a message's file is, and what opens it.
#[derive(Clone)]
pub struct LocalFile {
    hash: [u8; 32],
    key: [u8; 64],
    pub(super) file: BackupFile,
}

impl std::fmt::Debug for LocalFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalFile")
    }
}

/// The files the messages kept so far have, as they're made.
#[derive(Default)]
pub(super) struct Locals {
    /// By attachment id, of the message being made.
    now: HashMap<String, LocalFile>,
    all: Vec<LocalFile>,
}

/// As a transfer's, for an attachment whose file is only in the backup:
/// `LOCAL` ‖ its plaintext's hash ‖ ":" ‖ its place ‖ ":" ‖ pointer id.
const LOCAL: &str = "backup-file:";

pub(super) fn is_local(id: &str) -> bool {
    id.starts_with(LOCAL)
}

impl Locals {
    /// `a` was made from `p`: note its file, if the backup has one.
    pub(super) fn note(&mut self, p: Option<&pb::FilePointer>, n: usize, a: &mut Attachment) {
        let Some(l) = p.and_then(|p| p.locator_info.as_ref()) else { return };
        let hash = l.plaintext_hash.as_deref().and_then(|h| h.try_into().ok());
        let key = l.local_key.as_deref().and_then(|k| k.try_into().ok());
        let (Some(hash), Some(key)) = (hash, key) else { return };
        if let Some(ptr) = a.id.strip_prefix(GONE) {
            let ptr = ptr.split_once(':').map_or("", |(_, p)| p);
            a.id = format!("{LOCAL}{}:{n}:{ptr}", hex::encode::<[u8; 32]>(hash));
        }
        let target = guild_core::ids::MessageRef { group: GroupId([0; 32]), author: Aci(String::new()), sent_at: 0 };
        self.now.insert(a.id.clone(), LocalFile { hash, key, file: BackupFile { n: 0, target, place: 0, id: a.id.clone(), size: l.size.into() } });
    }

    /// The message is made, and kept as this.
    pub(super) fn kept(&mut self, group: GroupId, m: &HistoryItem) {
        for (place, a) in files_of(&m.attachments, &m.previews, m.special.as_ref()).enumerate() {
            let Some(f) = self.now.get(&a.id) else { continue };
            let target = guild_core::ids::MessageRef { group, author: m.author.clone(), sent_at: m.sent_at };
            let file = BackupFile { n: self.all.len(), target, place, ..f.file.clone() };
            self.all.push(LocalFile { file, ..f.clone() });
        }
        self.now.clear();
    }

    pub(super) fn skipped(&mut self) {
        self.now.clear();
    }

    pub(super) fn take(&mut self) -> Vec<LocalFile> {
        std::mem::take(&mut self.all)
    }
}

/// `main` as it's read again: that it's still what was checked. Fails at
/// its end if not.
struct Rechecked<R> {
    r: R,
    /// Of what the MAC is over.
    left: u64,
    mac: Option<Hmac<Sha256>>,
}

impl<R: Read> Read for Rechecked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = buf.len().min(self.left.min(1 << 30) as usize);
        let n = self.r.read(&mut buf[..want])?;
        if n == 0 && want > 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= n as u64;
        if let Some(m) = &mut self.mac {
            m.update(&buf[..n]);
        }
        if self.left == 0 {
            if let Some(m) = self.mac.take() {
                let mut tag = [0u8; MAC_LEN as usize];
                self.r.read_exact(&mut tag)?;
                // Not translated: a broken archive's details, as they come.
                m.verify_slice(&tag).map_err(|_| invalid("the backup changed while it was read"))?;
            }
        }
        Ok(n)
    }
}

struct Opened {
    folder: Arc<dyn Folder>,
    snapshot: Snapshot,
    keys: ArchiveKeys,
    me: Uuid,
    tx: mpsc::UnboundedSender<Cmd>,
    files: Mutex<Vec<LocalFile>>,
}

/// What the account's thread is asked: whose it is, and the key it was
/// given when linking; then to take in what the backup knew of people.
pub(crate) enum Ask {
    Account(oneshot::Sender<(Uuid, Option<BackupKey>)>),
    Learn(Vec<Person>, Vec<(Aci, u32, u32)>, UnboundedSender<BackendEvent>, oneshot::Sender<()>),
}

pub(crate) async fn answer(m: &Mgr, ask: Ask) {
    match ask {
        Ask::Account(r) => {
            // Not presage's own accessor: with none, that makes one up.
            let pool = m.store().fetch_account_entropy_pool().await.ok().flatten();
            let key = pool.as_ref().map(BackupKey::derive_from_account_entropy_pool);
            let _ = r.send((m.registration_data().service_ids.aci, key));
        }
        Ask::Learn(people, timers, ev, r) => {
            // Before the timers: a timer needs its contact in presage's store.
            let (named, _) = learn_people(&mut m.store().clone(), people).await;
            for contact in named {
                let _ = ev.send(BackendEvent::Contact { contact });
            }
            crate::timers::from_phone(m, &ev, timers).await;
            let _ = r.send(());
        }
    }
}

pub(crate) async fn open_folder(tx: &mpsc::UnboundedSender<Cmd>, folder: Arc<dyn Folder>, key: Option<RecoveryKey>, stop: Stop) -> Result<Arc<dyn OpenBackup>, Refusal> {
    let (r, answer) = oneshot::channel();
    let _ = tx.send(Cmd::Backup(Ask::Account(r)));
    let (me, stored) = answer.await.map_err(|_| Refusal::Cancelled)?;
    let typed = key.is_some();
    let key = match key {
        Some(k) => {
            let pool: AccountEntropyPool = k.as_str().parse().map_err(|_| Refusal::NeedsKey { wrong: true })?;
            Some(BackupKey::derive_from_account_entropy_pool(&pool))
        }
        None => stored,
    };
    let f = folder.clone();
    let (snapshot, keys) = tokio::task::spawn_blocking(move || match key {
        Some(k) => choose(&*f, &k, typed, me, &stop),
        // Whether it's a backup at all comes before its key.
        None => snapshots(&*f).and(Err(Refusal::NeedsKey { wrong: false })),
    })
    .await
    .map_err(|_| Refusal::Damaged)??;
    tracing::info!(bytes = snapshot.main, typed, "signal backup: opened");
    Ok(Arc::new(Opened { folder, snapshot, keys, me, tx: tx.clone(), files: Mutex::default() }))
}

#[async_trait::async_trait]
impl OpenBackup for Opened {
    async fn messages(&self, to: UnboundedSender<BackendEvent>, stop: Stop) -> Result<(), Refusal> {
        let (folder, s, keys, me, ev) = (self.folder.clone(), self.snapshot.clone(), self.keys.clone(), mapping::aci_of(self.me), to.clone());
        let asked = stop.clone();
        let read = tokio::task::spawn_blocking(move || -> anyhow::Result<Imported> {
            let r = BufReader::with_capacity(256 << 10, s.open_main(&*folder)?);
            let mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&keys.mac).expect("HMAC takes any key length");
            let r = Rechecked { r, left: s.main - MAC_LEN, mac: Some(mac) };
            // Not translated: for the log.
            import_as("signal backup", frames(r, s.main, &keys)?, me, now_ms(), &ev, &|| asked.asked(), true)
        });
        let mut got = read.await.map_err(|_| Refusal::Damaged)?.map_err(|e| {
            if stop.asked() {
                return Refusal::Cancelled;
            }
            tracing::warn!("signal backup: {e:#}");
            e.downcast_ref::<io::Error>().map_or(Refusal::Damaged, of_io)
        })?;
        *self.files.lock().unwrap() = std::mem::take(&mut got.files);
        let (r, learned) = oneshot::channel();
        let _ = self.tx.send(Cmd::Backup(Ask::Learn(got.people, got.timers, to, r)));
        let _ = learned.await;
        Ok(())
    }

    fn files(&self) -> Vec<BackupFile> {
        self.files.lock().unwrap().iter().map(|f| f.file.clone()).collect()
    }

    fn read(&self, file: &BackupFile) -> Result<Vec<u8>, FileMiss> {
        let l = self.files.lock().unwrap().get(file.n).cloned().ok_or(FileMiss::Gone)?;
        // IV, padding (Signal's, to hide the size, and the cipher's), MAC.
        let most = MAX_FILE + (8 << 20);
        if l.file.size > MAX_FILE {
            return Err(FileMiss::Bad);
        }
        let name = hex::encode(Sha256::new().chain_update(l.hash).chain_update(l.key).finalize());
        let r = self.snapshot.open_file(&*self.folder, &name).map_err(|e| if e.kind() == io::ErrorKind::NotFound { FileMiss::Gone } else { FileMiss::Bad })?;
        let mut data = Vec::with_capacity(l.file.size as usize + 1024);
        r.take(most + 1).read_to_end(&mut data).map_err(|_| FileMiss::Bad)?;
        if data.len() as u64 > most {
            return Err(FileMiss::Bad);
        }
        open_file(data, l.key, l.file.size as u32, &l.hash).map_err(|_| FileMiss::Bad)
    }
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
