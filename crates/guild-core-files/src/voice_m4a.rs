//! A voice message's file made from samples (see DESIGN.md, Recording voice
//! messages), for the recorders with no AAC encoder of their system's: the
//! microphone on Linux and Windows, and the demo's made-up voice there. The
//! Mac and the phones record through their system's encoder; this makes the
//! same file, as `voice_note` says: AAC-LC (ruaac, pure Rust, MIT) at 44.1
//! kHz, mono, 64 kbit/s, in an MPEG-4 file. Its edit list trims the
//! encoder's priming, so the file is as long as what was recorded.
//!
//! Windows has an AAC encoder of its own (Media Foundation's), but it makes
//! only 96 to 192 kbit/s, not the phone's 64; this one makes what the phone
//! does, the same on both.
//!
//! [`decode`] and [`probe`] are the way back, for any voice message, ours
//! or one received (see DESIGN.md, Playing voice messages): AAC-LC in
//! MPEG-4 (ours, the phones', Signal's iPhone app's) or in ADTS frames
//! (Signal-Android's). `probe` reads its length from the index alone;
//! `decode` gives its samples where the player reads no AAC (Linux's
//! `pw-play`, `paplay` and `aplay`, and Windows').
//!
//! Not translated: its errors are the log's, but for one.

use crate::voice_note as vn;
use std::path::Path;

/// Samples in an AAC frame (one access unit).
const FRAME: usize = 1024;
/// Access units to a chunk of the file (about 0.74 s), as players expect
/// rather than one chunk for the whole hour.
const CHUNK: usize = 32;

/// Samples in, AAC out, the file at the end.
pub struct Encoder {
    resample: Option<Resampler>,
    aac: ruaac::AacEncoder,
    /// Samples at core's rate waiting for a whole frame.
    pending: Vec<f32>,
    /// One access unit at a time.
    au: Vec<u8>,
    /// The access units end to end, and each one's size: an hour is about
    /// 29 MB, so they wait in memory and the file is written whole, its
    /// index first (players start without reading to the end).
    data: Vec<u8>,
    sizes: Vec<u32>,
    /// Samples given, at the input's rate.
    given: u64,
    rate: u32,
}

impl Encoder {
    /// For mono samples at `rate` (resampled to core's when it differs).
    pub fn new(rate: u32) -> Result<Self, String> {
        if rate == 0 {
            return Err("no sample rate".into());
        }
        let options = ruaac::EncoderOptions::new(vn::SAMPLE_RATE, vn::CHANNELS as usize).bitrate(vn::BIT_RATE);
        let aac = ruaac::AacEncoder::new(&options).map_err(|e| format!("the AAC encoder won't start ({e:?})"))?;
        Ok(Encoder {
            resample: (rate != vn::SAMPLE_RATE).then(|| Resampler::new(rate, vn::SAMPLE_RATE)),
            aac,
            pending: Vec::with_capacity(FRAME * 4),
            au: Vec::new(),
            data: Vec::new(),
            sizes: Vec::new(),
            given: 0,
            rate,
        })
    }

    /// Mono samples, -1 to 1.
    pub fn push(&mut self, samples: &[f32]) -> Result<(), String> {
        self.given += samples.len() as u64;
        match &mut self.resample {
            Some(r) => r.push(samples, &mut self.pending),
            None => self.pending.extend_from_slice(samples),
        }
        self.encode_whole_frames()
    }

    /// Interleaved samples of `channels` channels, mixed to one.
    pub fn push_interleaved(&mut self, samples: &[f32], channels: usize) -> Result<(), String> {
        if channels <= 1 {
            return self.push(samples);
        }
        let mono: Vec<f32> = samples.chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
        self.push(&mono)
    }

    /// How long what was given is, in milliseconds.
    pub fn ms(&self) -> u64 {
        self.given * 1000 / u64::from(self.rate)
    }

    fn encode_whole_frames(&mut self) -> Result<(), String> {
        let whole = self.pending.len() / FRAME * FRAME;
        for at in (0..whole).step_by(FRAME) {
            let frame = &self.pending[at..at + FRAME];
            if self.aac.encode(frame, &mut self.au).map_err(|e| format!("AAC: {e:?}"))? {
                self.data.extend_from_slice(&self.au);
                self.sizes.push(self.au.len() as u32);
            }
        }
        self.pending.drain(..whole);
        Ok(())
    }

    /// The rest encoded, and the file written at `path`. How long it is
    /// (milliseconds).
    pub fn finish(mut self, path: &Path) -> Result<u64, String> {
        if self.given == 0 {
            return Err(crate::tr!("nothing was recorded", in "why a voice message couldn't be recorded").into());
        }
        if let Some(r) = &mut self.resample {
            r.finish(&mut self.pending);
        }
        self.encode_whole_frames()?;
        if !self.pending.is_empty() {
            let rest = std::mem::take(&mut self.pending);
            if self.aac.encode(&rest, &mut self.au).map_err(|e| format!("AAC: {e:?}"))? {
                self.data.extend_from_slice(&self.au);
                self.sizes.push(self.au.len() as u32);
            }
        }
        while self.aac.finish(&mut self.au).map_err(|e| format!("AAC: {e:?}"))? {
            self.data.extend_from_slice(&self.au);
            self.sizes.push(self.au.len() as u32);
        }
        let track = Track { asc: self.aac.config().to_bytes(), sizes: &self.sizes, priming: self.aac.priming() as u32, length: self.aac.samples_in() };
        write_file(path, &track, &self.data).map_err(|e| e.to_string())?;
        Ok(self.ms())
    }
}

/// `frames` samples encoded into the file at `path`, `fill` giving them
/// (mono, -1 to 1, at core's rate) a second at a time: the demo's made-up
/// voice, as the Mac's `write_m4a` makes it there.
pub fn write(path: &Path, frames: usize, mut fill: impl FnMut(usize, &mut [f32])) -> Result<(), String> {
    let mut enc = Encoder::new(vn::SAMPLE_RATE)?;
    let mut chunk = vec![0f32; vn::SAMPLE_RATE as usize];
    let mut at = 0;
    while at < frames {
        let n = (frames - at).min(chunk.len());
        fill(at, &mut chunk[..n]);
        enc.push(&chunk[..n])?;
        at += n;
    }
    enc.finish(path).map(|_| ())
}

