//! The RIFF chunks Windows' formats use. WebP: the picture, its frames,
//! transparency and colours stay; EXIF, XMP and anything else go, and the
//! header is mended to match. WAV and AVI can be long, so there nothing
//! moves: a chunk that goes becomes an empty one (`JUNK`). AIFF is the
//! Mac's WAV.

use super::boxes::Edits;
use super::song::Song;
use super::{be32, exif, icc, Plan, Res, Src, Trouble, MOST};

/// What it takes to draw one.
const NEEDED: [&[u8; 4]; 7] = [b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF", b"ICCP"];
const HAS_EXIF: u8 = 0x08;
const HAS_XMP: u8 = 0x04;
const MOST_EXIF: u64 = 1 << 20;

pub(super) fn le32(b: &[u8], at: usize) -> Option<u32> {
    super::be32(b, at).map(u32::swap_bytes)
}

pub(super) fn webp(src: &mut Src) -> Res<Plan> {
    let said = u64::from(le32(&src.bytes(4, 4)?, 0).unwrap_or(0)) + 8;
    let to = said.min(src.len);
    let mut kept: Vec<(u64, u64)> = vec![];
    // The header with its flags, and where our EXIF goes.
    let mut wide: Option<(u64, u64)> = None;
    let mut ours: Option<(usize, u64, u64, Vec<u8>)> = None;
    let mut at = 12;
    while at + 8 <= to {
        let head = src.bytes(at, 8)?;
        let len = u64::from(le32(&head, 4).unwrap_or(0));
        // Odd ones are padded, but for a last one whose padding was left out.
        let end = at + 8 + len + len % 2;
        let cut = at + 8 + len > to;
        let end = end.min(to);
        let kind = &head[..4];
        if cut && !matches!(kind, b"VP8 " | b"VP8L" | b"ANMF") {
            break;
        }
        if NEEDED.iter().any(|n| n[..] == *kind) {
            if kind == b"VP8X" && wide.is_none() && len >= 10 {
                wide = Some((at, end));
            }
            kept.push((at, end));
        } else if kind == b"EXIF" && ours.is_none() {
            let d = exif::drawn(&src.upto(at + 8, len.min(MOST_EXIF))?);
            let mut c = vec![];
            if !d.plain() {
                let t = d.tiff();
                c = [&b"EXIF"[..], &(t.len() as u32).to_le_bytes(), &t].concat();
            }
            ours = Some((kept.len(), at, end, c));
        }
        at = end;
    }
    // Only the wide header can say there's EXIF: without it there's none.
    if wide.is_none() {
        ours = None;
    }
    let ours = ours.filter(|o| !o.3.is_empty());
    let new = kept.iter().map(|(a, b)| b - a).sum::<u64>() + ours.as_ref().map_or(0, |o| o.3.len() as u64) + 4;
    // One cut short still says how long it was, less what went.
    let new = new + (said - to);
    let mut p = Plan::default();
    p.keep(0, 4);
    p.put_for(src, 4, 4, (new as u32).to_le_bytes().to_vec())?;
    p.keep(8, 4);
    for i in 0..=kept.len() {
        if let Some((_, a, b, c)) = ours.as_ref().filter(|o| o.0 == i) {
            p.put_for(src, *a, b - a, c.clone())?;
        }
        let Some(&(a, b)) = kept.get(i) else { break };
        if wide.is_some_and(|w| w.0 == a) {
            let old = src.bytes(a + 8, 1)?[0];
            let flags = old & !(HAS_EXIF | HAS_XMP) | if ours.is_some() { HAS_EXIF } else { 0 };
            p.keep(a, 8);
            p.put_for(src, a + 8, 1, vec![flags])?;
            p.keep(a + 9, b - a - 9);
        } else if let Some(new) = profile(src, a, b)? {
            let end = a + 8 + new.len() as u64;
            p.keep(a, 8);
            p.put(new);
            p.keep(end, b - end);
        } else {
            p.keep(a, b - a);
        }
    }
    Ok(p)
}

/// The colour profile in the chunk from `a` to `b`, if it says whose
/// display it is, as it may go.
fn profile(src: &mut Src, a: u64, b: u64) -> Res<Option<Vec<u8>>> {
    let head = src.bytes(a, 8.min(b - a))?;
    match head.starts_with(b"ICCP") {
        true => Ok(icc::anonymous(&src.bytes(a + 8, u64::from(le32(&head, 4).unwrap_or(0)).min(b - a - 8))?)),
        false => Ok(None),
    }
}

/// A chunk: its kind, where it starts and where its contents end (before
/// the byte that makes it even), and whether that's in the file.
#[derive(Clone, Copy)]
struct Chunk {
    kind: [u8; 4],
    at: u64,
    end: u64,
    whole: bool,
}

impl Chunk {
    fn body(&self) -> u64 {
        self.at + 8
    }

    /// Empty padding from now on.
    fn drop(&self, e: &mut Edits) {
        if self.kind != *b"JUNK" {
            e.put(self.at, b"JUNK".to_vec());
        }
        e.zero(self.body(), self.end);
    }
}

fn chunk(src: &mut Src, at: u64, to: u64) -> Res<Option<Chunk>> {
    let h = src.upto(at, to.saturating_sub(at).min(8))?;
    let (Some(kind), Some(len)) = (h.get(..4), le32(&h, 4)) else { return Ok(None) };
    let end = at + 8 + u64::from(len);
    Ok(Some(Chunk { kind: kind.try_into().unwrap_or_default(), at, end: end.min(to), whole: end <= to }))
}

/// Where what a file (or a part of one) says is its end is: its own end if
/// it says none, as in a recording cut off.
fn said_end(src: &mut Src, at: u64) -> Res<u64> {
    let said = u64::from(le32(&src.upto(at + 4, 4)?, 0).unwrap_or(0));
    Ok(if said <= 4 { src.len } else { (at + 8 + said).min(src.len) })
}

/// What a WAV needs to play. `ds64` is one longer than 4 GB's lengths.
const IN_WAV: [&[u8; 4]; 6] = [b"fmt ", b"data", b"fact", b"ds64", b"wavl", b"slnt"];

/// What kind of sound, and the sound. The recorder, dates and places
/// (`bext`, `iXML`) go; a song's names (`LIST`, `id3 `) are written again,
/// if that's what it is.
pub(super) fn wav(src: &mut Src) -> Res<Plan> {
    let mut e = Edits::default();
    // Whatever length it says: not all writers get it right, and what
    // follows the last chunk goes the same way.
    let to = src.len;
    // Still being written, or cut off then.
    let open = le32(&src.upto(4, 4)?, 0).unwrap_or(0) <= 4;
    let mut long = None;
    let (mut words, mut recording) = (vec![], false);
    let mut at = 12;
    while let Some(mut c) = chunk(src, at, to)? {
        if c.kind == *b"ds64" {
            long = src.upto(c.body() + 8, 8)?.try_into().ok().map(u64::from_le_bytes);
        }
        if c.kind == *b"data" {
            // A long one says its length elsewhere.
            let len = le32(&src.bytes(c.at + 4, 4)?, 0).unwrap_or(0);
            match (len, long) {
                (0, _) if open => c.end = src.len,
                (u32::MAX, Some(n)) => c.end = c.body().saturating_add(n).min(src.len),
                _ => c.end = (c.body() + u64::from(len)).min(src.len),
            }
        } else if !IN_WAV.iter().any(|k| **k == c.kind) {
            recording |= matches!(&c.kind, b"bext" | b"iXML");
            match &c.kind {
                b"LIST" | b"id3 " | b"ID3 " if c.whole && c.end - c.body() < MOST => words.push(c),
                _ => c.drop(&mut e),
            }
        }
        at = c.end + (c.end - c.at) % 2;
    }
    for c in words {
        let b = src.bytes(c.body(), c.end - c.body())?;
        let mut s = Song::default();
        s.recording = recording;
        s.read_id3(&b);
        s.read_info(&b);
        let new = s.kept().and_then(|s| s.fit(|s| if c.kind == *b"LIST" { s.info(b.len()) } else { s.id3(Some(b.len())) }));
        match new {
            Some(new) => {
                e.anew = true;
                e.put(c.body(), new);
            }
            None => c.drop(&mut e),
        }
    }
    e.plan(src, to, vec![])
}

/// An AIFF: what kind of sound, and the sound; a song's names as in WAV.
/// Nothing in it says where the rest is, so what goes is left out.
pub(super) fn aiff(src: &mut Src) -> Res<Plan> {
    let mut kept = vec![];
    // Whether its sound is cut short.
    let (mut names, mut short) = (None, false);
    let mut at = 12;
    loop {
        let h = src.upto(at, 8)?;
        let (Some(kind), Some(len)) = (h.get(..4), be32(&h, 4)) else { break };
        let (body, end) = (at + 8, at + 8 + u64::from(len));
        let to = (end + end % 2).min(src.len);
        if end > src.len && kind != b"SSND" {
            return Err(Trouble::Damaged);
        }
        short |= end > src.len;
        match kind {
            b"FVER" | b"COMM" | b"SSND" => kept.push((at, to)),
            b"ID3 " if u64::from(len) < MOST && names.is_none() => {
                let mut s = Song::default();
                s.read_id3(&src.bytes(body, len.into())?);
                let new = s.kept().and_then(|s| s.fit(|s| s.id3(None)));
                names = new.map(|b| [&b"ID3 "[..], &(b.len() as u32).to_be_bytes(), &b, &[0][..b.len() % 2]].concat());
            }
            _ => {}
        }
        at = to;
    }
    if short {
        // It would be taken for sound.
        names = None;
    }
    let body: u64 = 4 + kept.iter().map(|(a, z)| z - a).sum::<u64>();
    // The byte that makes it even, left out at the end.
    let odd = body % 2;
    // One longer than a length can say never was.
    let len = u32::try_from(body + odd + names.as_ref().map_or(0, |n| n.len() as u64)).map_err(|_| Trouble::Damaged)?;
    let mut p = Plan::default();
    let kind = src.bytes(8, 4)?;
    p.put_for(src, 0, 12, [&b"FORM"[..], &len.to_be_bytes(), &kind].concat())?;
    let end = kept.last().map_or(12, |k| k.1);
    kept.iter().for_each(|(a, z)| p.keep(*a, z - a));
    p.zeros(odd);
    if let Some(n) = names {
        p.put_for(src, end, (n.len() as u64).min(src.len - end), n)?;
    }
    Ok(p)
}

/// An AVI: its header and its frames. A stream that's neither seen nor
/// heard is a dash camera's words with its position: its frames are
/// blanked.
pub(super) fn avi(src: &mut Src) -> Res<Plan> {
    let mut e = Edits::default();
    let mut streams = vec![];
    let mut at = 0;
    // A long one is several, one after the other.
    while src.upto(at, 4)? == b"RIFF" {
        let to = said_end(src, at)?;
        let kind = src.upto(at + 8, 4)?;
        if kind != b"AVI " && kind != b"AVIX" {
            break;
        }
        avi_list(src, &mut e, (at + 12, to), b"RIFF", &mut streams)?;
        at = to + to % 2;
    }
    let cut = at.min(src.len);
    e.plan(src, cut, vec![])
}

/// What's in the list `of` from `from` to `to`.
fn avi_list(src: &mut Src, e: &mut Edits, (from, to): (u64, u64), of: &[u8; 4], streams: &mut Vec<bool>) -> Res<()> {
    let mut at = from;
    while let Some(c) = chunk(src, at, to)? {
        at = c.end + (c.end - c.at) % 2;
        let frames = matches!(of, b"movi" | b"rec ");
        // Only frames may be cut short.
        if !c.whole && !frames && c.kind != *b"LIST" {
            return Err(Trouble::Damaged);
        }
        if c.kind == *b"LIST" {
            let kind: [u8; 4] = src.upto(c.body(), 4)?.try_into().unwrap_or_default();
            // The frames of a recording cut off: their length was to come.
            let end = if kind == *b"movi" && c.end - c.at < 12 { to } else { c.end };
            at = at.max(end);
            let known = match of {
                b"RIFF" => matches!(&kind, b"hdrl" | b"movi"),
                b"hdrl" => matches!(&kind, b"strl" | b"odml"),
                b"movi" => kind == *b"rec ",
                _ => false,
            };
            match known && end - c.at >= 12 {
                true => avi_list(src, e, (c.body() + 4, end), &kind, streams)?,
                false => c.drop(e),
            }
            continue;
        }
        let stays = match of {
            b"RIFF" => c.kind == *b"idx1",
            b"hdrl" => c.kind == *b"avih",
            b"odml" => c.kind == *b"dmlh",
            // Its maker's own (`strd`, where Canon puts EXIF) and its name go.
            b"strl" => matches!(&c.kind, b"strh" | b"strf" | b"indx" | b"vprp"),
            _ => c.kind.starts_with(b"ix") || frame_stays(&c.kind, streams),
        };
        if c.kind == *b"strh" {
            streams.push(matches!(&src.upto(c.body(), 4)?[..], b"vids" | b"auds" | b"iavs"));
        }
        if frames && !stays && c.kind != *b"JUNK" {
            // Its place in the index stays right.
            e.zero(c.body(), c.end);
        } else if !stays {
            c.drop(e);
        }
    }
    Ok(())
}

/// Whether a frame is of a stream that stays: its kind starts with the
/// stream's number.
fn frame_stays(kind: &[u8; 4], streams: &[bool]) -> bool {
    let n = std::str::from_utf8(&kind[..2]).ok().and_then(|n| n.parse::<usize>().ok());
    n.and_then(|n| streams.get(n)).copied().unwrap_or(false)
}
