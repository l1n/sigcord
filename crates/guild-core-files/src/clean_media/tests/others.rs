//! Sound files, and videos that aren't boxes: WAV and AVI, MP3, FLAC, Ogg,
//! Matroska and WebM; and a display's colour profile.

use super::super::{icc, matroska, sound};
use super::*;

/// Every planted word, one after the other.
pub(super) fn told() -> Vec<u8> {
    format!("{PLACE} {SERIAL} {DATE} {PHONE}").into_bytes()
}

pub(super) fn riff(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&kind[..], &(body.len() as u32).to_le_bytes(), body, &[0][..body.len() % 2]].concat()
}

fn list(of: &[u8; 4], body: &[u8]) -> Vec<u8> {
    riff(b"LIST", &[&of[..], body].concat())
}

/// Bytes that are nothing else's: the sound itself.
pub(super) fn noise(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 37 % 251) as u8).collect()
}

pub(super) fn wav() -> Vec<u8> {
    let fmt = [&1u16.to_le_bytes()[..], &1u16.to_le_bytes(), &8000u32.to_le_bytes(), &8000u32.to_le_bytes(), &1u16.to_le_bytes(), &8u16.to_le_bytes()].concat();
    riff(b"RIFF", &[&b"WAVE"[..], &riff(b"bext", &told()), &riff(b"fmt ", &fmt), &riff(b"data", &noise(501)), &list(b"INFO", &riff(b"ICRD", &told())), &riff(b"iXML", &xmp())].concat())
}

#[test]
fn recordings_in_wav() {
    let b = wav();
    let out = cleaned(&b, "wav");
    assert_eq!(out.len(), b.len(), "nothing moves");
    assert!(has(&out, &noise(501)));
    // Cut off while it was recorded: no lengths yet.
    let mut open = b.clone();
    let data = b.windows(4).position(|w| w == b"data").unwrap();
    open.truncate(data + 8 + 501);
    open[4..8].fill(0);
    open[data + 4..data + 8].fill(0);
    assert!(has(&cleaned(&open, "cut off"), &noise(501)));
}

pub(super) fn avi() -> Vec<u8> {
    let stream = |kind: &[u8; 4], more: &[u8]| list(b"strl", &[&riff(b"strh", &[&kind[..], &[0; 52]].concat()), &riff(b"strf", &[1; 40]), more].concat());
    let head = list(b"hdrl", &[&riff(b"avih", &[2; 56])[..], &stream(b"vids", &riff(b"strd", &told())), &stream(b"txts", &riff(b"strn", &told()))].concat());
    let frames = list(b"movi", &[&riff(b"00dc", &noise(333))[..], &riff(b"01tx", &told()), &riff(b"JUNK", &told()), &list(b"rec ", &[riff(b"00dc", &noise(100)), riff(b"01tx", &told())].concat())].concat());
    let first = riff(b"RIFF", &[&b"AVI "[..], &riff(b"IDIT", DATE.as_bytes()), &head, &list(b"INFO", &riff(b"ISFT", &told())), &frames, &riff(b"idx1", &[3; 32])].concat());
    [first, riff(b"RIFF", &[&b"AVIX"[..], &list(b"movi", &riff(b"01tx", &told()))].concat()), told()].concat()
}

#[test]
fn old_cameras_videos() {
    let b = avi();
    let out = cleaned(&b, "avi");
    assert_eq!(out.len(), b.len() - told().len(), "only what follows it goes");
    for (what, part) in [("frames", noise(333)), ("frames in a group", noise(100)), ("the index", riff(b"idx1", &[3; 32])), ("the format", riff(b"strf", &[1; 40]))] {
        assert!(has(&out, &part), "{what}");
    }
}

pub(super) fn mp3() -> Vec<u8> {
    let notes = [told(), xmp(), vec![0; 60]].concat();
    let n = notes.len() as u32;
    let size = [(n >> 21) as u8 & 127, (n >> 14) as u8 & 127, (n >> 7) as u8 & 127, n as u8 & 127];
    let ape = [&told()[..], b"APETAGEX", &2000u32.to_le_bytes(), &(told().len() as u32 + 32).to_le_bytes(), &1u32.to_le_bytes(), &0u32.to_le_bytes(), &[0; 8]].concat();
    // Nobody's: only a comment.
    let mut old = [&b"TAG"[..], &[0; 94], PLACE.as_bytes()].concat();
    old.resize(128, 0);
    [b"ID3\x04\0\0", &size[..], &notes, &mp3_sound(3), &ape, &old].concat()
}

