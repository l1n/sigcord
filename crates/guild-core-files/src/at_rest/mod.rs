//! What we keep on disk, encrypted (docs/design/encryption-at-rest.md).
//!
//! One random key per account's folder, held by the system's key store
//! ([`KeyStore`], a few lines per platform: `crates/guild-keystore`).
//! Everything else is here, once: which files, their format (`sealed.rs`
//! for files, `pages.rs` for messages.redb; presage's database is
//! SQLCipher's own), moving a plain store over (`moving.rs`) and the words
//! (`words.rs`).
//!
//! A [`Vault`] is what the rest of core writes through. With no key it
//! writes plain files, as before, with one rule: it never writes over an
//! encrypted one.

pub mod aside;
pub mod moving;
pub mod pages;
mod sealed;
pub mod words;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod unflushed;
#[cfg(target_arch = "wasm32")]
mod web_file;

pub use moving::{FOLDERS, WHOLE};
pub use moving::{account_here, after, after_with, more_after, more_after_with, open, open_as, open_with, start_over, stay_plain, Opened, Place, Ran, SignalDb, Start, State, Stopped};
pub use sealed::{Reader, Writer};

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use verified_garbage::hashes::sha256::Sha256;
use verified_garbage::kdf::hkdf::Hkdf;
use zeroize::Zeroize;

/// Whether the apps encrypt what they keep: a new account from its first
/// byte, a plain one at one of its next starts. The user decided so on 27
/// December 2026. Off again, no build moves a store, makes a new encrypted
/// one or makes a key, and one that is encrypted already still opens: that's
/// how a release stops it (docs/design/encryption-at-rest.md, If it goes
/// wrong for people).
pub const ENCRYPT_STORES: bool = true;

/// Why the system can't give us the key, or keep it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// No key store at all: Linux with no Secret Service running.
    NoKeyStore,
    /// It's locked: a keychain or keyring not unlocked, a phone not
    /// unlocked since it restarted.
    Locked,
    /// The person said no, or closed the question.
    Refused,
    /// The store answers, and the key isn't there: deleted, or these files
    /// came from another device.
    Missing,
    /// A key is there, and it isn't these files'.
    WrongKey,
    /// Another start has these files, and is still opening them.
    Busy,
    /// This device's storage is full.
    Full,
    /// Anything else, in the system's words (for the log).
    Failed(String),
}

impl From<io::Error> for Trouble {
    fn from(e: io::Error) -> Trouble {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Trouble::Full,
            _ => Trouble::Failed(e.to_string()),
        }
    }
}

/// Whether `why`, what the system or SQLite says of something that failed,
/// is that the storage is full. With no room for even the files it locks with,
/// SQLite says "disk I/O error" or "unable to open database file", which could
/// be anything: then it's asked of `dir`, where the database is.
// Not translated: the system's own words, to know them by.
pub fn is_full(why: &str, dir: Option<&std::path::Path>) -> bool {
    let full = if cfg!(windows) { "(os error 112)" } else { "(os error 28)" };
    if why.contains("disk is full") || why.contains(full) {
        return true;
    }
    let unsure = why.contains("disk I/O error") || why.contains("unable to open database file");
    unsure && dir.is_some_and(|d| moving::room(d).is_err())
}

/// The system's place for secrets. Stores and returns bytes under a name,
/// or says why it can't; decides nothing.
pub trait KeyStore: Send + Sync {
    /// The secret kept under `name`; `Ok(None)` only when the store was
    /// asked and has none.
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble>;
    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble>;
    fn remove(&self, name: &str) -> Result<(), Trouble>;
}

// Not translated: no system of ours runs out of it.
pub fn random(out: &mut [u8]) -> io::Result<()> {
    getrandom::fill(out).map_err(|e| io::Error::other(format!("no randomness: {e}")))
}

/// Which key: kept in the clear in each file's header, so files whose
/// journal is lost can still name theirs.
pub type KeyId = [u8; 8];

/// The account's key.
pub struct Key {
    pub id: KeyId,
    pub bytes: [u8; 32],
}

impl Drop for Key {
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}

impl Key {
    pub fn new(id: KeyId, secret: &[u8]) -> Option<Key> {
        Some(Key { id, bytes: secret.try_into().ok()? })
    }

    pub fn random() -> io::Result<Key> {
        let mut k = Key { id: [0; 8], bytes: [0; 32] };
        random(&mut k.id)?;
        random(&mut k.bytes)?;
        Ok(k)
    }

    pub fn secret(&self) -> &[u8] {
        &self.bytes
    }

    /// A key of its own for each use (and, with its salt, each file).
    pub fn derive(&self, label: &str, salt: &[u8]) -> [u8; 32] {
        let mut out = [0u8; 32];
        // Not translated: a key's label.
        Hkdf::<Sha256>::new(Some(salt), &self.bytes).expand(format!("sigcord at rest 1: {label}").as_bytes(), &mut out).expect("32 bytes");
        out
    }

