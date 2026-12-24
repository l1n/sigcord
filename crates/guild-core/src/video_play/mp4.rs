//! A video file's index: which bytes are which frame, when each shows, and
//! what decodes them. MPEG-4 and QuickTime files, whole or in fragments
//! (screen recorders and browsers write those). Pure reading: nothing here
//! decodes, and every count, size and offset comes from the sender, so each
//! is checked against the file and [`super`]'s limits before it's used.

use super::{Why, MOST_BYTES, MOST_MS, MOST_SIDE};
use crate::voice_m4a::{be32, be64, boxes, child, esds_config, path_to, sample_offsets, sample_sizes, timescale};
use std::io::{Read, Seek, SeekFrom};

/// The largest index read (`moov`, or a fragment's `moof`): two hours at 60
/// frames a second takes about 20 MB.
const MOST_INDEX: u64 = 32 << 20;
/// Frames, or sound units, in a track: two hours at 240 a second.
const MOST_SAMPLES: usize = 2 * 60 * 60 * 240;
/// Boxes at the top of a file: a fragment every tenth of a second for two
/// hours is 144,000.
const MOST_BOXES: usize = 200_000;
/// The largest frame: a 4K picture hardly compressed.
const MOST_SAMPLE: u32 = 32 << 20;

/// What a file's bytes are read from.
pub(super) trait Bytes: Read + Seek + Send {}
impl<T: Read + Seek + Send> Bytes for T {}

/// `len` bytes at `at`; None past the end of the file.
pub(super) fn read_at(src: &mut dyn Bytes, at: u64, len: usize) -> Option<Vec<u8>> {
    src.seek(SeekFrom::Start(at)).ok()?;
    let mut b = vec![0; len];
    src.read_exact(&mut b).ok()?;
    Some(b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Codec {
    H264,
    H265,
}

/// A frame of video or a unit of sound in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sample {
    pub at: u64,
    pub len: u32,
    /// Decodes on its own: where a seek can start.
    pub sync: bool,
    /// When it shows, in microseconds from the start of the video as its
    /// edit list has it: negative for what's cut from the front.
    pub pts: i64,
}

/// How the picture is stored against how it's shown: the track's matrix,
/// each entry -1, 0 or 1 (a quarter turn, a flip).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Turn {
    pub a: i8,
    pub b: i8,
    pub c: i8,
    pub d: i8,
}

impl Turn {
    pub const NONE: Turn = Turn { a: 1, b: 0, c: 0, d: 1 };
    /// Width and height change places.
    pub fn sideways(self) -> bool {
        self.a == 0
    }
}

/// The colours' meaning, from `colr`: H.273's matrix, and full range or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Colour {
    pub matrix: u16,
    pub full: bool,
}

#[derive(Debug)]
pub(super) struct Movie {
    pub codec: Codec,
    /// `avcC` or `hvcC`.
    pub config: Vec<u8>,
    /// The stored picture's size, as the index says it (the stream says it
    /// again, and that's checked too).
    pub size: (u32, u32),
    /// A pixel's shape, width to height.
    pub pixel: (u32, u32),
    pub turn: Turn,
    pub colour: Option<Colour>,
    /// In the order they decode.
    pub frames: Vec<Sample>,
    /// When the last frame ends, in microseconds.
    pub end: i64,
    /// The sound: its index, or the format we don't decode.
    pub sound: Option<Result<Sound, String>>,
}

