//! TIFF, and DNG, which is one: a phone's raw photo. Directories of tags,
//! each with its value or where that is. What draws the picture stays, by a
//! list; the entries for the rest go from the directories, and every byte
//! that nothing kept points at is blanked, so what they pointed at goes
//! too. Nothing moves, so no place has to be worked out again.
//!
//! A camera maker's own raw is a TIFF as well (NEF, ARW, CR2 …), but takes
//! the maker's notes to develop, and the serial number is among those, so
//! it isn't sent.
//!
//! Not translated: what files have in them.

use super::boxes::joined;
use super::{icc, jpeg, Plan, Res, Src, Trouble};
use std::collections::{BTreeMap, BTreeSet};

/// What it takes to draw one, first to last of each run. TIFF's own, then
/// DNG's (from 50706): how to develop it, but not the camera's serial
/// number and lens, the first file's name or whole copies of it, dates,
/// what's made for one program, or the maker's private data. EXIF, GPS,
/// XMP, IPTC, Photoshop's and maps' own aren't in it.
const NEEDED: &[(u16, u16)] = &[
    (254, 259),
    (262, 266),
    (273, 274),
    (277, 284),
    (290, 293),
    (296, 297),
    (301, 301),
    (317, 328),
    (330, 330),
    (332, 332),
    (334, 334),
    (336, 336),
    (338, 342),
    (347, 347),
    (512, 515),
    (517, 518),
    (529, 532),
    (33421, 33422),
    (34675, 34675),
    (50674, 50674),
    (50706, 50708),
    (50710, 50734),
    (50737, 50739),
    (50778, 50780),
    (50829, 50834),
    (50879, 50879),
    (50931, 50932),
    (50935, 50935),
    (50937, 50941),
    (50964, 50965),
    (50970, 50970),
    (50974, 50975),
    (50981, 50982),
    (51008, 51009),
    (51022, 51022),
    (51041, 51041),
    (51044, 51044),
    (51089, 51091),
    (51107, 51110),
    (51112, 51112),
    (51125, 51125),
    (51177, 51181),
    (52525, 52526),
    (52529, 52538),
    (52543, 52544),
    (52547, 52547),
    (52550, 52551),
    (52553, 52553),
];

const COMPRESSION: u16 = 259;
const JPEG: [u64; 3] = [6, 7, 34892];
const PHOTOMETRIC: u16 = 262;
/// Colours of which some are for a few dots at once.
const YCBCR: u64 = 6;
const SIZE: (u16, u16) = (256, 257);
const TILE_SIZE: (u16, u16) = (322, 323);
const BITS: u16 = 258;
const SAMPLES: u16 = 277;
const ROWS: u16 = 278;
const PLANES: u16 = 284;
const STRIPS: (u16, u16) = (273, 279);
const TILES: (u16, u16) = (324, 325);
/// A small JPEG, the old way: where it is and how long.
const OLD_JPEG: (u16, u16) = (513, 514);
const SUB_DIRECTORIES: u16 = 330;
const JPEG_TABLES: u16 = 347;
const PROFILE: u16 = 34675;
const COLOUR_FILTER: u16 = 33422;
const DNG_VERSION: u16 = 50706;
/// DNG wants the camera's name. Adobe's reader says this for one without.
const CAMERA: u16 = 50708;
const NO_CAMERA: &[u8] = b"Digital Negative\0";
const EXIF: u16 = 34665;
/// Directories in an entry that goes: EXIF's, GPS's and EXIF's own next.
const NOTES: [u64; 3] = [34665, 34853, 40965];
const NOTE: u16 = 37500;
/// An iPhone's note, empty. Apple's reader develops a ProRAW photo another
/// way without one, whatever it says.
const APPLES: &[u8] = b"Apple iOS\0\0\x01MM\0\0\0\0\0\0";

/// A sensor's own colours, before they're developed.
const SENSOR: [u64; 2] = [32803, 34892];
/// Leaf's, Sony's, Epson's, Samsung's, Kodak's, Nikon's and Pentax's ways
/// to store them.
const MAKERS: [u64; 9] = [99, 32767, 32769, 32770, 32772, 32867, 34713, 65000, 65535];

