//! Encrypted backups of the app's own data (Signal's are of its chats):
//! servers, settings and message history, so a new install, once linked,
//! can have them back. Never Signal's keys: those stay with the Signal
//! store, and restoring them elsewhere would clone a device.
//!
//! The file is `MAGIC`, a 32-byte salt, then chunks of at most 1 MiB, each
//! its length (u32 LE) and ChaCha20-Poly1305 ciphertext with its tag. The
//! key is HKDF-SHA256 of the 256-bit recovery key with the salt; chunk `i`'s
//! nonce is `i` (u64 LE) and a last byte of 1 on the final chunk, so
//! missing, reordered or cut-off chunks don't decrypt. Inside is a list of
//! files: name length (u16 LE), name, size (u64 LE), bytes; then a zero
//! name length.

use crate::lang::{self, Word};
use crate::{tr, word};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use verified_garbage::aead::chacha20poly1305::ChaCha20Poly1305;
use verified_garbage::hashes::sha256::Sha256;
use verified_garbage::kdf::hkdf::Hkdf;

// Not translated: what the file begins with, whatever it's called now.
pub const MAGIC: &[u8] = b"signal-guilds backup 1\n";
const CHUNK: usize = 1 << 20;
const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

fn random32() -> io::Result<[u8; 32]> {
    // The X25519 generator is our getrandom: 32 raw OS-random bytes.
    // Not translated: for us. A system without randomness runs nothing of ours.
    let k = verified_garbage::x25519::PrivateKey::generate().map_err(|e| io::Error::other(format!("no randomness: {e:?}")))?;
    Ok(*k.as_bytes())
}

/// Where a backup is written until it's whole: beside the file they chose,
/// or in `ours` where only the chosen file is ours to write, as in the
/// Mac's sandbox (docs/design/mac-store.md, The Mac's sandbox).
pub fn part_file(dest: &Path, ours: &Path) -> io::Result<(PathBuf, File)> {
    let beside = dest.with_file_name(format!("{}.part", dest.file_name().and_then(|n| n.to_str()).unwrap_or("backup")));
    match File::create(&beside) {
        Ok(f) => Ok((beside, f)),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            let part = ours.join("backup.part");
            Ok((part.clone(), File::create(&part)?))
        }
        Err(e) => Err(e),
    }
}

/// Put the whole backup where they chose. Written over it where it can't
/// be moved there: on another disk than our folder, or among files that
/// aren't ours.
pub fn put(part: &Path, dest: &Path) -> io::Result<()> {
    if std::fs::rename(part, dest).is_ok() {
        return Ok(());
    }
    std::fs::copy(part, dest)?;
    File::options().write(true).open(dest)?.sync_all()?;
    // Ours goes with its folder.
    let _ = std::fs::remove_file(part);
    Ok(())
}

/// A new recovery key: 52 letters and digits in groups of four.
pub fn new_key() -> io::Result<(String, [u8; 32])> {
    let k = random32()?;
    Ok((show_key(&k), k))
}

fn show_key(k: &[u8; 32]) -> String {
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = String::new();
    for b in k {
        bits = (bits << 8) | u32::from(*b);
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(ALPHABET[((bits >> n) & 31) as usize] as char);
        }
    }
    if n > 0 {
        out.push(ALPHABET[((bits << (5 - n)) & 31) as usize] as char);
    }
    out.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(" ")
}

/// Read a recovery key as typed: spaces, dashes and case don't matter.
pub fn parse_key(s: &str) -> Option<[u8; 32]> {
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = vec![];
    let mut count = 0;
    for c in s.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let v = ALPHABET.iter().position(|a| *a as char == c.to_ascii_lowercase())? as u32;
        bits = (bits << 5) | v;
        n += 5;
        count += 1;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    (count == 52).then_some(())?;
    out.truncate(32);
    out.try_into().ok()
}

fn cipher(key: &[u8; 32], salt: &[u8; 32]) -> ChaCha20Poly1305 {
    let mut k = [0u8; 32];
    // Not translated: the key's label.
    Hkdf::<Sha256>::new(Some(salt), key).expand(b"signal-guilds backup v1", &mut k).expect("32 bytes");
    ChaCha20Poly1305::new(&k)
}

