//! What a camera or phone writes into a picture, video or recording about
//! who, where, when and with what: taken out of everything we send (see
//! DESIGN.md, Taking the location out of what we send). Always, with no
//! setting, as Signal's apps and Discord do.
//!
//! Nothing is encoded again: the picture's own data goes as it is, and
//! what's round it is left out or blanked. Each format keeps a list of
//! what's needed to draw or play it, and everything else goes, so a kind
//! of note nobody here has heard of goes too. A file is known by its
//! bytes, never by its name or the type someone gave it. Files that aren't
//! pictures, video or sound (a PDF, a zip) go as they are.
//!
//! Each format's `plan` reads a file's structure and says which bytes stay
//! and what goes between them ([`Plan`]), without holding the file in
//! memory: a 100 MB video costs its index. A file that's damaged so that
//! we can't tell what's in it isn't sent ([`Trouble::Damaged`]).

mod boxes;
mod exif;
mod gif;
mod heif;
mod icc;
mod jpeg;
mod matroska;
mod movie;
mod png;
mod riff;
mod song;
mod sound;
mod tiff;

#[cfg(test)]
mod tests;

use crate::at_rest::Vault;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Why a picture or video can't go: what's in it can't be followed.
pub const DAMAGED: &str = "This file is damaged, so its location and camera details can't be taken out. It wasn't sent.";

/// Why a camera's raw photo can't go: developing it takes the maker's own
/// notes, and those have the camera's serial number among them.
pub const RAW: &str = "A camera's raw photo can't be sent without the serial number in it. Send it as a JPEG, HEIC or DNG instead.";

/// Why one can't go now: there was no writing the copy without them.
pub const NO_COPY: &str = "Couldn't make a copy of this file without its location and camera details, so it wasn't sent";

/// Why a file wasn't made ready to send.
#[derive(Debug)]
pub enum Trouble {
    /// It says it's a picture, video or recording, and its structure can't
    /// be followed.
    Damaged,
    /// A raw photo of a camera maker's own kind.
    Raw,
    /// It couldn't be read, or the copy written.
    Io(io::Error),
    /// Stopped between two steps, as asked.
    Stopped,
}

impl From<io::Error> for Trouble {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            // Shorter than it said it was.
            io::ErrorKind::UnexpectedEof => Trouble::Damaged,
            _ => Trouble::Io(e),
        }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Damaged => f.write_str(DAMAGED),
            Trouble::Raw => f.write_str(RAW),
            Trouble::Io(e) => write!(f, "{NO_COPY}: {e}"),
            Trouble::Stopped => f.write_str("stopped"),
        }
    }
}

type Res<T> = Result<T, Trouble>;

/// What a file is read from.
pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// The most of a file read into memory at once: a long video's index is a
/// few MB.
const MOST: u64 = 64 << 20;
/// How much is looked through, or copied, between two looks at `halt`.
const STEP: usize = 1 << 20;
/// And blanked: little in tests, so that they stop in the middle of it.
const BLANK: usize = if cfg!(test) { 16 } else { STEP };

/// The file being looked at. Every place and length in it comes from the
/// file, so each read is checked against its end.
struct Src<'a> {
    r: &'a mut dyn ReadSeek,
    len: u64,
    /// The last little stretch read, and where it's from: structures are
    /// read a few bytes at a time.
    near: Vec<u8>,
    near_at: u64,
}

const NEAR: usize = 8 << 10;