/// As many frames, each as long as it says: 128 thousand bits a second.
pub(super) fn mp3_sound(n: usize) -> Vec<u8> {
    [&[0xFF, 0xFB, 0x90, 0x64][..], &noise(413)].concat().repeat(n)
}

#[test]
fn songs() {
    let out = cleaned(&mp3(), "mp3");
    assert_eq!(out, mp3_sound(3));
    // Without the notes before it, by those after it.
    let b = mp3();
    let at = b.windows(4).position(|w| w == [0xFF, 0xFB, 0x90, 0x64]).unwrap();
    assert_eq!(cleaned(&b[at..], "old notes only"), out);
    // Two joined, with notes between them, and more after that say no end.
    assert_eq!(cleaned(&[mp3(), mp3(), told()].concat(), "two"), mp3_sound(6));
    assert_eq!(cleaned(&[&mp3_sound(3)[..], &mp3_sound(1)[..200], &mp3()].concat(), "the first cut short"), mp3_sound(6));
    // The last frame cut short.
    let short = [mp3_sound(3), mp3_sound(1)[..200].to_vec()].concat();
    assert_eq!(cleaned(&short, "cut short"), short);
    let aac = [&[0xFF, 0xF1, 0x50, 0x80, 0x0D, 0x5F, 0xFC][..], &noise(99)].concat().repeat(3);
    assert_eq!(cleaned(&[&aac[..], &told()].concat(), "aac"), aac);
    // Text that starts like one.
    let text = [&[0xFF, 0xFE][..], &PLACE.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()].concat();
    assert_eq!(clean(text.clone()).unwrap(), text);
}

/// How long frames are, as the formats' tables have it.
#[test]
fn frames_are_as_long_as_they_say() {
    for (h, len) in [
        ([0xFF, 0xFB, 0x90, 0x64], 417),
        ([0xFF, 0xFB, 0x92, 0x64], 418),
        ([0xFF, 0xFB, 0xE4, 0x64], 960),
        ([0xFF, 0xF3, 0x80, 0xC4], 208),
        ([0xFF, 0xE3, 0x18, 0xC4], 72),
        ([0xFF, 0xFD, 0xA4, 0x04], 576),
        ([0xFF, 0xFF, 0xC8, 0x04], 576),
    ] {
        assert_eq!(sound::frame(&[&h[..], &[0; 2]].concat()).map(|f| f.0), Some(len), "{h:x?}");
    }
    for h in [[0xFF, 0xFB, 0xF0, 0], [0xFF, 0xFB, 0x00, 0], [0xFF, 0xFB, 0x9C, 0], [0xFF, 0xEB, 0x90, 0], [0xFF, 0xD8, 0x90, 0]] {
        assert_eq!(sound::frame(&[&h[..], &[0; 2]].concat()), None, "{h:x?}");
    }
}

pub(super) fn flac() -> Vec<u8> {
    let block = |kind: u8, b: &[u8]| [&[kind][..], &(b.len() as u32).to_be_bytes()[1..], b].concat();
    [&b"fLaC"[..], &block(0, &[7; 34]), &block(4, &told()), &block(3, &[8; 18]), &block(0x80 | 6, &[told(), xmp()].concat()), &[0xFF, 0xF8], &noise(300)].concat()
}

#[test]
fn songs_in_flac() {
    let b = flac();
    let out = cleaned(&b, "flac");
    assert_eq!(out.len(), b.len());
    assert!(out.starts_with(&b[..42]) && out.ends_with(&noise(300)) && has(&out, &[8; 18]));
}