fn nonce(i: u64, last: bool) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[..8].copy_from_slice(&i.to_le_bytes());
    n[11] = u8::from(last);
    n
}

/// Writes an encrypted backup: [`Writer::file`] for each file, then
/// [`Writer::finish`].
pub struct Writer<W: Write> {
    out: W,
    aead: ChaCha20Poly1305,
    buf: Vec<u8>,
    i: u64,
}

impl<W: Write> Writer<W> {
    pub fn new(mut out: W, key: &[u8; 32]) -> io::Result<Self> {
        let salt = random32()?;
        out.write_all(MAGIC)?;
        out.write_all(&salt)?;
        Ok(Writer { out, aead: cipher(key, &salt), buf: Vec::with_capacity(CHUNK), i: 0 })
    }

    fn emit(&mut self, last: bool) -> io::Result<()> {
        let take = self.buf.len().min(CHUNK);
        let mut data: Vec<u8> = self.buf.drain(..take).collect();
        let tag = self.aead.encrypt_in_place(&nonce(self.i, last), MAGIC, &mut data).map_err(|e| io::Error::other(format!("{e:?}")))?;
        data.extend_from_slice(&tag);
        self.out.write_all(&(data.len() as u32).to_le_bytes())?;
        self.out.write_all(&data)?;
        self.i += 1;
        Ok(())
    }