impl Movie {
    /// How long it plays: the longer of its picture and its sound.
    pub fn length(&self) -> i64 {
        self.end.max(self.sound.as_ref().and_then(|s| s.as_ref().ok()).map_or(0, |s| s.end))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Sound {
    /// The AudioSpecificConfig.
    pub asc: Vec<u8>,
    pub units: Vec<Sample>,
    pub end: i64,
}

/// The index of the video in `src`.
pub(super) fn read(src: &mut dyn Bytes) -> Result<Movie, Why> {
    let len = src.seek(SeekFrom::End(0)).map_err(|_| Why::Unreadable)?;
    if len > MOST_BYTES {
        return Err(Why::TooBig);
    }
    let top = top_boxes(src, len)?;
    let (_, at, size) = *top.iter().find(|b| &b.0 == b"moov").ok_or(Why::Damaged)?;
    if size > MOST_INDEX {
        return Err(Why::Damaged);
    }
    let moov = read_at(src, at, size as usize).ok_or(Why::Damaged)?;
    let movie_scale = child(&moov, b"mvhd").and_then(timescale).unwrap_or(1000);
    let traks: Vec<&[u8]> = boxes(&moov).filter(|(k, _)| k == b"trak").map(|(_, b)| b).collect();
    let of = |kind: &[u8; 4]| traks.iter().copied().find(|t| handler(t) == Some(*kind) && enabled(t)).or_else(|| traks.iter().copied().find(|t| handler(t) == Some(*kind)));
    let video = of(b"vide").ok_or(Why::Damaged)?;
    let stsd = path_to(video, &[b"mdia", b"minf", b"stbl", b"stsd"]).ok_or(Why::Damaged)?;
    let picture = picture_entry(stsd)?;

    let mut tracks: Vec<Track> = vec![Track::new(video, movie_scale)?];
    // A phone may record its sound twice, in a format of its own beside the
    // AAC everyone plays: the first we decode, else the first.
    let sounds = || traks.iter().copied().filter(|t| handler(t) == Some(*b"soun")).map(|t| (t, sound_entry(t)));
    let sound = sounds().find(|(t, s)| s.is_ok() && enabled(t)).or_else(|| sounds().find(|(_, s)| s.is_ok())).or_else(|| sounds().next());
    let asc = match &sound {
        Some((t, Ok(asc))) => match Track::new(t, movie_scale) {
            Ok(track) => {
                tracks.push(track);
                Some(Ok(asc.clone()))
            }
            // A picture whose sound's index is broken still plays.
            Err(_) => None,
        },
        Some((_, Err(name))) => Some(Err(name.clone())),
        None => None,
    };
    if child(&moov, b"mvex").is_some() {
        fragments(src, &top, &moov, &mut tracks)?;
    }
    let mut done = tracks.into_iter();
    let (frames, end) = done.next().ok_or(Why::Damaged)?.finish(len)?;
    if frames.is_empty() {
        return Err(Why::Damaged);
    }
    let sound = match asc {
        Some(Ok(asc)) => done.next().and_then(|t| t.finish(len).ok()).filter(|(u, _)| !u.is_empty()).map(|(units, end)| Ok(Sound { asc, units, end })),
        Some(Err(name)) => Some(Err(name)),
        None => None,
    };
    let movie = Movie { turn: child(video, b"tkhd").map_or(Turn::NONE, turn), frames, end, sound, ..picture };
    if movie.length() > MOST_MS as i64 * 1000 {
        return Err(Why::TooLong);
    }
    Ok(movie)
}

/// The file's outermost boxes: kind, where the body starts, and its size.
/// WebM and anything else is named for what it is.
fn top_boxes(src: &mut dyn Bytes, len: u64) -> Result<Vec<([u8; 4], u64, u64)>, Why> {
    let head = read_at(src, 0, len.min(12) as usize).ok_or(Why::Unreadable)?;
    if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Err(Why::Format("WebM".into()));
    }
    let (mut at, mut out) = (0u64, Vec::new());
    while at + 8 <= len {
        if out.len() >= MOST_BOXES {
            return Err(Why::Damaged);
        }
        let Some(h) = read_at(src, at, (len - at).min(16) as usize) else { break };
        let kind = [h[4], h[5], h[6], h[7]];
        let (head, size) = match be32(&h, 0) {
            Some(0) => (8, len - at),
            Some(1) => match be64(&h, 8) {
                Some(s) => (16, s),
                None => break,
            },
            Some(s) => (8, u64::from(s)),
            None => break,
        };
        // Anything but box after box isn't one of these files.
        if size < head || !kind.iter().all(|c| (0x20..0x7f).contains(c) || *c == 0xa9) {
            break;
        }
        // The last one may be cut short: a file that didn't all arrive.
        out.push((kind, at + head, (size - head).min(len - at - head)));
        at = match at.checked_add(size) {
            Some(n) => n,
            None => break,
        };
    }
    Ok(out)
}

fn handler(trak: &[u8]) -> Option<[u8; 4]> {
    path_to(trak, &[b"mdia", b"hdlr"])?.get(8..12)?.try_into().ok()
}

/// tkhd's flag 1: the track is in the movie.
fn enabled(trak: &[u8]) -> bool {
    child(trak, b"tkhd").and_then(|t| t.get(3)).is_some_and(|f| f & 1 != 0)
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// tkhd's matrix, as quarter turns and flips; anything else shows as
/// stored.
fn turn(tkhd: &[u8]) -> Turn {
    let at = if tkhd.first() == Some(&1) { 52 } else { 40 };
    let v = |i: usize| match be32(tkhd, at + 4 * i).map(|v| v as i32) {
        Some(0x0001_0000) => Some(1i8),
        Some(-0x0001_0000) => Some(-1),
        Some(0) => Some(0),
        _ => None,
    };
    match (v(0), v(1), v(3), v(4)) {
        (Some(a), Some(b), Some(c), Some(d)) if (a != 0 && d != 0 && b == 0 && c == 0) || (a == 0 && d == 0 && b != 0 && c != 0) => Turn { a, b, c, d },
        _ => Turn::NONE,
    }
}

/// The video's format (stsd's first entry), with the rest of the movie
/// still to fill in.
fn picture_entry(stsd: &[u8]) -> Result<Movie, Why> {
    let (kind, entry) = stsd.get(8..).and_then(|b| boxes(b).next()).ok_or(Why::Damaged)?;
    let (codec, config) = match &kind {
        b"avc1" | b"avc3" => (Codec::H264, b"avcC"),
        b"hvc1" | b"hev1" => (Codec::H265, b"hvcC"),
        other => return Err(Why::Format(picture_name(other))),
    };
    let size = (u32::from(be16(entry, 24).ok_or(Why::Damaged)?), u32::from(be16(entry, 26).ok_or(Why::Damaged)?));
    if size.0.max(size.1) > MOST_SIDE || u64::from(size.0) * u64::from(size.1) > super::MOST_PIXELS {
        return Err(Why::TooLarge(size.0, size.1));
    }
    let inside = entry.get(78..).ok_or(Why::Damaged)?;
    let config = child(inside, config).ok_or(Why::Damaged)?.to_vec();
    let pixel = child(inside, b"pasp").and_then(|p| Some((be32(p, 0)?, be32(p, 4)?)));
    // A shape that's a mistake or a trick (a pixel 1000 wide) is square.
    let pixel = pixel.filter(|(w, h)| *w > 0 && *h > 0 && u64::from(*w) <= 4 * u64::from(*h) && u64::from(*h) <= 4 * u64::from(*w)).unwrap_or((1, 1));
    let colour = boxes(inside).filter(|(k, _)| k == b"colr").find_map(|(_, c)| match c.get(..4)? {
        b"nclx" => Some(Colour { matrix: be16(c, 8)?, full: c.get(10)? & 0x80 != 0 }),
        b"nclc" => Some(Colour { matrix: be16(c, 8)?, full: false }),
        _ => None,
    });
    Ok(Movie { codec, config, size, pixel, turn: Turn::NONE, colour, frames: vec![], end: 0, sound: None })
}

/// What a video format is called, by its four letters.
fn picture_name(kind: &[u8; 4]) -> String {
    match kind {
        b"vp08" => "VP8".into(),
        b"vp09" => "VP9".into(),
        b"av01" => "AV1".into(),
        b"mp4v" => "MPEG-4 Part 2".into(),
        b"s263" | b"h263" | b"H263" => "H.263".into(),
        b"vvc1" | b"vvi1" => "H.266".into(),
        b"dvh1" | b"dvhe" => "Dolby Vision".into(),
        b"encv" => "copy-protected".into(),
        b"jpeg" | b"mjpa" | b"mjpb" => "Motion JPEG".into(),
        [b'a', b'p', ..] => "ProRes".into(),
        _ => "in a format sigcord doesn't know".into(),
    }
}

/// The sound's config (AAC), or what its format is called.
fn sound_entry(trak: &[u8]) -> Result<Vec<u8>, String> {
    let stsd = path_to(trak, &[b"mdia", b"minf", b"stbl", b"stsd"]).unwrap_or_default();
    let kind = stsd.get(8..).and_then(|b| boxes(b).next()).map(|(k, _)| k).unwrap_or_default();
    let name = match &kind {
        b"mp4a" => match esds_config(stsd) {
            Some(asc) => return Ok(asc),
            None => "MP3 or an old kind of AAC",
        },
        b"ac-3" => "AC-3",
        b"ec-3" => "Dolby Digital Plus",
        b"ac-4" => "AC-4",
        b"Opus" => "Opus",
        b"samr" | b"sawb" => "AMR",
        b"alac" => "Apple Lossless",
        b"fLaC" => "FLAC",
        b".mp3" => "MP3",
        b"sowt" | b"twos" | b"lpcm" | b"in24" | b"in32" | b"fl32" | b"ipcm" | b"fpcm" | b"raw " | b"NONE" => "uncompressed",
        _ => "in a format sigcord doesn't know",
    };
    Err(name.into())
}

/// One track as it's read: its samples at the media's own times, then
/// shifted onto the movie's by its edit list.
struct Track {
    id: u32,
    scale: u32,
    /// Where in the media it starts, what waits before it, and how long it
    /// plays, in microseconds (none: to its end).
    from: i64,
    wait: i64,
    length: Option<i64>,
    samples: Vec<Sample>,
    /// Where the next fragment starts if it doesn't say, in the media's
    /// timescale.
    next: i64,
    /// The end of the last sample, in microseconds of the media.
    end: i64,
}

/// `t` in `scale` units a second, in microseconds.
fn micros(t: i64, scale: u32) -> i64 {
    (i128::from(t) * 1_000_000 / i128::from(scale.max(1))).clamp(i128::from(i64::MIN / 4), i128::from(i64::MAX / 4)) as i64
}

impl Track {
    fn new(trak: &[u8], movie_scale: u32) -> Result<Track, Why> {
        let tkhd = child(trak, b"tkhd").ok_or(Why::Damaged)?;
        let id = be32(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 }).ok_or(Why::Damaged)?;
        let scale = path_to(trak, &[b"mdia", b"mdhd"]).and_then(timescale).ok_or(Why::Damaged)?;
        let (from, wait, length) = path_to(trak, &[b"edts", b"elst"]).and_then(|e| edit(e, scale, movie_scale)).unwrap_or((0, 0, None));
        let stbl = path_to(trak, &[b"mdia", b"minf", b"stbl"]).ok_or(Why::Damaged)?;
        let mut t = Track { id, scale, from, wait, length, samples: vec![], next: 0, end: 0 };
        t.whole(stbl)?;
        Ok(t)
    }

    /// The samples of `stbl`'s tables: none in a file that's all fragments.
    fn whole(&mut self, stbl: &[u8]) -> Result<(), Why> {
        let stsz = child(stbl, b"stsz").ok_or(Why::Damaged)?;
        let n = be32(stsz, 8).ok_or(Why::Damaged)? as usize;
        if n > MOST_SAMPLES {
            return Err(Why::TooLong);
        }
        if n == 0 {
            return Ok(());
        }
        let sizes = sample_sizes(stsz).ok_or(Why::Damaged)?;
        let offsets = sample_offsets(stbl, &sizes).ok_or(Why::Damaged)?;
        let mut deltas = Runs::new(child(stbl, b"stts").ok_or(Why::Damaged)?);
        let mut shifts = child(stbl, b"ctts").map(Runs::new);
        // No table: every sample decodes on its own.
        let syncs = child(stbl, b"stss");
        let mut sync_at = 0usize;
        let mut t = 0i64;
        self.samples.reserve(n);
        for i in 0..n {
            let delta = i64::from(deltas.next().unwrap_or(0));
            let shift = shifts.as_mut().map_or(0, |s| i64::from(s.next().unwrap_or(0) as i32));
            let sync = syncs.is_none_or(|s| {
                while be32(s, 8 + 4 * sync_at).is_some_and(|k| (k as usize) < i + 1) {
                    sync_at += 1;
                }
                be32(s, 8 + 4 * sync_at) == Some(i as u32 + 1)
            });
            self.push(Sample { at: offsets[i], len: sizes[i], sync, pts: t + shift }, delta);
            t += delta;
        }
        self.next = t;
        Ok(())
    }

    /// Take a sample whose `pts` is still in the media's timescale.
    fn push(&mut self, s: Sample, delta: i64) {
        self.end = self.end.max(micros(s.pts.saturating_add(delta), self.scale));
        self.samples.push(Sample { pts: micros(s.pts, self.scale), ..s });
    }

    /// The samples on the movie's clock, and when the track ends: only
    /// those the file (of `len` bytes) really holds, so one cut short plays
    /// as far as it goes.
    fn finish(mut self, len: u64) -> Result<(Vec<Sample>, i64), Why> {
        let held = self.samples.iter().position(|s| s.len > MOST_SAMPLE || s.at.checked_add(u64::from(s.len)).is_none_or(|end| end > len)).unwrap_or(self.samples.len());
        if held < self.samples.len() {
            self.samples.truncate(held);
            self.end = self.samples.iter().map(|s| s.pts).max().unwrap_or(0);
        }
        // Nothing before the first sync sample can be decoded.
        if let Some(first) = self.samples.iter().position(|s| s.sync) {
            self.samples.drain(..first);
        } else if let Some(s) = self.samples.first_mut() {
            s.sync = true;
        }
        let by = self.wait - self.from;
        for s in &mut self.samples {
            s.pts += by;
        }
        let end = self.length.map_or(self.end + by, |l| (self.end + by).min(self.wait + l));
        // What's cut from the end isn't decoded, but for the frames others
        // before the cut are made from: those come first in decode order.
        let last = self.samples.iter().rposition(|s| s.pts < end).map_or(0, |i| i + 1);
        self.samples.truncate(last);
        Ok((self.samples, end.max(0)))
    }
}

/// An edit list's (first) edit: where it starts in the media, what empty
/// time comes before it, and its length, in microseconds.
fn edit(elst: &[u8], scale: u32, movie_scale: u32) -> Option<(i64, i64, Option<i64>)> {
    let (long, count) = (*elst.first()? == 1, be32(elst, 4)?);
    let mut wait = 0i64;
    for i in 0..count.min(16) as usize {
        let (length, start) = if long {
            let at = 8 + 20 * i;
            (be64(elst, at)?.min(i64::MAX as u64) as i64, be64(elst, at + 8)? as i64)
        } else {
            let at = 8 + 12 * i;
            (i64::from(be32(elst, at)?), i64::from(be32(elst, at + 4)? as i32))
        };
        if start < 0 {
            wait = wait.saturating_add(micros(length, movie_scale)).min(MOST_MS as i64 * 1000);
        } else {
            // Files in fragments write 0: all of it.
            return Some((micros(start, scale), wait, (length > 0).then(|| micros(length, movie_scale))));
        }
    }
    None
}

/// A table of runs (`stts`, `ctts`): a count, then what each of them is.
struct Runs<'a> {
    table: &'a [u8],
    at: usize,
    left: u32,
    value: u32,
}