/// A page with these packets, each whole or (the last) going on.
fn page(serial: u32, n: u32, flags: u8, packets: &[&[u8]], goes_on: bool) -> Vec<u8> {
    let mut table = vec![];
    for (i, p) in packets.iter().enumerate() {
        table.extend(vec![255; p.len() / 255]);
        if !goes_on || i + 1 < packets.len() {
            table.push((p.len() % 255) as u8);
        }
    }
    let mut b = [&b"OggS\0"[..], &[flags], &[0; 8], &serial.to_le_bytes(), &n.to_le_bytes(), &[0; 4], &[table.len() as u8], &table, &packets.concat()].concat();
    let sum = sound::sum(&b);
    b[22..26].copy_from_slice(&sum.to_le_bytes());
    b
}

/// A page of whole packets.
pub(super) fn ogg_page(serial: u32, n: u32, flags: u8, packets: &[&[u8]]) -> Vec<u8> {
    page(serial, n, flags, packets, false)
}

/// One with these first two packets, on as many pages as they need.
pub(super) fn ogg_of(first: &[u8], notes: &[u8]) -> Vec<u8> {
    stream(5, first, notes)
}

pub(super) fn stream(serial: u32, first: &[u8], notes: &[u8]) -> Vec<u8> {
    let mut out = page(serial, 0, 2, &[first], false);
    let parts: Vec<&[u8]> = notes.chunks(510).collect();
    for (i, p) in parts.iter().enumerate() {
        let on = u8::from(i > 0);
        out.extend(match i + 1 == parts.len() {
            false => page(serial, i as u32 + 1, on, &[p], true),
            true => page(serial, i as u32 + 1, on, &[p, &noise(300)], false),
        });
    }
    out.extend(page(serial, parts.len() as u32 + 1, 4, &[&noise(400), &noise(20)], false));
    out
}

/// A recording whose notes are on two pages, and sound after them.
pub(super) fn ogg() -> Vec<u8> {
    let words = told();
    let picture = vec![9; 600];
    let mut notes = [&b"OpusTags"[..], &(words.len() as u32).to_le_bytes(), &words, &2u32.to_le_bytes(), &(words.len() as u32).to_le_bytes(), &words, &600u32.to_le_bytes(), &picture].concat();
    notes.extend(&words);
    [
        page(5, 0, 2, &[b"OpusHead\x01\x01\0\0\x80\xBB\0\0\0\0\0"], false),
        page(5, 1, 0, &[&notes[..510]], true),
        page(5, 2, 1, &[&notes[510..], &noise(300)], false),
        page(5, 3, 4, &[&noise(400), &noise(20)], false),
    ]
    .concat()
}

#[test]
fn recordings_in_ogg() {
    // A page's sum as the format's own example has it: over nothing.
    assert_eq!(sound::sum(&[1]), 0x04C1_1DB7);
    let b = ogg();
    let out = cleaned(&b, "opus");
    assert_eq!(out.len(), b.len());
    // Every page's sum is right, and the sound's pages are as they were.
    let mut at = 0;
    while at < out.len() {
        let table = &out[at + 27..at + 27 + out[at + 26] as usize];
        let end = at + 27 + table.len() + table.iter().map(|n| usize::from(*n)).sum::<usize>();
        let mut p = out[at..end].to_vec();
        p[22..26].fill(0);
        assert_eq!(sound::sum(&p).to_le_bytes(), out[at + 22..at + 26]);
        at = end;
    }
    assert!(has(&out, &noise(300)) && has(&out, &b"OpusTags\0\0\0\0\0\0\0\0"[..]) && out.ends_with(&noise(20)));
    let last = b.windows(4).rposition(|w| w == b"OggS").unwrap();
    assert_eq!(out[last..], b[last..]);
    let vorbis = [page(1, 0, 2, &[&[&b"\x01vorbis"[..], &[1; 23]].concat()], false), page(1, 1, 0, &[&[&b"\x03vorbis"[..], &told(), &[1]].concat(), &b"\x05vorbis"[..]], false)].concat();
    let out = cleaned(&vorbis, "vorbis");
    assert!(has(&out, b"\x03vorbis\0\0\0\0\0\0\0\0\x01"), "empty, and its end marked");
}

/// An element, its length in eight bytes, as recorders leave room for.
fn el(id: u32, body: &[u8]) -> Vec<u8> {
    let id = id.to_be_bytes();
    let id = &id[id.iter().take_while(|b| **b == 0).count()..];
    let mut len = (body.len() as u64).to_be_bytes();
    len[0] = 1;
    [id, &len, body].concat()
}

