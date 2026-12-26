//! MP4, QuickTime, 3GP and M4A: the tracks that are seen or heard stay,
//! with how they're turned, cropped and timed. What's told about the whole
//! (`udta`, `meta`: the place, the camera, the date, its software) goes,
//! but for a song's names and cover ([`super::song`]),
//! the times each part was made become 0, and tracks of anything else go
//! with all they point at: a phone logs its position (`camm`, `mebx`), an
//! action camera its GPS (`gpmd`), many the time of day (`tmcd`). Data that
//! no track that stays points at goes too ([`super::boxes`]).

use super::boxes::{self, inside, Bx, Edits};
use super::song::Song;
use super::{be16, be32, be64, icc, Res, Src, Trouble};
use std::collections::HashMap;

/// Tracks that are seen or heard: pictures and their extra planes, sound,
/// and words shown over them.
const SHOWN: [&[u8; 4]; 8] = [b"vide", b"auxv", b"pict", b"soun", b"sbtl", b"subt", b"text", b"clcp"];
const WORDS: [&[u8; 4]; 4] = [b"sbtl", b"subt", b"text", b"clcp"];

/// What each box needs of what may be in it; the rest goes.
const MOOV: &[&[u8; 4]] = &[b"mvhd", b"trak", b"mvex", b"iods", b"pssh", b"udta"];
const TRAK: &[&[u8; 4]] = &[b"tkhd", b"edts", b"tref", b"mdia", b"tapt", b"clip", b"matt", b"load", b"trgr"];
const MDIA: &[&[u8; 4]] = &[b"mdhd", b"hdlr", b"minf", b"elng"];
const MINF: &[&[u8; 4]] = &[b"vmhd", b"smhd", b"nmhd", b"sthd", b"gmhd", b"hdlr", b"dinf", b"stbl"];
const STBL: &[&[u8; 4]] = &[
    b"stsd", b"stts", b"ctts", b"cslg", b"stsc", b"stsz", b"stz2", b"stco", b"co64", b"stss", b"stps", b"stsh", b"stdp", b"padb", b"sdtp", b"sbgp", b"sgpd", b"subs", b"saiz", b"saio",
];
const MOOF: &[&[u8; 4]] = &[b"mfhd", b"traf", b"pssh"];
const TRAF: &[&[u8; 4]] = &[b"tfhd", b"tfdt", b"edts", b"trun", b"sbgp", b"sgpd", b"subs", b"saiz", b"saio", b"sdtp", b"senc"];

/// Subtitles are looked through this far for a position.
const MOST_WORDS: u64 = 8 << 20;

#[derive(Default)]
pub(super) struct Movie {
    /// Tracks that stay, by number, once the index has been read.
    stay: Option<Vec<u32>>,
    /// A sample's size where a fragment doesn't say, by track.
    sizes: HashMap<u32, u32>,
    /// The chunks of those that stay, and where each track's start.
    kept: Vec<Chunk>,
    starts: Vec<u64>,
}

/// A stretch of a track's samples: where, how long by its sizes, and the
/// most it may be. Sound in QuickTime's older ways gives a size of 1 and
/// leaves the rest to its description, so it's allowed what that says, up
/// to where the next chunk starts.
#[derive(Clone, Copy)]
struct Chunk {
    at: u64,
    len: u64,
    most: u64,
}

/// Drop what isn't in `keep`; the rest comes back.
fn sift(src: &mut Src, from: u64, to: u64, keep: &[&[u8; 4]], e: &mut Edits) -> Res<Vec<Bx>> {
    let (stay, go): (Vec<Bx>, Vec<Bx>) = inside(src, from, to)?.into_iter().partition(|b| keep.iter().any(|k| **k == b.kind));
    go.iter().for_each(|b| e.drop_box(b));
    Ok(stay)
}

fn find(all: &[Bx], kind: &[u8; 4]) -> Option<Bx> {
    all.iter().find(|b| b.kind == *kind).copied()
}

struct Track {
    at: Bx,
    id: u32,
    kind: [u8; 4],
    parts: Vec<Bx>,
    mdia: Vec<Bx>,
    minf: Vec<Bx>,
    stbl: Vec<Bx>,
}

