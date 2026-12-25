//! What a month's card shows (explored.rs, Recap), worked out here so that
//! it's the same picture on every device.

use super::explored::QUILT;
use std::collections::BTreeMap;

/// The part of a month's squares (zoom 15) to draw: the biggest patch, with
/// what's within about 60 km of it.
pub(super) fn patch(cells: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut bins: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for (x, y) in cells {
        *bins.entry((x >> 5, y >> 5)).or_default() += 1;
    }
    let mut best = None;
    for (at, n) in bins {
        if best.is_none_or(|(_, most)| n > most) {
            best = Some((at, n));
        }
    }
    let Some(((x, y), _)) = best else { return vec![] };
    let (cx, cy) = ((x << 5) + 16, (y << 5) + 16);
    cells.iter().copied().filter(|(x, y)| x.abs_diff(cx) <= 60 && y.abs_diff(cy) <= 60).collect()
}

/// A quilt from the month and its numbers, in words: those are on the card
/// anyway. The right half mirrors the left.
pub(super) fn quilt(seed: &str) -> Vec<(u8, u8)> {
    let mut h = seed.encode_utf16().fold(0x811C_9DC5_u64, |h, c| ((h ^ u64::from(c)) * 0x0100_0193) & 0xFFFF_FFFF);
    let mut roll = |n: u64| {
        h = (h * 1_103_515_245 + 12_345) & 0x7FFF_FFFF;
        ((h >> 12) % n) as u8
    };
    let mut out = vec![(6, 0); QUILT * QUILT];
    for y in 0..QUILT {
        for x in 0..QUILT / 2 {
            let (what, turn) = (roll(7), roll(4));
            out[y * QUILT + x] = (what, turn);
            out[y * QUILT + QUILT - 1 - x] = (what, [1, 0, 3, 2][usize::from(turn)]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_is_its_biggest_patch() {
        let far: Vec<_> = (0..9).map(|i| (100 + i, 100)).chain([(20_000, 9_000)]).collect();
        assert_eq!(patch(&far).len(), 9);
        assert!(patch(&[]).is_empty());
    }

    #[test]
    fn a_quilt_is_its_numbers() {
        let q = quilt("December 2025 1.2 km² new ground");
        assert_eq!(q, quilt("December 2025 1.2 km² new ground"));
        assert_ne!(q, quilt("December 2025 1.3 km² new ground"));
        assert!(q.len() == 64 && q.iter().all(|(what, turn)| *what < 7 && *turn < 4));
        // Mirrored: the same pieces, turned the other way.
        assert!(q.chunks(8).all(|r| (0..4).all(|x| r[x].0 == r[7 - x].0 && r[x].1 ^ 1 == r[7 - x].1)));
    }
}
