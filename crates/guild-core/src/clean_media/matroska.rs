//! Matroska and WebM: elements inside elements, each its number, its
//! length and its contents. A list says which stay; the others become
//! empty ones of the same length (`Void`, which every reader steps over),
//! so nothing moves and what says where the frames are stays right.
//! Titles, tags, dates, attached files, chapters and the names of the
//! programs go, and tracks that are neither seen nor heard, with their
//! frames.

use super::boxes::Edits;
use super::{Plan, Res, Src, Trouble};

const HEAD: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const CLUSTER: u32 = 0x1F43_B675;
const SEEK_HEAD: u32 = 0x114D_9B74;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const CUES: u32 = 0x1C53_BB6B;
const TAGS: u32 = 0x1254_C367;
const CHAPTERS: u32 = 0x1043_A770;
const ATTACHMENTS: u32 = 0x1941_A469;
const VOID: u32 = 0xEC;

const TRACK: u32 = 0xAE;
const TRACK_NUMBER: u32 = 0xD7;
const TRACK_TYPE: u32 = 0x83;
const SEEK: u32 = 0x4DBB;
const SEEK_ID: u32 = 0x53AB;
const BLOCKS: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const ONE_BLOCK: u32 = 0xA3;
/// The programs that made it: they have to be there, and may be empty.
const PROGRAMS: [u32; 2] = [0x4D80, 0x5741];

/// Which kind of file, and what it takes to read one.
const IN_HEAD: [u32; 7] = [0x4286, 0x42F7, 0x42F2, 0x42F3, 0x4282, 0x4287, 0x4285];
/// How long a tick is, and how long it lasts.
const IN_INFO: [u32; 4] = [0x2A_D7B1, 0x4489, PROGRAMS[0], PROGRAMS[1]];
/// Its numbers, language and codec, how it's timed, and the picture's and
/// the sound's shape. Not its name.
const IN_TRACK: [u32; 24] = [
    TRACK_NUMBER, 0x73C5, TRACK_TYPE, 0xB9, 0x88, 0x55AA, 0x55AB, 0x55AC, 0x55AF, 0x9C, 0x6DE7, 0x6DF8, 0x23_E383, 0x23_4E7A, 0x23_314F, 0x55EE, 0x41E4, 0x22_B59C, 0x86, 0x63A2, 0x56AA, 0x56BB, 0xE0, 0xE1,
];
/// Compressed or locked, and tracks made of others.
const IN_TRACK_TOO: [u32; 3] = [0x6D80, 0xE2, 0x6FAB];
const IN_CLUSTER: [u32; 6] = [0xE7, 0xA7, 0xAB, 0x5854, BLOCKS, ONE_BLOCK];
const IN_BLOCKS: [u32; 7] = [BLOCK, 0x9B, 0xFA, 0xFB, 0xA4, 0x75A1, 0x75A2];
/// Picture, sound, both, and words under the picture.
const SEEN_OR_HEARD: [u64; 4] = [1, 2, 3, 0x11];

/// An element: its number, where it starts, where its contents do, and
/// their length (None: until the next one of its kind).
#[derive(Clone, Copy)]
struct El {
    id: u32,
    at: u64,
    body: u64,
    len: Option<u64>,
}

impl El {
    /// Where it ends, if that's before `to`.
    fn end(&self, to: u64) -> Option<u64> {
        self.body.checked_add(self.len?).filter(|e| *e <= to)
    }
}

/// The number at the start of `b`, with or without the bit that says how
/// long it is, and that length.
pub(super) fn number(b: &[u8], whole: bool) -> Option<(u64, usize)> {
    let n = b.first()?.leading_zeros() as usize + 1;
    let v = b.get(..n).filter(|_| n <= 8)?.iter().fold(0, |v, b| v << 8 | u64::from(*b));
    Some((if whole { v } else { v & !(1 << (7 * n)) }, n))
}

/// The element at `at`; None if there isn't room for one, or it's none.
fn el(src: &mut Src, at: u64, to: u64) -> Res<Option<El>> {
    let h = src.upto(at, to.saturating_sub(at).min(12))?;
    let Some((id, a)) = number(&h, true).filter(|n| n.1 <= 4) else { return Ok(None) };
    let Some((len, b)) = number(&h[a..], false) else { return Ok(None) };
    let open = len == (1 << (7 * b)) - 1;
    Ok(Some(El { id: id as u32, at, body: at + (a + b) as u64, len: (!open).then_some(len) }))
}