impl Track {
    fn read(src: &mut Src, t: &Bx) -> Res<Track> {
        let within = |src: &mut Src, all: &[Bx], kind: &[u8; 4]| match find(all, kind) {
            Some(b) => inside(src, b.body, b.end),
            None => Ok(vec![]),
        };
        let parts = inside(src, t.body, t.end)?;
        let mdia = within(src, &parts, b"mdia")?;
        let minf = within(src, &mdia, b"minf")?;
        let stbl = within(src, &minf, b"stbl")?;
        let id = match find(&parts, b"tkhd") {
            Some(h) => {
                let long = src.bytes(h.body, 1)?[0] == 1;
                be32(&src.bytes(h.body + if long { 20 } else { 12 }, 4)?, 0).unwrap_or(0)
            }
            None => return Err(Trouble::Damaged),
        };
        let kind = match find(&mdia, b"hdlr") {
            Some(h) => src.bytes(h.body + 8, 4)?.try_into().expect("4"),
            None => [0; 4],
        };
        Ok(Track { at: *t, id, kind, parts, mdia, minf, stbl })
    }

    /// How many bytes `n` samples of this sound take by its description, if
    /// its sizes don't tell.
    fn described(&self, src: &mut Src) -> Res<Box<dyn Fn(u64) -> u64>> {
        let entry = match find(&self.stbl, b"stsd") {
            Some(b) if self.kind == *b"soun" => inside(src, b.body + 8, b.end)?.first().copied(),
            _ => None,
        };
        let Some(x) = entry else { return Ok(Box::new(|_| 0)) };
        // After the entry's own eight: a version, and by it, the rest.
        let d = src.bytes(x.body, x.len().min(80))?;
        let short = |at: usize| u64::from(be16(&d, at).unwrap_or(0));
        let long = |at: usize| u64::from(be32(&d, at).unwrap_or(0));
        let (per, bytes) = match short(8) {
            1 => (long(28), long(36)),
            2 => (long(60), long(56)),
            _ => (1, short(16) * short(18).max(8).div_ceil(8)),
        };
        Ok(Box::new(move |n| n.div_ceil(per.max(1)).saturating_mul(bytes)))
    }

    /// Where its samples are in the file.
    fn samples(&self, src: &mut Src) -> Res<Vec<Chunk>> {
        let table = |src: &mut Src, kind: &[u8; 4]| find(&self.stbl, kind).map(|b| src.bytes(b.body, b.len())).transpose();
        let (chunks, wide) = match (table(src, b"stco")?, table(src, b"co64")?) {
            (Some(t), _) => (t, 4),
            (None, Some(t)) => (t, 8),
            (None, None) => return Ok(vec![]),
        };
        let count = |t: &[u8], at: usize, each: usize| -> Res<usize> {
            let n = be32(t, at).ok_or(Trouble::Damaged)? as usize;
            (n <= (t.len() - at - 4) / each).then_some(n).ok_or(Trouble::Damaged)
        };
        let n = count(&chunks, 4, wide)?;
        if n == 0 {
            return Ok(vec![]);
        }
        let per = table(src, b"stsc")?.ok_or(Trouble::Damaged)?;
        let runs = count(&per, 4, 12)?;
        // Each: the first chunk (from 1) that has so many samples.
        let runs: Vec<(u32, u32)> = (0..runs).map(|i| (be32(&per, 8 + 12 * i).unwrap_or(0), be32(&per, 12 + 12 * i).unwrap_or(0))).collect();
        if runs.first().is_none_or(|r| r.0 != 1) || runs.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err(Trouble::Damaged);
        }
        let (sizes, bits) = match (table(src, b"stsz")?, table(src, b"stz2")?) {
            (Some(t), _) => (t, 32),
            (None, Some(t)) => {
                let bits = *t.get(7).ok_or(Trouble::Damaged)?;
                (t, usize::from(bits))
            }
            (None, None) => return Err(Trouble::Damaged),
        };
        let all = if bits == 32 { be32(&sizes, 4).ok_or(Trouble::Damaged)? } else { 0 };
        let listed = match (all, bits) {
            (0, 32) => count(&sizes, 8, 4)?,
            (0, 4) => (be32(&sizes, 8).ok_or(Trouble::Damaged)? as usize).min((sizes.len() - 12) * 2),
            (0, 8) => count(&sizes, 8, 1)?,
            (0, 16) => count(&sizes, 8, 2)?,
            (0, _) => return Err(Trouble::Damaged),
            _ => 0,
        };
        let size = |i: usize| -> u64 {
            match bits {
                4 => u64::from(sizes[12 + i / 2] >> if i % 2 == 0 { 4 } else { 0 } & 15),
                8 => sizes[12 + i].into(),
                16 => be16(&sizes, 12 + 2 * i).unwrap_or(0).into(),
                _ => be32(&sizes, 12 + 4 * i).unwrap_or(0).into(),
            }
        };
        let described = self.described(src)?;
        let mut out = vec![];
        let (mut run, mut next) = (0, 0usize);
        for i in 0..n {
            while runs.get(run + 1).is_some_and(|r| r.0 as usize <= i + 1) {
                run += 1;
            }
            let samples = runs[run].1 as usize;
            let len = if all > 0 {
                samples as u64 * u64::from(all)
            } else {
                let to = next.saturating_add(samples).min(listed);
                let len = (next..to).map(size).sum();
                next = to;
                len
            };
            let at = if wide == 8 { be64(&chunks, 8 + 8 * i) } else { be32(&chunks, 8 + 4 * i).map(u64::from) }.unwrap_or(0);
            let most = if all > 0 { len.max(described(samples as u64)) } else { len };
            if most > 0 && at < src.len {
                out.push(Chunk { at, len: len.min(src.len - at), most });
            }
        }
        Ok(out)
    }
}

