//! A video file's frames, decoded in the order they show: H.264 by
//! rust_h264 and HEVC by rust_h265, both Rust with no C, so a hostile
//! stream can at worst fail, not write over the app's memory. Every
//! parameter set, the index's and any inside the stream, is held to
//! [`super`]'s limits before the decoder sees it, since that's what it
//! sizes its pictures by.

use super::mp4::{read_at, Bytes, Codec, Colour, Movie};
use super::picture::{Plane, Yuv};
use super::{picture_fits, Format, Why};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

/// Pictures this big and up are decoded several at once (a 1080p phone
/// video takes one core most of its time).
const MANY_FROM: u64 = 1280 * 720;
/// At most this many at once: each holds a picture's memory.
const MOST_THREADS: usize = 8;

/// The frames of `movie` from `src`.
pub(super) struct Frames {
    src: Box<dyn Bytes>,
    pub movie: Movie,
    decoder: Decoder,
    /// The next sample to decode.
    next: usize,
    /// Decoded, waiting to be taken.
    ready: VecDeque<(i64, Yuv)>,
    /// Asked for everything still inside the decoder.
    flushed: bool,
    /// A stream error since the last sync sample: which frame is which is
    /// settled again there.
    hurt: bool,
    /// Playing has fallen behind: H.264 frames no other is made from (its
    /// B-frames, mostly) are left out.
    pub hurry: bool,
    colour: Option<Colour>,
    /// Pictures decoded so far, and what the decoder last refused.
    made: u64,
    refused: Option<Why>,
}

impl Frames {
    pub fn new(src: Box<dyn Bytes>, movie: Movie) -> Result<Self, Why> {
        let (decoder, colour) = Decoder::new(&movie)?;
        let colour = movie.colour.or(colour);
        Ok(Frames { src, movie, decoder, next: 0, ready: VecDeque::new(), flushed: false, hurt: false, hurry: false, colour, made: 0, refused: None })
    }

    pub fn source(&mut self) -> &mut dyn Bytes {
        &mut *self.src
    }

    /// The sync sample a picture at `pts` decodes from: the last one
    /// showing at or before it.
    pub fn sync_before(&self, pts: i64) -> usize {
        self.movie.frames.iter().rposition(|s| s.sync && s.pts <= pts).unwrap_or(0)
    }

    /// How far decoding has got.
    pub fn at(&self) -> usize {
        self.next
    }

    /// Start again from sample `i` (a sync sample).
    pub fn restart(&mut self, i: usize) -> Result<(), Why> {
        self.decoder = Decoder::new(&self.movie)?.0;
        self.next = i;
        self.ready.clear();
        self.flushed = false;
        self.hurt = false;
        Ok(())
    }

    /// The next frame in the order they show, with when (microseconds;
    /// negative for what's cut from the front); None at the end. A damaged
    /// frame is passed over. An error when nothing here could be decoded.
    pub fn next(&mut self) -> Result<Option<(i64, Yuv)>, Why> {
        loop {
            if let Some(f) = self.ready.pop_front() {
                self.made += 1;
                // Cut from the end, but decoded for the frames before it.
                if f.0 >= self.movie.end {
                    continue;
                }
                return Ok(Some(f));
            }
            let Some(s) = self.movie.frames.get(self.next).copied() else {
                if self.flushed {
                    return if self.made == 0 { Err(self.refused.clone().unwrap_or(Why::Damaged)) } else { Ok(None) };
                }
                self.flushed = true;
                self.ready.extend(self.decoder.flush());
                continue;
            };
            self.next += 1;
            if s.sync && std::mem::take(&mut self.hurt) {
                self.ready.extend(self.decoder.flush());
            }
            let bytes = read_at(&mut *self.src, s.at, s.len as usize).ok_or(Why::Unreadable)?;
            if self.hurry && self.decoder.spare(&bytes) {
                continue;
            }
            match self.decoder.feed(&bytes, s.pts, &mut self.ready) {
                Ok(()) => {}
                // Too large, or a kind of the format it doesn't decode: so
                // is the rest.
                Err(e @ (Why::TooLarge(..) | Why::Format(_))) if self.made == 0 => return Err(e),
                Err(e) => {
                    self.hurt = true;
                    self.refused = Some(e);
                }
            }
        }
    }

    /// What the pictures' numbers mean: the index's word, else the stream's.
    pub fn colour(&self) -> Option<Colour> {
        self.colour
    }
}

enum Kind {
    H264(rust_h264::threading::ThreadedDecoder),
    H265(Box<rust_h265::Decoder>),
}