/// The elements from `from` to `to`, which they fill.
fn inside(src: &mut Src, from: u64, to: u64) -> Res<Vec<(El, u64)>> {
    let mut out = vec![];
    let mut at = from;
    while at < to {
        let x = el(src, at, to)?.ok_or(Trouble::Damaged)?;
        at = x.end(to).ok_or(Trouble::Damaged)?;
        out.push((x, at));
    }
    Ok(out)
}

/// `x`, up to `end`, as an empty one.
fn void(e: &mut Edits, x: &El, end: u64) {
    if x.id == VOID {
        return e.zero(x.body, end);
    }
    // Two bytes are the shortest an element can be.
    if let Some(h) = empty(end - x.at) {
        let body = x.at + h.len() as u64;
        e.put(x.at, h);
        e.zero(body, end);
    }
}

/// The start of an empty element that's `room` long in all: its length in
/// the fewest bytes that can say it (all ones would say it's open).
pub(super) fn empty(room: u64) -> Option<Vec<u8>> {
    let (k, len) = (1..=8u64).filter_map(|k| Some((k, room.checked_sub(1 + k)?))).find(|(k, len)| *len < (1 << (7 * k)) - 1)?;
    let said = (len | 1 << (7 * k)).to_be_bytes();
    Some([&[VOID as u8][..], &said[8 - k as usize..]].concat())
}

/// Those from `from` to `to`; the ones that aren't in `keep` emptied.
fn only(src: &mut Src, e: &mut Edits, from: u64, to: u64, keep: &[u32]) -> Res<Vec<(El, u64)>> {
    let mut out = vec![];
    for (x, end) in inside(src, from, to)? {
        match keep.contains(&x.id) {
            true => out.push((x, end)),
            false => void(e, &x, end),
        }
    }
    Ok(out)
}

/// What stays at the top of a segment, and what else there can be: where
/// an open cluster ends.
const TOP: [u32; 5] = [SEEK_HEAD, INFO, TRACKS, CUES, CLUSTER];
const ALSO_TOP: [u32; 3] = [TAGS, CHAPTERS, ATTACHMENTS];

pub(super) fn plan(src: &mut Src) -> Res<Plan> {
    let mut e = Edits::default();
    let mut m = Movie::default();
    let mut at = 0;
    while at < src.len {
        let x = el(src, at, src.len)?.ok_or(Trouble::Damaged);
        let x = match x {
            // Something after it all that isn't its own is cut off.
            Err(_) if m.found => break,
            x => x?,
        };
        at = match x.id {
            HEAD => {
                let end = x.end(src.len).ok_or(Trouble::Damaged)?;
                only(src, &mut e, x.body, end, &IN_HEAD)?;
                end
            }
            // Open, or longer than the file: a recording cut off.
            SEGMENT => {
                m.found = true;
                let end = x.end(src.len);
                m.segment(src, &mut e, x.body, end.unwrap_or(src.len), end.is_none())?;
                end.unwrap_or(src.len)
            }
            _ if m.found => break,
            _ => return Err(Trouble::Damaged),
        };
    }
    if !m.found {
        return Err(Trouble::Damaged);
    }
    for (from, to) in std::mem::take(&mut m.clusters) {
        m.cluster(src, &mut e, from, to)?;
    }
    e.plan(src, at, m.data)
}

#[derive(Default)]
struct Movie {
    found: bool,
    /// Tracks that go.
    gone: Vec<u64>,
    clusters: Vec<(u64, u64)>,
    data: Vec<(u64, u64)>,
}

