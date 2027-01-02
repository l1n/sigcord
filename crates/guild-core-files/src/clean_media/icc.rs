//! Colour profiles. Most are one everybody has, but a Mac puts its own
//! display's into every screenshot, and that says whose it is: Apple's kind
//! (`mmod`) has the display's maker, model, serial number and when it was
//! made, one made by measuring the display (DisplayCAL and the like) has
//! the serial number and the day in its name and in a list of its own. The
//! colours stay to the byte; what says whose they are is blanked, in the
//! same length, so it goes back into any file where the old one was.
//!
//! Not translated: profiles' own names.

use super::be32;

/// When it was made: no real moment.
const DATE: [u8; 12] = [0x07, 0xD0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0];

/// What the profiles everybody has are called, or begin with, in small
/// letters. Another's name is a display's or a camera's, and can be one the
/// person gave it.
const EVERYBODYS: [&str; 32] = [
    "srgb",
    "e-srgb",
    "adobe rgb",
    "adobergb",
    "display p3",
    "dci-p3",
    "dci(p3)",
    "apple rgb",
    "apple wide color",
    "generic ",
    "gimp built-in",
    "artifex",
    "urgb",
    "colormatch rgb",
    "wide gamut rgb",
    "prophoto rgb",
    "romm rgb",
    "ecirgb",
    "acescg",
    "aces ",
    "smpte",
    "pal/secam",
    "hdtv (rec",
    "itu-",
    "rec. ",
    "rec2020",
    "rec709",
    "bt.",
    "dot gain",
    "gray gamma",
    "sgray",
    "linear ",
];

/// What's about colours, and nothing else.
const COLOURS: [&[u8; 4]; 38] = [
    b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC", b"kTRC", b"aarg", b"aagg", b"aabg", b"wtpt", b"bkpt", b"chad", b"chrm", b"cicp", b"lumi", b"meas", b"view", b"tech", b"gamt",
    b"A2B0", b"A2B1", b"A2B2", b"A2B3", b"B2A0", b"B2A1", b"B2A2", b"B2A3", b"D2B0", b"D2B1", b"D2B2", b"D2B3", b"B2D0", b"B2D1", b"B2D2", b"B2D3", b"rig0", b"rig2",
];

/// So is this, but it's how to set up one display.
const SETUP: [&[u8; 4]; 4] = [b"vcgt", b"vcgp", b"ndin", b"MHC2"];

/// The words in one everybody has. More is somebody's own.
const WORDS: [&[u8; 4]; 6] = [b"desc", b"dscm", b"cprt", b"dmnd", b"dmdd", b"vued"];

/// `p` without whose display it is; None if it doesn't say.
pub(super) fn anonymous(p: &[u8]) -> Option<Vec<u8>> {
    let n = be32(p, 128).unwrap_or(0) as usize;
    let list = 132 + 12 * n.min(200);
    if p.get(36..40) != Some(b"acsp") || n > 200 || p.len() < list {
        // Nobody takes it for a profile.
        return p.iter().any(|b| *b != 0).then(|| vec![0; p.len()]);
    }
    // Displays', and cameras' and scanners'. A printer's says the paper,
    // and people who print go by that.
    if !matches!(&p[12..16], b"mntr" | b"scnr") {
        return None;
    }
    let mut tags: Vec<(&[u8], usize, &[u8])> = p[132..list]
        .chunks_exact(12)
        .filter_map(|e| {
            let at = be32(e, 4)? as usize;
            Some((&e[..4], at, p.get(at..at.checked_add(be32(e, 8)? as usize)?)?)).filter(|_| at >= list)
        })
        .collect();
    let name = tags.iter().find(|t| t.0 == b"desc").map(|t| first_words(t.2).to_lowercase()).unwrap_or_default();
    let is = |all: &[&[u8; 4]], tag: &[u8]| all.iter().any(|t| *t == tag);
    if tags.iter().all(|t| is(&COLOURS, t.0) || is(&WORDS, t.0)) && EVERYBODYS.iter().any(|e| name.trim_start().starts_with(e)) {
        return None;
    }
    // What no tag has goes too.
    let mut out = vec![0; p.len()];
    out[..list].copy_from_slice(&p[..list]);
    out[24..36].copy_from_slice(&DATE);
    // Its maker, model and kind, the program that made this, and a sum over
    // the profile.
    out[48..64].fill(0);
    out[80..100].fill(0);
    // Colours last, as tags can share a value.
    let colours = |tag: &[u8]| is(&COLOURS, tag) || is(&SETUP, tag);
    tags.sort_by_key(|t| colours(t.0));
    for (_, at, v) in &tags {
        out[*at..at + v.len()].copy_from_slice(v);
    }
    for (tag, at, v) in tags {
        let to = &mut out[at..at + v.len()];
        match colours(tag) {
            true => to.copy_from_slice(v),
            false => blank(to),
        }
    }
    (out != p).then_some(out)
}

/// The first words in a tag of them.
fn first_words(v: &[u8]) -> String {
    let some = |at: usize, len: usize| v.get(at..at.saturating_add(len).min(v.len())).unwrap_or(&[]);
    match v.get(..4) {
        Some(b"desc") => some(12, be32(v, 8).unwrap_or(0) as usize).iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect(),
        Some(b"mluc") => {
            let at = |i| be32(v, i).unwrap_or(0) as usize;
            let letters: Vec<u16> = some(at(24), at(20)).chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&letters)
        }
        _ => String::new(),
    }
}

/// What's in a tag, blanked so that it's still one of its kind.
fn blank(v: &mut [u8]) {
    let n = be32(v, 8).unwrap_or(0) as usize;
    v.iter_mut().take(8).skip(4).for_each(|b| *b = 0);
    match v.get(..4) {
        // Plain words, then the same twice more in other alphabets.
        Some(b"desc") if v.len() > 12 => {
            let end = 12usize.saturating_add(n).clamp(13, v.len());
            v[12..end - 1].fill(b' ');
            v[end - 1..].fill(0);
        }
        Some(b"text") if v.len() > 8 => {
            let end = v.len() - 1;
            v[8..end].fill(b' ');
            v[end] = 0;
        }
        // A list of them, by language.
        Some(b"mluc") => {
            let n = n.min(1000);
            let list = (16 + 12 * n).min(v.len());
            let words: Vec<(usize, usize)> = (0..n).filter_map(|i| Some((be32(v, 24 + 12 * i)? as usize, be32(v, 20 + 12 * i)? as usize))).collect();
            v[list..].fill(0);
            for (at, len) in words {
                // Not over the list itself.
                for c in v.get_mut(at.max(list)..at.saturating_add(len)).unwrap_or(&mut []).chunks_exact_mut(2) {
                    c.copy_from_slice(&[0, b' ']);
                }
            }
        }
        // One of names and values, with none in it: how long each entry is
        // stays.
        Some(b"dict") if v.len() >= 16 => {
            v[8..12].fill(0);
            v[16..].fill(0);
        }
        _ if v.len() > 8 => v[8..].fill(0),
        _ => {}
    }
}
