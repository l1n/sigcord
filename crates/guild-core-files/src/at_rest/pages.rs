//! messages.redb, encrypted under redb: a storage backend that keeps each
//! 4 KiB block as a random nonce, ciphertext and tag (AES-256-GCM-SIV, the
//! block's number checked with it), and hands redb its own bytes.
//!
//! redb survives a crash by writing new pages into free space and then its
//! header (block 0) in place, counting on a header torn part way being old
//! bytes and new bytes, both readable. A torn encrypted block is neither.
//! So block 0 has two places, written in turn: the last one known to be on
//! the disk is never written over. A torn page elsewhere was free when the
//! last durable commit was made; while redb opens (and repairs), one reads
//! as zeros, which its own checksums refuse, and it falls back as it would
//! on a plain file. Once open, a block that doesn't check is an error,
//! never made-up bytes.
//!
//! The file: a block with the header (sealed.rs) and a tag that only the
//! right key makes, the two places for block 0, then blocks 1 on.
//!
//! Not translated: its errors are the log's: a damaged disk's, or a wrong key's, which
//! at_rest/words.rs says.

use super::sealed::{bad, new_header, open_header, seal, HEADER, PAGES};
use super::{beside, random, Key};
use redb::{BackendError, Database, DatabaseError, StorageBackend};
#[cfg(not(any(test, target_arch = "wasm32")))]
use redb::backends::FileBackend;
#[cfg(target_arch = "wasm32")]
use super::web_file::WebFile as FileBackend;
#[cfg(test)]
use super::unflushed::Unflushed as FileBackend;
use std::io::{self, Read};
use std::ops::Bound;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use verified_garbage::aead::aes_gcm_siv::AesGcmSiv;

const BLOCK: usize = 4096;
const NONCE: usize = 12;
/// A block on disk.
const REC: usize = NONCE + BLOCK + 16;
/// Block 0's two places, and where the rest start.
const PLACES: [u64; 2] = [BLOCK as u64, 3 * BLOCK as u64];
const BLOCKS: u64 = 5 * BLOCK as u64;

fn io_of(e: BackendError) -> io::Error {
    match e {
        BackendError::Io(e) => e,
        e => io::Error::other(e.to_string()),
    }
}

struct Head {
    /// Block 0 as redb wrote it last.
    plain: Vec<u8>,
    seq: u64,
    /// The place known to be on the disk.
    durable: usize,
    /// The other has been written since.
    dirty: bool,
}

/// redb's file, encrypted into `B` (a file; the tests' crashing disk).
pub struct Sealed<B> {
    inner: B,
    c: AesGcmSiv,
    head: Mutex<Head>,
    opening: Arc<AtomicBool>,
}

impl<B> std::fmt::Debug for Sealed<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sealed")
    }
}

/// The header's tag: an empty text under the file's key.
fn check_tag(c: &AesGcmSiv, h: &[u8; HEADER]) -> io::Result<[u8; 16]> {
    seal(c, &[0xff; NONCE], h, &mut [])
}

impl<B: StorageBackend> Sealed<B> {
    /// Start one in the empty `inner`.
    pub fn create(inner: B, key: &Key) -> io::Result<()> {
        let (h, c) = new_header(PAGES, key)?;
        let mut first = vec![0u8; BLOCK];
        first[..HEADER].copy_from_slice(&h);
        first[HEADER..HEADER + 16].copy_from_slice(&check_tag(&c, &h)?);
        inner.set_len(BLOCK as u64).map_err(io_of)?;
        inner.write(0, &first).map_err(io_of)?;
        inner.sync_data().map_err(io_of)
    }