impl Movie {
    /// `short`: it goes on to the end of the file, and may stop anywhere.
    fn segment(&mut self, src: &mut Src, e: &mut Edits, from: u64, to: u64, short: bool) -> Res<()> {
        let mut at = from;
        while at < to {
            let Some(x) = el(src, at, to)? else {
                if short {
                    e.zero(at, to);
                    break;
                }
                return Err(Trouble::Damaged);
            };
            let end = match (x.end(to), x.id) {
                (Some(end), _) => end,
                (None, CLUSTER) if x.len.is_none() => cluster_end(src, x.body, to)?,
                (None, _) if short && x.len.is_some() => to,
                _ => return Err(Trouble::Damaged),
            };
            // Its index cut short: no telling what the tracks are.
            if end == to && x.end(to).is_none() && matches!(x.id, INFO | TRACKS | SEEK_HEAD | CUES) {
                return Err(Trouble::Damaged);
            }
            match x.id {
                SEEK_HEAD => {
                    for (seek, end) in only(src, e, x.body, end, &[SEEK])? {
                        let to = inside(src, seek.body, end)?.iter().find(|s| s.0.id == SEEK_ID).copied();
                        let id = match to {
                            Some((s, end)) => src.bytes(s.body, (end - s.body).min(8))?.iter().fold(0, |n, b| n << 8 | u64::from(*b)),
                            None => 0,
                        };
                        if !TOP.iter().any(|t| u64::from(*t) == id) {
                            void(e, &seek, end);
                        }
                    }
                }
                INFO => {
                    for (i, end) in only(src, e, x.body, end, &IN_INFO)? {
                        if PROGRAMS.contains(&i.id) {
                            e.zero(i.body, end);
                        }
                    }
                }
                TRACKS => {
                    for (t, end) in only(src, e, x.body, end, &[TRACK])? {
                        self.track(src, e, &t, end)?;
                    }
                }
                CLUSTER => self.clusters.push((x.body, end)),
                CUES => {}
                _ => void(e, &x, end),
            }
            at = end;
        }
        Ok(())
    }

    fn track(&mut self, src: &mut Src, e: &mut Edits, t: &El, end: u64) -> Res<()> {
        let all = inside(src, t.body, end)?;
        let mut say = |id: u32| -> Res<Option<u64>> {
            let Some((x, end)) = all.iter().find(|x| x.0.id == id) else { return Ok(None) };
            Ok(Some(src.bytes(x.body, (end - x.body).min(8))?.iter().fold(0, |n, b| n << 8 | u64::from(*b))))
        };
        let (number, kind) = (say(TRACK_NUMBER)?.ok_or(Trouble::Damaged)?, say(TRACK_TYPE)?.unwrap_or(0));
        if !SEEN_OR_HEARD.contains(&kind) {
            self.gone.push(number);
            void(e, t, end);
            return Ok(());
        }
        for (x, end) in all {
            if !IN_TRACK.contains(&x.id) && !IN_TRACK_TOO.contains(&x.id) {
                void(e, &x, end);
            }
        }
        Ok(())
    }

    /// A stretch of frames. The file can end in the middle of one.
    fn cluster(&mut self, src: &mut Src, e: &mut Edits, from: u64, to: u64) -> Res<()> {
        self.data.push((from, to));
        let mut at = from;
        while at < to {
            let x = el(src, at, to)?.filter(|x| x.len.is_some());
            let end = x.and_then(|x| x.end(to));
            let (Some(x), Some(end)) = (x, end.or(Some(to).filter(|_| to == src.len))) else {
                if to == src.len {
                    e.zero(at, to);
                    return Ok(());
                }
                return Err(Trouble::Damaged);
            };
            let whole = x.end(to).is_some();
            match x.id {
                ONE_BLOCK if self.stays(src, &x)? => {}
                // Only a whole one can be looked into.
                BLOCKS if whole => {
                    let parts = inside(src, x.body, end)?;
                    let block = parts.iter().find(|p| p.0.id == BLOCK).copied();
                    let stays = match block {
                        Some((b, _)) => self.stays(src, &b)?,
                        None => false,
                    };
                    if stays {
                        only(src, e, x.body, end, &IN_BLOCKS)?;
                    } else {
                        void(e, &x, end);
                    }
                }
                id if IN_CLUSTER.contains(&id) && whole && id != ONE_BLOCK => {}
                _ => void(e, &x, end),
            }
            at = end;
        }
        Ok(())
    }

    /// Whether this block is of a track that stays.
    fn stays(&self, src: &mut Src, block: &El) -> Res<bool> {
        let b = src.upto(block.body, 8)?;
        Ok(number(&b, false).is_some_and(|n| !self.gone.contains(&n.0)))
    }
}

/// Where a cluster that doesn't say how long it is ends: at the next thing
/// that can't be in one.
fn cluster_end(src: &mut Src, from: u64, to: u64) -> Res<u64> {
    let mut at = from;
    while at < to {
        let Some(x) = el(src, at, to)? else { return Ok(to) };
        if TOP.contains(&x.id) || ALSO_TOP.contains(&x.id) || x.id == HEAD || x.id == SEGMENT {
            return Ok(at);
        }
        at = match x.end(to) {
            Some(end) => end,
            None => return Ok(to),
        };
    }
    Ok(to)
}
