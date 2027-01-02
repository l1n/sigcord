//! Encrypted files: AES-256-GCM-SIV (verified-garbage, the crate our
//! backups use), under a key derived for each file from the account's.
//!
//! A header, in the clear but checked with every chunk: a magic, what kind
//! it is, which key, a random salt. Then a file is chunks of at most 64
//! KiB, each its length (u32 LE, the top bit on the last), ciphertext and
//! tag; the nonce is the chunk's number and whether it's the last, so one
//! missing, moved or cut off doesn't open. A log is records written one at
//! a time, each its length, a random nonce, ciphertext and tag.
//!
//! Not translated: its errors are the log's: a damaged disk's, or a wrong key's, which
//! at_rest/words.rs says.

use super::{create_private, no_key, random, read_up_to, Key, KeyId};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use verified_garbage::aead::aes_gcm_siv::AesGcmSiv;

const MAGIC: &[u8; 15] = b"sigcord sealed1";
pub const FILE: u8 = b'F';
pub(super) const LOG: u8 = b'L';
pub const PAGES: u8 = b'D';
pub(super) const HEADER: usize = 16 + 8 + 32;
const CHUNK: usize = 64 * 1024;
const LAST: u32 = 1 << 31;
/// Signal takes no bigger message, and a log record is one in base64.
const MAX_RECORD: usize = 1 << 20;

pub fn bad(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.to_string())
}

pub fn is_sealed(head: &[u8]) -> bool {
    head.starts_with(MAGIC)
}

/// A file's first bytes, into `head`. Only a file's: something else picked
/// to send (a pipe) could keep whoever opens it waiting, and what's read
/// from it is gone.
fn peek(path: &Path, head: &mut [u8]) -> Option<usize> {
    std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    std::fs::File::open(path).and_then(|mut f| read_up_to(&mut f, head)).ok()
}

pub(super) fn file_is_sealed(path: &Path) -> bool {
    let mut head = [0u8; 15];
    peek(path, &mut head).is_some() && is_sealed(&head)
}

/// Which key a file of ours was written with.
pub fn key_of(path: &Path) -> Option<KeyId> {
    let mut head = [0u8; HEADER];
    let n = peek(path, &mut head)?;
    (n == HEADER && is_sealed(&head)).then(|| head[16..24].try_into().expect("8"))
}

/// A file's length before it was encrypted, from its length after.
pub(super) fn plain_len(len: u64) -> u64 {
    let body = len.saturating_sub(HEADER as u64);
    body.saturating_sub(body.div_ceil(CHUNK as u64 + 20) * 20)
}

/// A new header, and its file's cipher.
pub(super) fn new_header(kind: u8, key: &Key) -> io::Result<([u8; HEADER], AesGcmSiv)> {
    let mut h = [0u8; HEADER];
    h[..15].copy_from_slice(MAGIC);
    h[15] = kind;
    h[16..24].copy_from_slice(&key.id);
    random(&mut h[24..])?;
    Ok((h, cipher(key, &h)))
}

/// The cipher of the file `h` heads, if it's `kind` and our key's.
pub(super) fn open_header(h: &[u8; HEADER], kind: u8, key: &Key) -> io::Result<AesGcmSiv> {
    if !is_sealed(h) || h[15] != kind {
        return Err(bad("not one of our encrypted files"));
    }
    if h[16..24] != key.id {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "encrypted with another key"));
    }
    Ok(cipher(key, h))
}

fn cipher(key: &Key, h: &[u8; HEADER]) -> AesGcmSiv {
    AesGcmSiv::new(&key.derive("file", &h[15..])).expect("32 bytes")
}

pub fn seal(c: &AesGcmSiv, nonce: &[u8; 12], aad: &[u8], data: &mut [u8]) -> io::Result<[u8; 16]> {
    c.encrypt_in_place(nonce, aad, data).map_err(|e| io::Error::other(e.to_string()))
}

fn nonce(i: u64, last: bool) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[..8].copy_from_slice(&i.to_le_bytes());
    n[11] = last.into();
    n
}