    /// Tells the right key from another, and nothing else about it.
    pub fn check(&self) -> String {
        hex::encode(&self.derive("check", &self.id)[..8])
    }

    pub fn name(&self) -> String {
        key_name(&self.id)
    }
}

pub(crate) fn key_name(id: &KeyId) -> String {
    format!("store-key-{}", hex::encode(id))
}

/// The keys of the accounts open now, for [`read`]: a file names its own.
static OPEN: Mutex<Vec<Weak<Key>>> = Mutex::new(vec![]);

/// A file to send, whole: the person's own, or a copy of ours, encrypted
/// or not. For the backends, which only get its path.
pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    let key = sealed::key_of(path).and_then(|id| open_key(&id));
    Vault(key).read(path)
}

/// What a file is read from.
pub trait ReadSeek: io::Read + io::Seek {}
impl<T: io::Read + io::Seek> ReadSeek for T {}

/// [`read`], a piece at a time and from anywhere in it.
pub fn open_file(path: impl AsRef<Path>) -> io::Result<Box<dyn ReadSeek>> {
    let path = path.as_ref();
    let f = std::fs::File::open(path)?;
    let Some(id) = sealed::key_of(path) else { return Ok(Box::new(f)) };
    let key = open_key(&id).ok_or_else(|| no_key(path))?;
    Ok(Box::new(sealed::Seeker::new(f, &key)?))
}

fn open_key(id: &KeyId) -> Option<Arc<Key>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade).find(|k| k.id == *id)
}

/// How long [`read`]'s bytes are, without reading them.
pub fn file_len(path: impl AsRef<Path>) -> io::Result<u64> {
    let len = std::fs::metadata(&path)?.len();
    Ok(if is_sealed(&path) { sealed::plain_len(len) } else { len })
}

/// Whether a file is one of our encrypted ones.
pub fn is_sealed(path: impl AsRef<Path>) -> bool {
    sealed::file_is_sealed(path.as_ref())
}

/// How our files are written: plain, or encrypted with the account's key.
#[derive(Clone, Default)]
pub struct Vault(Option<Arc<Key>>);

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Vault(encrypted)" } else { "Vault(plain)" })
    }
}

// Not translated: the app opens its files with the key, or not at all.
fn no_key(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, format!("{} is encrypted, and we don't have its key", path.file_name().unwrap_or_default().to_string_lossy()))
}

/// `name` + `more`, beside `path`.
pub fn beside(path: &Path, more: &str) -> PathBuf {
    let mut n = path.file_name().unwrap_or_default().to_os_string();
    n.push(more);
    path.with_file_name(n)
}

/// A new, empty file only this account can read.
pub(crate) fn create_private(path: &Path) -> io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).truncate(true).read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)
}

/// What redb may hold in memory of the open message store. By itself it
/// takes up to 1 GB, and a photo's file is one of its pages: every one read
/// would stay (docs/design/picture-memory.md, Core's own).
const IN_MEMORY: usize = 32 << 20;

impl Vault {
    /// Plain files, as we always wrote them.
    pub fn plain() -> Vault {
        Vault(None)
    }

    /// A vault with a made-up key, for tests and the demo.
    #[doc(hidden)]
    pub fn made_up() -> Vault {
        Vault::with(Key::random().expect("randomness"))
    }

