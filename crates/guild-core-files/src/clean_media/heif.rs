//! HEIC, HEIF and AVIF: one picture or several (`meta`'s items), with EXIF
//! and XMP as items beside them. Those become an EXIF block that says only
//! which way up, and an empty XMP one; the pictures' own items, which way
//! they turn (`irot`, `imir`), their colours, depth and brightness maps
//! stay.
//!
//! Not translated: what files have in them.

use super::boxes::{at, inside, Bx, Edits};
use super::{be16, be32, exif, icc, Res, Src, Trouble};

/// What `meta` needs to give its pictures.
const NEEDED: [&[u8; 4]; 10] = [b"hdlr", b"pitm", b"iloc", b"iinf", b"iref", b"iprp", b"idat", b"dinf", b"grpl", b"free"];
/// Kinds of item that are pictures, or made of them.
const PICTURES: [&[u8; 4]; 13] = [b"hvc1", b"hev1", b"lhv1", b"av01", b"avc1", b"vvc1", b"jpeg", b"j2k1", b"unci", b"grid", b"iovl", b"iden", b"tmap"];
/// Properties that say when, or anything in words. The rest describe the
/// picture; one that can't be left out says so, and these don't.
const TOLD: [&[u8; 4]; 5] = [b"crtt", b"mdft", b"udes", b"altt", b"uuid"];
/// Runs of bytes that items are in: a phone's photo has about fifty.
const MOST_RUNS: usize = 1 << 20;
const EMPTY_XMP: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>";

/// Whether this `meta` is a picture's, not a note on a video.
pub(super) fn is_picture(src: &mut Src, meta: &Bx) -> Res<bool> {
    let Some(h) = at(src, meta.body + 4, meta.end)?.filter(|h| h.kind == *b"hdlr" && h.len() >= 12) else { return Ok(false) };
    Ok(src.bytes(h.body + 8, 4)? == b"pict")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Picture,
    Exif,
    Xmp,
    Other,
}

