//! PNG and APNG: the picture, its frames and its colours stay, by a list;
//! text, times, EXIF and chunks of anyone's own go, and what follows the
//! end. A chunk kept is kept whole, its checksum too.
//!
//! Not translated: what files have in them.

use super::{be32, exif, icc, Plan, Res, Src};
use std::io::Read;

pub(super) const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// What it takes to draw one. `CgBI` is Apple's own kind of PNG, which
/// nothing opens without it.
const NEEDED: [&[u8; 4]; 19] = [
    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"CgBI", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV", b"cLLI", b"bKGD", b"pHYs", b"acTL", b"fcTL", b"fdAT",
];
/// EXIF is a few KB; which way up is said at its start.
const MOST_EXIF: u64 = 1 << 20;

pub fn plan(src: &mut Src) -> Res<Plan> {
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
        let whose = if kind == b"iCCP" { profile(&src.bytes(at + 8, len.into())?) } else { None };
        if let Some(new) = whose {
            p.put(new);
        } else if needed {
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

/// A colour profile that says whose display it is, as it may go: a Mac's
/// screenshots have one.
fn profile(data: &[u8]) -> Option<Vec<u8>> {
    let name = data.iter().position(|b| *b == 0)?;
    let mut old = vec![];
    // Packed, after its name and how it's packed. No profile is longer.
    flate2::read::ZlibDecoder::new(data.get(name + 2..)?).take(8 << 20).read_to_end(&mut old).ok()?;
    let new = icc::anonymous(&old)?;
    let mut packed = flate2::read::ZlibEncoder::new(&new[..], flate2::Compression::best());
    let mut out = b"ICC Profile\0\0".to_vec();
    packed.read_to_end(&mut out).ok()?;
    Some(chunk(b"iCCP", &out))
}

pub fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    [&(data.len() as u32).to_be_bytes()[..], kind, data, &crc.sum().to_be_bytes()].concat()
}
