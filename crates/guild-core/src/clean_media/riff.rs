//! WebP, in the RIFF chunks Windows' formats use: the picture, its frames,
//! transparency and colours stay; EXIF, XMP and anything else go, and the
//! header is mended to match.

use super::{exif, Plan, Res, Src};

/// What it takes to draw one.
const NEEDED: [&[u8; 4]; 7] = [b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF", b"ICCP"];
const HAS_EXIF: u8 = 0x08;
const HAS_XMP: u8 = 0x04;
const MOST_EXIF: u64 = 1 << 20;

fn le32(b: &[u8], at: usize) -> Option<u32> {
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
        } else {
            p.keep(a, b - a);
        }
    }
    Ok(p)
}