    pub fn open(inner: B, key: &Key) -> io::Result<Self> {
        if inner.len().map_err(io_of)? < BLOCK as u64 {
            return Err(bad("the encrypted message store is cut short"));
        }
        let mut first = [0u8; HEADER + 16];
        inner.read(0, &mut first).map_err(io_of)?;
        let h: [u8; HEADER] = first[..HEADER].try_into().expect("its length");
        let c = open_header(&h, PAGES, key)?;
        if check_tag(&c, &h)? != first[HEADER..] {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "encrypted with another key"));
        }
        // What an earlier process wrote may still be on its way to the
        // disk: there before we count either place as durable.
        inner.sync_data().map_err(io_of)?;
        let mut head = Head { plain: vec![0; BLOCK], seq: 0, durable: 0, dirty: false };
        if inner.len().map_err(io_of)? >= BLOCKS {
            for (i, at) in PLACES.iter().enumerate() {
                let mut b = vec![0u8; 8 + REC];
                inner.read(*at, &mut b).map_err(io_of)?;
                let seq = u64::from_le_bytes(b[..8].try_into().expect("8"));
                if seq > head.seq && open_block(&c, &aad(b's', seq), &mut b[8..]) {
                    head = Head { plain: b[8 + NONCE..8 + NONCE + BLOCK].to_vec(), seq, durable: i, dirty: false };
                }
            }
            if !head.plain.starts_with(b"redb") {
                // It died while the store was being made, before redb's
                // first commit: nothing was ever in it.
                inner.set_len(BLOCK as u64).map_err(io_of)?;
                head.plain.fill(0);
            }
        }
        Ok(Sealed { inner, c, head: Mutex::new(head), opening: Arc::new(AtomicBool::new(true)) })
    }

    #[cfg(test)]
    pub fn now_open(&self) {
        self.opening.store(false, Ordering::Release);
    }

    fn head(&self) -> MutexGuard<'_, Head> {
        self.head.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write_head(&self, h: &mut Head) -> io::Result<()> {
        h.seq += 1;
        let mut b = h.seq.to_le_bytes().to_vec();
        b.extend(self.sealed(&aad(b's', h.seq), &h.plain)?);
        h.dirty = true;
        self.inner.write(PLACES[1 - h.durable], &b).map_err(io_of)
    }

    fn sealed(&self, aad: &[u8], plain: &[u8]) -> io::Result<Vec<u8>> {
        let mut rec = vec![0u8; REC];
        let (n, rest) = rec.split_at_mut(NONCE);
        random(n)?;
        rest[..BLOCK].copy_from_slice(plain);
        let tag = seal(&self.c, (&*n).try_into().expect("12"), aad, &mut rest[..BLOCK])?;
        rest[BLOCK..].copy_from_slice(&tag);
        Ok(rec)
    }

    /// Blocks `from..from + n` (from 1 on), decrypted.
    fn blocks(&self, from: u64, n: usize) -> io::Result<Vec<u8>> {
        let mut raw = vec![0u8; n * REC];
        self.inner.read(BLOCKS + (from - 1) * REC as u64, &mut raw).map_err(io_of)?;
        let mut out = Vec::with_capacity(n * BLOCK);
        for (i, rec) in raw.chunks_exact_mut(REC).enumerate() {
            let at = from + i as u64;
            // Never written: zeros, as redb expects of new space.
            if rec.iter().any(|b| *b != 0) && !open_block(&self.c, &aad(b'b', at), rec) {
                if !self.opening.load(Ordering::Acquire) {
                    return Err(bad("a block of the encrypted message store is damaged"));
                }
                rec.fill(0);
            }
            out.extend_from_slice(&rec[NONCE..NONCE + BLOCK]);
        }
        Ok(out)
    }

    fn plain_len(&self) -> io::Result<u64> {
        let len = self.inner.len().map_err(io_of)?;
        Ok(if len < BLOCKS { 0 } else { (1 + (len - BLOCKS) / REC as u64) * BLOCK as u64 })
    }

    fn read_plain(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        if out.is_empty() {
            return Ok(());
        }
        let b = BLOCK as u64;
        let (first, end) = (offset / b, (offset + out.len() as u64).div_ceil(b));
        if end * b > self.plain_len()? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut got = if first == 0 { self.head().plain.clone() } else { vec![] };
        let from = first.max(1);
        if end > from {
            got.extend(self.blocks(from, (end - from) as usize)?);
        }
        let skip = (offset - first * b) as usize;
        out.copy_from_slice(&got[skip..skip + out.len()]);
        Ok(())
    }

    fn write_plain(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        let b = BLOCK as u64;
        let (mut at, mut data) = (offset, data);
        if at < b && !data.is_empty() {
            let n = data.len().min((b - at) as usize);
            let mut h = self.head();
            h.plain[at as usize..at as usize + n].copy_from_slice(&data[..n]);
            self.write_head(&mut h)?;
            (at, data) = (at + n as u64, &data[n..]);
        }
        if data.is_empty() {
            return Ok(());
        }
        // redb writes whole pages; fill out the ends if it ever doesn't.
        let (first, end) = (at / b, (at + data.len() as u64).div_ceil(b));
        let whole = at % b == 0 && data.len() % BLOCK == 0;
        let mut own = vec![];
        let blocks = if whole {
            data
        } else {
            own = self.blocks(first, (end - first) as usize)?;
            let skip = (at - first * b) as usize;
            own[skip..skip + data.len()].copy_from_slice(data);
            &own[..]
        };
        let mut raw = Vec::with_capacity((end - first) as usize * REC);
        for (i, p) in blocks.chunks_exact(BLOCK).enumerate() {
            raw.extend(self.sealed(&aad(b'b', first + i as u64), p)?);
        }
        drop(own);
        self.inner.write(BLOCKS + (first - 1) * REC as u64, &raw).map_err(io_of)
    }

    fn set_plain_len(&self, len: u64) -> io::Result<()> {
        let b = BLOCK as u64;
        if len % b != 0 {
            return Err(io::Error::other("a message store's length isn't whole pages"));
        }
        self.inner.set_len(if len == 0 { b } else { BLOCKS + (len / b - 1) * REC as u64 }).map_err(io_of)
    }

    fn sync(&self) -> io::Result<()> {
        let mut h = self.head();
        self.inner.sync_data().map_err(io_of)?;
        if std::mem::take(&mut h.dirty) {
            h.durable = 1 - h.durable;
        }
        Ok(())
    }
}

