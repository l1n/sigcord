//! Files made of boxes, each its length, its kind and its contents: MP4,
//! QuickTime and 3GP videos and recordings ([`super::movie`]), HEIC, HEIF
//! and AVIF pictures ([`super::heif`]), and JPEG XL and JPEG 2000 ones.
//!
//! Indexes in these say where in the file each frame is, so nothing moves:
//! a box that must go becomes an empty one of the same length (`free`,
//! which every reader steps over). Of the data itself (`mdat`), only what a
//! picture, or a track that's seen or heard, points at stays: a track of
//! positions is blanked, and so is what nothing points at, where some dash
//! cameras put theirs. Only what follows the last box that's needed is cut
//! off.
//!
//! Not translated: a picture's first bytes.

use super::{be32, be64, heif, movie, Piece, Plan, Res, Src, Trouble};

/// One box: where it starts, where its contents start, and its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bx {
    pub kind: [u8; 4],
    pub at: u64,
    pub body: u64,
    pub end: u64,
}

impl Bx {
    pub fn len(&self) -> u64 {
        self.end - self.body
    }
}

/// The box at `at`, inside what ends at `to`; None if there isn't one that
/// fits there.
pub fn at(src: &mut Src, at: u64, to: u64) -> Res<Option<Bx>> {
    let room = to.saturating_sub(at);
    if room < 8 {
        return Ok(None);
    }
    let h = src.bytes(at, 8)?;
    let (head, size) = match be32(&h, 0).unwrap_or(0) {
        // To the end.
        0 => (8, room),
        1 if room >= 16 => (16, be64(&src.bytes(at + 8, 8)?, 0).unwrap_or(0)),
        n => (8, n.into()),
    };
    let kind = [h[4], h[5], h[6], h[7]];
    Ok((size >= head && size <= room).then(|| Bx { kind, at, body: at + head, end: at + size }))
}

/// The boxes from `from` to `to`, which they fill. QuickTime ends some
/// lists with a few zeros: those are left. Anything else is damage.
pub fn inside(src: &mut Src, from: u64, to: u64) -> Res<Vec<Bx>> {
    let mut out = vec![];
    let mut p = from;
    while p < to {
        let head = src.upto(p, (to - p).min(8))?;
        if head.iter().take(4).all(|b| *b == 0) {
            if !src.all_zero(p, to)? {
                return Err(Trouble::Damaged);
            }
            break;
        }
        let b = at(src, p, to)?.ok_or(Trouble::Damaged)?;
        p = b.end;
        out.push(b);
    }
    Ok(out)
}

/// What's changed in a file where nothing moves.
#[derive(Default)]
pub struct Edits {
    /// New bytes over old ones, which win over `zeros`.
    puts: Vec<(u64, Vec<u8>)>,
    zeros: Vec<(u64, u64)>,
    /// Where the pictures and sound themselves are in the file.
    pub used: Vec<(u64, u64)>,
    /// Some of them couldn't be told: what nothing points at stays then.
    pub unsure: bool,
    /// Something goes for what's in it, so half blanked it wouldn't be
    /// known for what it is: the file is written anew, all or nothing.
    pub anew: bool,
}

/// Boxes that are padding already: only their contents are blanked.
const PADDING: [&[u8; 4]; 3] = [b"free", b"skip", b"wide"];

impl Edits {
    pub fn put(&mut self, at: u64, b: Vec<u8>) {
        self.puts.push((at, b));
    }

    pub fn zero(&mut self, at: u64, end: u64) {
        if end > at {
            self.zeros.push((at, end));
        }
    }

    /// `b` as padding, empty.
    pub fn drop_box(&mut self, b: &Bx) {
        if !PADDING.iter().any(|p| **p == b.kind) {
            self.put(b.at + 4, b"free".to_vec());
        }
        self.zero(b.body, b.end);
    }