// ------------------------------------------------------------- resampling

/// Taps each side of a resampled sample, and fractional positions tabled.
const TAPS: usize = 32;
const PHASES: usize = 256;

/// From one sample rate to another, for a microphone that won't give
/// core's (Windows' shared devices run at their own, often 48 kHz): a
/// windowed sinc (Blackman, 64 taps), its cutoff at 90% of the lower
/// rate's half (19.8 kHz into 44.1), so nothing above that half folds back
/// into what's heard.
pub struct Resampler {
    from: u64,
    to: u64,
    /// Input not used up yet: `buf[0]` is input sample `base` (negative
    /// at first: the silence before the first sample).
    buf: Vec<f32>,
    base: i64,
    /// Input samples given, and output samples made.
    given: u64,
    made: u64,
    /// `PHASES + 1` rows of `2 * TAPS` weights.
    table: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let cutoff = 0.9 * (f64::from(to) / f64::from(from)).min(1.);
        let mut table = Vec::with_capacity((PHASES + 1) * 2 * TAPS);
        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let row: Vec<f64> = (0..2 * TAPS)
                .map(|j| {
                    // Distance from the output's position to input tap j.
                    let d = frac + (TAPS as f64 - 1.) - j as f64;
                    let u = d / TAPS as f64;
                    if u.abs() >= 1. {
                        return 0.;
                    }
                    let x = std::f64::consts::PI * cutoff * d;
                    let sinc = if x.abs() < 1e-9 { 1. } else { x.sin() / x };
                    let w = 0.42 + 0.5 * (std::f64::consts::PI * u).cos() + 0.08 * (2. * std::f64::consts::PI * u).cos();
                    cutoff * sinc * w
                })
                .collect();
            // Steady sound passes at its own level.
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|w| (w / sum) as f32));
        }
        Resampler { from: u64::from(from), to: u64::from(to), buf: vec![0.; TAPS - 1], base: -(TAPS as i64 - 1), given: 0, made: 0, table }
    }

    /// Resample `input`, appending what's ready to `out` (the last few
    /// wait for what follows them).
    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.given += input.len() as u64;
        self.buf.extend_from_slice(input);
        self.make(u64::MAX, out);
    }

    /// The last samples, as if silence followed: as many in all as the
    /// input's length at the new rate.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let total = (self.given * self.to).div_ceil(self.from);
        self.buf.extend(std::iter::repeat_n(0., TAPS + 1));
        self.make(total, out);
    }

    fn make(&mut self, until: u64, out: &mut Vec<f32>) {
        let end = self.base + self.buf.len() as i64;
        while self.made < until {
            let pos = self.made * self.from;
            let (i, rem) = ((pos / self.to) as i64, pos % self.to);
            if i + TAPS as i64 >= end {
                break;
            }
            let first = (i - TAPS as i64 + 1 - self.base) as usize;
            let taps = &self.buf[first..first + 2 * TAPS];
            let at = rem as f64 * PHASES as f64 / self.to as f64;
            let (p, t) = (at as usize, (at - at.floor()) as f32);
            let (a, b) = (&self.table[p * 2 * TAPS..][..2 * TAPS], &self.table[(p + 1) * 2 * TAPS..][..2 * TAPS]);
            let y: f32 = taps.iter().zip(a.iter().zip(b)).map(|(x, (wa, wb))| x * (wa + (wb - wa) * t)).sum();
            out.push(y);
            self.made += 1;
        }
        // Drop input no later sample reaches.
        let next = ((self.made * self.from / self.to) as i64 - TAPS as i64 + 1 - self.base).max(0) as usize;
        let drop = next.min(self.buf.len());
        if drop > 4096 {
            self.buf.drain(..drop);
            self.base += drop as i64;
        }
    }
}

// --------------------------------------------------------------- the file

/// What the file's index says about its one track.
struct Track<'a> {
    /// The AudioSpecificConfig (the esds's), the encoder's.
    asc: Vec<u8>,
    sizes: &'a [u32],
    /// Samples before the first one recorded, and how many were.
    priming: u32,
    length: u64,
}

/// ftyp, moov, then mdat: the index first, as Apple's and the phones'
/// recorders write it, so a player needs no seek to the end.
fn write_file(path: &Path, track: &Track, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let ftyp = ftyp();
    let moov_len = moov(track, 0).len();
    let moov = moov(track, (ftyp.len() + moov_len + 8) as u64);
    debug_assert_eq!(moov.len(), moov_len);
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    out.write_all(&ftyp)?;
    out.write_all(&moov)?;
    out.write_all(&(8 + data.len() as u32).to_be_bytes())?;
    out.write_all(b"mdat")?;
    out.write_all(data)?;
    out.flush()
}

/// Boxes as they're written: each opened, filled, then closed with its size.
#[derive(Default)]
struct Boxes(Vec<u8>);

impl Boxes {
    fn open(&mut self, kind: &[u8; 4]) -> usize {
        let at = self.0.len();
        self.0.extend_from_slice(&[0; 4]);
        self.0.extend_from_slice(kind);
        at
    }
    /// A "full box": a version and flags first.
    fn full(&mut self, kind: &[u8; 4], version: u8, flags: u32) -> usize {
        let at = self.open(kind);
        self.u32(u32::from(version) << 24 | flags);
        at
    }
    fn close(&mut self, at: usize) {
        let n = (self.0.len() - at) as u32;
        self.0[at..at + 4].copy_from_slice(&n.to_be_bytes());
    }
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
    fn zeros(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }
    /// The identity matrix of mvhd and tkhd.
    fn matrix(&mut self) {
        for v in [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            self.u32(v);
        }
    }
    /// An MPEG-4 descriptor's tag and length, the length in four bytes as
    /// ffmpeg and Apple write it.
    fn descriptor(&mut self, tag: u8, len: usize) {
        self.u8(tag);
        for shift in [21, 14, 7] {
            self.u8(0x80 | ((len >> shift) & 0x7f) as u8);
        }
        self.u8((len & 0x7f) as u8);
    }
}