impl<'a> Src<'a> {
    fn new(r: &'a mut dyn ReadSeek) -> io::Result<Src<'a>> {
        let len = r.seek(SeekFrom::End(0))?;
        Ok(Src { r, len, near: vec![], near_at: 0 })
    }

    /// Up to `buf`'s length from `at`: less at the end of the file.
    fn some(&mut self, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        if at >= self.len {
            return Ok(0);
        }
        if buf.len() > NEAR / 2 {
            self.r.seek(SeekFrom::Start(at))?;
            return crate::at_rest::read_up_to(&mut self.r, buf);
        }
        let want = (buf.len() as u64).min(self.len - at);
        if at < self.near_at || at + want > self.near_at + self.near.len() as u64 {
            self.near.resize(NEAR, 0);
            self.r.seek(SeekFrom::Start(at))?;
            let n = crate::at_rest::read_up_to(&mut self.r, &mut self.near)?;
            self.near.truncate(n);
            self.near_at = at;
        }
        let have = &self.near[((at - self.near_at) as usize).min(self.near.len())..];
        let n = have.len().min(buf.len());
        buf[..n].copy_from_slice(&have[..n]);
        Ok(n)
    }

    /// Exactly `n` bytes from `at`.
    fn bytes(&mut self, at: u64, n: u64) -> Res<Vec<u8>> {
        if n > MOST || at.checked_add(n).is_none_or(|end| end > self.len) {
            return Err(Trouble::Damaged);
        }
        let mut b = vec![0; n as usize];
        match self.some(at, &mut b)? == b.len() {
            true => Ok(b),
            false => Err(Trouble::Damaged),
        }
    }

    /// Up to `n` bytes from `at`, fewer at the end.
    fn upto(&mut self, at: u64, n: u64) -> Res<Vec<u8>> {
        match self.len.saturating_sub(at) {
            0 => Ok(vec![]),
            left => self.bytes(at, n.min(left)),
        }
    }

    fn all_zero(&mut self, at: u64, end: u64) -> Res<bool> {
        let mut buf = vec![0; (end - at).min(1 << 16) as usize];
        let mut at = at;
        while at < end {
            let n = (end - at).min(buf.len() as u64) as usize;
            if self.some(at, &mut buf[..n])? != n {
                return Err(Trouble::Damaged);
            }
            if buf[..n].iter().any(|b| *b != 0) {
                return Ok(false);
            }
            at += n as u64;
        }
        Ok(true)
    }
}

/// A run of the new file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    /// The old one's bytes, from `at`.
    Keep { at: u64, len: u64 },
    Put(Vec<u8>),
    Zeros(u64),
}

impl Piece {
    fn len(&self) -> u64 {
        match self {
            Piece::Keep { len, .. } | Piece::Zeros(len) => *len,
            Piece::Put(b) => b.len() as u64,
        }
    }
}

/// A file as it may go: which of its bytes stay, and what's between them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pieces: Vec<Piece>,
    /// Where the file's data is, apart from its index, if it can be changed
    /// where it is.
    data: Option<Vec<(u64, u64)>>,
}

impl Plan {
    fn keep(&mut self, at: u64, len: u64) {
        if len == 0 {
            return;
        }
        if let Some(Piece::Keep { at: a, len: l }) = self.pieces.last_mut() {
            if *a + *l == at {
                *l += len;
                return;
            }
        }
        self.pieces.push(Piece::Keep { at, len });
    }

    fn put(&mut self, b: Vec<u8>) {
        if !b.is_empty() {
            self.pieces.push(Piece::Put(b));
        }
    }

    /// `b` in place of the old file's `old` bytes at `at`: kept, if that's
    /// what they are.
    fn put_for(&mut self, src: &mut Src, at: u64, old: u64, b: Vec<u8>) -> Res<()> {
        if old == b.len() as u64 && src.bytes(at, old)? == b {
            self.keep(at, old);
        } else {
            self.put(b);
        }
        Ok(())
    }

    fn zeros(&mut self, n: u64) {
        if n > 0 {
            self.pieces.push(Piece::Zeros(n));
        }
    }

    /// None if it changes nothing about a file of `len` bytes.
    fn unless_same(self, len: u64) -> Option<Plan> {
        match self.pieces.as_slice() {
            [] if len == 0 => None,
            [Piece::Keep { at: 0, len: l }] if *l == len => None,
            _ => Some(self),
        }
    }

