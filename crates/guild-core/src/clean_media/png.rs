//! PNG and APNG: the picture, its frames and its colours stay, by a list;
//! text, times, EXIF and chunks of anyone's own go, and what follows the
//! end. A chunk kept is kept whole, its checksum too.

use super::{be32, exif, Plan, Res, Src};

pub(super) const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// What it takes to draw one. `CgBI` is Apple's own kind of PNG, which
/// nothing opens without it.
const NEEDED: [&[u8; 4]; 19] = [
    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"CgBI", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV", b"cLLI", b"bKGD", b"pHYs", b"acTL", b"fcTL", b"fdAT",
];
/// EXIF is a few KB; which way up is said at its start.
const MOST_EXIF: u64 = 1 << 20;

pub(super) fn plan(src: &mut Src) -> Res<Plan> {
    let mut p = Plan::default();
    p.keep(0, 8);
    let mut at = 8;
    let mut turned = false;
    loop {
        let head = src.upto(at, 8)?;
        let (Some(len), Some(kind)) = (be32(&head, 0), head.get(4..8)) else { return Ok(p) };
        let end = at + 12 + u64::from(len);
        let needed = NEEDED.iter().any(|n| n[..] == *kind);
        if end > src.len {
            // Cut short: what there is of the picture still shows.
            if matches!(kind, b"IDAT" | b"fdAT") {
                p.keep(at, src.len - at);
            }
            return Ok(p);
        }
        if needed {
            p.keep(at, end - at);
        } else if kind == b"eXIf" && !turned {
            turned = true;
            let d = exif::drawn(&src.upto(at + 8, u64::from(len).min(MOST_EXIF))?);
            if !d.plain() {
                p.put_for(src, at, end - at, chunk(b"eXIf", &d.tiff()))?;
            }
        }
        if kind == b"IEND" {
            return Ok(p);
        }
        at = end;
    }
}

pub(super) fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    [&(data.len() as u32).to_be_bytes()[..], kind, data, &crc.sum().to_be_bytes()].concat()
}
