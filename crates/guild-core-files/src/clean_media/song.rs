//! What a song says it is: its title, artist, album, number, genre and
//! cover, read from any of the formats and written again, those and
//! nothing else. People send music for what it is.
//!
//! A recording has a title too, and there it can be the place: phones name
//! them by the street. So these stay only if there's an artist or an album,
//! and nothing says that a recorder made it, or where. What's kept is
//! written anew rather than left, as a shop puts its buyer, and a program
//! the day and itself, in the same notes.
//!
//! Not translated: tags' names, and what recorders write.

use super::boxes::{inside, Bx};
use super::riff::le32;
use super::{be16, be32, png, sound, Res, Src};
use base64::Engine as _;

const ARTIST: usize = 1;
const ALBUM: usize = 2;
const ALBUM_ARTIST: usize = 3;
const GENRE: usize = 4;
const TRACK: usize = 5;
const DISC: usize = 6;

/// What each is called in M4A, in ID3 since 2.3 and before, in FLAC and
/// Ogg, and in WAV (zeros: nothing).
struct Names {
    mp4: &'static [u8; 4],
    id3: &'static [u8; 4],
    id3_old: &'static [u8; 3],
    vorbis: &'static str,
    wav: &'static [u8; 4],
}

const fn names(mp4: &'static [u8; 4], id3: &'static [u8; 4], id3_old: &'static [u8; 3], vorbis: &'static str, wav: &'static [u8; 4]) -> Names {
    Names { mp4, id3, id3_old, vorbis, wav }
}

const NAMES: [Names; 7] = [
    names(b"\xA9nam", b"TIT2", b"TT2", "TITLE", b"INAM"),
    names(b"\xA9ART", b"TPE1", b"TP1", "ARTIST", b"IART"),
    names(b"\xA9alb", b"TALB", b"TAL", "ALBUM", b"IPRD"),
    names(b"aART", b"TPE2", b"TP2", "ALBUMARTIST", &[0; 4]),
    names(b"\xA9gen", b"TCON", b"TCO", "GENRE", b"IGNR"),
    names(b"trkn", b"TRCK", b"TRK", "TRACKNUMBER", b"ITRK"),
    names(b"disk", b"TPOS", b"TPA", "DISCNUMBER", &[0; 4]),
];

/// An artist, album or genre that a recorder gives what it records. A band
/// called one loses its name, which costs less than somebody's street.
fn recorders(name: &str) -> bool {
    let low = name.to_lowercase();
    ["voice memo", "voicememo", "voice record"].iter().any(|w| low.contains(w)) || low.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "recorder" | "recording" | "recordings"))
}

/// Longer isn't a title.
const LONGEST: usize = 1000;

#[derive(Clone, Default)]
pub(super) struct Song {
    texts: [Option<String>; NAMES.len()],
    /// A picture, cleaned as any other.
    cover: Option<Vec<u8>>,
    /// A recorder made it, or it says where it was made.
    pub recording: bool,
}

impl Song {
    /// Itself, if it's a song.
    pub fn kept(self) -> Option<Song> {
        (!self.recording && (self.texts[ARTIST].is_some() || self.texts[ALBUM].is_some())).then_some(self)
    }

    /// Written by `write`, without its cover if there's no room for that.
    pub fn fit(self, write: impl Fn(&Song) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
        write(&self).or_else(|| write(&Song { cover: None, ..self }))
    }

    /// The first there is of each stays.
    fn say(&mut self, i: usize, text: &str) {
        let text = text.replace('\u{FEFF}', "");
        // Several artists are one after the other, with zeros between.
        let text = text.split('\0').map(|s| s.trim_matches(|c: char| c.is_ascii_whitespace())).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let text = match i {
            TRACK | DISC => match pair(&text) {
                (0, _) => return,
                (n, 0) => n.to_string(),
                (n, of) => format!("{n}/{of}"),
            },
            _ => text,
        };
        if text.is_empty() || text.len() > LONGEST {
            return;
        }
        if matches!(i, ARTIST | ALBUM | GENRE) {
            self.recording |= recorders(&text);
        }
        self.texts[i].get_or_insert(text);
    }