fn ftyp() -> Vec<u8> {
    let mut b = Boxes::default();
    let at = b.open(b"ftyp");
    b.bytes(b"M4A ");
    b.u32(0);
    for brand in [b"M4A ", b"mp42", b"isom"] {
        b.bytes(brand);
    }
    b.close(at);
    b.0
}

/// ISO 639-2 "und", packed as mdhd keeps it.
const UNDETERMINED: u16 = (21 << 10) | (14 << 5) | 4;

/// The index of one AAC track whose access units start `base` bytes into
/// the file, back to back.
fn moov(t: &Track, base: u64) -> Vec<u8> {
    let rate = vn::SAMPLE_RATE;
    let n = t.sizes.len();
    let media = (n * FRAME) as u32;
    let length = t.length as u32;
    let bytes: u64 = t.sizes.iter().map(|s| u64::from(*s)).sum();
    let avg = (bytes * 8 * u64::from(rate) / (n.max(1) * FRAME) as u64) as u32;
    // The most in any second (43 frames), and the largest frame.
    let second = (rate as usize).div_ceil(FRAME);
    let max = t.sizes.windows(second.min(n).max(1)).map(|w| w.iter().map(|s| u64::from(*s)).sum::<u64>()).max().unwrap_or(0);
    let max = (max * 8 * u64::from(rate) / (second.min(n).max(1) * FRAME) as u64) as u32;
    let largest = t.sizes.iter().copied().max().unwrap_or(0);

    let mut b = Boxes::default();
    let moov = b.open(b"moov");
    let mvhd = b.full(b"mvhd", 0, 0);
    b.zeros(8); // created, modified
    b.u32(rate);
    b.u32(length);
    b.u32(0x0001_0000); // rate 1.0
    b.u16(0x0100); // volume 1.0
    b.zeros(10);
    b.matrix();
    b.zeros(24);
    b.u32(2); // next track id
    b.close(mvhd);

    let trak = b.open(b"trak");
    let tkhd = b.full(b"tkhd", 0, 0x3); // enabled, in the movie
    b.zeros(8);
    b.u32(1); // track id
    b.zeros(4);
    b.u32(length);
    b.zeros(8);
    b.u16(0); // layer
    b.u16(0); // alternate group
    b.u16(0x0100); // volume
    b.zeros(2);
    b.matrix();
    b.zeros(8); // width, height
    b.close(tkhd);
    // What plays: the recording, after the encoder's priming.
    let edts = b.open(b"edts");
    let elst = b.full(b"elst", 0, 0);
    b.u32(1);
    b.u32(length);
    b.u32(t.priming);
    b.u32(0x0001_0000);
    b.close(elst);
    b.close(edts);

    let mdia = b.open(b"mdia");
    let mdhd = b.full(b"mdhd", 0, 0);
    b.zeros(8);
    b.u32(rate);
    b.u32(media);
    b.u16(UNDETERMINED);
    b.u16(0);
    b.close(mdhd);
    let hdlr = b.full(b"hdlr", 0, 0);
    b.u32(0);
    b.bytes(b"soun");
    b.zeros(12);
    b.bytes(b"SoundHandler\0");
    b.close(hdlr);

    let minf = b.open(b"minf");
    let smhd = b.full(b"smhd", 0, 0);
    b.u32(0);
    b.close(smhd);
    let dinf = b.open(b"dinf");
    let dref = b.full(b"dref", 0, 0);
    b.u32(1);
    let url = b.full(b"url ", 0, 1); // in this file
    b.close(url);
    b.close(dref);
    b.close(dinf);

    let stbl = b.open(b"stbl");
    let stsd = b.full(b"stsd", 0, 0);
    b.u32(1);
    let mp4a = b.open(b"mp4a");
    b.zeros(6);
    b.u16(1); // data reference
    b.zeros(8);
    b.u16(vn::CHANNELS as u16);
    b.u16(16);
    b.zeros(4);
    b.u32(rate << 16);
    let esds = b.full(b"esds", 0, 0);
    let config_len = 13 + 5 + t.asc.len();
    b.descriptor(0x03, 3 + 5 + config_len + 5 + 1); // ES_Descriptor
    b.u16(0); // ES_ID, 0 in a file
    b.u8(0);
    b.descriptor(0x04, config_len); // DecoderConfigDescriptor
    b.u8(0x40); // Audio ISO/IEC 14496-3
    b.u8(0x05 << 2 | 1); // an audio stream
    b.bytes(&largest.to_be_bytes()[1..]);
    b.u32(max);
    b.u32(avg);
    b.descriptor(0x05, t.asc.len()); // DecoderSpecificInfo
    b.bytes(&t.asc);
    b.descriptor(0x06, 1); // SLConfigDescriptor: MP4's
    b.u8(0x02);
    b.close(esds);
    b.close(mp4a);
    b.close(stsd);

    let stts = b.full(b"stts", 0, 0);
    b.u32(1);
    b.u32(n as u32);
    b.u32(FRAME as u32);
    b.close(stts);
    let (whole, rest) = (n / CHUNK, n % CHUNK);
    let stsc = b.full(b"stsc", 0, 0);
    b.u32(u32::from(whole > 0) + u32::from(rest > 0));
    if whole > 0 {
        for v in [1, CHUNK as u32, 1] {
            b.u32(v);
        }
    }
    if rest > 0 {
        for v in [whole as u32 + 1, rest as u32, 1] {
            b.u32(v);
        }
    }
    b.close(stsc);
    let stsz = b.full(b"stsz", 0, 0);
    b.u32(0);
    b.u32(n as u32);
    for s in t.sizes {
        b.u32(*s);
    }
    b.close(stsz);
    let stco = b.full(b"stco", 0, 0);
    b.u32(n.div_ceil(CHUNK) as u32);
    let mut at = base;
    for chunk in t.sizes.chunks(CHUNK) {
        b.u32(at as u32);
        at += chunk.iter().map(|s| u64::from(*s)).sum::<u64>();
    }
    b.close(stco);
    b.close(stbl);
    b.close(minf);
    b.close(mdia);
    b.close(trak);

    // The same priming and length the way iTunes writes them (iTunSMPB):
    // Apple's AudioFile, which iOS's players read through, takes no edit
    // list and assumes its own encoder's 2112 samples of priming without it.
    let udta = b.open(b"udta");
    let meta = b.full(b"meta", 0, 0);
    let hdlr = b.full(b"hdlr", 0, 0);
    b.u32(0);
    b.bytes(b"mdirappl");
    b.zeros(9);
    b.close(hdlr);
    let ilst = b.open(b"ilst");
    let item = b.open(b"----");
    let mean = b.full(b"mean", 0, 0);
    b.bytes(b"com.apple.iTunes");
    b.close(mean);
    let name = b.full(b"name", 0, 0);
    b.bytes(b"iTunSMPB");
    b.close(name);
    let data = b.full(b"data", 0, 1); // UTF-8
    b.u32(0);
    let padding = u64::from(media).saturating_sub(u64::from(t.priming) + t.length);
    b.bytes(format!(" 00000000 {:08X} {:08X} {:016X}{}", t.priming, padding, t.length, " 00000000".repeat(8)).as_bytes());
    b.close(data);
    b.close(item);
    b.close(ilst);
    b.close(meta);
    b.close(udta);
    b.close(moov);
    b.0
}