fn aad(kind: u8, n: u64) -> [u8; 9] {
    let mut a = [kind; 9];
    a[1..].copy_from_slice(&n.to_le_bytes());
    a
}

fn open_block(c: &AesGcmSiv, aad: &[u8], rec: &mut [u8]) -> bool {
    let (n, rest) = rec.split_at_mut(NONCE);
    let (data, tag) = rest.split_at_mut(BLOCK);
    c.decrypt_in_place((&*n).try_into().expect("12"), aad, data, (&*tag).try_into().expect("16")).is_ok()
}

type Lock = (Bound<u64>, Bound<u64>);

impl<B: StorageBackend> StorageBackend for Sealed<B> {
    fn len(&self) -> Result<u64, BackendError> {
        Ok(self.plain_len()?)
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> Result<(), BackendError> {
        Ok(self.read_plain(offset, out)?)
    }
    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        Ok(self.set_plain_len(len)?)
    }
    fn sync_data(&self) -> Result<(), BackendError> {
        Ok(self.sync()?)
    }
    fn write(&self, offset: u64, data: &[u8]) -> Result<(), BackendError> {
        Ok(self.write_plain(offset, data)?)
    }
    fn close(&self) -> Result<(), BackendError> {
        self.inner.close()
    }
    // redb's locks are on bytes far past any file's end: the file's own.
    fn try_lock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<bool, BackendError> {
        self.inner.try_lock_range(a, b)
    }
    fn try_lock_shared_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<bool, BackendError> {
        self.inner.try_lock_shared_range(a, b)
    }
    fn lock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<(), BackendError> {
        self.inner.lock_range(a, b)
    }
    fn lock_shared_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<(), BackendError> {
        self.inner.lock_shared_range(a, b)
    }
    fn unlock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<(), BackendError> {
        self.inner.unlock_range(a, b)
    }
    fn query_lock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<bool, BackendError> {
        self.inner.query_lock_range(a, b)
    }
}

const ALL: Lock = (Bound::Unbounded, Bound::Unbounded);

fn file(path: &Path) -> io::Result<FileBackend> {
    Ok(FileBackend::new(std::fs::OpenOptions::new().read(true).write(true).open(path)?))
}