    /// The program that wrote it.
    fn made_with(&mut self, name: &str) {
        self.recording |= name.to_lowercase().contains("recorder") || recorders(name);
    }

    fn cover(&mut self, b: &[u8]) {
        if self.cover.is_none() && (b.starts_with(b"\xFF\xD8\xFF") || b.starts_with(png::SIGNATURE)) {
            self.cover = super::clean(b.to_vec()).ok();
        }
    }

    /// The cover's type, as a word and as M4A's number.
    fn cover_type(b: &[u8]) -> (&'static str, u32) {
        if b.starts_with(png::SIGNATURE) { ("image/png", 14) } else { ("image/jpeg", 13) }
    }

    fn all(&self) -> impl Iterator<Item = (usize, &Names, &str)> {
        self.texts.iter().zip(&NAMES).enumerate().filter_map(|(i, (t, n))| Some((i, n, t.as_deref()?)))
    }
}

/// "3/12", or "3".
fn pair(s: &str) -> (u16, u16) {
    let mut n = s.split('/').map(|n| n.trim().parse().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// A genre by its number in ID3's list, which it goes by there as "(17)".
fn genre_number(s: &str) -> Option<u16> {
    s.strip_prefix('(')?.strip_suffix(')')?.parse().ok().filter(|n| *n < 255)
}

/// UTF-8, or if it isn't that, a byte a letter.
fn words(b: &[u8]) -> String {
    std::str::from_utf8(b).map_or_else(|_| b.iter().map(|b| char::from(*b)).collect(), str::to_owned)
}

/// M4A: in the index's `udta`, a list of boxes.
impl Song {
    pub fn read_mp4(&mut self, src: &mut Src, moov: &[Bx]) -> Res<()> {
        // A phone's own way of saying where, beside or in place of it.
        let mut metas: Vec<Bx> = moov.iter().filter(|b| b.kind == *b"meta").copied().collect();
        for b in moov.iter().filter(|b| b.kind == *b"udta") {
            let all = inside(src, b.body, b.end)?;
            self.recording |= all.iter().any(|b| matches!(&b.kind, b"\xA9xyz" | b"loci"));
            metas.extend(all.iter().filter(|b| b.kind == *b"meta"));
        }
        for m in metas {
            // A version comes first, but not in QuickTime's.
            let from = m.body + if src.upto(m.body, 4)? == [0; 4] { 4 } else { 0 };
            for b in inside(src, from, m.end)? {
                match &b.kind {
                    b"keys" => self.recording |= src.bytes(b.body, b.len())?.windows(8).any(|w| w == b"location"),
                    b"ilst" => {
                        for item in inside(src, b.body, b.end)? {
                            self.item(src, &item)?;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn item(&mut self, src: &mut Src, item: &Bx) -> Res<()> {
        let of = NAMES.iter().position(|n| *n.mp4 == item.kind);
        if of.is_none() && !matches!(&item.kind, b"gnre" | b"covr" | b"\xA9too" | b"\xA9xyz") {
            return Ok(());
        }
        let Some(d) = inside(src, item.body, item.end)?.into_iter().find(|b| b.kind == *b"data" && b.len() > 8) else { return Ok(()) };
        // After the value's kind and language.
        let v = src.bytes(d.body + 8, d.len() - 8)?;
        let short = |at| be16(&v, at).unwrap_or(0);
        match (of, &item.kind) {
            (Some(i @ (TRACK | DISC)), _) => self.say(i, &format!("{}/{}", short(2), short(4))),
            (Some(i), _) => self.say(i, &words(&v)),
            (_, b"gnre") if short(0) > 0 => self.say(GENRE, &format!("({})", short(0) - 1)),
            (_, b"covr") => self.cover(&v),
            (_, b"\xA9too") => self.made_with(&words(&v)),
            (_, b"\xA9xyz") => self.recording = true,
            _ => {}
        }
        Ok(())
    }

    /// The whole `udta`.
    pub fn mp4(&self) -> Vec<u8> {
        let bx = |kind: &[u8; 4], b: &[&[u8]]| {
            let b = b.concat();
            [&(b.len() as u32 + 8).to_be_bytes()[..], kind, &b].concat()
        };
        let item = |name: &[u8; 4], kind: u32, v: &[u8]| bx(name, &[&bx(b"data", &[&kind.to_be_bytes(), &[0; 4], v])]);
        let mut list = vec![];
        for (i, n, s) in self.all() {
            list.extend(match (i, genre_number(s)) {
                (TRACK | DISC, _) => {
                    let (a, of) = pair(s);
                    item(n.mp4, 0, &[[0; 2], a.to_be_bytes(), of.to_be_bytes(), [0; 2]].concat())
                }
                (GENRE, Some(g)) => item(b"gnre", 0, &(g + 1).to_be_bytes()),
                _ => item(n.mp4, 1, s.as_bytes()),
            });
        }
        if let Some(c) = &self.cover {
            list.extend(item(b"covr", Song::cover_type(c).1, c));
        }
        let kind = bx(b"hdlr", &[&[0; 8], b"mdirappl", &[0; 9]]);
        bx(b"udta", &[&bx(b"meta", &[&[0; 4], &kind, &bx(b"ilst", &[&list])])])
    }
}

/// ID3, before MP3 and AAC and in a part of WAV and AIFF.
impl Song {
    pub fn read_id3(&mut self, b: &[u8]) {
        let Some(len) = sound::id3(b) else { return };
        let (v, flags) = (b[3], b[5]);
        if !(2..=4).contains(&v) {
            return;
        }
        let b = &b[10..b.len().min(len as usize)];
        let whole = if v < 4 && flags & 0x80 != 0 { told_apart(b) } else { b.to_vec() };
        let mut b = &whole[..];
        if v > 2 && flags & 0x40 != 0 {
            let n = if v == 4 { sevens(b) } else { be32(b, 0).unwrap_or(0).saturating_add(4) };
            b = b.get(n as usize..).unwrap_or(&[]);
        }
        let (id, head) = if v == 2 { (3, 6) } else { (4, 10) };
        while let Some(h) = b.get(..head).filter(|h| h[0] != 0) {
            let len = match v {
                2 => be32(&[0, h[3], h[4], h[5]], 0).unwrap_or(0),
                4 if h[4..8].iter().all(|b| *b < 0x80) => sevens(&h[4..8]),
                _ => be32(h, 4).unwrap_or(0),
            } as usize;
            let Some(body) = b[head..].get(..len) else { break };
            b = &b[head + len..];
            // Packed or locked ones aren't read. Others can have a few
            // bytes first: which group it's in, how long it is.
            let how = if v == 2 { 0 } else { h[9] };
            let (closed, skip, apart) = match v {
                4 => (how & 0x0C != 0, usize::from(how >> 6 & 1) + 4 * usize::from(how & 1), how & 2 != 0),
                _ => (how & 0xC0 != 0, usize::from(how >> 5 & 1), false),
            };
            match body.get(skip..) {
                Some(body) if !closed && apart => self.frame(&h[..id], &told_apart(body)),
                Some(body) if !closed => self.frame(&h[..id], body),
                _ => {}
            }
        }
    }

    fn frame(&mut self, id: &[u8], b: &[u8]) {
        let Some((&letters, b)) = b.split_first() else { return };
        let words = |b: &[u8]| -> String {
            match letters {
                1 | 2 => {
                    let little = letters == 1 && !b.starts_with(&[0xFE, 0xFF]);
                    let all: Vec<u16> = b.chunks_exact(2).map(|c| if little { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
                    String::from_utf16_lossy(&all)
                }
                3 => String::from_utf8_lossy(b).into_owned(),
                _ => b.iter().map(|b| char::from(*b)).collect(),
            }
        };
        if let Some(i) = NAMES.iter().position(|n| n.id3[..] == *id || n.id3_old[..] == *id) {
            self.say(i, &words(b));
        } else if matches!(id, b"TSSE" | b"TENC" | b"TSS" | b"TEN") {
            self.made_with(&words(b));
        } else if matches!(id, b"APIC" | b"PIC") {
            // Its type, which cover it is, a few words, and the picture.
            let after = if id.len() == 3 { b.get(3..) } else { b.iter().position(|b| *b == 0).map(|n| &b[n + 1..]) };
            let Some([_, rest @ ..]) = after else { return };
            let end = match letters {
                1 | 2 => rest.chunks_exact(2).position(|c| c == [0, 0]).map(|n| 2 * n + 2),
                _ => rest.iter().position(|b| *b == 0).map(|n| n + 1),
            };
            if let Some(n) = end {
                self.cover(&rest[n..]);
            }
        }
    }

    /// The oldest kind, 128 bytes at a file's end.
    pub fn read_id3_end(&mut self, b: &[u8]) {
        let part = |from: usize, len: usize| b.get(from..from + len).map(|b| b.iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect::<String>()).unwrap_or_default();
        for (i, from) in [(0, 3), (ARTIST, 33), (ALBUM, 63)] {
            self.say(i, &part(from, 30));
        }
        if let Some([0, n, genre]) = b.get(125..128) {
            self.say(TRACK, &n.to_string());
            if *genre < 192 {
                self.say(GENRE, &format!("({genre})"));
            }
        }
    }

    /// As ID3 2.3, which everything reads: `room` long, if that's said.
    pub fn id3(&self, room: Option<usize>) -> Option<Vec<u8>> {
        let mut out = b"ID3\x03\0\0\0\0\0\0".to_vec();
        let mut add = |id: &[u8; 4], b: &[&[u8]]| {
            let b = b.concat();
            out.extend([&id[..], &(b.len() as u32).to_be_bytes(), &[0; 2], &b].concat());
        };
        for (_, n, s) in self.all() {
            // A byte a letter if they fit: some wrote another alphabet
            // there, and what guessed which still can.
            match s.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect::<Option<Vec<u8>>>() {
                Some(b) => add(n.id3, &[&[0], &b]),
                None => add(n.id3, &[&[1, 0xFF, 0xFE], &s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()]),
            }
        }
        if let Some(c) = &self.cover {
            add(b"APIC", &[&[0], Song::cover_type(c).0.as_bytes(), &[0, 3, 0], c]);
        }
        if room.is_some_and(|r| r < out.len()) {
            return None;
        }
        out.resize(room.unwrap_or(out.len()), 0);
        let len = out.len() - 10;
        if len >= 1 << 28 {
            return None;
        }
        for (i, b) in out[6..10].iter_mut().enumerate() {
            *b = (len >> (21 - 7 * i)) as u8 & 0x7F;
        }
        Some(out)
    }
}

/// Seven bits a byte, as ID3 says most lengths.
fn sevens(b: &[u8]) -> u32 {
    b.iter().take(4).fold(0, |n, b| n << 7 | u32::from(b & 0x7F))
}

/// Without the zeros that keep what's in notes from looking like sound.
fn told_apart(b: &[u8]) -> Vec<u8> {
    let mut last = 0;
    b.iter().copied().filter(|b| !(std::mem::replace(&mut last, *b) == 0xFF && *b == 0)).collect()
}

/// What has its length before it.
fn said<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (v, rest) = b.get(4..)?.split_at_checked(le32(b, 0)? as usize)?;
    *b = rest;
    Some(v)
}

/// FLAC, Opus and Vorbis: lines, `NAME=` and what it is.
impl Song {
    pub fn read_vorbis(&mut self, mut b: &[u8]) {
        let Some(with) = said(&mut b) else { return };
        // How many there are; it's as many as fit.
        let count = le32(b, 0).unwrap_or(0);
        b = b.get(4..).unwrap_or(&[]);
        let lines = (0..count).map_while(|_| said(&mut b)).collect::<Vec<_>>();
        self.made_with(&words(with));
        for line in lines {
            let Some(at) = line.iter().position(|b| *b == b'=') else { continue };
            let (name, v) = (words(&line[..at]).to_ascii_uppercase(), &line[at + 1..]);
            match &name[..] {
                "METADATA_BLOCK_PICTURE" => {
                    if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(v) {
                        self.read_picture(&b);
                    }
                }
                "ENCODER" | "ENCODED-BY" => self.made_with(&words(v)),
                n if ["LOCATION", "GEO", "GPS", "LATITUDE"].iter().any(|w| n.starts_with(w)) => self.recording = true,
                n => {
                    let Some(i) = NAMES.iter().position(|x| x.vorbis == n) else { continue };
                    // Each artist has a line.
                    let before = self.texts[i].take_if(|_| matches!(i, ARTIST | ALBUM_ARTIST | GENRE));
                    self.say(i, &format!("{}\0{}", before.clone().unwrap_or_default(), words(v)));
                    // Too many of them: those that fit.
                    self.texts[i] = self.texts[i].take().or(before);
                }
            }
        }
    }

    /// FLAC's way with a picture: what it is of, its type, a few words, how
    /// large it is, and itself.
    pub fn read_picture(&mut self, b: &[u8]) {
        let after = |at: usize| Some(at + 4 + be32(b, at)? as usize);
        let at = after(4).and_then(after).map(|at| at + 16);
        if let Some(p) = at.and_then(|at| b.get(at + 4..)?.get(..be32(b, at)? as usize)) {
            self.cover(p);
        }
    }

    /// The lines, with the cover as one of them, as in Ogg, or without.
    pub fn vorbis(&self, with_cover: bool) -> Vec<u8> {
        let mut lines: Vec<Vec<u8>> = self.all().map(|(_, n, s)| format!("{}={s}", n.vorbis).into_bytes()).collect();
        if let Some(p) = self.picture().filter(|_| with_cover) {
            lines.push(format!("METADATA_BLOCK_PICTURE={}", base64::engine::general_purpose::STANDARD.encode(p)).into_bytes());
        }
        let mut out = [[0; 4], (lines.len() as u32).to_le_bytes()].concat();
        for l in lines {
            out.extend((l.len() as u32).to_le_bytes());
            out.extend(l);
        }
        out
    }

    /// The cover, as FLAC has it. Zeros: how large it is, it says itself.
    pub fn picture(&self) -> Option<Vec<u8>> {
        let c = self.cover.as_ref()?;
        let kind = Song::cover_type(c).0;
        Some([&3u32.to_be_bytes()[..], &(kind.len() as u32).to_be_bytes(), kind.as_bytes(), &[0; 4], &[0; 16], &(c.len() as u32).to_be_bytes(), c].concat())
    }
}

/// WAV's `INFO` list.
impl Song {
    pub fn read_info(&mut self, b: &[u8]) {
        let mut b = b.strip_prefix(b"INFO").unwrap_or(&[]);
        while let (Some(kind), Some(len)) = (b.get(..4), le32(b, 4)) {
            let Some(v) = b[8..].get(..len as usize) else { break };
            match NAMES.iter().position(|n| n.wav[..] == *kind && kind != [0; 4]) {
                Some(i) => self.say(i, &words(v)),
                // The other name for it.
                None if kind == b"IPRT" => self.say(TRACK, &words(v)),
                None if kind == b"ISFT" => self.made_with(&words(v)),
                None => {}
            }
            b = b.get(8 + len as usize + len as usize % 2..).unwrap_or(&[]);
        }
    }

    /// `room` long: zeros after the last word are its own.
    pub fn info(&self, room: usize) -> Option<Vec<u8>> {
        let mut out = b"INFO".to_vec();
        let mut last = 0;
        for (_, n, s) in self.all().filter(|(_, n, _)| *n.wav != [0; 4]) {
            last = out.len();
            out.extend([&n.wav[..], &(s.len() as u32 + 1).to_le_bytes(), s.as_bytes(), &[0; 2][..1 + (s.len() + 1) % 2]].concat());
        }
        if last == 0 || out.len() > room {
            return None;
        }
        out.resize(room, 0);
        out[last + 4..last + 8].copy_from_slice(&((room - last - 8) as u32).to_le_bytes());
        Some(out)
    }
}