// ---------------------------------------------------------- the way back

/// The largest file read back: Signal's limit for an attachment, so no
/// Signal app sent a larger voice message. A received file is untrusted,
/// and this bounds what reading one may take.
pub const MOST_BYTES: u64 = crate::files::MAX_FILE_BYTES;
/// The longest one read back: two hours (a recording is at most one), so
/// a damaged or hostile index can't ask for the machine's memory or an
/// afternoon of decoding. Checked against the index, before decoding.
pub const MOST_MS: u64 = 2 * 60 * 60 * 1000;

/// What a voice message's file holds, from its index alone: what
/// [`decode`] gives, without decoding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    /// Samples a second.
    pub rate: u32,
    /// Mono samples, the priming trimmed.
    pub samples: u64,
}

impl Probe {
    /// How long it is, in milliseconds.
    pub fn ms(&self) -> u64 {
        self.samples * 1000 / u64::from(self.rate)
    }
}

/// The samples of an AAC voice message (as [`Encoder`] writes it, as the
/// phones' and Signal's apps do): mono, -1 to 1, at its own rate, which
/// comes with them. The priming is trimmed.
pub fn decode(path: &Path) -> Result<(u32, Vec<f32>), String> {
    let file = read(path)?;
    decode_bytes(&file)
}

/// The file at `path`, if it's no larger than [`MOST_BYTES`].
pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MOST_BYTES {
        return Err("larger than any voice message".into());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

fn decode_bytes(file: &[u8]) -> Result<(u32, Vec<f32>), String> {
    let mut out = Vec::new();
    let p = decode_with(file, |s| {
        out.extend_from_slice(s);
        Ok(())
    })?;
    Ok((p.rate, out))
}

/// What `file` holds, from its index (MPEG-4's, or ADTS's frame headers)
/// without decoding it: its rate and length. An error for anything that
/// isn't AAC-LC in either, or is larger or longer than a voice message is.
pub fn probe(file: &[u8]) -> Result<Probe, String> {
    plan(file).map(|p| p.probe())
}

/// Decode `file`, handing `each` its samples in order: mono, -1 to 1, the
/// priming trimmed. Its rate and length, as [`probe`] gives them.
pub fn decode_with(file: &[u8], mut each: impl FnMut(&[f32]) -> Result<(), String>) -> Result<Probe, String> {
    let mut plan = plan(file)?;
    let probe = plan.probe();
    let (channels, frame) = (plan.dec.channels().max(1), plan.dec.frame_length());
    let mut pcm = vec![0f32; channels * frame];
    let mut mono = Vec::with_capacity(frame);
    let (start, end) = (plan.skip, plan.skip + plan.keep);
    let mut at = 0u64;
    for au in &plan.units {
        if at >= end {
            break;
        }
        let info = plan.dec.decode(au, &mut pcm).map_err(|e| format!("not an AAC voice message ({e:?})"))?;
        let n = info.samples.min(frame);
        // Planar: channel c at c * frame.
        mono.clear();
        mono.extend((0..n).map(|i| (0..channels).map(|c| pcm[c * frame + i]).sum::<f32>() / channels as f32));
        let from = start.saturating_sub(at).min(n as u64) as usize;
        let to = (end - at).min(n as u64) as usize;
        if from < to {
            each(&mono[from..to])?;
        }
        at += n as u64;
    }
    Ok(probe)
}

/// A file's AAC as its index lays it out: the decoder for it, its access
/// units in order, and which of the samples they decode to are the sound.
struct Plan<'a> {
    dec: ruaac::AacDecoder,
    units: Vec<&'a [u8]>,
    /// The encoder's priming, skipped, then the samples kept.
    skip: u64,
    keep: u64,
}

impl<'a> Plan<'a> {
    fn new(dec: ruaac::AacDecoder, units: Vec<&'a [u8]>, skip: u64, keep: u64) -> Self {
        let all = units.len() as u64 * dec.frame_length() as u64;
        let skip = skip.min(all);
        Plan { keep: keep.min(all - skip), skip, units, dec }
    }

    fn probe(&self) -> Probe {
        Probe { rate: self.dec.sample_rate(), samples: self.keep }
    }
}

fn bad(what: &str) -> String {
    format!("not an AAC voice message ({what})")
}

const TOO_LONG: &str = "longer than any voice message";

/// Access units in [`MOST_MS`] for that decoder.
fn most_units(dec: &ruaac::AacDecoder) -> usize {
    (MOST_MS * u64::from(dec.sample_rate()) / 1000 / dec.frame_length().max(1) as u64) as usize + 1
}