/// Encrypts what's written to it; [`Writer::finish`] ends the file.
pub struct Writer<W: Write> {
    out: W,
    c: AesGcmSiv,
    head: [u8; HEADER],
    buf: Vec<u8>,
    i: u64,
}

impl<W: Write> Writer<W> {
    pub fn new(mut out: W, key: &Key) -> io::Result<Self> {
        let (head, c) = new_header(FILE, key)?;
        out.write_all(&head)?;
        Ok(Writer { out, c, head, buf: Vec::with_capacity(CHUNK), i: 0 })
    }

    fn emit(&mut self, last: bool) -> io::Result<()> {
        let tag = seal(&self.c, &nonce(self.i, last), &self.head, &mut self.buf)?;
        self.out.write_all(&(self.buf.len() as u32 | if last { LAST } else { 0 }).to_le_bytes())?;
        self.out.write_all(&self.buf)?;
        self.out.write_all(&tag)?;
        self.buf.clear();
        self.i += 1;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.emit(true)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

impl<W: Write> Write for Writer<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if self.buf.len() == CHUNK {
            self.emit(false)?;
        }
        let n = b.len().min(CHUNK - self.buf.len());
        self.buf.extend_from_slice(&b[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Reads one back, each chunk checked before any of it is given.
pub struct Reader<R: Read> {
    from: R,
    c: AesGcmSiv,
    head: [u8; HEADER],
    buf: Vec<u8>,
    pos: usize,
    i: u64,
    done: bool,
}

impl<R: Read> Reader<R> {
    pub fn new(mut from: R, key: &Key) -> io::Result<Self> {
        let mut head = [0u8; HEADER];
        from.read_exact(&mut head)?;
        let c = open_header(&head, FILE, key)?;
        Ok(Reader { from, c, head, buf: vec![], pos: 0, i: 0, done: false })
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.pos == self.buf.len() {
            if self.done {
                return Ok(0);
            }
            let mut len = [0u8; 4];
            self.from.read_exact(&mut len).map_err(|_| bad("an encrypted file is cut short"))?;
            let len = u32::from_le_bytes(len);
            let (last, len) = (len & LAST != 0, (len & !LAST) as usize);
            if len > CHUNK {
                return Err(bad("an encrypted file is damaged"));
            }
            self.buf.resize(len, 0);
            self.pos = 0;
            let mut tag = [0u8; 16];
            let read = self.from.read_exact(&mut self.buf).and_then(|()| self.from.read_exact(&mut tag));
            let opened = read.is_ok() && self.c.decrypt_in_place(&nonce(self.i, last), &self.head, &mut self.buf, &tag).is_ok();
            if !opened {
                self.buf.clear();
                return Err(bad("an encrypted file is damaged"));
            }
            self.i += 1;
            self.done = last;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Reads one back from anywhere in it: every chunk but the last is full,
/// so where one starts is known.
pub(super) struct Seeker {
    f: std::fs::File,
    c: AesGcmSiv,
    head: [u8; HEADER],
    len: u64,
    pos: u64,
    /// The chunk that's open, and its number.
    buf: Vec<u8>,
    i: Option<u64>,
}

impl Seeker {
    pub fn new(mut f: std::fs::File, key: &Key) -> io::Result<Self> {
        let mut head = [0u8; HEADER];
        f.read_exact(&mut head)?;
        let c = open_header(&head, FILE, key)?;
        let len = plain_len(f.metadata()?.len());
        Ok(Seeker { f, c, head, len, pos: 0, buf: vec![], i: None })
    }

    fn open_chunk(&mut self, i: u64) -> io::Result<()> {
        self.i = None;
        self.f.seek(SeekFrom::Start(HEADER as u64 + i * (CHUNK as u64 + 20)))?;
        let mut len = [0u8; 4];
        self.f.read_exact(&mut len).map_err(|_| bad("an encrypted file is cut short"))?;
        let len = u32::from_le_bytes(len);
        let (last, len) = (len & LAST != 0, (len & !LAST) as usize);
        if len > CHUNK {
            return Err(bad("an encrypted file is damaged"));
        }
        self.buf.resize(len, 0);
        let mut tag = [0u8; 16];
        self.f.read_exact(&mut self.buf).and_then(|()| self.f.read_exact(&mut tag)).map_err(|_| bad("an encrypted file is cut short"))?;
        self.c.decrypt_in_place(&nonce(i, last), &self.head, &mut self.buf, &tag).map_err(|_| bad("an encrypted file is damaged"))?;
        self.i = Some(i);
        Ok(())
    }
}

impl Read for Seeker {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len || out.is_empty() {
            return Ok(0);
        }
        let (i, from) = (self.pos / CHUNK as u64, (self.pos % CHUNK as u64) as usize);
        if self.i != Some(i) {
            self.open_chunk(i)?;
        }
        let have = self.buf.get(from..).filter(|b| !b.is_empty()).ok_or_else(|| bad("an encrypted file is damaged"))?;
        let n = out.len().min(have.len());
        out[..n].copy_from_slice(&have[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Seeker {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        };
        self.pos = at.ok_or_else(|| bad("before the start of a file"))?;
        Ok(self.pos)
    }
}

// ------------------------------------------------------------------- logs

/// Plain, a log is a line per record, as it always was.
pub fn log_add(path: &Path, key: Option<&Key>, records: &[Vec<u8>], fresh: bool) -> io::Result<()> {
    if key.is_none() && file_is_sealed(path) {
        return Err(no_key(path));
    }
    // One written the other way (or not there) can't be added to.
    let start = fresh || file_is_sealed(path) != key.is_some();
    if start {
        let old = if fresh { vec![] } else { log_read(path, key).unwrap_or_default() };
        let tmp = super::beside(path, ".new");
        let mut f = create_private(&tmp)?;
        let all: Vec<&Vec<u8>> = old.iter().chain(records).collect();
        match key {
            None => all.iter().try_for_each(|r| f.write_all(&[r, &b"\n"[..]].concat()))?,
            Some(k) => {
                let (head, c) = new_header(LOG, k)?;
                let mut out = head.to_vec();
                for r in all {
                    record(&mut out, &c, &head, r)?;
                }
                f.write_all(&out)?;
            }
        }
        return std::fs::rename(&tmp, path);
    }
    let mut out = vec![];
    if let Some(k) = key {
        let mut head = [0u8; HEADER];
        std::fs::File::open(path)?.read_exact(&mut head)?;
        let c = open_header(&head, LOG, k)?;
        for r in records {
            record(&mut out, &c, &head, r)?;
        }
    } else {
        records.iter().for_each(|r| out.extend([r, &b"\n"[..]].concat()));
    }
    std::fs::OpenOptions::new().append(true).open(path)?.write_all(&out)
}

fn record(out: &mut Vec<u8>, c: &AesGcmSiv, head: &[u8; HEADER], r: &[u8]) -> io::Result<()> {
    let mut n = [0u8; 12];
    random(&mut n)?;
    let mut data = r.to_vec();
    let tag = seal(c, &n, head, &mut data)?;
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(n);
    out.extend(data);
    out.extend(tag);
    Ok(())
}

pub fn log_read(path: &Path, key: Option<&Key>) -> io::Result<Vec<Vec<u8>>> {
    let bytes = std::fs::read(path)?;
    if !is_sealed(&bytes) {
        return Ok(bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(<[u8]>::to_vec).collect());
    }
    let head: [u8; HEADER] = bytes.get(..HEADER).ok_or_else(|| bad("an encrypted log is cut short"))?.try_into().expect("its length");
    let c = open_header(&head, LOG, key.ok_or_else(|| no_key(path))?)?;
    let (mut at, mut out) = (HEADER, vec![]);
    while let Some(len) = bytes.get(at..at + 4) {
        let len = u32::from_le_bytes(len.try_into().expect("4")) as usize;
        let Some(rec) = (len <= MAX_RECORD).then(|| bytes.get(at + 4..at + 4 + 12 + len + 16)).flatten() else { break };
        let mut data = rec[12..12 + len].to_vec();
        if c.decrypt_in_place(rec[..12].try_into().expect("12"), &head, &mut data, rec[12 + len..].try_into().expect("16")).is_err() {
            break;
        }
        out.push(data);
        at += 4 + 12 + len + 16;
    }
    Ok(out)
}