pub(super) fn is_tiff(head: &[u8]) -> bool {
    matches!(head, [b'I', b'I', 42 | 43, 0, ..] | [b'M', b'M', 0, 42 | 43, ..])
}

/// Raws of makers' own kinds, which aren't quite TIFFs: Panasonic and
/// Leica, Olympus, Fujifilm, Sigma, Minolta, and Canon's first.
pub(super) fn is_makers(head: &[u8]) -> bool {
    [&b"IIU\0"[..], b"IIRO", b"IIRS", b"MMOR", b"FUJIFILMCCD-RAW", b"FOVb", b"\0MRM"].iter().any(|m| head.starts_with(m)) || head.get(6..14) == Some(b"HEAPCCDR")
}

/// How this one's numbers are written: which way round, and with places of
/// eight bytes (BigTIFF) or four.
#[derive(Clone, Copy)]
struct Form {
    big: bool,
    wide: bool,
}

impl Form {
    fn n(&self, b: &[u8]) -> u64 {
        let up = |n: u64, b: &u8| n << 8 | u64::from(*b);
        if self.big { b.iter().fold(0, up) } else { b.iter().rev().fold(0, up) }
    }

    fn put(&self, n: u64, long: usize) -> Vec<u8> {
        if self.big { n.to_be_bytes()[8 - long..].to_vec() } else { n.to_le_bytes()[..long].to_vec() }
    }

    /// How long a place is.
    fn place(&self) -> usize {
        if self.wide { 8 } else { 4 }
    }

    /// How long a directory's count of entries is.
    fn count(&self) -> usize {
        if self.wide { 8 } else { 2 }
    }

    /// How long an entry is: tag, type, how many, and the value or its place.
    fn entry(&self) -> usize {
        4 + 2 * self.place()
    }
}

/// How long a value of type `kind` is; None for one nobody knows.
fn size_of(kind: u64) -> Option<u64> {
    Some(match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 | 16 | 17 | 18 => 8,
        _ => return None,
    })
}

/// A directory's entry that stays.
struct Entry {
    tag: u16,
    kind: u64,
    /// As it's written.
    raw: Vec<u8>,
    /// Where its value is, and how long.
    at: u64,
    len: u64,
}

impl Entry {
    /// Its value, as whole numbers.
    fn numbers(&self, src: &mut Src, f: Form) -> Res<Vec<u64>> {
        match self.kind {
            1 | 3 | 4 | 13 | 16 | 18 => {}
            _ => return Err(Trouble::Damaged),
        }
        let each = size_of(self.kind).unwrap_or(1) as usize;
        Ok(src.bytes(self.at, self.len)?.chunks_exact(each).map(|c| f.n(c)).collect())
    }
}

#[derive(Default)]
struct Walk {
    /// What stays, and what of that is blanked all the same.
    keep: Vec<(u64, u64)>,
    blank: Vec<(u64, u64)>,
    /// Directories written anew, by where they are.
    puts: BTreeMap<u64, Vec<u8>>,
    seen: BTreeSet<u64>,
    /// Stretches of picture, each once.
    pictures: BTreeSet<(u64, u64)>,
    /// What the entries that go point at, and the directories among that
    /// which are still to be read.
    gone: Vec<(u64, u64)>,
    notes: Vec<u64>,
    dng: bool,
    sensor: bool,
}