struct Decoder {
    kind: Kind,
    /// Bytes in the length before each NAL unit.
    prefix: u8,
    /// When the frames inside the decoder show. It gives frames back in
    /// the order they show, so the earliest here is the next one's.
    inside: BinaryHeap<Reverse<i64>>,
    /// HEVC: the pictures decoding can start at met so far (2: more than
    /// one). Those shown before the first but decoded after it may need
    /// ones from before it, and the decoder leaves them out.
    starts: u8,
}

impl Decoder {
    fn new(movie: &Movie) -> Result<(Self, Option<Colour>), Why> {
        let big = u64::from(movie.size.0) * u64::from(movie.size.1) >= MANY_FROM;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let threads = if big { cores.saturating_sub(1).clamp(1, MOST_THREADS) } else { 1 };
        let mut colour = None;
        let (kind, prefix) = match movie.codec {
            Codec::H264 => {
                let c = rust_h264::nal::parse_avcc_config(&movie.config).map_err(|_| Why::Damaged)?;
                let mut depth = reorder_depth(movie);
                for nal in c.sps_nals.iter() {
                    let sps = h264_sps(nal)?;
                    // The stream may say more than an index without its
                    // frames' own times.
                    depth = depth.max(sps.max_reorder_frames.unwrap_or(0).min(16) as usize);
                    // 2: not said.
                    colour = Some(Colour { matrix: if sps.matrix == 0 { 2 } else { u16::from(sps.matrix) }, full: sps.full_range });
                }
                let mut d = rust_h264::threading::ThreadedDecoder::with_max_depth(threads, depth);
                for nal in c.sps_nals.iter().chain(&c.pps_nals) {
                    d.decode_nal(nal).map_err(h264_why)?;
                }
                (Kind::H264(d), c.length_size as u8)
            }
            Codec::H265 => {
                let limits = rust_h265::DecodeLimits { max_picture_pixels: super::MOST_PIXELS, max_picture_memory_bytes: super::MOST_KEPT_BYTES };
                let mut d = rust_h265::Decoder::with_limits(limits).with_display_order().with_threads(threads);
                let (prefix, units) = hvcc(&movie.config).ok_or(Why::Damaged)?;
                for unit in units {
                    let Some(nal) = rust_h265::parse_nal(unit) else { continue };
                    if nal.nal_unit_type == rust_h265::NalUnitType::Sps {
                        h265_sps_ok(&nal.rbsp)?;
                    }
                    d.decode_nal(&nal).map_err(h265_why)?;
                }
                (Kind::H265(Box::new(d)), prefix)
            }
        };
        Ok((Decoder { kind, prefix, inside: BinaryHeap::new(), starts: 0 }, colour))
    }

    /// Whether no other frame is made from this one (H.264 says so in the
    /// first byte of each of its slices).
    fn spare(&self, sample: &[u8]) -> bool {
        let Kind::H264(_) = &self.kind else { return false };
        let (mut rest, mut slices) = (sample, 0);
        while let Some((len, after)) = rest.split_at_checked(usize::from(self.prefix)) {
            let len = len.iter().fold(0usize, |n, b| n << 8 | usize::from(*b));
            let Some((unit, next)) = after.split_at_checked(len) else { return false };
            if let Some(b) = unit.first().filter(|b| matches!(**b & 0x1f, 1..=5)) {
                if b & 0x60 != 0 {
                    return false;
                }
                slices += 1;
            }
            rest = next;
        }
        slices > 0
    }

    /// One sample in; the frames that come out go to `out`.
    fn feed(&mut self, sample: &[u8], pts: i64, out: &mut VecDeque<(i64, Yuv)>) -> Result<(), Why> {
        let mut first = true;
        let mut bad = None;
        match &mut self.kind {
            Kind::H264(d) => {
                use rust_h264::nal::NalUnitType as N;
                for nal in rust_h264::nal::parse_avcc(sample, usize::from(self.prefix)) {
                    if nal.nal_unit_type == N::Sps {
                        h264_sps(&nal)?;
                    }
                    if matches!(nal.nal_unit_type, N::Slice | N::SliceIdr) && std::mem::take(&mut first) {
                        self.inside.push(Reverse(pts));
                    }
                    match d.decode_nal(&nal) {
                        Ok(frames) => out.extend(frames.into_iter().filter_map(|f| Some((self.inside.pop()?.0, h264_yuv(f)?)))),
                        Err(e) => bad = Some(h264_why(e)),
                    }
                }
            }
            Kind::H265(d) => {
                use rust_h265::NalUnitType as N;
                for nal in rust_h265::parse_hvcc(sample, self.prefix) {
                    let kind = nal.nal_unit_type;
                    if kind == N::Sps {
                        h265_sps_ok(&nal.rbsp)?;
                    }
                    if kind.is_vcl() && nal.nuh_layer_id == 0 && std::mem::take(&mut first) {
                        if kind.is_irap() {
                            self.starts = (self.starts + 1).min(2);
                        }
                        if self.starts > 1 || !matches!(kind, N::RaslN | N::RaslR) {
                            self.inside.push(Reverse(pts));
                        }
                    }
                    if let Err(e) = d.decode_nal(&nal) {
                        bad = Some(h265_why(e));
                    }
                    while let Some(f) = d.next_output() {
                        out.extend(self.inside.pop().and_then(|t| Some((t.0, h265_yuv(f)?))));
                    }
                }
            }
        }
        bad.map_or(Ok(()), Err)
    }