    /// How long the new file is.
    pub fn len(&self) -> u64 {
        self.pieces.iter().map(Piece::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// What to write to change the file where it is, and where; None if
    /// it's to be written anew. The data comes first: were the index first,
    /// and the app killed after it, nothing would say any more that there
    /// are positions in the data, or where, and the next try would send
    /// them. What's changed in the index is blanked again however far it
    /// got (`free` boxes always are).
    fn in_place(&self) -> Option<[Vec<(u64, &Piece)>; 2]> {
        let data = self.data.as_ref()?;
        let mut at = 0;
        let mut out = [vec![], vec![]];
        for p in &self.pieces {
            match p {
                Piece::Keep { at: a, .. } if *a != at => return None,
                Piece::Keep { .. } => {}
                _ => out[usize::from(!data.iter().any(|(a, z)| *a <= at && at < *z))].push((at, p)),
            }
            at += p.len();
        }
        Some(out)
    }

    fn write(&self, src: &mut Src, out: &mut dyn Write, halt: &dyn Fn() -> bool) -> Res<()> {
        let mut buf = vec![0; STEP];
        for p in &self.pieces {
            let (mut at, mut left) = match p {
                Piece::Put(b) => {
                    out.write_all(b)?;
                    continue;
                }
                Piece::Keep { at, len } => (Some(*at), *len),
                Piece::Zeros(n) => {
                    buf.fill(0);
                    (None, *n)
                }
            };
            while left > 0 {
                if halt() {
                    return Err(Trouble::Stopped);
                }
                let n = left.min(STEP as u64) as usize;
                if let Some(a) = &mut at {
                    if src.some(*a, &mut buf[..n])? != n {
                        return Err(Trouble::Damaged);
                    }
                    *a += n as u64;
                }
                out.write_all(&buf[..n])?;
                left -= n as u64;
            }
        }
        Ok(())
    }

    /// Change `f`, which the plan was made for, where it is: `steps` in
    /// their order, the first lot on the disk before the second is begun.
    fn patch(&self, steps: [Vec<(u64, &Piece)>; 2], f: &mut std::fs::File, halt: &dyn Fn() -> bool) -> Res<()> {
        let zeros = vec![0; BLANK];
        for (i, lot) in steps.iter().enumerate() {
            for (at, p) in lot {
                f.seek(SeekFrom::Start(*at))?;
                if let Piece::Put(b) = p {
                    if halt() {
                        return Err(Trouble::Stopped);
                    }
                    f.write_all(b)?;
                    continue;
                }
                let mut left = p.len();
                while left > 0 {
                    if halt() {
                        return Err(Trouble::Stopped);
                    }
                    let k = left.min(BLANK as u64);
                    f.write_all(&zeros[..k as usize])?;
                    left -= k;
                }
            }
            if i == 0 && !lot.is_empty() {
                f.sync_data()?;
            }
        }
        f.set_len(self.len())?;
        f.flush()?;
        Ok(())
    }
}

/// What takes the notes out of a file that starts like this; None for one
/// that isn't a picture, video or sound.
fn cleaner(head: &[u8]) -> Option<fn(&mut Src) -> Res<Option<Plan>>> {
    Some(match head {
        [0xFF, 0xD8, ..] => jpeg::plan,
        h if h.starts_with(png::SIGNATURE) => |s| png::plan(s).map(Some),
        h if h.starts_with(b"GIF87a") || h.starts_with(b"GIF89a") => |s| gif::plan(s).map(Some),
        h if h.starts_with(b"RIFF") && h.get(8..12) == Some(b"WEBP") => |s| riff::webp(s).map(Some),
        h if matches!(h.get(..4), Some(b"RIFF" | b"RF64" | b"BW64")) && h.get(8..12) == Some(b"WAVE") => |s| riff::wav(s).map(Some),
        h if h.starts_with(b"RIFF") && h.get(8..12) == Some(b"AVI ") => |s| riff::avi(s).map(Some),
        h if h.starts_with(b"FORM") && matches!(h.get(8..12), Some(b"AIFF" | b"AIFC")) => |s| riff::aiff(s).map(Some),
        h if h.starts_with(b"caff") => |s| sound::caf(s).map(Some),
        h if h.starts_with(b"\x1A\x45\xDF\xA3") => |s| matroska::plan(s).map(Some),
        h if h.starts_with(b"OggS") => |s| sound::ogg(s).map(Some),
        h if h.starts_with(b"fLaC") => |s| sound::flac(s).map(Some),
        h if sound::has_notes(h) || sound::may_be_mp3(h) => |s| sound::plain(s).map(Some),
        h if boxes::is_boxes(h) => |s| boxes::plan(s).map(Some),
        h if tiff::is_tiff(h) => |s| tiff::plan(s).map(Some),
        h if tiff::is_makers(h) => |_| Err(Trouble::Raw),
        _ => return None,
    })
}

/// What a file needs before it goes; None if it may go as it is.
fn plan(src: &mut Src) -> Res<Option<Plan>> {
    let p = match cleaner(&src.upto(0, 16)?) {
        Some(plan) => plan(src)?,
        None => sound::by_its_end(src)?,
    };
    Ok(p.and_then(|p| p.unless_same(src.len)))
}

/// What cleaning changes can need another look (a note inside a note);
/// more than this and something's wrong.
const PASSES: usize = 3;

/// `bytes` as they may go. They're looked at again once done, and only go
/// if there's nothing left to take out.
pub fn clean(mut bytes: Vec<u8>) -> Res<Vec<u8>> {
    for _ in 0..PASSES {
        let mut cur = io::Cursor::new(&bytes[..]);
        let mut src = Src::new(&mut cur)?;
        let Some(p) = plan(&mut src)? else { return Ok(bytes) };
        let mut out = Vec::with_capacity(p.len() as usize);
        p.write(&mut src, &mut out, &|| false)?;
        bytes = out;
    }
    match is_clean(&bytes)? {
        true => Ok(bytes),
        false => Err(Trouble::Damaged),
    }
}

/// A sticker pack's pictures, as they may go.
pub fn clean_pack(mut pack: crate::backend::StickerUpload) -> Res<crate::backend::StickerUpload> {
    for (image, _) in &mut pack.stickers {
        *image = clean(std::mem::take(image))?;
    }
    Ok(pack)
}

/// Whether there's nothing in `bytes` to take out.
pub fn is_clean(bytes: &[u8]) -> Res<bool> {
    let mut cur = io::Cursor::new(bytes);
    Ok(plan(&mut Src::new(&mut cur)?)?.is_none())
}

/// What a file that's about to go needs; None if it may go as it is.
fn plan_file(path: &Path) -> Res<Option<Plan>> {
    let mut f = crate::at_rest::open_file(path)?;
    plan(&mut Src::new(&mut f)?)
}

/// The last look at a file before a backend hands it on by its path: an
/// error unless there's nothing to take out (what core sends has been
/// through [`ready`]).
pub fn check_file(path: impl AsRef<Path>) -> Res<()> {
    let path = path.as_ref();
    // One that isn't there says nothing.
    if !crate::files::exists(path) {
        return Ok(());
    }
    match plan_file(path)? {
        None => Ok(()),
        Some(_) => Err(Trouble::Io(io::Error::other("it still has them"))),
    }
}

/// Make the file at `path` ready to go. One that's `ours` (the outbox's
/// copy) is changed where it is. Someone's own never is: if there's
/// something to take out, a copy without it is written into the folder
/// `spare` makes, under the same name, and its path comes back. `halt` is
/// asked between steps. However it was written, it's looked at again, and
/// an error comes back unless there's nothing left to take out.
pub(crate) fn ready(path: &Path, ours: bool, spare: &dyn Fn() -> PathBuf, vault: &Vault, halt: &dyn Fn() -> bool) -> Res<Option<PathBuf>> {
    // A pipe can be read once, and not looked through: copied first.
    if !std::fs::metadata(path)?.is_file() {
        let to = spare_place(path, spare)?;
        let made = (|| {
            vault.write_from(&to, &mut std::fs::File::open(path)?, false)?;
            ready(&to, true, spare, vault, halt)
        })();
        return kept(made, &to).map(|_| Some(to));
    }
    let Some(mut p) = plan_file(path)? else { return Ok(None) };
    if halt() {
        return Err(Trouble::Stopped);
    }
    if !ours {
        let to = spare_place(path, spare)?;
        let made = write_copy(&p, path, &to, vault, halt).and_then(|()| ready(&to, true, spare, vault, halt));
        return kept(made, &to).map(|_| Some(to));
    }
    for _ in 0..PASSES {
        change(&p, path, vault, halt)?;
        match plan_file(path)? {
            None => return Ok(None),
            Some(more) => p = more,
        }
    }
    Err(Trouble::Damaged)
}

/// A copy we made for the message, or no trace of it.
fn kept<T>(made: Res<T>, to: &Path) -> Res<T> {
    if made.is_err() {
        crate::outbox::remove_files(&[to.to_path_buf()]);
    }
    made
}

fn spare_place(path: &Path, spare: &dyn Fn() -> PathBuf) -> Res<PathBuf> {
    let dir = spare();
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(path.file_name().unwrap_or("file".as_ref())))
}

/// Our own file, changed: where it is if nothing moves, so that a big
/// video costs what's blanked in it, else by a new one put in its place.
fn change(p: &Plan, path: &Path, vault: &Vault, halt: &dyn Fn() -> bool) -> Res<()> {
    if let Some(steps) = p.in_place().filter(|_| !crate::at_rest::is_sealed(path)) {
        // One we may not write to (its own mode came along) is replaced.
        if let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).open(path) {
            return p.patch(steps, &mut f, halt);
        }
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // As an unfinished copy is named: swept after a crash (`outbox::settle`).
    let part = path.with_file_name(format!(".{name}.part"));
    let done = write_copy(p, path, &part, vault, halt).and_then(|()| Ok(std::fs::rename(&part, path)?));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

fn write_copy(p: &Plan, from: &Path, to: &Path, vault: &Vault, halt: &dyn Fn() -> bool) -> Res<()> {
    let mut f = crate::at_rest::open_file(from)?;
    let mut src = Src::new(&mut f)?;
    match vault.encrypts() {
        true => {
            let mut w = vault.writer(to)?;
            p.write(&mut src, &mut w, halt)?;
            w.finish()?;
        }
        false => {
            let mut w = io::BufWriter::new(crate::at_rest::create_private(to)?);
            p.write(&mut src, &mut w, halt)?;
            w.flush()?;
        }
    }
    Ok(())
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at.checked_add(8)?)?.try_into().ok()?))
}
