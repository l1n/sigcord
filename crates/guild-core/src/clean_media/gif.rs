//! GIF: its frames, their timing, how often it loops and its colour profile
//! stay. Comments, XMP and other programs' blocks go, and what follows the
//! end.

use super::{icc, Plan, Res, Src, Trouble};

/// Programs' blocks that change how it's drawn: the loops, and a profile.
const NEEDED: [&[u8; 11]; 2] = [b"NETSCAPE2.0", b"ANIMEXTS1.0"];
const ICC: &[u8; 11] = b"ICCRGBG1012";
/// No profile is longer.
const MOST_ICC: u64 = 8 << 20;

pub(super) fn plan(src: &mut Src) -> Res<Plan> {
    let mut p = Plan::default();
    let head = src.upto(0, 13)?;
    let mut at = 13 + head.get(10).map_or(0, |f| colours(*f));
    p.keep(0, at.min(src.len));
    // A frame's timing goes with the frame it's before.
    let mut timing: Option<(u64, u64)> = None;
    let mut stray = 0;
    while at < src.len {
        let b = src.upto(at, 14)?;
        match b[0] {
            b',' => {
                let Some(f) = b.get(9) else { break };
                let end = blocks_end(src, at + 10 + colours(*f) + 1)?;
                if let Some((a, z)) = timing.take() {
                    p.keep(a, z - a);
                }
                p.keep(at, end - at);
                at = end;
            }
            b'!' => {
                let end = blocks_end(src, at + 2)?;
                match b.get(1) {
                    Some(0xF9) => timing = Some((at, end)),
                    Some(0xFF) if b.get(2) == Some(&11) && NEEDED.iter().any(|n| b.get(3..14) == Some(&n[..])) => p.keep(at, end - at),
                    Some(0xFF) if b.get(2) == Some(&11) && b.get(3..14) == Some(ICC) => match profile(src, at + 14, end)? {
                        Some(new) => {
                            p.keep(at, 14);
                            p.put(new);
                        }
                        None => p.keep(at, end - at),
                    },
                    // Text drawn as a frame, which nothing does.
                    Some(0x01) => timing = None,
                    _ => {}
                }
                at = end;
            }
            b';' => {
                p.keep(at, 1);
                break;
            }
            // Stray padding between blocks.
            0 if stray < 1000 => (at, stray) = (at + 1, stray + 1),
            _ => break,
        }
    }
    Ok(p)
}

/// The data blocks from `at` to `end` of a colour profile that says whose
/// display it is, as they may go.
fn profile(src: &mut Src, at: u64, end: u64) -> Res<Option<Vec<u8>>> {
    if end - at > MOST_ICC {
        return Err(Trouble::Damaged);
    }
    let b = src.bytes(at, end - at)?;
    let (mut all, mut rest) = (vec![], &b[..]);
    while let [n, more @ ..] = rest {
        let (here, more) = more.split_at(more.len().min((*n).into()));
        all.extend(here);
        rest = more;
    }
    Ok(icc::anonymous(&all).map(|new| new.chunks(255).flat_map(|c| [&[c.len() as u8][..], c].concat()).chain([0]).collect()))
}

/// A colour table's length, from the flags before it.
fn colours(flags: u8) -> u64 {
    if flags & 0x80 == 0 {
        return 0;
    }
    3 << ((flags & 7) + 1)
}

/// The end of the data blocks from `at`: each its length, then that many
/// bytes, up to an empty one.
fn blocks_end(src: &mut Src, mut at: u64) -> Res<u64> {
    let mut buf = vec![0; 1 << 16];
    let (mut from, mut have) = (at, 0);
    loop {
        if at >= src.len {
            return Ok(src.len);
        }
        if at >= from + have as u64 {
            (from, have) = (at, src.some(at, &mut buf)?);
            if have == 0 {
                return Ok(src.len);
            }
        }
        let n = u64::from(buf[(at - from) as usize]);
        at += 1 + n;
        if n == 0 {
            return Ok(at);
        }
    }
}