    /// Everything still inside, in order.
    fn flush(&mut self) -> Vec<(i64, Yuv)> {
        let mut out = vec![];
        match &mut self.kind {
            Kind::H264(d) => {
                for f in d.flush() {
                    out.extend(self.inside.pop().and_then(|t| Some((t.0, h264_yuv(f)?))));
                }
            }
            Kind::H265(d) => {
                while let Some(f) = d.flush() {
                    out.extend(self.inside.pop().and_then(|t| Some((t.0, h265_yuv(f)?))));
                }
            }
        }
        // Frames the decoder lost to damage never come.
        self.inside.clear();
        out
    }
}

/// How many frames must wait inside the decoder for one that shows before
/// them, by the index (H.264 leaves it out of many streams, and 16, its
/// most, would hold half a second of pictures).
fn reorder_depth(movie: &Movie) -> usize {
    let mut later = vec![i64::MAX; movie.frames.len() + 1];
    for (i, s) in movie.frames.iter().enumerate().rev() {
        later[i] = later[i + 1].min(s.pts);
    }
    let (mut waiting, mut most) = (BinaryHeap::new(), 0);
    for (i, s) in movie.frames.iter().enumerate() {
        waiting.push(Reverse(s.pts));
        while waiting.peek().is_some_and(|t| t.0 <= later[i + 1]) {
            waiting.pop();
        }
        most = most.max(waiting.len());
        if most >= 16 {
            return 16;
        }
    }
    most.max(1)
}

fn h264_why(e: rust_h264::error::DecodeError) -> Why {
    match e {
        rust_h264::error::DecodeError::Unsupported(what) => Why::Format(Format::Uncommon("H.264", what.to_string())),
        _ => Why::Damaged,
    }
}

fn h265_why(e: rust_h265::DecodeError) -> Why {
    match e {
        rust_h265::DecodeError::Unsupported(what) => Why::Format(Format::Uncommon("HEVC", what.to_string())),
        _ => Why::Damaged,
    }
}

/// What an H.264 SPS says, if it's within the limits.
fn h264_sps(nal: &rust_h264::nal::NalUnit<'_>) -> Result<rust_h264::nal::SpsInfo, Why> {
    let i = rust_h264::nal::parse_sps_info(nal).map_err(h264_why)?;
    if !picture_fits(i.coded_width, i.coded_height, i.reference_frames, i.bit_depth_luma.div_ceil(8)) {
        return Err(Why::TooLarge(i.coded_width, i.coded_height));
    }
    Ok(i)
}

/// An HEVC SPS within the limits. The decoder checks the picture's size
/// itself, but not how many pictures the stream has it keep.
fn h265_sps_ok(rbsp: &[u8]) -> Result<(), Why> {
    let s = h265_sps(rbsp).ok_or(Why::Damaged)?;
    if picture_fits(s.width, s.height, s.kept, s.depth.div_ceil(8)) {
        Ok(())
    } else {
        Err(Why::TooLarge(s.width, s.height))
    }
}

#[derive(Debug, PartialEq)]
struct Sps {
    width: u32,
    height: u32,
    depth: u32,
    kept: u32,
}

/// The start of an HEVC SPS (H.265, 7.3.2.2.1), as far as the number of
/// pictures it keeps.
fn h265_sps(rbsp: &[u8]) -> Option<Sps> {
    let mut b = Bits { data: rbsp, at: 0 };
    b.skip(4)?;
    let layers = b.take(3)?;
    b.skip(1)?;
    // The profile, tier and level: 88 bits and 8, then each lower layer's.
    b.skip(96)?;
    let present: Vec<(u32, u32)> = (0..layers).map(|_| Some((b.take(1)?, b.take(1)?))).collect::<Option<_>>()?;
    if layers > 0 {
        b.skip(2 * (8 - layers as usize))?;
    }
    for (profile, level) in present {
        b.skip(88 * profile as usize + 8 * level as usize)?;
    }
    b.ue()?; // its id
    if b.ue()? == 3 {
        b.skip(1)?;
    }
    let (width, height) = (b.ue()?, b.ue()?);
    if b.take(1)? == 1 {
        for _ in 0..4 {
            b.ue()?;
        }
    }
    let depth = 8 + b.ue()?.max(b.ue()?).min(8);
    b.ue()?; // the picture order count's bits
    let from = if b.take(1)? == 1 { 0 } else { layers };
    let mut kept = 1;
    for _ in from..=layers {
        kept = kept.max(b.ue()?.saturating_add(1));
        b.ue()?;
        b.ue()?;
    }
    Some(Sps { width, height, depth, kept })
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.data.get(self.at / 8)?;
            v = v << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Some(v)
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        self.at += n;
        (self.at <= self.data.len() * 8).then_some(())
    }

    /// An Exp-Golomb number.
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.take(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1u32 << zeros) - 1 + self.take(zeros)?)
    }
}