fn plan(file: &[u8]) -> Result<Plan<'_>, String> {
    if file.len() as u64 > MOST_BYTES {
        return Err("larger than any voice message".into());
    }
    match adts_start(file) {
        Some(at) => adts_plan(file, at),
        None => mp4_plan(file),
    }
}

/// AAC in MPEG-4 (M4A): ours, the phones', Signal's iPhone app's.
fn mp4_plan(file: &[u8]) -> Result<Plan<'_>, String> {
    let moov = child(file, b"moov").ok_or_else(|| bad("no moov"))?;
    let movie_scale = child(moov, b"mvhd").and_then(timescale).unwrap_or(1000);
    let trak = boxes(moov)
        .filter(|(k, _)| k == b"trak")
        .map(|(_, b)| b)
        .find(|t| path_to(t, &[b"mdia", b"hdlr"]).is_some_and(|h| h.get(8..12) == Some(b"soun")))
        .ok_or_else(|| bad("no sound track"))?;
    let mdia = child(trak, b"mdia").ok_or_else(|| bad("no mdia"))?;
    let media_scale = child(mdia, b"mdhd").and_then(timescale).ok_or_else(|| bad("no mdhd"))?;
    let stbl = path_to(mdia, &[b"minf", b"stbl"]).ok_or_else(|| bad("no stbl"))?;
    let asc = child(stbl, b"stsd").and_then(esds_config).ok_or_else(|| bad("no AAC config"))?;
    let config = ruaac::AudioSpecificConfig::parse(&asc).map_err(|e| bad(&format!("{e:?}")))?;
    let dec = ruaac::AacDecoder::new(&config).map_err(|e| bad(&format!("{e:?}")))?;
    let stsz = child(stbl, b"stsz").ok_or_else(|| bad("no stsz"))?;
    if be32(stsz, 8).is_some_and(|n| n as usize > most_units(&dec)) {
        return Err(TOO_LONG.into());
    }
    let sizes = sample_sizes(stsz).ok_or_else(|| bad("no stsz"))?;
    let offsets = sample_offsets(stbl, &sizes).ok_or_else(|| bad("no chunk table"))?;
    let units = offsets
        .iter()
        .zip(&sizes)
        .map(|(off, size)| file.get(usize::try_from(*off).ok()?..)?.get(..*size as usize))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| bad("an access unit outside the file"))?;
    // Skip the priming, stop at the recording's end: by the edit list, or
    // by iTunes' tag where there's none (Apple's encoder writes only that).
    let rate = u128::from(dec.sample_rate());
    let samples = |t: u64, scale: u32| (u128::from(t) * rate / u128::from(scale)).min(u128::from(u64::MAX)) as u64;
    let edit = path_to(trak, &[b"edts", b"elst"]).and_then(first_edit).map(|(start, length)| (samples(start, media_scale), samples(length, movie_scale)));
    let (skip, keep) = edit.or_else(|| itunes_gapless(moov)).unwrap_or((0, u64::MAX));
    Ok(Plan::new(dec, units, skip, keep))
}

/// Where an ADTS stream starts in `file`, if it is one: past an ID3 tag
/// (some writers put one first), a frame header's sync word and layer 0
/// (MP3's frames have the same sync word, and layers 1 to 3).
fn adts_start(file: &[u8]) -> Option<usize> {
    let at = match file.get(..10) {
        Some(h) if &h[..3] == b"ID3" => {
            let size = h[6..10].iter().fold(0usize, |n, b| n << 7 | usize::from(b & 0x7f));
            10 + size + if h[5] & 0x10 != 0 { 10 } else { 0 }
        }
        _ => 0,
    };
    let h = file.get(at..at + 2)?;
    (h[0] == 0xff && h[1] & 0xf6 == 0xf0).then_some(at)
}

/// AAC in ADTS frames, one access unit to a frame: Signal-Android's voice
/// messages (its recorder's `AAC_ADTS`). No priming is written down, so
/// none is trimmed: a frame's worth of quiet at the start.
fn adts_plan(file: &[u8], mut at: usize) -> Result<Plan<'_>, String> {
    let mut dec: Option<(ruaac::AacDecoder, [u8; 3], usize)> = None;
    let mut units = Vec::new();
    while let Some(h) = file.get(at..at + 7) {
        // The frames end where the sync word does (an ID3v1 tag may follow).
        if h[0] != 0xff || h[1] & 0xf6 != 0xf0 {
            break;
        }
        // Profile, sampling frequency index, channel configuration.
        let format = [h[2] >> 6, (h[2] >> 2) & 0xf, (h[2] & 1) << 2 | h[3] >> 6];
        let len = usize::from(h[3] & 3) << 11 | usize::from(h[4]) << 3 | usize::from(h[5] >> 5);
        let head = if h[1] & 1 == 0 { 9 } else { 7 };
        if h[6] & 3 != 0 {
            return Err(bad("several access units to an ADTS frame"));
        }
        let most = match &dec {
            None => {
                let config = ruaac::AudioSpecificConfig::from_adts(format[0], format[1], format[2]).map_err(|e| bad(&format!("{e:?}")))?;
                let d = ruaac::AacDecoder::new(&config).map_err(|e| bad(&format!("{e:?}")))?;
                let most = most_units(&d);
                dec = Some((d, format, most));
                most
            }
            Some((_, first, _)) if *first != format => return Err(bad("its format changes")),
            Some((_, _, most)) => *most,
        };
        // A frame cut short ends it, as a recording stopped mid-write would.
        let Some(unit) = file.get(at + head..at + len).filter(|_| len > head) else { break };
        units.push(unit);
        if units.len() > most {
            return Err(TOO_LONG.into());
        }
        at += len;
    }
    let (dec, _, _) = dec.ok_or_else(|| bad("no ADTS frame"))?;
    if units.is_empty() {
        return Err(bad("no ADTS frame"));
    }
    Ok(Plan::new(dec, units, 0, u64::MAX))
}