    fn put(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let room = CHUNK - self.buf.len();
            let n = room.min(bytes.len());
            self.buf.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.buf.len() == CHUNK {
                self.emit(false)?;
            }
        }
        Ok(())
    }

    /// Add a file, read from `from` (`size` bytes).
    pub fn file(&mut self, name: &str, size: u64, mut from: impl Read) -> io::Result<()> {
        if name.is_empty() || name.len() > 255 {
            // Not translated: for us, who name them all.
            return Err(io::Error::other("bad file name"));
        }
        self.put(&(name.len() as u16).to_le_bytes())?;
        self.put(name.as_bytes())?;
        self.put(&size.to_le_bytes())?;
        let mut left = size;
        let mut chunk = vec![0u8; 64 * 1024];
        while left > 0 {
            let n = from.read(&mut chunk[..left.min(64 * 1024) as usize])?;
            if n == 0 {
                return Err(io::Error::other(tr!("file shorter than its size", in "why a backup couldn't be written, after a colon")));
            }
            self.put(&chunk[..n])?;
            left -= n as u64;
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.put(&0u16.to_le_bytes())?;
        while self.buf.len() > CHUNK {
            self.emit(false)?;
        }
        self.emit(true)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

/// Why one can't be read, where there are several ways to find out.
const CUT_SHORT: Word = word!("the backup is cut short", in "why a backup can't be read, after a colon");
const DAMAGED: Word = word!("the backup is damaged", in "why a backup can't be read, after a colon");
const NOT_ONE: Word = word!("not a sigcord backup", in "why a file can't be read as a backup, after a colon");

/// The plaintext of a backup, chunk by chunk, checking each.
struct Plain<R: Read> {
    from: R,
    aead: ChaCha20Poly1305,
    buf: Vec<u8>,
    pos: usize,
    i: u64,
    done: bool,
}

impl<R: Read> Plain<R> {
    fn next_chunk(&mut self) -> io::Result<()> {
        let bad = |s: &str| io::Error::new(io::ErrorKind::InvalidData, s.to_string());
        let mut len = [0u8; 4];
        self.from.read_exact(&mut len).map_err(|_| bad(CUT_SHORT.text()))?;
        let len = u32::from_le_bytes(len) as usize;
        if !(16..=CHUNK + 16).contains(&len) {
            return Err(bad(DAMAGED.text()));
        }
        let mut data = vec![0u8; len];
        self.from.read_exact(&mut data).map_err(|_| bad(CUT_SHORT.text()))?;
        let tag: [u8; 16] = data.split_off(len - 16).try_into().expect("16");
        // Try as a middle chunk, then as the last.
        let mut tried = data.clone();
        if self.aead.decrypt_in_place(&nonce(self.i, false), MAGIC, &mut tried, &tag).is_ok() {
            data = tried;
        } else if self.aead.decrypt_in_place(&nonce(self.i, true), MAGIC, &mut data, &tag).is_ok() {
            self.done = true;
            let mut extra = [0u8; 1];
            if self.from.read(&mut extra)? != 0 {
                return Err(bad(tr!("the backup has data after its end", in "why a backup can't be read, after a colon")));
            }
        } else {
            return Err(bad(tr!("wrong recovery key, or the backup is damaged", in "why a backup can't be read, after a colon")));
        }
        self.i += 1;
        self.buf = data;
        self.pos = 0;
        Ok(())
    }
}

impl<R: Read> Read for Plain<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.pos == self.buf.len() {
            if self.done {
                return Ok(0);
            }
            self.next_chunk()?;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Read a backup: `each(name, size, reader)` for each file, in order. Only
/// returns Ok if the whole backup decrypted and was complete.
pub fn read(mut from: impl Read, key: &[u8; 32], mut each: impl FnMut(&str, u64, &mut dyn Read) -> io::Result<()>) -> io::Result<()> {
    let bad = |s: &str| io::Error::new(io::ErrorKind::InvalidData, s.to_string());
    let mut magic = vec![0u8; MAGIC.len()];
    from.read_exact(&mut magic).map_err(|_| bad(NOT_ONE.text()))?;
    if magic != MAGIC {
        return Err(bad(NOT_ONE.text()));
    }
    let mut salt = [0u8; 32];
    from.read_exact(&mut salt).map_err(|_| bad(NOT_ONE.text()))?;
    let mut p = Plain { from, aead: cipher(key, &salt), buf: vec![], pos: 0, i: 0, done: false };
    loop {
        let mut nl = [0u8; 2];
        p.read_exact(&mut nl).map_err(|e| if e.kind() == io::ErrorKind::UnexpectedEof { bad(CUT_SHORT.text()) } else { e })?;
        let nl = u16::from_le_bytes(nl) as usize;
        if nl == 0 {
            break;
        }
        let mut name = vec![0u8; nl];
        p.read_exact(&mut name)?;
        let name = String::from_utf8(name).map_err(|_| bad(tr!("bad file name", in "why a backup can't be read, after a colon: it's damaged")))?;
        let mut size = [0u8; 8];
        p.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        let mut part = (&mut p).take(size);
        each(&name, size, &mut part)?;
        // Skip whatever `each` didn't read.
        io::copy(&mut part, &mut io::sink())?;
    }
    // Everything after the end marker must be the (verified) final chunk.
    let mut rest = [0u8; 1];
    if p.read(&mut rest)? != 0 || !p.done {
        return Err(bad(DAMAGED.text()));
    }
    Ok(())
}

/// Why a restore stopped, in words: a full disk has none a person would
/// know, and the rest say it themselves.
pub fn why(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => tr!("there isn't enough free space here for what's in the backup", in "why a backup can't be restored, after a colon").into(),
        _ => e.to_string(),
    }
}

/// What the apps say of a restore that stopped. The reasons are the end of
/// a sentence, so they start small.
pub fn not_restored(e: &crate::client_error::ClientError) -> String {
    match e {
        crate::client_error::ClientError::Io(why) => tr!("Couldn't read the backup: {why}."),
        e => lang::ended(&lang::because(tr!("Couldn't restore", in "a backup, before why it can't be"), &lang::after_colon(&e.user_text(0)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder where only the chosen file is ours to write, as the Mac's
    /// sandbox has it: the backup still gets there, whole.
    #[cfg(unix)]
    #[test]
    fn a_backup_reaches_a_file_with_nothing_allowed_beside_it() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("sg-backup-{}", uuid::Uuid::new_v4().simple()));
        let (theirs, ours) = (d.join("theirs"), d.join("ours"));
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::create_dir_all(&ours).unwrap();
        let dest = theirs.join("b.sgbackup");
        std::fs::write(&dest, b"an older one, which was longer").unwrap();
        let allow = |mode| std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(mode)).unwrap();
        allow(0o555);
        let (part, mut f) = part_file(&dest, &ours).unwrap();
        assert!(part.starts_with(&ours));
        f.write_all(b"whole").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"an older one, which was longer");
        put(&part, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"whole");
        assert!(!part.exists());
        // Elsewhere, as ever: beside it, then moved over it.
        allow(0o755);
        let (part, mut f) = part_file(&dest, &ours).unwrap();
        assert_eq!(part, theirs.join("b.sgbackup.part"));
        f.write_all(b"newer").unwrap();
        put(&part, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"newer");
        assert_eq!(std::fs::read_dir(&theirs).unwrap().count(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_restore_that_stopped_is_one_sentence() {
        let full = crate::client_error::ClientError::Invalid(why(&io::ErrorKind::StorageFull.into()).into());
        assert_eq!(not_restored(&full), "Couldn't restore: there isn't enough free space here for what's in the backup.");
        assert_eq!(not_restored(&crate::client_error::ClientError::Io("no such file".into())), "Couldn't read the backup: no such file.");
    }

    /// By the app's name now: only what's in the file keeps the old one.
    #[test]
    fn a_file_that_isnt_a_backup_is_said_by_the_apps_name() {
        for file in [&b"GIF89a"[..], &[7; 100]] {
            let e = read(file, &[0; 32], |_, _, _| Ok(())).unwrap_err();
            assert_eq!(not_restored(&crate::client_error::ClientError::Invalid(why(&e).into())), "Couldn't restore: not a sigcord backup.");
        }
    }

    #[test]
    fn a_full_disk_is_said_in_words() {
        #[cfg(unix)]
        assert!(why(&io::Error::from_raw_os_error(28)).contains("free space"), "ENOSPC");
        assert!(why(&io::ErrorKind::StorageFull.into()).contains("free space"));
        assert_eq!(why(&io::Error::new(io::ErrorKind::InvalidData, "the backup is cut short")), "the backup is cut short");
    }

    #[test]
    fn round_trip_and_tampering() {
        let (shown, key) = new_key().unwrap();
        assert_eq!(shown.split(' ').count(), 13);
        assert_eq!(parse_key(&shown.to_uppercase().replace(' ', "-")), Some(key));
        assert_eq!(parse_key("abcd"), None);
        let big = vec![7u8; CHUNK * 2 + 123];
        let mut w = Writer::new(Vec::new(), &key).unwrap();
        w.file("a.json", 5, &b"hello"[..]).unwrap();
        w.file("big.bin", big.len() as u64, &big[..]).unwrap();
        let file = w.finish().unwrap();
        let mut got = vec![];
        read(&file[..], &key, |n, s, r| {
            let mut v = vec![];
            r.read_to_end(&mut v)?;
            assert_eq!(v.len() as u64, s);
            got.push((n.to_string(), v));
            Ok(())
        })
        .unwrap();
        assert_eq!(got, vec![("a.json".to_string(), b"hello".to_vec()), ("big.bin".to_string(), big)]);
        let nothing = |_: &str, _: u64, _: &mut dyn Read| Ok(());
        let (_, other) = new_key().unwrap();
        assert!(read(&file[..], &other, nothing).is_err(), "wrong key");
        assert!(read(&file[..file.len() - 100], &key, nothing).is_err(), "cut short");
        let first_chunk_end = MAGIC.len() + 32 + 4 + CHUNK + 16;
        assert!(read(&file[..first_chunk_end], &key, nothing).is_err(), "cut at a chunk boundary");
        let mut flipped = file.clone();
        flipped[MAGIC.len() + 40] ^= 1;
        assert!(read(&flipped[..], &key, nothing).is_err(), "altered");
        let mut longer = file.clone();
        longer.push(0);
        assert!(read(&longer[..], &key, nothing).is_err(), "extra data");
    }
}