impl Movie {
    pub fn index(&mut self, src: &mut Src, moov: &Bx, e: &mut Edits) -> Res<()> {
        let parts = inside(src, moov.body, moov.end)?;
        if find(&parts, b"cmov").is_some() || (moov.len() > 0 && find(&parts, b"mvhd").is_none()) {
            // Packed, as QuickTime once could: nobody writes it now.
            return Err(Trouble::Damaged);
        }
        let mut stay = vec![];
        // Where a dash camera's index says it put its positions, in the data
        // between the frames.
        for b in parts.iter().filter(|b| b.kind == *b"gps ") {
            for x in src.bytes(b.body, b.len())?.chunks_exact(8).skip(1) {
                let (at, len) = (be32(x, 0).unwrap_or(0).into(), be32(x, 4).unwrap_or(0));
                if src.upto(at + 4, 8)? == b"freeGPS " {
                    e.anew = true;
                    e.zero(at, (at + u64::from(len)).min(src.len));
                }
            }
        }
        for b in sift(src, moov.body, moov.end, MOOV, e)? {
            match &b.kind {
                b"mvhd" => times(src, &b, e)?,
                b"mvex" => {
                    for x in inside(src, b.body, b.end)?.iter().filter(|x| x.kind == *b"trex") {
                        let t = src.bytes(x.body, 24)?;
                        self.sizes.insert(be32(&t, 4).unwrap_or(0), be32(&t, 16).unwrap_or(0));
                    }
                }
                b"trak" => {
                    let t = Track::read(src, &b)?;
                    let told = WORDS.iter().any(|k| **k == t.kind) && has_position(src, &t)?;
                    e.anew |= told;
                    if !told && SHOWN.iter().any(|k| **k == t.kind) {
                        stay.push(t);
                    } else {
                        for c in t.samples(src)? {
                            e.zero(c.at, c.at + c.len);
                            self.starts.push(c.at);
                        }
                        e.drop_box(&t.at);
                    }
                }
                _ => {}
            }
        }
        let song = if stay.iter().any(|t| t.kind == *b"soun") && stay.iter().all(|t| t.kind == *b"soun" || WORDS.contains(&&t.kind)) { song(src, &parts)? } else { None };
        words(src, &parts, song, e)?;
        let ids: Vec<u32> = stay.iter().map(|t| t.id).collect();
        self.stay.get_or_insert_default().extend(&ids);
        for t in &stay {
            // Encrypted ones keep more in the data than their samples.
            match t.samples(src) {
                Ok(c) if find(&t.stbl, b"saio").is_none() => {
                    self.starts.extend(c.iter().map(|c| c.at));
                    self.kept.extend(c);
                }
                Ok(_) | Err(Trouble::Damaged) => e.unsure = true,
                Err(other) => return Err(other),
            }
            track(src, t, &ids, e)?;
        }
        Ok(())
    }

    /// Once all is read: what the tracks that stay use of the data.
    pub fn settle(mut self, src: &Src, e: &mut Edits) {
        self.starts.sort_unstable();
        for c in &self.kept {
            let next = self.starts.get(self.starts.partition_point(|s| *s <= c.at)).copied().unwrap_or(src.len);
            let end = c.at.saturating_add(c.most).min(next).min(src.len).max(c.at + c.len);
            e.used.push((c.at, end));
        }
    }