pub fn plan(src: &mut Src, meta: &Bx, e: &mut Edits) -> Res<()> {
    let parts = inside(src, meta.body + 4, meta.end)?;
    let one = |kind: &[u8; 4]| parts.iter().find(|b| b.kind == *kind).copied();
    for b in &parts {
        if !NEEDED.iter().any(|n| **n == b.kind) || b.kind == *b"free" {
            e.drop_box(b);
        }
    }
    if let Some(props) = one(b"iprp") {
        for b in inside(src, props.body, props.end)?.iter().filter(|b| b.kind == *b"ipco") {
            for p in inside(src, b.body, b.end)? {
                if TOLD.iter().any(|t| **t == p.kind) || p.kind == *b"free" {
                    e.drop_box(&p);
                }
                if p.kind == *b"colr" && matches!(&src.upto(p.body, 4)?[..], b"prof" | b"rICC") {
                    if let Some(new) = icc::anonymous(&src.bytes(p.body + 4, p.end - p.body - 4)?) {
                        e.put(p.body + 4, new);
                    }
                }
            }
        }
    }
    let Some(list) = one(b"iinf") else { return Ok(()) };
    let items = items(src, &list)?;
    let Some(places) = one(b"iloc") else { return Err(Trouble::Damaged) };
    let runs = runs(src, &places, one(b"idat"))?;
    for (id, what) in items {
        let Some((_, r)) = runs.iter().find(|r| r.0 == id) else {
            if what == What::Picture {
                continue;
            }
            // Somewhere in the file, and nothing says where.
            return Err(Trouble::Damaged);
        };
        if what == What::Picture {
            e.used.extend(r.iter().flatten());
            continue;
        }
        let r = r.as_ref().ok_or(Trouble::Damaged)?;
        for (a, z) in r {
            e.zero(*a, *z);
        }
        let Some(&(a, z)) = r.first() else { continue };
        let room = z - a;
        match what {
            // Where the block starts, after four bytes that say so.
            What::Exif if room >= 4 => {
                let b = src.upto(a, room.min(1 << 20))?;
                let skip = u64::from(be32(&b, 0).unwrap_or(0));
                let d = b.get((4 + skip).min(b.len() as u64) as usize..).map(exif::drawn).unwrap_or_default();
                let new = [&[0; 4][..], &d.tiff()].concat();
                if new.len() as u64 <= room {
                    e.put(a, new);
                }
            }
            What::Xmp if room >= EMPTY_XMP.len() as u64 => {
                let mut new = EMPTY_XMP.to_vec();
                new.resize(room.min(1 << 20) as usize, b' ');
                e.put(a, new);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Each item's number, and what it is.
fn items(src: &mut Src, list: &Bx) -> Res<Vec<(u32, What)>> {
    let skip = if src.bytes(list.body, 1)?[0] == 0 { 6 } else { 8 };
    let mut out = vec![];
    for b in inside(src, list.body + skip, list.end)?.iter().filter(|b| b.kind == *b"infe") {
        let v = src.bytes(b.body, b.len().min(4096))?;
        let version = *v.first().ok_or(Trouble::Damaged)?;
        let id = if version >= 3 { be32(&v, 4) } else { be16(&v, 4).map(u32::from) }.ok_or(Trouble::Damaged)?;
        let rest = if version >= 3 { 10 } else { 8 };
        let kind = v.get(rest..rest + 4).filter(|_| version >= 2);
        // After the kind, a name, then for a file inside, its type.
        let mut words = v.get(rest + 4..).unwrap_or(&[]).split(|b| *b == 0).skip(1);
        let what = match kind {
            Some(k) if PICTURES.iter().any(|p| p[..] == *k) => What::Picture,
            Some(b"Exif") => What::Exif,
            Some(b"mime") => match words.next() {
                Some(t) if t.starts_with(b"image/") => What::Picture,
                Some(b"application/rdf+xml") if words.next().is_none_or(|packed| packed.is_empty()) => What::Xmp,
                _ => What::Other,
            },
            _ => What::Other,
        };
        out.push((id, what));
    }
    Ok(out)
}

/// Where an item's bytes are; None if they're made from another item's.
type Runs = Option<Vec<(u64, u64)>>;

/// Where each item's bytes are.
fn runs(src: &mut Src, places: &Bx, idat: Option<Bx>) -> Res<Vec<(u32, Runs)>> {
    let b = src.bytes(places.body, places.len())?;
    let mut at = 6;
    let mut take = |n: usize| -> Res<u64> {
        let v = b.get(at..at + n).ok_or(Trouble::Damaged)?;
        at += n;
        Ok(v.iter().fold(0, |a, b| a << 8 | u64::from(*b)))
    };
    let (Some(&version), Some(&wide), Some(&more)) = (b.first(), b.get(4), b.get(5)) else { return Err(Trouble::Damaged) };
    let (offset, length, base, index) = ((wide >> 4) as usize, (wide & 15) as usize, (more >> 4) as usize, if version > 0 { (more & 15) as usize } else { 0 });
    if version > 2 || [offset, length, base, index].iter().any(|n| !matches!(n, 0 | 4 | 8)) {
        return Err(Trouble::Damaged);
    }
    let long = if version == 2 { 4 } else { 2 };
    let n = take(long)?;
    let mut total = 0;
    let mut out = vec![];
    for _ in 0..n {
        let id = take(long)? as u32;
        // In the file, in `idat`, or in another item.
        let how = if version > 0 { take(2)? & 15 } else { 0 };
        let elsewhere = take(2)? != 0;
        let from = take(base)?;
        let count = take(2)?;
        total += count as usize;
        if total > MOST_RUNS {
            return Err(Trouble::Damaged);
        }
        let within = match (how, idat) {
            (0, _) => Some((0, src.len)),
            (1, Some(d)) => Some((d.body, d.end)),
            _ => None,
        };
        let mut r = within.map(|_| vec![]);
        for _ in 0..count {
            take(index)?;
            let (o, l) = (take(offset)?, take(length)?);
            let (Some((start, end)), Some(r)) = (within, &mut r) else { continue };
            let a = start.saturating_add(from).saturating_add(o).min(end);
            // No length: all the rest.
            let z = if l == 0 { end } else { a.saturating_add(l).min(end) };
            if !elsewhere && z > a {
                r.push((a, z));
            }
        }
        out.push((id, r));
    }
    Ok(out)
}
