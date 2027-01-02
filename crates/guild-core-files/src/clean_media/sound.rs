//! Sound files with notes round the sound: MP3 and AAC (ID3 before it,
//! more after), FLAC, Ogg (Opus, Vorbis) and Apple's CAF. A song keeps its
//! names and cover ([`super::song`]); a recording's title, dates, places
//! and the recorder's name go, and the sound goes as it is.
//!
//! Not translated: what files have in them.

use super::boxes::Edits;
use super::riff::le32;
use super::song::Song;
use super::{be32, be64, Plan, Res, Src, Trouble, MOST, STEP};
use std::collections::BTreeMap;

/// Notes the other way round: MP3's old kind at its end, now and then at
/// its start.
const APE: &[u8] = b"APETAGEX";

/// Whether a file starts with notes that only sound has, whatever else they
/// say. After "ID3" comes its version, not a letter.
pub(super) fn has_notes(head: &[u8]) -> bool {
    matches!(head, [b'I', b'D', b'3', v, ..] if !v.is_ascii_graphic() && !v.is_ascii_whitespace()) || head.starts_with(APE)
}

/// How long the ID3 notes at the start say they are; None if there are none.
pub(super) fn id3(head: &[u8]) -> Option<u64> {
    let h: [u8; 10] = head.get(..10)?.try_into().ok()?;
    if h[0] != b'I' || !has_notes(&h) {
        return None;
    }
    // Seven bits a byte. Some old writers didn't know.
    let bits = if h[6..].iter().all(|b| *b < 0x80) { 7 } else { 8 };
    let len = h[6..].iter().fold(0, |n, b| n << bits | u64::from(*b));
    Some(10 + len + if h[5] & 0x10 != 0 { 10 } else { 0 })
}

/// MP3's and AAC's first bytes. Only the first eleven bits are sure, so
/// this isn't enough to say what a file is.
pub(super) fn may_be_mp3(head: &[u8]) -> bool {
    matches!(head, [0xFF, b, ..] if b & 0xE0 == 0xE0)
}