/// What redb may hold in memory of a store that's opened only to be mended
/// or checked. By itself it takes up to 1 GB, and a phone may end us for that.
pub(crate) const PASSING: usize = 32 << 20;

fn redb_with(cache: Option<usize>) -> redb::Builder {
    let mut b = Database::builder();
    if let Some(n) = cache {
        b.set_cache_size(n);
    }
    b
}

/// redb's own plain file at `path`, made if it isn't there. `cache`: at
/// most so many bytes of it in memory (none: redb's own choice).
#[cfg(not(any(test, target_arch = "wasm32")))]
pub(crate) fn plain_db(path: &Path, cache: Option<usize>) -> Result<Database, DatabaseError> {
    redb_with(cache).create(path)
}
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn plain_db(path: &Path, cache: Option<usize>) -> Result<Database, DatabaseError> {
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).map_err(|e| DatabaseError::Storage(redb::StorageError::Io(e)))?;
    redb_with(cache).create_with_backend(FileBackend::new(f))
}

/// A new, empty one at `path`, there only once whole.
fn make(path: &Path, key: &Key) -> io::Result<()> {
    let tmp = beside(path, ".tmp");
    Sealed::create(FileBackend::new(super::create_private(&tmp)?), key)?;
    std::fs::rename(&tmp, path)
}

pub fn database<B: StorageBackend>(b: Sealed<B>, cache: Option<usize>) -> Result<Database, DatabaseError> {
    let opening = b.opening.clone();
    let db = redb_with(cache).create_with_backend(b)?;
    opening.store(false, Ordering::Release);
    Ok(db)
}

/// The encrypted store at `path`, made if it isn't there.
pub(crate) fn open_db(path: &Path, key: &Key, cache: Option<usize>) -> Result<Database, DatabaseError> {
    let of = |e: io::Error| DatabaseError::Storage(redb::StorageError::Io(e));
    if super::kind(path).map_err(of)? == super::Kind::Absent {
        make(path, key).map_err(of)?;
    }
    database(Sealed::open(file(path).map_err(of)?, key).map_err(of)?, cache)
}

/// Encrypt a plain redb file's bytes (`len` of them, from `from`) into a
/// new one at `to`, on the disk when it returns. Nobody may have either
/// open. `said` hears how many bytes are done.
pub fn copy_in(mut from: impl Read, len: u64, to: &Path, key: &Key, said: &dyn Fn(u64)) -> io::Result<()> {
    make(to, key)?;
    let s = Sealed::open(file(to)?, key)?;
    s.set_plain_len(len)?;
    let mut buf = vec![0u8; 256 * BLOCK];
    let mut at = 0;
    while at < len {
        let n = ((len - at) as usize).min(buf.len());
        from.read_exact(&mut buf[..n])?;
        s.write_plain(at, &buf[..n])?;
        at += n as u64;
        super::moving::tests_stop("half")?;
        said(at);
    }
    s.sync()
}

/// An encrypted store's redb file, as plain bytes to read (a backup's, and
/// to compare). Nobody may have it open to write.
pub struct PlainBytes {
    s: Sealed<FileBackend>,
    pub len: u64,
    at: u64,
}

impl PlainBytes {
    pub fn open(path: &Path, key: &Key) -> io::Result<PlainBytes> {
        let s = Sealed::open(file(path)?, key)?;
        s.opening.store(false, Ordering::Release);
        // Held by a store that's open: its file may be changing.
        if !s.inner.try_lock_range(ALL.0, ALL.1).unwrap_or(true) {
            return Err(io::Error::new(io::ErrorKind::ResourceBusy, "the message store is open"));
        }
        let len = s.plain_len()?;
        Ok(PlainBytes { s, len, at: 0 })
    }
}

impl Drop for PlainBytes {
    fn drop(&mut self) {
        let _ = self.s.inner.close();
    }
}

impl Read for PlainBytes {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = (self.len - self.at).min(out.len() as u64).min(256 * BLOCK as u64) as usize;
        self.s.read_plain(self.at, &mut out[..n])?;
        self.at += n as u64;
        Ok(n)
    }
}