pub fn plan(src: &mut Src) -> Res<Plan> {
    let head = src.upto(0, 16)?;
    let f = Form { big: head.starts_with(b"M"), wide: head[2..4].contains(&43) };
    // Canon's second kind, and Phase One's.
    if head.get(8..10) == Some(b"CR") || matches!(head.get(8..12), Some(b"IIII" | b"MMMM")) {
        return Err(Trouble::Raw);
    }
    let start = if f.wide { 16 } else { 8 };
    let first = head.get(start - f.place()..start).ok_or(Trouble::Damaged)?;
    let mut w = Walk { keep: vec![(0, start as u64)], ..Walk::default() };
    let mut todo = vec![f.n(first)];
    let mut read = 0;
    while let Some(at) = todo.pop() {
        if at == 0 || !w.seen.insert(at) {
            continue;
        }
        w.directory(src, f, at, &mut todo)?;
        // Together they're no longer than the file, unless they overlap.
        read += w.puts[&at].len() as u64;
        if read > src.len {
            return Err(Trouble::Damaged);
        }
    }
    if w.sensor && !w.dng {
        return Err(Trouble::Raw);
    }
    let (mut known, mut read) = (BTreeSet::new(), 0);
    while let Some(at) = w.notes.pop() {
        if !known.insert(at) {
            continue;
        }
        let (head, each) = (f.count(), f.entry());
        let n = f.n(&src.upto(at, head as u64)?).min(1000) as usize;
        let all = src.upto(at, (head + n * each) as u64)?;
        read += all.len() as u64;
        if read > src.len + super::STEP as u64 {
            return Err(Trouble::Damaged);
        }
        let list = all.get(head..).unwrap_or(&[]).chunks_exact(each);
        // Something else, if the place was wrong.
        if at < start as u64 || list.len() < n || list.clone().any(|raw| size_of(f.n(&raw[2..4])).is_none()) {
            continue;
        }
        w.gone.push((at, at + all.len() as u64));
        list.for_each(|raw| w.goes(src, f, raw));
    }
    w.done(src)
}

impl Walk {
    /// An entry that goes, with what it points at.
    fn goes(&mut self, src: &Src, f: Form, raw: &[u8]) {
        let place = f.place();
        let len = f.n(&raw[4..4 + place]).saturating_mul(size_of(f.n(&raw[2..4])).unwrap_or(1));
        let at = f.n(&raw[4 + place..]);
        if len > place as u64 && at < src.len {
            self.gone.push((at, at.saturating_add(len).min(src.len)));
        }
        if NOTES.contains(&f.n(&raw[..2])) {
            self.notes.push(at);
        }
    }

    fn directory(&mut self, src: &mut Src, f: Form, at: u64, todo: &mut Vec<u64>) -> Res<()> {
        let n = f.n(&src.bytes(at, f.count() as u64)?);
        let (head, each, place) = (f.count(), f.entry(), f.place());
        let list = n.checked_mul(each as u64).filter(|l| *l < super::MOST).ok_or(Trouble::Damaged)? as usize;
        let all = src.bytes(at, (head + list + place) as u64)?;
        let mut kept: Vec<Entry> = vec![];
        let mut exif = None;
        for (i, raw) in all[head..head + list].chunks_exact(each).enumerate() {
            let (tag, kind, many) = (f.n(&raw[..2]) as u16, f.n(&raw[2..4]), f.n(&raw[4..4 + place]));
            // JPEG the oldest way, its tables strewn about: hardly anyone
            // wrote these, and nobody for 25 years.
            if (519..=521).contains(&tag) {
                return Err(Trouble::Damaged);
            }
            if tag == EXIF {
                exif = Some(Entry { tag, kind: 4, raw: raw.to_vec(), at: 0, len: 0 });
            }
            let size = size_of(kind).filter(|_| NEEDED.iter().any(|(a, z)| (*a..=*z).contains(&tag)));
            let Some(size) = size else {
                self.goes(src, f, raw);
                continue;
            };
            let len = many.checked_mul(size).ok_or(Trouble::Damaged)?;
            let here = at + (head + i * each + 4 + place) as u64;
            kept.push(Entry { tag, kind, raw: raw.to_vec(), at: if len <= place as u64 { here } else { f.n(&raw[4 + place..]) }, len });
        }
        if let Some(x) = exif.filter(|_| kept.iter().any(|e| e.tag == DNG_VERSION)) {
            if self.apples_note(src, f, f.n(&x.raw[4 + place..]))? {
                kept.insert(kept.partition_point(|e| e.tag < EXIF), x);
            }
        }
        // The camera's name goes where the entries that went were.
        let free = head + kept.len() * each + place;
        let mut named = false;
        if let Some(i) = kept.iter().position(|e| e.tag == CAMERA) {
            let e = &mut kept[i];
            if e.len != NO_CAMERA.len() as u64 || src.bytes(e.at, e.len)? != NO_CAMERA {
                named = free + NO_CAMERA.len() <= all.len();
                e.raw[4..].copy_from_slice(&[f.put(NO_CAMERA.len() as u64, place), f.put(at + free as u64, place)].concat());
                e.len = 0;
                if !named {
                    kept.remove(i);
                }
            }
        }
        self.picture(src, f, &kept)?;
        for e in &kept {
            if e.tag == SUB_DIRECTORIES {
                todo.extend(e.numbers(src, f)?);
            }
            // The short ones are in the entry.
            if e.len <= place as u64 {
                continue;
            }
            let end = end_of(src, e.at, e.len)?;
            if e.tag == PROFILE {
                if let Some(new) = icc::anonymous(&src.bytes(e.at, e.len)?) {
                    self.puts.insert(e.at, new);
                    continue;
                }
            }
            self.keep.push((e.at, end));
        }
        let next = &all[head + list..];
        todo.push(f.n(next));
        let mut new = f.put(kept.len() as u64, head);
        kept.iter().for_each(|e| new.extend(&e.raw));
        new.extend(next);
        if named {
            new.extend(NO_CAMERA);
        }
        new.resize(all.len(), 0);
        self.puts.insert(at, new);
        Ok(())
    }