    pub fn with(key: Key) -> Vault {
        let key = Arc::new(key);
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|k| k.strong_count() > 0);
        open.push(Arc::downgrade(&key));
        Vault(Some(key))
    }

    /// A new encrypted file at `path` (not a temporary name of its own),
    /// for a vault that [encrypts](Vault::encrypts).
    pub fn writer(&self, path: &Path) -> io::Result<Writer<io::BufWriter<std::fs::File>>> {
        Writer::new(io::BufWriter::new(create_private(path)?), self.key().ok_or_else(|| no_key(path))?)
    }

    pub fn key(&self) -> Option<&Key> {
        self.0.as_deref()
    }

    pub fn encrypts(&self) -> bool {
        self.0.is_some()
    }

    /// presage's database's key, as SQLCipher takes a raw one: `x'…'`, 64
    /// hex digits (so it doesn't stretch it as it would a password). None:
    /// open it plain.
    pub fn signal_db_key(&self, db: &Path) -> io::Result<Option<String>> {
        match (self.key(), kind(db)?) {
            (_, Kind::PlainSqlite) | (None, _) => Ok(None),
            (Some(k), _) => Ok(Some(sqlcipher_key(k))),
        }
    }

    /// The message store's database at `path`, made if it isn't there.
    pub fn database(&self, path: &Path) -> Result<redb::Database, redb::DatabaseError> {
        self.database_holding(path, Some(IN_MEMORY))
    }

    /// The same with another cache, to measure it (examples/at_rest.rs).
    #[doc(hidden)]
    pub fn database_holding(&self, path: &Path, cache: Option<usize>) -> Result<redb::Database, redb::DatabaseError> {
        let of = |e: io::Error| redb::DatabaseError::Storage(redb::StorageError::Io(e));
        match self.key() {
            Some(k) if kind(path).map_err(of)? != Kind::PlainRedb => pages::open_db(path, k, cache),
            None if sealed::file_is_sealed(path) => Err(of(no_key(path))),
            _ => pages::plain_db(path, cache),
        }
    }

    /// The message store at `path` as redb's own plain bytes, and how many
    /// (for a backup, which is encrypted under its own key).
    pub fn database_bytes(&self, path: &Path) -> io::Result<(u64, Box<dyn io::Read>)> {
        if let Some(k) = self.key().filter(|_| sealed::file_is_sealed(path)) {
            let b = pages::PlainBytes::open(path, k)?;
            return Ok((b.len, Box::new(b)));
        }
        let f = std::fs::File::open(path)?;
        Ok((f.metadata()?.len(), Box::new(io::BufReader::new(f))))
    }

    /// Those bytes (a backup's) as a message store at `path`.
    pub fn put_database(&self, path: &Path, len: u64, from: &mut dyn io::Read) -> io::Result<()> {
        match self.key() {
            Some(k) => pages::copy_in(from, len, path, k, &|_| {}),
            None => {
                let mut f = std::fs::File::create(path)?;
                io::copy(from, &mut f)?;
                on_disk(&f)
            }
        }
    }

    /// A file of ours, whole, whichever way it was written.
    pub fn read(&self, path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
        let path = path.as_ref();
        let bytes = std::fs::read(path)?;
        if !sealed::is_sealed(&bytes) {
            return Ok(bytes);
        }
        let mut out = Vec::with_capacity(bytes.len());
        io::Read::read_to_end(&mut Reader::new(&bytes[..], self.key().ok_or_else(|| no_key(path))?)?, &mut out)?;
        Ok(out)
    }

    /// Write a file whole or not at all.
    pub fn write(&self, path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
        self.write_from(path.as_ref(), &mut &bytes[..], false)
    }

    /// [`Vault::write`], on the disk before it returns.
    pub fn write_synced(&self, path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
        self.write_from(path.as_ref(), &mut &bytes[..], true)
    }

    /// [`Vault::write`], a file only this account can read even if plain.
    pub fn write_private(&self, path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
        // `create` keeps the mode of the one that's there.
        drop(create_private(&beside(path.as_ref(), ".tmp"))?);
        self.write(path, bytes)
    }

    pub fn write_from(&self, path: &Path, from: &mut dyn io::Read, sync: bool) -> io::Result<()> {
        if self.0.is_none() && sealed::file_is_sealed(path) {
            return Err(no_key(path));
        }
        let tmp = beside(path, ".tmp");
        let done = (|| {
            let f = match self.key() {
                Some(k) => {
                    let mut w = Writer::new(io::BufWriter::new(create_private(&tmp)?), k)?;
                    io::copy(from, &mut w)?;
                    w.finish()?.into_inner().map_err(|e| e.into_error())?
                }
                None => {
                    let mut f = std::fs::File::create(&tmp)?;
                    io::copy(from, &mut f)?;
                    f
                }
            };
            if sync {
                on_disk(&f)?;
            }
            drop(f);
            std::fs::rename(&tmp, path)
        })();
        if done.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        done
    }

    /// Add one record to a log only we can read; `fresh` starts it over.
    pub fn log_add(&self, path: &Path, records: &[Vec<u8>], fresh: bool) -> io::Result<()> {
        sealed::log_add(path, self.key(), records, fresh)
    }

    /// A log's records, as far as they can be read (a crash can cut the
    /// last one short).
    pub fn log_read(&self, path: &Path) -> io::Result<Vec<Vec<u8>>> {
        sealed::log_read(path, self.key())
    }
}

/// `f` is on the disk when this returns; not in core's own unit tests,
/// which couldn't tell (unflushed.rs).
fn on_disk(f: &std::fs::File) -> io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    f.sync_all()
}

pub(crate) fn sqlcipher_key(k: &Key) -> String {
    format!("x'{}'", hex::encode(k.derive("store.db", &k.id)))
}

/// What a database file is, by its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Not there, or empty: whatever opens it makes it.
    Absent,
    PlainSqlite,
    PlainRedb,
    /// SQLCipher's (random bytes), or ours.
    Other,
}

pub fn kind(path: &Path) -> io::Result<Kind> {
    let mut head = [0u8; 16];
    let n = match std::fs::File::open(path) {
        Ok(mut f) => read_up_to(&mut f, &mut head)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Kind::Absent),
        Err(e) => return Err(e),
    };
    Ok(match &head[..n] {
        [] => Kind::Absent,
        h if h == b"SQLite format 3\0" => Kind::PlainSqlite,
        h if h.starts_with(b"redb\x1a\x0a") => Kind::PlainRedb,
        _ => Kind::Other,
    })
}

pub fn read_up_to(r: &mut impl io::Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}