/// A segment that says no length, with a track that logs where it is.
pub(super) fn webm(open: bool) -> Vec<u8> {
    let track = |n: u8, kind: u8| el(0xAE, &[el(0xD7, &[n]), el(0x83, &[kind]), el(0x536E, &told()), el(0x86, b"V_VP9")].concat());
    let block = |n: u8, b: &[u8]| el(0xA3, &[&[0x80 | n, 0, 0, 0x80][..], b].concat());
    let cluster = |parts: &[Vec<u8>]| {
        let b = [el(0xE7, &[0]), parts.concat()].concat();
        if open { [&[0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF][..], &b].concat() } else { el(0x1F43_B675, &b) }
    };
    let seek = |id: u32| el(0x4DBB, &[el(0x53AB, &id.to_be_bytes()), el(0x53AC, &[9])].concat());
    let group = el(0xA0, &[el(0xA1, &[&[0x82, 0, 0, 0][..], &told()].concat()), el(0x9B, &[1])].concat());
    let inside = [
        el(0x114D_9B74, &[seek(0x1654_AE6B), seek(0x1254_C367)].concat()),
        el(0x1549_A966, &[el(0xBF, &[1; 4]), el(0x2AD7B1, &[0x0F, 0x42, 0x40]), el(0x4461, &[1; 8]), el(0x7BA9, &told()), el(0x4D80, &told()), el(0x5741, PHONE.as_bytes())].concat()),
        el(0x1654_AE6B, &[track(1, 1), track(2, 0x21), track(3, 2)].concat()),
        cluster(&[block(1, &noise(300)), block(2, &told()), group, block(3, &noise(200))]),
        cluster(&[el(0xEC, &told()), block(1, &noise(99))]),
        el(0x1254_C367, &[el(0x7373, &told())].concat()),
        el(0x1941_A469, &xmp()),
    ]
    .concat();
    let head = el(0x1A45_DFA3, &[el(0x4286, &[1]), el(0x4282, b"webm")].concat());
    let segment = if open { [&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF][..], &inside].concat() } else { el(0x1853_8067, &inside) };
    [head, segment].concat()
}

#[test]
fn recordings_in_webm() {
    for open in [false, true] {
        let b = webm(open);
        let out = cleaned(&b, &format!("open {open}"));
        assert_eq!(out.len(), b.len(), "nothing moves");
        for n in [300, 200, 99] {
            let at = |b: &[u8]| b.windows(n).position(|w| w == noise(n)).unwrap();
            assert_eq!(at(&out), at(&b), "a frame where it was");
        }
        assert_eq!(out.windows(5).filter(|w| w == b"V_VP9").count(), 2, "the seen and the heard track");
        assert!(!has(&out, &0x1254_C367u32.to_be_bytes()), "nor a note on where the tags are");
        // And the file, cut off as it was recorded.
        for cut in [b.len() - 40, b.len() / 2, b.len() * 2 / 3] {
            if let Ok(out) = clean(b[..cut].to_vec()) {
                assert_no_trace(&out, &format!("open {open}, cut at {cut}"));
            }
        }
    }
}

/// An empty element says its length, whatever that is.
#[test]
fn empty_elements() {
    for room in (2..20_000).chain([1 << 21, (1 << 21) + 3, 1 << 40]) {
        let h = matroska::empty(room).unwrap();
        let (len, n) = matroska::number(&h[1..], false).unwrap();
        assert_eq!((h[0], h.len(), len + h.len() as u64), (0xEC, 1 + n, room));
        assert!(len < (1 << (7 * n)) - 1, "not open");
    }
    assert_eq!(matroska::empty(1), None, "nothing's that short");
}