impl<'a> Runs<'a> {
    fn new(table: &'a [u8]) -> Self {
        Runs { table, at: 8, left: 0, value: 0 }
    }
}

impl Iterator for Runs<'_> {
    type Item = u32;
    fn next(&mut self) -> Option<u32> {
        // An empty run is skipped; the table's end ends them.
        while self.left == 0 {
            (self.left, self.value) = (be32(self.table, self.at)?, be32(self.table, self.at + 4)?);
            self.at += 8;
        }
        self.left -= 1;
        Some(self.value)
    }
}

/// What a fragment's samples are when it doesn't say (`trex`, `tfhd`).
#[derive(Clone, Copy, Default)]
struct Defaults {
    delta: u32,
    size: u32,
    flags: u32,
}

/// The samples of a file written in fragments (`moof`), added to `tracks`.
fn fragments(src: &mut dyn Bytes, top: &[([u8; 4], u64, u64)], moov: &[u8], tracks: &mut [Track]) -> Result<(), Why> {
    let mvex = child(moov, b"mvex").unwrap_or_default();
    let defaults: Vec<Defaults> = tracks
        .iter()
        .map(|t| {
            let trex = boxes(mvex).filter(|(k, _)| k == b"trex").map(|(_, b)| b).find(|b| be32(b, 4) == Some(t.id)).unwrap_or_default();
            Defaults { delta: be32(trex, 12).unwrap_or(0), size: be32(trex, 16).unwrap_or(0), flags: be32(trex, 20).unwrap_or(0) }
        })
        .collect();
    for (_, at, size) in top.iter().filter(|b| &b.0 == b"moof") {
        if *size > MOST_INDEX {
            return Err(Why::Damaged);
        }
        // Cut short: what came before it plays.
        let Some(moof) = read_at(src, *at, *size as usize) else { break };
        // Its boxes' offsets count from where the box itself starts.
        let start = at.saturating_sub(8);
        for (_, traf) in boxes(&moof).filter(|(k, _)| k == b"traf") {
            let Some(tfhd) = child(traf, b"tfhd") else { continue };
            let Some(i) = tracks.iter().position(|t| be32(tfhd, 4) == Some(t.id)) else { continue };
            if fragment(&mut tracks[i], defaults[i], tfhd, traf, start).is_none() {
                return Err(Why::Damaged);
            }
            if tracks[i].samples.len() > MOST_SAMPLES {
                return Err(Why::TooLong);
            }
        }
    }
    Ok(())
}

