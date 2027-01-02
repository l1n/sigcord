//! JPEG: the tables and the picture stay, with JFIF, the colour profile
//! and Adobe's colour mark; which way up goes in an EXIF block of our own.
//! Everything else goes: EXIF (its small copy of the picture, which can
//! show what was cropped away, included), XMP, IPTC, comments, and whatever
//! follows the picture, where phones put a motion photo's video, or more
//! pictures, each with a location of its own.
//!
//! Read as decoders read it, so a damaged one is followed as far as they
//! would: what isn't a marker is skipped, and one cut short in its picture
//! shows what there is of it. One cut short before that is damaged.
//!
//! Not translated: what files have in them.

use super::{exif, icc, Plan, Res, Src, Trouble};
use std::collections::BTreeMap;

const ICC: &[u8] = b"ICC_PROFILE\0";
const EXIF: &[u8] = b"Exif\0";

/// None if it only starts as one.
pub fn plan(src: &mut Src) -> Res<Option<Plan>> {
    let mut p = Plan::default();
    p.keep(0, 2);
    let mut at = 2;
    let (mut frame, mut scan, mut turned) = (false, false, false);
    let mut whose: Option<BTreeMap<u64, Vec<u8>>> = None;
    while let Some(m) = next_marker(src, at)? {
        let mark = m.0;
        at = match mark {
            // The end of the picture.
            0xD9 => {
                p.keep(m.1 - 1, 2);
                break;
            }
            // On their own, and nothing between segments.
            0x01 | 0xD0..=0xD8 => {
                at = m.1 + 1;
                continue;
            }
            _ => m.1 + 1,
        };
        let head = src.upto(at, 2)?;
        let Some(len) = super::be16(&head, 0).map(u64::from) else { break };
        let end = at + len;
        if len < 2 {
            // No segment is this short: look on from here.
            continue;
        }
        if end > src.len {
            // Cut short in its tables: nothing after it can be drawn.
            break;
        }
        let (start, data) = (m.1 - 1, at + 2);
        at = end;
        match mark {
            0xE0 => {
                let b = src.bytes(data, (len - 2).min(12))?;
                // Without its own small copy of the picture.
                if b.len() == 12 && b.starts_with(b"JFIF\0") {
                    let new = [&[0xFF, 0xE0, 0, 16][..], &b, &[0, 0]].concat();
                    p.put_for(src, start, end - start, new)?;
                }
            }
            0xE1 if !turned => {
                let b = src.bytes(data, len - 2)?;
                if b.starts_with(EXIF) {
                    // The first is the one that counts.
                    turned = true;
                    let d = exif::drawn(b.get(6..).unwrap_or(&[]));
                    if !d.plain() {
                        let t = d.tiff();
                        let new = [&[0xFF, 0xE1][..], &(t.len() as u16 + 8).to_be_bytes(), b"Exif\0\0", &t].concat();
                        p.put_for(src, start, end - start, new)?;
                    }
                }
            }
            0xE2 if !scan && src.upto(data, 12)? == ICC && len > 14 => {
                if whose.is_none() {
                    whose = Some(profile(src, start)?);
                }
                match whose.as_mut().and_then(|w| w.remove(&start)) {
                    Some(new) => {
                        p.keep(start, ICC_HEAD);
                        p.put(new);
                    }
                    None => p.keep(start, end - start),
                }
            }
            0xEE => {
                let b = src.bytes(data, (len - 2).min(12))?;
                if b.len() == 12 && b.starts_with(b"Adobe") {
                    p.put_for(src, start, end - start, [&[0xFF, 0xEE, 0, 14][..], &b].concat())?;
                }
            }
            // Frames, tables, and what goes with them.
            0xC0..=0xCF | 0xDB..=0xDF => {
                frame |= !matches!(mark, 0xC4 | 0xC8 | 0xCC | 0xDB..=0xDF);
                p.keep(start, end - start);
            }
            // The picture itself, up to the next marker.
            0xDA => {
                scan = true;
                let to = scan_end(src, end)?;
                p.keep(start, to - start);
                at = to;
            }
            _ => {}
        }
    }
    // Two bytes are little to go by: a file that only begins as one, with
    // nothing to draw, isn't one. With the third there's no doubt, and one
    // that ends before its picture begins is damaged.
    match src.upto(2, 1)? == [0xFF] {
        true if !scan => Err(Trouble::Damaged),
        sure => Ok((sure || (frame && scan)).then_some(p)),
    }
}