/// iTunes' gapless tag (iTunSMPB, in udta's metadata): the priming and the
/// length, in samples.
fn itunes_gapless(moov: &[u8]) -> Option<(u64, u64)> {
    let meta = path_to(moov, &[b"udta", b"meta"])?;
    let ilst = child(meta.get(4..)?, b"ilst")?;
    boxes(ilst).filter(|(k, _)| k == b"----").find_map(|(_, item)| {
        if child(item, b"name")?.get(4..)? != b"iTunSMPB" {
            return None;
        }
        let text = std::str::from_utf8(child(item, b"data")?.get(8..)?).ok()?;
        let fields: Vec<u64> = text.split_whitespace().take(4).map(|h| u64::from_str_radix(h, 16).ok()).collect::<Option<_>>()?;
        Some((*fields.get(1)?, *fields.get(3)?))
    })
}

/// A box's children (or a file's boxes): kind and body.
pub(crate) fn boxes(mut data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as u64;
        let kind: [u8; 4] = data.get(4..8)?.try_into().ok()?;
        let (head, size) = match size {
            0 => (8, data.len() as u64),
            1 => (16, u64::from_be_bytes(data.get(8..16)?.try_into().ok()?)),
            s => (8, s),
        };
        if size < head as u64 || size > data.len() as u64 {
            return None;
        }
        let (this, rest) = data.split_at(size as usize);
        data = rest;
        Some((kind, &this[head..]))
    })
}

pub(crate) fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|(k, _)| k == kind).map(|(_, b)| b)
}

pub(crate) fn path_to<'a>(data: &'a [u8], kinds: &[&[u8; 4]]) -> Option<&'a [u8]> {
    kinds.iter().try_fold(data, |d, k| child(d, k))
}

pub(crate) fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub(crate) fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// mvhd's or mdhd's timescale.
pub(crate) fn timescale(b: &[u8]) -> Option<u32> {
    match b.first()? {
        0 => be32(b, 12),
        1 => be32(b, 20),
        _ => None,
    }
    .filter(|s| *s > 0)
}

/// The first edit that plays something: where in the media it starts, and
/// how long it is (in the movie's timescale).
fn first_edit(b: &[u8]) -> Option<(u64, u64)> {
    let (version, count) = (*b.first()?, be32(b, 4)?);
    let entry = if version == 1 { 20 } else { 12 };
    (0..count.min(16) as usize).find_map(|i| {
        let at = 8 + i * entry;
        let (length, start) = if version == 1 { (be64(b, at)?, be64(b, at + 8)? as i64) } else { (u64::from(be32(b, at)?), i64::from(be32(b, at + 4)? as i32)) };
        (start >= 0).then_some((start as u64, length))
    })
}

/// The AudioSpecificConfig in stsd's first entry (mp4a, then esds).
pub(crate) fn esds_config(stsd: &[u8]) -> Option<Vec<u8>> {
    let (_, mp4a) = boxes(stsd.get(8..)?).next()?;
    // A sound sample entry: 28 bytes, 16 more in QuickTime's version 1, 36
    // in its version 2.
    let fixed = match u16::from_be_bytes(mp4a.get(8..10)?.try_into().ok()?) {
        1 => 44,
        2 => 64,
        _ => 28,
    };
    // QuickTime keeps it a box deeper, in `wave`.
    let inside = mp4a.get(fixed..)?;
    let esds = child(inside, b"esds").or_else(|| child(child(inside, b"wave")?, b"esds"))?;
    let mut d = esds.get(4..)?;
    // ES_Descriptor, DecoderConfigDescriptor, DecoderSpecificInfo.
    let read = |d: &mut &[u8]| -> Option<(u8, usize)> {
        let tag = *d.first()?;
        let mut len = 0usize;
        let mut i = 1;
        loop {
            let b = *d.get(i)?;
            len = len << 7 | usize::from(b & 0x7f);
            i += 1;
            if b & 0x80 == 0 || i > 4 {
                break;
            }
        }
        *d = d.get(i..)?;
        Some((tag, len))
    };
    let (tag, _) = read(&mut d)?;
    if tag != 0x03 {
        return None;
    }
    let flags = *d.get(2)?;
    let mut skip = 3 + if flags & 0x80 != 0 { 2 } else { 0 };
    if flags & 0x40 != 0 {
        skip += 1 + usize::from(*d.get(skip)?);
    }
    if flags & 0x20 != 0 {
        skip += 2;
    }
    d = d.get(skip..)?;
    // Its object type may be MPEG-4's or MPEG-2's AAC: the config says.
    let (tag, _) = read(&mut d)?;
    if tag != 0x04 {
        return None;
    }
    d = d.get(13..)?;
    let (tag, len) = read(&mut d)?;
    if tag != 0x05 {
        return None;
    }
    d.get(..len).map(<[u8]>::to_vec)
}

pub(crate) fn sample_sizes(stsz: &[u8]) -> Option<Vec<u32>> {
    let (same, count) = (be32(stsz, 4)?, be32(stsz, 8)? as usize);
    if same != 0 {
        return Some(vec![same; count]);
    }
    (0..count).map(|i| be32(stsz, 12 + 4 * i)).collect()
}