    /// Blank what's from `at` to `end` but isn't `used` (sorted, and none
    /// over another).
    fn unused(&mut self, mut at: u64, end: u64, used: &[(u64, u64)]) {
        for (a, z) in used.iter().skip(used.partition_point(|u| u.1 <= at)) {
            if *a >= end {
                break;
            }
            self.zero(at, *a);
            at = at.max(*z);
        }
        self.zero(at, end);
    }

    /// The whole of it as a plan for the file's first `cut` bytes. What's
    /// as it should be already isn't a change.
    pub fn plan(mut self, src: &mut Src, cut: u64, data: Vec<(u64, u64)>) -> Res<Plan> {
        let mut all: Vec<(u64, u64, Piece)> = vec![];
        self.puts.sort_by_key(|p| p.0);
        for (at, b) in self.puts {
            let end = at + b.len() as u64;
            // Two boxes in one place: it can't be what it says.
            if end > cut || all.last().is_some_and(|l| l.1 > at) {
                return Err(Trouble::Damaged);
            }
            all.push((at, end, Piece::Put(b)));
        }
        let runs = joined(self.zeros);
        // Round the new bytes, not over them.
        let mut holes = vec![];
        let mut puts = all.iter().map(|x| (x.0, x.1)).peekable();
        for (mut a, z) in runs {
            let z = z.min(cut);
            while a < z {
                while puts.peek().is_some_and(|p| p.1 <= a) {
                    puts.next();
                }
                match puts.peek() {
                    Some(&(pa, pz)) if pa < z => {
                        if a < pa {
                            holes.push((a, pa));
                        }
                        a = pz;
                    }
                    _ => {
                        holes.push((a, z));
                        a = z;
                    }
                }
            }
        }
        for (a, z) in holes {
            if !src.all_zero(a, z)? {
                all.push((a, z, Piece::Zeros(z - a)));
            }
        }
        all.sort_by_key(|x| x.0);
        let mut p = Plan { data: (!self.anew).then_some(data), ..Plan::default() };
        let mut done = 0;
        for (a, z, piece) in all {
            p.keep(done, a - done);
            match piece {
                Piece::Put(b) => p.put_for(src, a, z - a, b)?,
                _ => p.zeros(z - a),
            }
            done = z;
        }
        p.keep(done, cut - done);
        Ok(p)
    }
}

/// Runs in order, those that touch or overlap as one.
pub fn joined(mut all: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    all.sort_unstable();
    let mut runs: Vec<(u64, u64)> = vec![];
    for (a, z) in all {
        match runs.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(z),
            _ => runs.push((a, z)),
        }
    }
    runs
}