    /// Whether an iPhone wrote the EXIF at `at`. All of it goes then but
    /// for its note, emptied ([`APPLES`]).
    fn apples_note(&mut self, src: &mut Src, f: Form, at: u64) -> Res<bool> {
        let (head, each, place) = (f.count(), f.entry(), f.place());
        let n = f.n(&src.upto(at, head as u64)?).min(1000) as usize;
        let all = src.upto(at, (head + n * each + place) as u64)?;
        if n == 0 || all.len() < head + n * each + place {
            return Ok(false);
        }
        let Some(raw) = all[head..].chunks_exact(each).take(n).find(|e| f.n(&e[..2]) == u64::from(NOTE)) else { return Ok(false) };
        let note = f.n(&raw[4 + place..]);
        if src.upto(note, 14)? != APPLES[..14] || note + APPLES.len() as u64 > src.len {
            return Ok(false);
        }
        let mut new = [&f.put(1, head)[..], &raw[..4], &f.put(APPLES.len() as u64, place), &raw[4 + place..]].concat();
        new.resize(all.len(), 0);
        self.puts.insert(at, new);
        self.puts.insert(note, APPLES.to_vec());
        Ok(true)
    }

    /// Where this directory's picture is.
    fn picture(&mut self, src: &mut Src, f: Form, kept: &[Entry]) -> Res<()> {
        let find = |tag: u16| kept.iter().find(|e| e.tag == tag);
        let mut one = |tag: u16| find(tag).map(|e| e.numbers(src, f)).transpose().map(|v| v.and_then(|v| v.first().copied()));
        let (packed, colours) = (one(COMPRESSION)?, one(PHOTOMETRIC)?);
        self.sensor |= colours.is_some_and(|c| SENSOR.contains(&c)) || packed.is_some_and(|c| MAKERS.contains(&c)) || find(COLOUR_FILTER).is_some();
        // Its picture's place is in a tag of the maker's own.
        self.sensor |= packed.is_some() && [STRIPS, TILES, OLD_JPEG].iter().all(|t| find(t.0).is_none());
        self.dng |= find(DNG_VERSION).is_some();
        let most = if matches!(packed, None | Some(1)) { self.most(src, f, kept)? } else { [u64::MAX; 2] };
        let packed = packed.is_some_and(|c| JPEG.contains(&c));
        if let Some(t) = find(JPEG_TABLES) {
            let end = end_of(src, t.at, t.len)?;
            self.blank.extend(jpeg::notes(src, t.at, end)?);
        }
        for (tag, lengths) in [STRIPS, TILES, OLD_JPEG] {
            let Some(places) = find(tag) else { continue };
            let (places, lengths) = (places.numbers(src, f)?, find(lengths).ok_or(Trouble::Damaged)?.numbers(src, f)?);
            if places.len() != lengths.len() {
                return Err(Trouble::Damaged);
            }
            for (at, len) in places.into_iter().zip(lengths) {
                // One cut short shows what there is of it. One that says
                // it's longer than it can be has something after it.
                let most = if tag == OLD_JPEG.0 { u64::MAX } else { most[usize::from(tag == TILES.0)] };
                let end = at.saturating_add(len.min(most)).min(src.len);
                if at < end && self.pictures.insert((at, end)) {
                    self.keep.push((at, end));
                    if packed || tag == OLD_JPEG.0 {
                        self.blank.extend(jpeg::notes(src, at, end)?);
                    }
                }
            }
        }
        Ok(())
    }