/// Where each sample is: chunks from stco (or co64), samples to a chunk
/// from stsc, back to back within a chunk. One pass over each table, so a
/// hostile one costs no more than its size.
pub(crate) fn sample_offsets(stbl: &[u8], sizes: &[u32]) -> Option<Vec<u64>> {
    let chunks: Vec<u64> = if let Some(stco) = child(stbl, b"stco") {
        (0..be32(stco, 4)? as usize).map(|i| be32(stco, 8 + 4 * i).map(u64::from)).collect::<Option<_>>()?
    } else {
        let co64 = child(stbl, b"co64")?;
        (0..be32(co64, 4)? as usize).map(|i| be64(co64, 8 + 8 * i)).collect::<Option<_>>()?
    };
    let stsc = child(stbl, b"stsc")?;
    let runs: Vec<(usize, usize)> = (0..be32(stsc, 4)? as usize).map(|i| Some((be32(stsc, 8 + 12 * i)? as usize, be32(stsc, 12 + 12 * i)? as usize))).collect::<Option<_>>()?;
    let mut out = Vec::with_capacity(sizes.len());
    let mut run = None;
    for (c, start) in chunks.iter().enumerate() {
        // The last run starting at or before this chunk (they're in order).
        let mut next = run.map_or(0, |r| r + 1);
        while runs.get(next).is_some_and(|(first, _)| *first <= c + 1) {
            run = Some(next);
            next += 1;
        }
        let per = runs.get(run?)?.1;
        let mut at = *start;
        for _ in 0..per.min(sizes.len() - out.len()) {
            out.push(at);
            at += u64::from(sizes[out.len() - 1]);
        }
        if out.len() == sizes.len() {
            return Some(out);
        }
    }
    (out.len() == sizes.len()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice-like test sound: a hummed line in syllables (three a second)
    /// over a falling pitch, so the encoder meets onsets and silences.
    fn voice(t: f32) -> f32 {
        use std::f32::consts::TAU;
        let s = (TAU * 3. * t).sin().max(0.);
        let phase = TAU * (180. - 10. * t) * t;
        0.3 * s * s * (phase.sin() + 0.5 * (2. * phase).sin() + 0.25 * (3. * phase).sin())
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sg-voice-m4a-{name}-{}-{}", std::process::id(), crate::ids::now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn snr(a: &[f32], b: &[f32]) -> f32 {
        let (s, e) = a.iter().zip(b).fold((0f64, 0f64), |(s, e), (x, y)| (s + f64::from(*x).powi(2), e + f64::from(x - y).powi(2)));
        (10. * (s / e.max(1e-12)).log10()) as f32
    }

    /// The file is what the phone sends, by a parser of its own (the `mp4`
    /// crate): an M4A whose one track is AAC-LC, 44.1 kHz, mono, about
    /// 64 kbit/s, as long as what went in, with its index first.
    #[test]
    fn writes_the_phones_aac_in_mpeg4() {
        let d = dir("format");
        let p = d.join(vn::FILE_NAME);
        let frames = 44_100 * 3 + 777;
        write(&p, frames, |from, out| out.iter_mut().enumerate().for_each(|(i, s)| *s = voice((from + i) as f32 / 44_100.))).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        let kinds: Vec<[u8; 4]> = boxes(&bytes).map(|(k, _)| k).collect();
        assert_eq!(kinds, [*b"ftyp", *b"moov", *b"mdat"], "index before the audio");
        assert_eq!(&bytes[8..12], b"M4A ");

        let mp4 = mp4::Mp4Reader::read_header(std::io::Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(mp4.ftyp.major_brand.to_string(), "M4A ");
        let tracks: Vec<_> = mp4.tracks().values().collect();
        assert_eq!(tracks.len(), 1);
        let t = tracks[0];
        assert_eq!(t.track_type().unwrap(), mp4::TrackType::Audio);
        assert_eq!(t.media_type().unwrap(), mp4::MediaType::AAC);
        assert_eq!(t.audio_profile().unwrap(), mp4::AudioObjectType::AacLowComplexity);
        assert_eq!(t.sample_freq_index().unwrap(), mp4::SampleFreqIndex::Freq44100);
        assert_eq!(t.channel_config().unwrap(), mp4::ChannelConfig::Mono);
        assert_eq!(t.timescale(), 44_100);
        // Its frames: the priming frame and enough for every sample.
        let n = t.sample_count() as usize;
        assert_eq!(n, (frames + 1024).div_ceil(1024));
        // Close to 64 kbit/s (a hum takes a little less than speech).
        let audio: u64 = (1..=n as u32).map(|i| u64::from(t.trak.mdia.minf.stbl.stsz.sample_sizes[i as usize - 1])).sum();
        let kbps = audio as f64 * 8. / (frames as f64 / 44_100.) / 1000.;
        assert!((48. ..=68.).contains(&kbps), "{kbps} kbit/s");
        // The edit list plays exactly what went in, after the priming.
        let elst = t.trak.edts.as_ref().and_then(|e| e.elst.as_ref()).unwrap();
        assert_eq!((elst.entries[0].segment_duration, elst.entries[0].media_time), (frames as u64, 1024));
        assert_eq!(mp4.moov.mvhd.duration, frames as u64);
        // Its esds holds the encoder's config: AAC-LC (2), 44.1 kHz (4), mono (1).
        assert_eq!(esds_config(path_to(&bytes, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"]).unwrap()).unwrap(), [0x12, 0x08]);
        // Every frame where the index says, and the mp4 crate reads the same.
        let mut reader = mp4::Mp4Reader::read_header(std::io::Cursor::new(&bytes), bytes.len() as u64).unwrap();
        let first = reader.read_sample(1, 1).unwrap().unwrap();
        let last = reader.read_sample(1, n as u32).unwrap().unwrap();
        assert_eq!((first.start_time, last.start_time), (0, (n as u64 - 1) * 1024));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Decoded again (ruaac's decoder, through our own reading of the index),
    /// it's as long as what went in, sample for sample in time, and sounds
    /// like it: the priming is trimmed where the edit list says.
    #[test]
    fn decodes_to_what_went_in() {
        let d = dir("roundtrip");
        let p = d.join(vn::FILE_NAME);
        let frames = 44_100 * 2 + 300;
        let input: Vec<f32> = (0..frames).map(|i| voice(i as f32 / 44_100.)).collect();
        write(&p, frames, |from, out| out.copy_from_slice(&input[from..from + out.len()])).unwrap();
        let (rate, out) = decode(&p).unwrap();
        assert_eq!((rate, out.len()), (44_100, frames));
        let s = snr(&input, &out);
        assert!(s > 12., "{s} dB");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A 48 kHz stereo microphone (Windows' usual): mixed to one, made
    /// 44.1 kHz, the length kept.
    #[test]
    fn records_from_another_rate_and_two_channels() {
        let d = dir("48k");
        let p = d.join(vn::FILE_NAME);
        let mut enc = Encoder::new(48_000).unwrap();
        let mut sent = 0;
        // As a microphone hands them over: 10 ms at a time, left and right.
        for _ in 0..150 {
            let block: Vec<f32> = (0..480).flat_map(|i| {
                let s = voice((sent + i) as f32 / 48_000.);
                [s, s]
            }).collect();
            enc.push_interleaved(&block, 2).unwrap();
            sent += 480;
        }
        assert_eq!(enc.ms(), 1500);
        assert_eq!(enc.finish(&p).unwrap(), 1500);
        let (rate, out) = decode(&p).unwrap();
        assert_eq!(rate, 44_100);
        assert_eq!(out.len(), 1500 * 441 / 10);
        let want: Vec<f32> = (0..out.len()).map(|i| voice(i as f32 / 44_100.)).collect();
        let s = snr(&want, &out);
        assert!(s > 10., "{s} dB");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nothing_recorded_is_no_file() {
        let d = dir("empty");
        let p = d.join(vn::FILE_NAME);
        assert!(Encoder::new(44_100).unwrap().finish(&p).is_err());
        assert!(!p.exists());
        assert!(Encoder::new(0).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_resampler_keeps_pitch_and_length() {
        for (from, to) in [(48_000u32, 44_100u32), (16_000, 44_100), (96_000, 44_100)] {
            let n = from as usize * 2 + 123;
            let tone = |rate: u32, i: usize| (std::f32::consts::TAU * 1000. * i as f32 / rate as f32).sin() * 0.5;
            let input: Vec<f32> = (0..n).map(|i| tone(from, i)).collect();
            let mut r = Resampler::new(from, to);
            let mut out = Vec::new();
            // Fed in uneven pieces, as microphones do.
            for piece in input.chunks(333) {
                r.push(piece, &mut out);
            }
            r.finish(&mut out);
            assert_eq!(out.len(), (n as u64 * u64::from(to)).div_ceil(u64::from(from)) as usize, "{from} to {to}");
            // Away from the ends, the same 1 kHz tone at the new rate.
            let mid = to as usize / 4..out.len() - to as usize / 4;
            let want: Vec<f32> = mid.clone().map(|i| tone(to, i)).collect();
            let s = snr(&want, &out[mid]);
            assert!(s > 40., "{from} to {to}: {s} dB");
        }
        // Above the new rate's half, nothing comes through: 23 kHz at 48
        // kHz has no place at 44.1, and would fold back to 21.1 kHz.
        let input: Vec<f32> = (0..48_000).map(|i| (std::f32::consts::TAU * 23_000. * i as f32 / 48_000.).sin() * 0.5).collect();
        let mut r = Resampler::new(48_000, 44_100);
        let mut out = Vec::new();
        r.push(&input, &mut out);
        r.finish(&mut out);
        let db = vn::db_of(&out[4_410..out.len() - 4_410]);
        assert!(db < -40., "{db} dB");
    }

    /// The reader turns away what isn't a voice message's file, and a
    /// damaged one, without panicking.
    #[test]
    fn decode_refuses_what_it_cant_read() {
        assert!(decode_bytes(b"").is_err());
        assert!(decode_bytes(b"RIFF\0\0\0\0WAVEfmt ").is_err());
        let d = dir("damaged");
        let p = d.join(vn::FILE_NAME);
        write(&p, 44_100, |from, out| out.iter_mut().enumerate().for_each(|(i, s)| *s = voice((from + i) as f32 / 44_100.))).unwrap();
        let whole = std::fs::read(&p).unwrap();
        for cut in [10, 100, 400, whole.len() / 2, whole.len() - 1] {
            let _ = decode_bytes(&whole[..cut]);
        }
        let mut flipped = whole.clone();
        for i in (0..flipped.len()).step_by(97) {
            flipped[i] ^= 0x5a;
            let _ = decode_bytes(&flipped);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Where a file has iTunes' tag and no edit list (Apple's encoder's),
    /// the tag trims it.
    #[test]
    fn decode_trims_by_itunes_tag_alone() {
        let d = dir("itunsmpb");
        let p = d.join(vn::FILE_NAME);
        let frames = 44_100 + 4_321;
        write(&p, frames, |from, out| out.iter_mut().enumerate().for_each(|(i, s)| *s = voice((from + i) as f32 / 44_100.))).unwrap();
        let mut bytes = std::fs::read(&p).unwrap();
        // Rename the edit list's box so no reader sees it.
        let at = bytes.windows(4).position(|w| w == b"edts").unwrap();
        bytes[at..at + 4].copy_from_slice(b"free");
        assert_eq!(decode_bytes(&bytes).unwrap().1.len(), frames);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Apple's own reader and decoder agree (`afinfo`, `afconvert`): the
    /// file type, the format, the length, and the sound.
    #[cfg(target_os = "macos")]
    #[test]
    fn apples_tools_read_it() {
        let d = dir("afinfo");
        let p = d.join(vn::FILE_NAME);
        let frames = 44_100 * 2 + 500;
        let input: Vec<f32> = (0..frames).map(|i| voice(i as f32 / 44_100.)).collect();
        write(&p, frames, |from, out| out.copy_from_slice(&input[from..from + out.len()])).unwrap();
        let info = std::process::Command::new("afinfo").arg(&p).output().unwrap();
        let info = String::from_utf8_lossy(&info.stdout);
        assert!(info.contains("File type ID:   m4af"), "{info}");
        let flat = info.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains("1 ch, 44100 Hz, aac"), "{info}");
        let secs: f64 = info.lines().find_map(|l| l.trim().strip_prefix("estimated duration:")).unwrap().trim().trim_end_matches("sec").trim().parse().unwrap();
        assert!((secs - frames as f64 / 44_100.).abs() < 0.001, "{secs}");
        // Apple's decoder, to 32-bit float: the same sound, in time.
        let wav = d.join("back.wav");
        let ok = std::process::Command::new("afconvert").args(["-f", "WAVE", "-d", "LEF32@44100"]).arg(&p).arg(&wav).status().unwrap();
        assert!(ok.success());
        let b = std::fs::read(&wav).unwrap();
        let data = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        let out: Vec<f32> = b[data..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(out.len(), frames);
        let s = snr(&input, &out);
        assert!(s > 12., "{s} dB");
        let _ = std::fs::remove_dir_all(&d);
    }
}
