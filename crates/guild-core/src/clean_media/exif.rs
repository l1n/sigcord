//! EXIF, the little of it that turns a picture the right way up. A block is
//! a TIFF file in small; ours says only which way up, and that the colours
//! are Adobe RGB where a camera says so there and nowhere else.

/// What a picture's EXIF says about how it's drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Drawn {
    /// 2 to 8; None as it's stored (1, or nothing said).
    pub turn: Option<u8>,
    /// Adobe RGB by the camera makers' rule (DCF's "R03"), as cameras mark
    /// it instead of adding a colour profile.
    pub adobe: bool,
}

const ORIENTATION: u16 = 0x0112;
const EXIF: u16 = 0x8769;
const COLOUR_SPACE: u16 = 0xA001;
const INTEROP: u16 = 0xA005;
const INTEROP_INDEX: u16 = 0x0001;

struct Tiff<'a> {
    b: &'a [u8],
    big: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.b.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.b.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }

    /// Where `tag`'s value is in the directory at `dir`: in the entry.
    fn value(&self, dir: u32, tag: u16) -> Option<usize> {
        let dir = dir as usize;
        let n = self.u16(dir)? as usize;
        (0..n).map(|i| dir.saturating_add(2 + 12 * i)).find(|at| self.u16(*at) == Some(tag)).map(|at| at + 8)
    }
}

/// What the EXIF in `b` says, with or without the "Exif" heading it.
pub(super) fn drawn(b: &[u8]) -> Drawn {
    let b = b.strip_prefix(b"Exif\0\0").unwrap_or(b);
    let big = match b.get(..4) {
        Some(b"MM\0*") => true,
        Some(b"II*\0") => false,
        _ => return Drawn::default(),
    };
    let t = Tiff { b, big };
    let Some(first) = t.u32(4) else { return Drawn::default() };
    let turn = t.value(first, ORIENTATION).and_then(|at| t.u16(at)).filter(|o| (2..=8).contains(o)).map(|o| o as u8);
    let interop = t.value(first, EXIF).and_then(|at| t.u32(at)).and_then(|d| t.value(d, INTEROP)).and_then(|at| t.u32(at));
    let adobe = interop.and_then(|d| t.value(d, INTEROP_INDEX)).is_some_and(|at| b.get(at..at + 3) == Some(b"R03"));
    Drawn { turn, adobe }
}

/// A directory at `at`, of entries each (tag, type, count, value), and
/// where the next would be.
fn directory(out: &mut Vec<u8>, entries: &[(u16, u16, u32, [u8; 4])]) {
    out.extend((entries.len() as u16).to_be_bytes());
    for (tag, kind, n, value) in entries {
        out.extend(tag.to_be_bytes());
        out.extend(kind.to_be_bytes());
        out.extend(n.to_be_bytes());
        out.extend(value);
    }
    out.extend([0; 4]);
}

impl Drawn {
    /// Nothing to say: no EXIF at all.
    pub fn plain(&self) -> bool {
        *self == Drawn::default()
    }

    /// An EXIF block that says this and nothing else.
    pub fn tiff(&self) -> Vec<u8> {
        let mut out = b"MM\0*\0\0\0\x08".to_vec();
        let short = |v: u16| [(v >> 8) as u8, v as u8, 0, 0];
        let mut first = vec![];
        if let Some(t) = self.turn {
            first.push((ORIENTATION, 3, 1, short(t.into())));
        }
        if !self.adobe {
            directory(&mut out, &first);
            return out;
        }
        // The second and third directories come right after the first.
        let second = 8 + 2 + 12 * (first.len() as u32 + 1) + 4;
        let third = second + 2 + 12 * 2 + 4;
        first.push((EXIF, 4, 1, second.to_be_bytes()));
        directory(&mut out, &first);
        directory(&mut out, &[(COLOUR_SPACE, 3, 1, short(0xFFFF)), (INTEROP, 4, 1, third.to_be_bytes())]);
        directory(&mut out, &[(INTEROP_INDEX, 2, 4, *b"R03\0")]);
        out
    }
}