/// One track's part of a fragment; None if its tables are cut short.
fn fragment(track: &mut Track, mut d: Defaults, tfhd: &[u8], traf: &[u8], moof: u64) -> Option<()> {
    let flags = be32(tfhd, 0)? & 0xff_ffff;
    let mut at = 8;
    let mut take = |on: u32, long: bool| -> Option<Option<u64>> {
        if flags & on == 0 {
            return Some(None);
        }
        let v = if long { be64(tfhd, at)? } else { u64::from(be32(tfhd, at)?) };
        at += if long { 8 } else { 4 };
        Some(Some(v))
    };
    let base = take(0x1, true)?.unwrap_or(moof);
    take(0x2, false)?;
    let small = |v: u64| v as u32;
    d.delta = take(0x8, false)?.map_or(d.delta, small);
    d.size = take(0x10, false)?.map_or(d.size, small);
    d.flags = take(0x20, false)?.map_or(d.flags, small);
    let mut t = match child(traf, b"tfdt") {
        Some(b) if b.first() == Some(&1) => be64(b, 4)?.min(i64::MAX as u64 / 4) as i64,
        Some(b) => i64::from(be32(b, 4)?),
        None => track.next,
    };
    let mut from = base;
    for (_, trun) in boxes(traf).filter(|(k, _)| k == b"trun") {
        let flags = be32(trun, 0)? & 0xff_ffff;
        let n = be32(trun, 4)? as usize;
        let mut at = 8;
        if flags & 0x1 != 0 {
            from = base.checked_add_signed(i64::from(be32(trun, at)? as i32))?;
            at += 4;
        }
        let mut first = None;
        if flags & 0x4 != 0 {
            first = Some(be32(trun, at)?);
            at += 4;
        }
        // With no table to bound it, the count alone would.
        if n > MOST_SAMPLES || track.samples.len() + n > MOST_SAMPLES + 1 {
            track.samples.resize(MOST_SAMPLES + 1, Sample { at: 0, len: 0, sync: false, pts: 0 });
            return Some(());
        }
        for i in 0..n {
            let mut field = |on: u32, or: u32| -> Option<u32> {
                if flags & on == 0 {
                    return Some(or);
                }
                let v = be32(trun, at)?;
                at += 4;
                Some(v)
            };
            let delta = field(0x100, d.delta)?;
            let len = field(0x200, d.size)?;
            let own = field(0x400, if i == 0 { first.unwrap_or(d.flags) } else { d.flags })?;
            let shift = field(0x800, 0)? as i32;
            // Flag 0x10000: it isn't a sync sample.
            track.push(Sample { at: from, len, sync: own & 0x1_0000 == 0, pts: t.saturating_add(i64::from(shift)) }, i64::from(delta));
            from = from.checked_add(u64::from(len))?;
            t = t.saturating_add(i64::from(delta));
        }
    }
    track.next = t;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAGMENTS: &[u8] = include_bytes!("../../assets/test/colours-frag.mp4");
    const COLOURS: &[u8] = include_bytes!("../../assets/test/colours.mp4");

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }

    /// An iPhone's file: a sound track in Apple's own format, then AAC.
    #[test]
    fn the_sound_track_it_can_play() {
        let moov = child(FRAGMENTS, b"moov").unwrap();
        let trak = boxes(moov).filter(|(k, _)| k == b"trak").map(|(_, b)| b).find(|t| handler(t) == Some(*b"soun")).unwrap();
        let mut other = trak.to_vec();
        let at = other.windows(4).position(|w| w == b"mp4a").unwrap();
        other[at..at + 4].copy_from_slice(b"apac");
        let with = |first: &[&[u8]]| {
            // Fragments' offsets don't mind the index growing.
            let body: Vec<u8> = first.iter().flat_map(|t| boxed(b"trak", t)).chain(boxes(moov).filter(|(k, b)| k != b"trak" || handler(b) != Some(*b"soun")).flat_map(|(k, b)| boxed(&k, b))).collect();
            let file: Vec<u8> = boxes(FRAGMENTS).flat_map(|(k, b)| if &k == b"moov" { boxed(b"moov", &body) } else { boxed(&k, b) }).collect();
            read(&mut std::io::Cursor::new(file)).unwrap().sound
        };
        let units = with(&[&other, trak]).unwrap().unwrap().units.len();
        assert!((185..=192).contains(&units), "4 s of AAC: {units}");
        assert_eq!(with(&[&other]).unwrap().err().as_deref(), Some("in a format sigcord doesn't know"));
        assert!(with(&[]).is_none());
    }

    /// The same frames at the same times, whole or in fragments (but for
    /// the delay the whole one's edit list takes off), each in the file.
    #[test]
    fn whole_and_in_fragments() {
        let whole = read(&mut std::io::Cursor::new(COLOURS)).unwrap();
        let parts = read(&mut std::io::Cursor::new(FRAGMENTS)).unwrap();
        let shape = |m: &Movie| {
            let first = m.frames.iter().map(|f| f.pts).min().unwrap();
            m.frames.iter().map(|f| (f.len, f.sync, (f.pts - first + 500) / 1000)).collect::<Vec<_>>()
        };
        assert_eq!(shape(&whole), shape(&parts));
        assert_eq!(whole.frames.iter().filter(|f| f.sync).count(), 4, "one a second");
        assert_eq!(whole.end, 4_000_000);
        for (m, file) in [(whole, COLOURS), (parts, FRAGMENTS)] {
            let sound = m.sound.unwrap().unwrap();
            assert!(m.frames.iter().chain(&sound.units).all(|s| s.at + u64::from(s.len) <= file.len() as u64));
        }
    }
}