/// A display's own profile, as macOS makes them.
fn display() -> Vec<u8> {
    let words = format!("{PHONE} {SERIAL}");
    let name = [&b"desc\0\0\0\0"[..], &(words.len() as u32 + 1).to_be_bytes(), words.as_bytes(), &[0; 80]].concat();
    let wide: Vec<u8> = words.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let names = [&b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0CenUS"[..], &(wide.len() as u32).to_be_bytes(), &28u32.to_be_bytes(), &wide].concat();
    let maker = [&b"mmod\0\0\0\0"[..], SERIAL.as_bytes(), &[0; 22]].concat();
    let colour = [&b"XYZ \0\0\0\0"[..], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]].concat();
    profile(&[(b"desc", name), (b"dscm", names), (b"mmod", maker), (b"rXYZ", colour)])
}

/// One that's in every other photo.
pub(super) fn everybodys() -> Vec<u8> {
    named("sRGB IEC61966-2.1", &[])
}

/// A profile that's called this, with these parts more.
pub(super) fn named(name: &str, more: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let name = [&b"desc\0\0\0\0"[..], &(name.len() as u32 + 1).to_be_bytes(), name.as_bytes(), &[0; 80]].concat();
    let colour = [&b"XYZ \0\0\0\0"[..], &[8; 12]].concat();
    profile(&[&[(b"desc", name), (b"rXYZ", colour)], more].concat())
}

/// A display's profile, of these parts.
pub(super) fn profile(tags: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut p = vec![0; 132];
    p[12..16].copy_from_slice(b"mntr");
    p[24..36].copy_from_slice(b"\x07\xEA\0\x03\0\x0E\0\x0F\0\x09\0\x1A");
    p[36..40].copy_from_slice(b"acsp");
    p[48..56].copy_from_slice(b"SN7QK91X");
    p[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    let mut at = 132 + 12 * tags.len();
    let mut rest: Vec<u8> = vec![];
    for (tag, v) in tags {
        p.extend([&tag[..], &(at as u32).to_be_bytes(), &(v.len() as u32).to_be_bytes()].concat());
        at += v.len();
        rest.extend(v);
    }
    p.extend(rest);
    let len = p.len() as u32;
    p[..4].copy_from_slice(&len.to_be_bytes());
    p
}

/// A screenshot says whose display it's from, in its colour profile.
#[test]
fn a_displays_profile_says_not_whose() {
    let (p, n) = (display(), display().len());
    let new = icc::anonymous(&p).unwrap();
    assert_no_trace(&new, "the profile");
    assert!(!has(&new, b"SN7QK91X") && !has(&new, &"Plant".encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>()));
    assert_eq!((new.len(), icc::anonymous(&new)), (n, None));
    assert!(has(&new, &p[n - 20..]), "its colours as they were");

    let img = DynamicImage::ImageRgb8(picture(40, 30));
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
    std::io::Write::write_all(&mut z, &p).unwrap();
    let packed = z.finish().unwrap();
    let png = encoded(&img, ImageFormat::Png);
    let shot = [&png[..33], &super::super::png::chunk(b"iCCP", &[&b"Plantphone 12\0\0"[..], &packed].concat()), &png[33..]].concat();
    let jpeg = jpeg_of(&picture(40, 30));
    let part = |n: u8, b: &[u8]| [&[0xFF, 0xE2][..], &(b.len() as u16 + 16).to_be_bytes(), b"ICC_PROFILE\0", &[n, 2], b].concat();
    let photo = [&jpeg[..2], &part(1, &p[..150]), &part(2, &p[150..]), &jpeg[2..]].concat();
    // With notes, a table and a stray byte between its two halves.
    let table = jpeg.windows(2).position(|w| w == [0xFF, 0xDB]).unwrap();
    let to = table + 2 + usize::from(jpeg[table + 2]) * 256 + usize::from(jpeg[table + 3]);
    let strewn = [&jpeg[..2], &part(1, &p[..150]), &[0xFF, 0xE5, 0, 8], &[1; 6], &jpeg[table..to], &[0xFF], &part(2, &p[150..]), &jpeg[2..]].concat();
    for (b, what) in [(shot, "png"), (photo, "jpeg"), (strewn, "jpeg with it in two places")] {
        let out = cleaned(&b, what);
        let (was, is) = (drawn(&b), drawn(&out));
        assert!(was.0 == is.0, "{what}: the same pixels");
        assert_eq!((was.1.unwrap(), is.1.unwrap()), (p.clone(), new.clone()), "{what}");
    }
}