    /// A stretch of a video recorded in stretches.
    pub fn fragment(&mut self, src: &mut Src, moof: &Bx, e: &mut Edits) -> Res<()> {
        // On its own it can't be played, nor its tracks told apart.
        let stay = self.stay.as_ref().ok_or(Trouble::Damaged)?;
        // Where a track's data is counted from if it doesn't say: from where
        // the one before it ended. Take that one out, and nobody could tell.
        let (mut from, mut lost) = (moof.at, false);
        for t in sift(src, moof.body, moof.end, MOOF, e)?.iter().filter(|b| b.kind == *b"traf") {
            let parts = inside(src, t.body, t.end)?;
            let head = find(&parts, b"tfhd").ok_or(Trouble::Damaged)?;
            let h = src.bytes(head.body, head.len())?;
            let (flags, id) = (be32(&h, 0).ok_or(Trouble::Damaged)? & 0xFF_FFFF, be32(&h, 4).ok_or(Trouble::Damaged)?);
            let gone = !stay.contains(&id);
            // Each of these is there if its flag is.
            let mut p = 8;
            let mut field = |flag: u32, n: usize| -> Res<Option<u64>> {
                if flags & flag == 0 {
                    return Ok(None);
                }
                p += n;
                let v = if n == 8 { be64(&h, p - n) } else { be32(&h, p - n).map(u64::from) };
                v.map(Some).ok_or(Trouble::Damaged)
            };
            let base = field(1, 8)?;
            field(2, 4)?;
            field(8, 4)?;
            let each = field(0x10, 4)?.unwrap_or(self.sizes.get(&id).copied().unwrap_or(0).into());
            let base = match base {
                Some(b) => b,
                None if flags & 0x2_0000 != 0 => moof.at,
                None if lost && !gone => return Err(Trouble::Damaged),
                None => from,
            };
            from = base;
            for r in parts.iter().filter(|b| b.kind == *b"trun") {
                let b = src.bytes(r.body, r.len())?;
                let (flags, n) = (be32(&b, 0).ok_or(Trouble::Damaged)?, be32(&b, 4).ok_or(Trouble::Damaged)?);
                let mut p = 8;
                if flags & 1 != 0 {
                    let by = be32(&b, p).ok_or(Trouble::Damaged)? as i32;
                    from = base.checked_add_signed(by.into()).ok_or(Trouble::Damaged)?;
                    p += 4;
                }
                p += if flags & 4 != 0 { 4 } else { 0 };
                let row = 4 * [0x100, 0x200, 0x400, 0x800].iter().filter(|f| flags & **f != 0).count();
                let size_at = if flags & 0x100 != 0 { 4 } else { 0 };
                let len = if flags & 0x200 == 0 {
                    u64::from(n) * each
                } else {
                    let rows = b.get(p..).unwrap_or(&[]);
                    if rows.len() / row < n as usize {
                        return Err(Trouble::Damaged);
                    }
                    rows.chunks_exact(row).take(n as usize).map(|r| u64::from(be32(r, size_at).unwrap_or(0))).sum()
                };
                let end = from.saturating_add(len).min(src.len);
                if gone {
                    e.zero(from, end);
                } else if end > from {
                    e.used.push((from, end));
                }
                from = end;
            }
            if gone {
                lost = true;
                e.drop_box(t);
                continue;
            }
            e.unsure |= find(&parts, b"saio").is_some();
            sift(src, t.body, t.end, TRAF, e)?;
        }
        Ok(())
    }
}

/// What's told about a song: None if it's a recording, or if that can't be
/// followed.
fn song(src: &mut Src, moov: &[Bx]) -> Res<Option<Song>> {
    let mut s = Song::default();
    match s.read_mp4(src, moov) {
        Ok(()) => Ok(s.kept()),
        Err(Trouble::Damaged) => Ok(None),
        Err(e) => Err(e),
    }
}

/// In place of each `udta`: the song's names in the first with room for
/// them, else nothing.
fn words(src: &mut Src, moov: &[Bx], mut song: Option<Song>, e: &mut Edits) -> Res<()> {
    for b in moov.iter().filter(|b| b.kind == *b"udta") {
        let room = (b.end - b.at) as usize;
        // What's left over is an empty box, eight long at least.
        let fits = |s: &Song| Some(s.mp4()).filter(|n| n.len() == room || n.len() + 8 <= room);
        let Some(new) = song.take().and_then(|s| s.fit(fits)) else {
            e.drop_box(b);
            continue;
        };
        let end = b.at + new.len() as u64;
        // Half written, they'd be nobody's.
        e.anew |= src.bytes(b.at, new.len() as u64)? != new;
        e.put(b.at, new);
        if end < b.end {
            e.put(end, [&((b.end - end) as u32).to_be_bytes()[..], b"free"].concat());
            e.zero(end + 8, b.end);
        }
    }
    Ok(())
}