/// Thousands of bits a second, by MPEG's layer and version, then by the
/// number for it in a frame.
const RATES: [[u64; 14]; 5] = [
    [32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
    [32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
    [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    [32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
    [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
];

/// How long the frame of MP3 or AAC that starts with these six bytes is,
/// and what's the same in all of a file's.
pub fn frame(h: &[u8]) -> Option<(u64, [u8; 2])> {
    let h: [u8; 6] = h.try_into().ok().filter(|h: &[u8; 6]| may_be_mp3(h))?;
    if h[1] & 0xF6 == 0xF0 {
        let len = u64::from(h[3] & 3) << 11 | u64::from(h[4]) << 3 | u64::from(h[5] >> 5);
        return (len > 7).then_some((len, [h[1], h[2] & 0xFC]));
    }
    // MPEG 1 is 3, 2 is 2, and 2.5 is 0; layer one is 3, and three is 1.
    let (version, layer) = (h[1] >> 3 & 3, h[1] >> 1 & 3);
    let rate = match (version, layer) {
        (1, _) | (_, 0) => return None,
        (3, 3) => 0,
        (3, 2) => 1,
        (3, _) => 2,
        (_, 3) => 3,
        _ => 4,
    };
    let rate = *RATES[rate].get(usize::from(h[2] >> 4).checked_sub(1)?)? * 1000;
    let a_second = *[44100, 48000, 32000].get(usize::from(h[2] >> 2 & 3))? >> [2, 0, 1, 0][usize::from(version)];
    let more = u64::from(h[2] >> 1 & 1);
    let len = match (version, layer) {
        (_, 3) => (12 * rate / a_second + more) * 4,
        (3, _) | (_, 2) => 144 * rate / a_second + more,
        _ => 72 * rate / a_second + more,
    };
    Some((len, [h[1], h[2] & 0x0C]))
}

/// The kind of the frame at `at`, if it's sure to be one: by the next, or
/// `to`, being where it says.
fn sure(src: &mut Src, at: u64, to: u64) -> Res<Option<[u8; 2]>> {
    let Some((len, kind)) = frame(&src.upto(at, 6)?) else { return Ok(None) };
    let next = at + len;
    Ok((next == to || (next < to && frame(&src.upto(next, 6)?).is_some_and(|n| n.1 == kind))).then_some(kind))
}

/// Where the frames are, between `from`, where one is, and `to`: None if
/// it isn't. Players look for the next one where they lose them, and so do
/// we; what's between, as where two files were joined, isn't sound.
fn frames(src: &mut Src, from: u64, to: u64) -> Res<Option<Vec<(u64, u64)>>> {
    let Some(mut kind) = sure(src, from, to)? else { return Ok(None) };
    let mut runs = vec![];
    let (mut start, mut last, mut at) = (from, from, from);
    loop {
        match frame(&src.upto(at, 6)?) {
            Some((len, k)) if k == kind && at < to => {
                // The last can be cut short.
                (last, at) = (at, (at + len).min(to));
                continue;
            }
            _ => {
                // Or by notes, that begin where its end should be.
                let b = src.bytes(last, at - last)?;
                let notes = [&b"ID3"[..], b"TAG", APE].iter().any(|w| b.windows(w.len()).any(|x| x == *w));
                runs.push((start, if notes { last } else { at }));
            }
        }
        let next = look(src, at, to, |src, at| sure(src, at, to))?;
        let Some((next, k)) = next else { return Ok(Some(runs)) };
        (start, last, at, kind) = (next, next, next, k);
    }
}

/// The first place from `at` to `to` that may be a frame's and that `ok`
/// says something of.
fn look<T>(src: &mut Src, mut at: u64, to: u64, ok: impl Fn(&mut Src, u64) -> Res<Option<T>>) -> Res<Option<(u64, T)>> {
    while at < to {
        let some = src.upto(at, (to - at).min(STEP as u64))?;
        for i in (0..some.len()).filter(|i| may_be_mp3(&some[*i..])) {
            let here = at + i as u64;
            if let Some(found) = ok(src, here)? {
                return Ok(Some((here, found)));
            }
        }
        // Its two bytes can be on both sides.
        at += (some.len() as u64 - 1).max(1);
    }
    Ok(None)
}

/// The first frame from `at`, before `until`, in what can be anything:
/// four in a row, as any two may only look like it, or all there are.
fn first(src: &mut Src, at: u64, until: u64, to: u64) -> Res<Option<u64>> {
    let row = |src: &mut Src, mut at: u64| -> Res<Option<()>> {
        let (mut n, mut kind) = (0, None);
        while n < 4 && at < to {
            match frame(&src.upto(at, 6)?) {
                Some((len, k)) if kind.is_none_or(|x| x == k) && at + len <= to => (n, kind, at) = (n + 1, Some(k), at + len),
                _ => return Ok(None),
            }
        }
        Ok((n > 1).then_some(()))
    };
    Ok(look(src, at, until, row)?.map(|x| x.0))
}

/// Where the old notes at the end of a sound file start; a song's name is
/// read from them.
fn tail(src: &mut Src, from: u64, song: &mut Song) -> Res<u64> {
    let mut to = src.len;
    loop {
        let old = to;
        // A song's name, by whom and when, in 128 bytes; 227 more before
        // it; and another kind, of any length, that says it at its end.
        for (word, len) in [(&b"TAG"[..], 128), (&b"TAG+"[..], 227)] {
            if to >= from + len && src.bytes(to - len, word.len() as u64)? == word {
                to -= len;
                if len == 128 {
                    song.read_id3_end(&src.bytes(to, len)?);
                }
            }
        }
        if to >= from + 32 && src.bytes(to - 32, 8)? == APE {
            let foot = src.bytes(to - 32, 32)?;
            to = to.saturating_sub(ape(&foot) + if foot[23] >> 7 == 1 { 32 } else { 0 }).max(from);
        }
        if to == old {
            return Ok(to);
        }
    }
}

/// How long APE's notes are, by their first or last 32 bytes: without the
/// first.
fn ape(b: &[u8]) -> u64 {
    le32(b, 12).unwrap_or(0).into()
}

/// These frames, after a song's own notes.
fn only(src: &mut Src, song: Song, runs: &[(u64, u64)]) -> Res<Plan> {
    let mut p = Plan::default();
    if let Some(new) = song.kept().and_then(|s| s.fit(|s| s.id3(None))) {
        p.put_for(src, 0, runs[0].0, new)?;
    }
    runs.iter().for_each(|(a, z)| p.keep(*a, z - a));
    Ok(p)
}

/// MP3 and AAC without the notes before and after them, but for a song's
/// own.
pub fn plain(src: &mut Src) -> Res<Plan> {
    let mut song = Song::default();
    // Where the last of the notes start, and where they say they end.
    let (mut start, mut from) = (0, 0);
    loop {
        let head = src.upto(from, 32)?;
        let len = match id3(&head) {
            Some(n) => {
                if n < MOST {
                    song.read_id3(&src.upto(from, n)?);
                }
                n
            }
            None if head.starts_with(APE) => 32 + ape(&head),
            None => break,
        };
        (start, from) = (from, from + len);
    }
    let notes = has_notes(&src.upto(0, 16)?);
    // Zeros after them are theirs as well.
    while from > 0 && src.upto(from, 1)? == [0] {
        from += 1;
    }
    // They can say anything of their own length.
    if from >= src.len {
        from = start;
    }
    let to = tail(src, from, &mut song)?;
    if let Some(runs) = frames(src, from, to)? {
        return only(src, song, &runs);
    }
    if !notes {
        let mut p = Plan::default();
        p.keep(0, to);
        return Ok(by_its_end(src)?.unwrap_or(p));
    }
    // Another kind of file, which has notes of its own: these would hide
    // what it is. Or sound we know nothing more of.
    let next = src.upto(from, 16)?;
    if from > start && !may_be_mp3(&next) && (super::cleaner(&next).is_some() || OTHERS.iter().any(|k| next.starts_with(k))) {
        let mut p = Plan::default();
        p.keep(from, to - from);
        return Ok(p);
    }
    // Longer or shorter than they said, or something else before the sound.
    let at = first(src, start + 3, to, to)?.ok_or(Trouble::Damaged)?;
    let runs = frames(src, at, to)?.ok_or(Trouble::Damaged)?;
    only(src, song, &runs)
}

/// Sound that's as good as never recorded by a phone: Musepack, Monkey's
/// Audio, True Audio, WavPack, OptimFROG and Tak.
const OTHERS: [&[u8]; 7] = [b"MP+", b"MPCK", b"MAC ", b"TTA", b"wvpk", b"OFR ", b"tBaK"];

/// Longer than an MP3's frame can be.
const LONG: u64 = 2881;

/// Sound that starts in the middle of a frame, as what's saved from a
/// stream does: nothing says what it is but old notes at its end, and that
/// it's frames from the first whole one to there. A file with songs in it
/// has more round them.
pub(super) fn by_its_end(src: &mut Src) -> Res<Option<Plan>> {
    let mut song = Song::default();
    let to = tail(src, 0, &mut song)?;
    if to == src.len {
        return Ok(None);
    }
    let Some(at) = first(src, 0, to.min(LONG), to)? else { return Ok(None) };
    match frames(src, at, to)? {
        Some(runs) if runs.len() == 1 && runs[0].1 + LONG > to => only(src, song, &runs).map(Some),
        _ => Ok(None),
    }
}

/// FLAC: what the sound is and where to find a moment in it stay, and a
/// song's names and cover; the other notes become padding.
pub(super) fn flac(src: &mut Src) -> Res<Plan> {
    const PADDING: u8 = 1;
    let mut e = Edits::default();
    let mut song = Song::default();
    let mut parts = vec![];
    let mut at = 4;
    loop {
        let h = src.bytes(at, 4)?;
        let len = u64::from(be32(&h, 0).unwrap_or(0) & 0xFF_FFFF);
        let (last, kind) = (h[0] & 0x80, h[0] & 0x7F);
        let end = at + 4 + len;
        if end > src.len || kind == 0x7F {
            return Err(Trouble::Damaged);
        }
        match kind {
            0 | 3 => parts.push((kind, src.bytes(at + 4, len)?)),
            4 => song.read_vorbis(&src.bytes(at + 4, len)?),
            6 => song.read_picture(&src.bytes(at + 4, len)?),
            _ => {}
        }
        if !matches!(kind, 0 | 3) {
            e.put(at, vec![last | PADDING]);
            e.zero(at + 4, end);
        }
        at = end;
        if last != 0 {
            break;
        }
    }
    // Some put a song's old notes after it all the same.
    let to = tail(src, at, &mut song)?;
    // More notes, after one that says it's the last.
    if at < to && !matches!(src.upto(at, 2)?[..], [0xFF, 0xF8 | 0xF9] | [_]) {
        return Err(Trouble::Damaged);
    }
    let Some(song) = song.kept() else { return e.plan(src, to, vec![]) };
    parts.push((4, song.vorbis(false)));
    // As long as a block can say.
    parts.extend(song.picture().filter(|p| p.len() < 1 << 24).map(|p| (6, p)));
    let mut head = b"fLaC".to_vec();
    for (i, (kind, b)) in parts.iter().enumerate() {
        let last = if i + 1 == parts.len() { 0x80 } else { 0 };
        head.extend((u32::from(last | kind) << 24 | b.len() as u32).to_be_bytes());
        head.extend(b);
    }
    // Nothing says where in the file the sound is.
    let mut p = Plan::default();
    p.put_for(src, 0, at, head)?;
    p.keep(at, to - at);
    Ok(p)
}

/// What a CAF needs to play: `chan` is which speaker is which, `kuki` and
/// `pakt` are what its codec needs. `info` has its title and when it was
/// recorded.
const IN_CAF: [&[u8; 4]; 5] = [b"desc", b"data", b"pakt", b"kuki", b"chan"];

/// Apple's own kind of recording. Nothing in it says where the rest is, so
/// what goes is left out.
pub(super) fn caf(src: &mut Src) -> Res<Plan> {
    let mut p = Plan::default();
    p.keep(0, 8);
    let mut at = 8;
    while let (h, 12) = (src.upto(at, 12)?, src.len.saturating_sub(at).min(12)) {
        let kind = &h[..4];
        let end = match be64(&h, 4) {
            // To the end: it was still being recorded.
            Some(u64::MAX) if kind == b"data" => src.len,
            Some(n) if n <= src.len - at - 12 => at + 12 + n,
            _ if kind == b"data" => src.len,
            _ => return Err(Trouble::Damaged),
        };
        if IN_CAF.iter().any(|k| k[..] == *kind) {
            p.keep(at, end - at);
        }
        at = end;
    }
    Ok(p)
}

/// What a stream in an Ogg file is, by its first packet. There are others:
/// subtitles (Kate, CMML), video hardly anyone has made (Dirac, VP8, OGM's),
/// sound from before these (CELT, FLAC's first way). Each has notes in a
/// place of its own, so a file with one isn't sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Codec {
    Opus,
    Vorbis,
    Theora,
    Speex,
    Flac,
    /// What the others are, by name, and when they were made (Skeleton).
    List,
}

impl Codec {
    fn of(first: &[u8]) -> Option<Codec> {
        Some(match first {
            f if f.starts_with(b"OpusHead") => Codec::Opus,
            f if f.starts_with(b"\x01vorbis") => Codec::Vorbis,
            f if f.starts_with(b"\x80theora") => Codec::Theora,
            f if f.starts_with(b"Speex   ") => Codec::Speex,
            f if f.starts_with(b"\x7FFLAC") => Codec::Flac,
            f if f.starts_with(b"fishead\0") => Codec::List,
            _ => return None,
        })
    }

    /// Packet `n` as it may go, if it's notes, as long as they were: a
    /// song's (and whether it is one), or empty ones.
    fn notes(self, n: u64, b: &[u8]) -> Option<(Vec<u8>, bool)> {
        let head = match self {
            Codec::Opus if n == 1 => 8,
            Codec::Vorbis | Codec::Theora if n == 1 => 7,
            Codec::Speex if n == 1 => 0,
            Codec::Flac if n > 0 && b.first().is_some_and(|k| *k != 0xFF && !matches!(k & 0x7F, 0 | 3)) => 4,
            _ => return None,
        };
        // The bit that ends Vorbis' notes.
        let end = usize::from(self == Codec::Vorbis);
        if matches!(self, Codec::Opus | Codec::Vorbis | Codec::Speex) {
            let mut song = Song::default();
            song.read_vorbis(&b[head.min(b.len())..]);
            let write = |s: &Song| Some([&b[..head], &s.vorbis(true), &[1][..end]].concat()).filter(|n| n.len() <= b.len());
            let new = song.kept().and_then(|s| s.fit(write));
            if let Some(mut out) = new {
                out.resize(b.len(), 0);
                return Some((out, true));
            }
        }
        let mut out = b.get(..head)?.to_vec();
        out.resize(b.len(), 0);
        // After two lengths of nothing.
        if end == 1 {
            *out.get_mut(head + 8)? = 1;
        }
        Some((out, false))
    }
}

/// Part of a packet: on which page, and where.
#[derive(Clone, Copy)]
struct Part {
    page: (u64, u64),
    from: u64,
    to: u64,
}

/// A stream while its pages are read: what it is, how many of its packets
/// are whole, and where the one being read is so far.
struct Stream {
    codec: Option<Codec>,
    packets: u64,
    /// FLAC's notes go on until its sound begins.
    sound: bool,
    /// Its notes are a song's.
    song: bool,
    now: Vec<Part>,
}

/// Pages that change: where each ends, and what's new in it.
type Pages = BTreeMap<u64, (u64, Vec<(u64, Vec<u8>)>)>;

/// The most notes read into memory: they can hold a picture.
const MOST_NOTES: u64 = 32 << 20;
/// Pages one packet may be on.
const MOST_PARTS: usize = 1 << 14;

impl Stream {
    /// Its next packet is whole.
    fn packet(&mut self, src: &mut Src, pages: &mut Pages) -> Res<()> {
        let parts = std::mem::take(&mut self.now);
        let n = self.packets;
        self.packets += 1;
        if n > 1 && (self.codec != Some(Codec::Flac) || self.sound) {
            return Ok(());
        }
        if parts.iter().map(|p| p.to - p.from).sum::<u64>() > MOST_NOTES {
            return Err(Trouble::Damaged);
        }
        let mut b = vec![];
        for p in &parts {
            b.extend(src.bytes(p.from, p.to - p.from)?);
        }
        if n == 0 {
            self.codec = Some(Codec::of(&b).ok_or(Trouble::Damaged)?);
        }
        let Some(codec) = self.codec.filter(|_| n > 0) else { return Ok(()) };
        self.sound = b.first() == Some(&0xFF);
        let Some((new, song)) = codec.notes(n, &b) else {
            // Notes too short to be any.
            return if n == 1 && matches!(codec, Codec::Opus | Codec::Vorbis | Codec::Theora) { Err(Trouble::Damaged) } else { Ok(()) };
        };
        self.song |= song;
        if new == b {
            return Ok(());
        }
        let mut rest = &new[..];
        for p in parts {
            let (here, more) = rest.split_at((p.to - p.from) as usize);
            pages.entry(p.page.0).or_insert((p.page.1, vec![])).1.push((p.from, here.to_vec()));
            rest = more;
        }
        Ok(())
    }
}

/// Ogg: pages of packets, a few streams taking turns. A stream's second
/// packet is its notes; they're emptied where they are, or a song's put
/// there, and the sums of the pages they're on are worked out again.
pub(super) fn ogg(src: &mut Src) -> Res<Plan> {
    let mut e = Edits::default();
    let mut streams: BTreeMap<u32, Stream> = BTreeMap::new();
    let mut pages = Pages::new();
    // Without the pages of a list.
    let (mut rest, mut lists) = (Plan::default(), false);
    let mut at = 0;
    loop {
        let h = src.upto(at, 27)?;
        // Cut short: nothing plays from a page that isn't whole.
        let Some(&count) = h.get(26) else { break };
        if !h.starts_with(b"OggS\0") {
            return Err(Trouble::Damaged);
        }
        let table = src.upto(at + 27, count.into())?;
        let body = at + 27 + u64::from(count);
        let end = body + table.iter().map(|n| u64::from(*n)).sum::<u64>();
        if end > src.len {
            break;
        }
        let serial = be32(&h, 14).unwrap_or(0);
        if h[5] & 2 != 0 {
            streams.insert(serial, Stream { codec: None, packets: 0, sound: false, song: false, now: vec![] });
        }
        let s = streams.get_mut(&serial).ok_or(Trouble::Damaged)?;
        let (mut from, mut to) = (body, body);
        for (i, n) in table.iter().enumerate() {
            to += u64::from(*n);
            // 255 says there's more of it, on the next page if need be.
            let whole = *n < 255;
            if whole || i + 1 == table.len() {
                s.now.push(Part { page: (at, end), from, to });
                from = to;
            }
            if whole {
                s.packet(src, &mut pages)?;
            }
        }
        if s.now.len() > MOST_PARTS {
            return Err(Trouble::Damaged);
        }
        match s.codec {
            Some(Codec::List) => lists = true,
            _ => rest.keep(at, end - at),
        }
        at = end;
    }
    // Notes cut short, and so no sound after them.
    if streams.values().any(|s| !s.now.is_empty() && (s.packets < 2 || (s.codec == Some(Codec::Flac) && !s.sound))) {
        return Err(Trouble::Damaged);
    }
    // The others' notes are for the next look.
    if lists {
        return Ok(rest);
    }
    // Half written, a song's would be nobody's.
    e.anew = streams.values().any(|s| s.song);
    for (at, (end, news)) in pages {
        let mut page = src.bytes(at, end - at)?;
        for (place, b) in news {
            let i = (place - at) as usize;
            page[i..i + b.len()].copy_from_slice(&b);
            e.put(place, b);
        }
        page[22..26].fill(0);
        e.put(at + 22, sum(&page).to_le_bytes().to_vec());
    }
    e.plan(src, at, vec![])
}

/// Ogg's own kind of sum over a page.
pub fn sum(page: &[u8]) -> u32 {
    page.iter().fold(0, |sum, b| (0..8).fold(sum ^ u32::from(*b) << 24, |s, _| s << 1 ^ if s >> 31 == 1 { 0x04C1_1DB7 } else { 0 }))
}