/// `hvcC`: the length before each NAL unit, and the parameter sets.
fn hvcc(b: &[u8]) -> Option<(u8, Vec<&[u8]>)> {
    let prefix = (b.get(21)? & 3) + 1;
    let (mut at, mut units) = (23, vec![]);
    for _ in 0..*b.get(22)? {
        let n = u16::from_be_bytes([*b.get(at + 1)?, *b.get(at + 2)?]);
        at += 3;
        for _ in 0..n {
            let len = usize::from(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]));
            units.push(b.get(at + 2..at + 2 + len)?);
            at += 2 + len;
        }
    }
    Some((prefix, units))
}

fn h264_yuv(f: rust_h264::decoder::Frame) -> Option<Yuv> {
    let sub = (1, if f.chroma_format == rust_h264::decoder::ChromaFormat::Yuv422 { 0 } else { 1 });
    let plane = |v: Vec<u8>| if f.bit_depth > 8 { Plane::Pairs(v) } else { Plane::Bytes(v) };
    Yuv { w: f.width as usize, h: f.height as usize, sub, depth: f.bit_depth, planes: Some((plane(f.u), plane(f.v))), y: plane(f.y) }.whole()
}

fn h265_yuv(f: rust_h265::Frame) -> Option<Yuv> {
    let plane = |p: rust_h265::PixelData| match p {
        rust_h265::PixelData::U8(v) => Plane::Bytes(v),
        rust_h265::PixelData::U16(v) => Plane::Words(v),
    };
    let sub = if f.chroma_format_idc == 3 { (0, 0) } else { (1, 1) };
    let planes = (f.chroma_format_idc != 0).then(|| (plane(f.u), plane(f.v)));
    Yuv { w: f.width as usize, h: f.height as usize, sub, depth: f.bit_depth, planes, y: plane(f.y) }.whole()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_hevc_sps_as_far_as_its_limits() {
        let file = include_bytes!("../../../guild-core/assets/test/colours-hevc.mp4");
        let at = file.windows(4).position(|w| w == b"hvcC").unwrap() + 4;
        let (prefix, units) = hvcc(&file[at..]).unwrap();
        assert_eq!(prefix, 4);
        let sps = units.iter().filter_map(|u| rust_h265::parse_nal(u)).find(|n| n.nal_unit_type == rust_h265::NalUnitType::Sps).unwrap().rbsp.to_vec();
        // 180 lines are coded as 184; x265 keeps five pictures.
        let s = h265_sps(&sps).unwrap();
        assert_eq!((s.width, s.height, s.depth), (320, 184, 10));
        assert!((2..=6).contains(&s.kept), "{s:?}");
        assert_eq!(h265_sps_ok(&sps), Ok(()));
        // Cut anywhere, it's read or refused, never read past.
        for n in 0..sps.len() {
            let _ = h265_sps(&sps[..n]);
        }
        for n in 0..60 {
            let _ = hvcc(&file[at..at + n]);
        }
        let mut b = Bits { data: &[0b1_010_011_0, 0b0100_0000], at: 0 };
        assert_eq!([b.ue(), b.ue(), b.ue(), b.ue()], [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!(Bits { data: &[0; 8], at: 0 }.ue(), None, "a number with no end");
    }

    /// Behind, it leaves out only frames others don't need: the rest come
    /// out the same, at the same times.
    #[test]
    fn in_a_hurry_it_leaves_out_what_no_other_frame_needs() {
        let all = |hurry: bool| {
            let mut src = std::io::Cursor::new(&include_bytes!("../../../guild-core/assets/test/colours.mp4")[..]);
            let movie = super::super::mp4::read(&mut src).unwrap();
            let mut f = Frames::new(Box::new(src), movie).unwrap();
            f.hurry = hurry;
            let mut out = vec![];
            while let Some((pts, y)) = f.next().unwrap() {
                out.push((pts, y.picture((8, 8), super::super::mp4::Turn::NONE, None).bgra));
            }
            out
        };
        let (every, some) = (all(false), all(true));
        assert_eq!(every.len(), 120);
        assert!((30..100).contains(&some.len()), "{} frames", some.len());
        assert!(some.iter().all(|f| every.contains(f)));
    }
}