/// A track that stays, when only those in `ids` do.
fn track(src: &mut Src, t: &Track, ids: &[u32], e: &mut Edits) -> Res<()> {
    for b in sift(src, t.at.body, t.at.end, TRAK, e)? {
        match &b.kind {
            b"tkhd" => times(src, &b, e)?,
            // What it goes with: not with a track that isn't there.
            b"tref" => {
                for r in inside(src, b.body, b.end)? {
                    let to = src.bytes(r.body, r.len())?;
                    if to.chunks_exact(4).any(|id| be32(id, 0).is_some_and(|id| id > 0 && !ids.contains(&id))) {
                        e.drop_box(&r);
                    }
                }
            }
            _ => {}
        }
    }
    let within = |src: &mut Src, all: &[Bx], kind: &[u8; 4], keep, e: &mut Edits| match find(all, kind) {
        Some(b) => sift(src, b.body, b.end, keep, e),
        None => Ok(vec![]),
    };
    for b in within(src, &t.parts, b"mdia", MDIA, e)? {
        match &b.kind {
            b"mdhd" => times(src, &b, e)?,
            b"hdlr" => name(&b, e),
            _ => {}
        }
    }
    for b in within(src, &t.mdia, b"minf", MINF, e)? {
        match &b.kind {
            b"hdlr" => name(&b, e),
            // Where the samples are if in another file: a Mac's alias
            // says which disk, folder and person's.
            b"dinf" => {
                for d in inside(src, b.body, b.end)?.iter().filter(|d| d.kind == *b"dref") {
                    for x in inside(src, d.body + 8, d.end)? {
                        e.zero(x.body + 4, x.end);
                    }
                }
            }
            _ => {}
        }
    }
    for b in within(src, &t.minf, b"stbl", STBL, e)? {
        // The encoder's name and maker's code, in each picture format.
        if b.kind == *b"stsd" && t.kind == *b"vide" {
            for x in inside(src, b.body + 8, b.end)?.iter().filter(|x| x.len() >= 78) {
                e.zero(x.body + 12, x.body + 16);
                e.zero(x.body + 42, x.body + 74);
                // A display's own colours, in a recording of it.
                let mut at = x.body + 78;
                while let Some(c) = boxes::at(src, at, x.end)? {
                    if c.kind == *b"colr" && matches!(&src.upto(c.body, 4)?[..], b"prof" | b"rICC") {
                        if let Some(new) = icc::anonymous(&src.bytes(c.body + 4, c.end - c.body - 4)?) {
                            e.put(c.body + 4, new);
                        }
                    }
                    at = c.end;
                }
            }
        }
    }
    Ok(())
}

/// When it was made and changed, in a `mvhd`, `tkhd` or `mdhd`: never.
fn times(src: &mut Src, b: &Bx, e: &mut Edits) -> Res<()> {
    let n = if src.bytes(b.body, 1)?[0] == 1 { 16 } else { 8 };
    if b.len() < 4 + n {
        return Err(Trouble::Damaged);
    }
    e.zero(b.body + 4, b.body + 4 + n);
    Ok(())
}

/// A handler's maker and name ("GoPro AVC", "Core Media Video"); not its
/// kind, before them.
fn name(b: &Bx, e: &mut Edits) {
    e.zero(b.body + 12, b.end);
}

/// Subtitles some drones and dash cameras write their position in.
fn has_position(src: &mut Src, t: &Track) -> Res<bool> {
    let mut left = MOST_WORDS;
    let mut all = vec![];
    for c in t.samples(src)? {
        let n = c.len.min(left);
        all.extend(src.bytes(c.at, n)?);
        all.push(0);
        left -= n;
        if left == 0 {
            break;
        }
    }
    all.make_ascii_lowercase();
    let said = |w: &[u8]| all.windows(w.len()).any(|x| x == w);
    Ok(["gps", "latitude", "longitude"].iter().any(|w| said(w.as_bytes())))
}