/// QuickTime files from before `ftyp` begin with one of these.
const OLD_STARTS: [&[u8; 4]; 7] = [b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot", b"styp"];

/// JPEG XL and JPEG 2000 in boxes, and what in each is the picture. They
/// say no places in the file, so the rest is left out.
type Kept = [&'static [u8; 4]];
const JXL: (&[u8; 12], &Kept) = (b"\0\0\0\x0CJXL \r\n\x87\n", &[b"JXL ", b"ftyp", b"jxll", b"jxlc", b"jxlp", b"jxli"]);
const JP2: (&[u8; 12], &Kept) = (b"\0\0\0\x0CjP  \r\n\x87\n", &[b"jP  ", b"ftyp", b"jp2h", b"jp2c"]);

pub(super) fn is_boxes(head: &[u8]) -> bool {
    let Some(kind) = head.get(4..8) else { return false };
    let len = be32(head, 0).unwrap_or(0);
    // An old start is only two plain words: its length has to be likely too.
    kind == b"ftyp" || head.starts_with(JXL.0) || head.starts_with(JP2.0) || (OLD_STARTS.iter().any(|k| k[..] == *kind) && (len >= 8 || (len < 2 && kind == b"mdat")))
}

/// What a video, or a picture in boxes, has at its top.
const TOP: [&[u8; 4]; 10] = [b"ftyp", b"styp", b"moov", b"moof", b"mdat", b"mfra", b"sidx", b"ssix", b"pdin", b"free"];

pub fn plan(src: &mut Src) -> Res<Plan> {
    let head = src.upto(0, 12)?;
    for (start, keep) in [JXL, JP2] {
        if head.starts_with(start) {
            return leave_out(src, keep);
        }
    }
    // Canon's raw photos: what develops them has their serial number in it.
    if head.starts_with(b"\0\0\0") && head[4..] == *b"ftypcrx " {
        return Err(Trouble::Raw);
    }
    let mut e = Edits::default();
    let mut top = vec![];
    // The end of the last box that's needed, and whether the file is one
    // we know the inside of.
    let (mut cut, mut p, mut known) = (0, 0, false);
    // Where data that's cut short begins.
    let mut short = None;
    let mut movie = movie::Movie::default();
    while p < src.len {
        let Some(b) = at(src, p, src.len)? else {
            let kind = src.upto(p + 4, 4)?;
            // A recording cut off while it was written.
            if kind == b"mdat" {
                cut = src.len;
                short = Some(p + if src.upto(p, 4)? == [0, 0, 0, 1] { 16 } else { 8 });
            } else if kind == b"moov" || kind == b"meta" || kind == b"moof" {
                return Err(Trouble::Damaged);
            }
            break;
        };
        p = b.end;
        let mut needed = TOP.iter().any(|t| **t == b.kind) && b.kind != *b"free";
        match &b.kind {
            b"moov" => {
                movie.index(src, &b, &mut e)?;
                known = true;
            }
            b"moof" => {
                movie.fragment(src, &b, &mut e)?;
                known = true;
            }
            b"meta" if heif::is_picture(src, &b)? => {
                heif::plan(src, &b, &mut e)?;
                (known, needed) = (true, true);
            }
            _ => {}
        }
        if needed {
            cut = b.end;
        }
        top.push((b, needed));
    }
    if !known {
        return Err(Trouble::Damaged);
    }
    movie.settle(src, &mut e);
    let used = joined(std::mem::take(&mut e.used));
    let has_some = |b: &Bx| used.get(used.partition_point(|u| u.1 <= b.body)).is_some_and(|u| u.0 < b.end);
    let mut data = vec![];
    for (b, needed) in &mut top {
        // Data in a box of another kind, as nobody should write it.
        if b.kind == *b"mdat" || (!*needed && has_some(b)) {
            (*needed, cut) = (true, cut.max(b.end));
            data.push((b.body, b.end));
        }
    }
    data.extend(short.map(|a| (a.min(cut), cut)));
    // Pictures' bytes in no box at all, and we'd cut them off.
    if used.last().is_some_and(|u| u.1 > cut) {
        return Err(Trouble::Damaged);
    }
    if !e.unsure {
        data.iter().for_each(|(a, z)| e.unused(*a, *z, &used));
    }
    for (b, _) in top.iter().filter(|(b, needed)| !needed && b.end <= cut) {
        e.drop_box(b);
    }
    // What went with those cut off went with them.
    e.puts.retain(|p| p.0 < cut);
    e.plan(src, cut, data)
}

/// A file whose boxes can move, without those not in `keep`.
fn leave_out(src: &mut Src, keep: &Kept) -> Res<Plan> {
    let mut p = Plan::default();
    let mut from = 0;
    while let Some(b) = at(src, from, src.len)? {
        if keep.iter().any(|k| **k == b.kind) {
            p.keep(b.at, b.end - b.at);
        }
        from = b.end;
    }
    // One cut short in its picture still shows what there is.
    if matches!(&src.upto(from + 4, 4)?[..], b"jxlc" | b"jxlp" | b"jp2c") {
        p.keep(from, src.len - from);
    }
    Ok(p)
}