    /// How long a strip and a tile that aren't packed can be.
    fn most(&self, src: &mut Src, f: Form, kept: &[Entry]) -> Res<[u64; 2]> {
        let all = |src: &mut Src, tag: u16| kept.iter().find(|e| e.tag == tag).map(|e| e.numbers(src, f)).transpose();
        let mut one = |tag: u16, or: u64| all(src, tag).map(|v| v.and_then(|v| v.first().copied()).unwrap_or(or));
        let (wide, high) = (one(SIZE.0, u64::MAX)?, one(SIZE.1, u64::MAX)?);
        let tile = (one(TILE_SIZE.0, u64::MAX)?, one(TILE_SIZE.1, u64::MAX)?);
        let rows = one(ROWS, high)?.min(high);
        // Each colour in a stretch of its own, or all together.
        let (samples, apart, few) = (one(SAMPLES, 1)?, one(PLANES, 1)? == 2, one(PHOTOMETRIC, 0)? == YCBCR);
        let bits = all(src, BITS)?.filter(|b| !b.is_empty()).unwrap_or_else(|| vec![1]);
        let samples = if apart { 1 } else { samples.max(bits.len() as u64) };
        let bits = bits.into_iter().max().unwrap_or(1);
        let long = |wide: u64, rows: u64| {
            let up = |n: u64| if few { n.saturating_add(3) / 4 * 4 } else { n };
            up(wide).saturating_mul(samples).saturating_mul(bits).div_ceil(8).saturating_mul(up(rows))
        };
        Ok([long(wide, rows), long(tile.0, tile.1)])
    }

    fn done(self, src: &mut Src) -> Res<Plan> {
        let blank = joined(self.blank);
        // A picture over what a note says is its own: packed, only what
        // unpacks it could say where it ends.
        let pictures = joined(self.pictures.into_iter().collect());
        for (mut a, z) in joined(self.gone) {
            while a < z {
                // On to what isn't blanked, then to what isn't a picture's.
                match blank.get(blank.partition_point(|b| b.1 <= a)) {
                    Some(b) if b.0 <= a => a = b.1,
                    b => {
                        let end = b.map_or(z, |b| b.0.min(z));
                        if pictures.get(pictures.partition_point(|p| p.1 <= a)).is_some_and(|p| p.0 < end) {
                            return Err(Trouble::Damaged);
                        }
                        a = end;
                    }
                }
            }
        }
        // What stays, in order, around what's blanked in it.
        let mut runs: Vec<(u64, u64, Option<Vec<u8>>)> = vec![];
        for (mut a, z) in joined(self.keep) {
            let from = blank.partition_point(|b| b.1 <= a);
            for &(b, c) in blank[from..].iter().take_while(|b| b.0 < z) {
                if b > a {
                    runs.push((a, b, None));
                }
                a = a.max(c);
            }
            if a < z {
                runs.push((a, z, None));
            }
        }
        runs.extend(self.puts.into_iter().map(|(at, b)| (at, at + b.len() as u64, Some(b))));
        runs.sort_unstable_by_key(|r| r.0);
        let mut p = Plan::default();
        let mut at = 0;
        for (a, z, new) in runs {
            // A directory on top of something else.
            if a < at {
                return Err(Trouble::Damaged);
            }
            gap(&mut p, src, at, a)?;
            match new {
                Some(b) => p.put_for(src, a, z - a, b)?,
                None => p.keep(a, z - a),
            }
            at = z;
        }
        gap(&mut p, src, at, src.len)?;
        Ok(p)
    }
}

fn end_of(src: &Src, at: u64, len: u64) -> Res<u64> {
    at.checked_add(len).filter(|end| *end <= src.len).ok_or(Trouble::Damaged)
}

/// Nothing that stays points at this.
fn gap(p: &mut Plan, src: &mut Src, at: u64, end: u64) -> Res<()> {
    match at == end || src.all_zero(at, end)? {
        true => p.keep(at, end - at),
        false => p.zeros(end - at),
    }
    Ok(())
}