/// A segment's mark and length, what it is, and which part of how many.
const ICC_HEAD: u64 = 18;

/// The colour profile from the segment at `at` on, if it says whose
/// display it is: each segment's part of it, as it may go. A long one is
/// in several, now and then with others between.
fn profile(src: &mut Src, mut at: u64) -> Res<BTreeMap<u64, Vec<u8>>> {
    let (mut all, mut parts) = (vec![], vec![]);
    loop {
        let h = src.upto(at, ICC_HEAD)?;
        let len = super::be16(&h, 2).map_or(0, u64::from);
        if h.starts_with(&[0xFF, 0xFF]) {
            at += 1;
            continue;
        }
        // Up to the picture; there can't be more parts than 255.
        if h.len() as u64 != ICC_HEAD || h[0] != 0xFF || matches!(h[1], 0..=0xBF | 0xD0..=0xDA) || len < 2 || at + 2 + len > src.len || parts.len() == 255 {
            break;
        }
        if h[1] != 0xE2 || h[4..16] != *ICC || len < ICC_HEAD - 2 {
            at += 2 + len;
            continue;
        }
        let b = src.bytes(at + ICC_HEAD, len + 2 - ICC_HEAD)?;
        parts.push((at, b.len()));
        all.extend(b);
        at += 2 + len;
    }
    let mut out = BTreeMap::new();
    if let Some(new) = icc::anonymous(&all) {
        let mut rest = &new[..];
        for (at, n) in parts {
            let (here, more) = rest.split_at(n);
            out.insert(at, here.to_vec());
            rest = more;
        }
    }
    Ok(out)
}

/// What to blank in the JPEG from `at` to `end`, inside a file where
/// nothing may move: the same as [`plan`] leaves out. A segment keeps its
/// mark and its length, which every reader steps over.
pub fn notes(src: &mut Src, at: u64, end: u64) -> Res<Vec<(u64, u64)>> {
    let mut out = vec![];
    if src.upto(at, (end - at).min(2))? != [0xFF, 0xD8] {
        return Ok(out);
    }
    let mut at = at + 2;
    while let Some((mark, second)) = next_marker(src, at)?.filter(|m| m.1 < end) {
        at = second + 1;
        match mark {
            0xD9 => {
                out.push((at, end));
                break;
            }
            0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }
        let head = src.upto(at, (end - at).min(2))?;
        let Some(len) = super::be16(&head, 0).map(u64::from) else { break };
        if len < 2 {
            continue;
        }
        let (data, to) = (at + 2, at + len);
        if to > end {
            out.push((second - 1, end));
            break;
        }
        let known = src.upto(data, to.saturating_sub(data).min(12))?;
        match mark {
            // JFIF without its small copy of the picture, and Adobe's mark.
            0xE0 if known.starts_with(b"JFIF\0") => out.push((data + 14, to)),
            0xEE if known.starts_with(b"Adobe") => out.push((data + 12, to)),
            0xE2 if known == ICC => {}
            0xC0..=0xCF | 0xDA..=0xDF => {}
            _ => out.push((data, to)),
        }
        at = if mark == 0xDA { scan_end(src, to)? } else { to };
    }
    Ok(out.into_iter().filter(|(a, z)| a < z).collect())
}

/// The next marker from `at`, and where its second byte is.
fn next_marker(src: &mut Src, mut at: u64) -> Res<Option<(u8, u64)>> {
    let mut buf = [0; 4096];
    let mut last = 0;
    loop {
        let n = src.some(at, &mut buf)?;
        if n == 0 {
            return Ok(None);
        }
        for (i, b) in buf[..n].iter().enumerate() {
            if last == 0xFF && !matches!(b, 0 | 0xFF) {
                return Ok(Some((*b, at + i as u64)));
            }
            last = *b;
        }
        at += n as u64;
    }
}

/// Where the picture data from `at` ends: at the next marker that isn't
/// part of it, or the end of the file.
fn scan_end(src: &mut Src, mut at: u64) -> Res<u64> {
    let mut buf = vec![0; 1 << 16];
    let mut last = 0;
    loop {
        let n = src.some(at, &mut buf)?;
        if n == 0 {
            return Ok(src.len);
        }
        for (i, b) in buf[..n].iter().enumerate() {
            if last == 0xFF && !matches!(b, 0 | 0xD0..=0xD7 | 0xFF) {
                return Ok(at + i as u64 - 1);
            }
            last = *b;
        }
        at += n as u64;
    }
}
