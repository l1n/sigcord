//! Files made here with a place, a serial number and a date planted all
//! over them, as phones and cameras do. What comes out has none of them,
//! draws the same, and is the same if cleaned again.

use super::*;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage, Rgba, RgbaImage};
use proptest::prelude::*;
use std::io::Cursor;

mod files;
mod formats;
mod lies;
mod movies;
mod others;
mod songs;
mod tiffs;

/// What's planted, in each way it's written.
const PLACE: &str = "+37.3349-122.0090+010.000/";
const SERIAL: &str = "SN7Q4K91XZ";
const DATE: &str = "2026:03:14 15:09:26";
const PHONE: &str = "Plantphone 12";
/// 37° 20' 5.64", as EXIF writes it: three fractions, either way round.
const LAT: [[u32; 2]; 3] = [[37, 1], [20, 1], [564, 100]];

fn lat(big: bool) -> Vec<u8> {
    LAT.iter().flatten().flat_map(|n| if big { n.to_be_bytes() } else { n.to_le_bytes() }).collect()
}

fn has(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

/// Nothing planted is left in `b`.
fn assert_no_trace(b: &[u8], what: &str) {
    for (w, name) in [(PLACE.as_bytes(), "place"), (SERIAL.as_bytes(), "serial number"), (DATE.as_bytes(), "date"), (PHONE.as_bytes(), "phone")] {
        assert!(!has(b, w), "{what}: the {name} is still there");
    }
    assert!(!has(b, &lat(true)) && !has(b, &lat(false)), "{what}: the latitude is still there");
}

/// Clean, checked: nothing planted left, nothing more to do, and hardly
/// any longer.
fn cleaned(b: &[u8], what: &str) -> Vec<u8> {
    let out = clean(b.to_vec()).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_no_trace(&out, what);
    assert!(is_clean(&out).unwrap(), "{what}: once is enough");
    assert_eq!(clean(out.clone()).unwrap(), out, "{what}: the same again");
    assert!(out.len() <= b.len() + 100, "{what}: no longer");
    out
}

/// EXIF as a phone writes it: which way up, who made it and when, a serial
/// number, GPS, a maker's note, and a small copy of the picture.
fn exif(turn: u16, big: bool) -> Vec<u8> {
    let n16 = |v: u16| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    let n32 = |v: u32| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    // Values too long for their entry go at the end.
    let mut far: Vec<u8> = vec![];
    const FAR: u32 = 600;
    let mut text = |s: &str| -> (u16, u32, [u8; 4]) {
        let at = FAR + far.len() as u32;
        far.extend(s.as_bytes());
        far.push(0);
        (2, s.len() as u32 + 1, n32(at))
    };
    let short = |v: u16| {
        let b = n16(v);
        (3, 1, [b[0], b[1], 0, 0])
    };
    let (make, model, date, serial, note) = (text(PHONE), text(PHONE), text(DATE), text(SERIAL), text(&format!("{SERIAL} {PLACE}")));
    let lat_at = FAR + far.len() as u32;
    far.extend(lat(big));
    let small_at = FAR + far.len() as u32;
    let small = jpeg_of(&picture(16, 12));
    far.extend(&small);
    let dirs = [
        (8u32, vec![(0x010F, make), (0x0110, model), (0x0112, short(turn)), (0x0132, date), (0x8769, (4, 1, n32(150))), (0x8825, (4, 1, n32(300)))], 400u32),
        (150, vec![(0x9003, date), (0x927C, (7, note.1, note.2)), (0xA431, serial)], 0),
        (300, vec![(0x0001, (2, 2, *b"N\0\0\0")), (0x0002, (5, 3, n32(lat_at)))], 0),
        (400, vec![(0x0103, short(6)), (0x0201, (4, 1, n32(small_at))), (0x0202, (4, 1, n32(small.len() as u32)))], 0),
    ];
    let mut out = if big { b"MM\0*\0\0\0\x08".to_vec() } else { b"II*\0\x08\0\0\0".to_vec() };
    out.resize(FAR as usize, 0);
    for (at, entries, next) in dirs {
        let mut d = n16(entries.len() as u16).to_vec();
        for (tag, (kind, count, value)) in entries {
            d.extend([&n16(tag)[..], &n16(kind), &n32(count), &value].concat());
        }
        d.extend(n32(next));
        out[at as usize..at as usize + d.len()].copy_from_slice(&d);
    }
    out.extend(far);
    out
}

fn xmp() -> Vec<u8> {
    format!("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF><rdf:Description exif:GPSLatitude=\"{PLACE}\" aux:SerialNumber=\"{SERIAL}\" xmp:CreateDate=\"{DATE}\"/></rdf:RDF></x:xmpmeta>").into_bytes()
}

fn picture(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| Rgb([(x * 7) as u8, (y * 5) as u8, ((x * y) % 251) as u8]))
}

fn encoded(img: &DynamicImage, f: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, f).unwrap();
    out.into_inner()
}

fn jpeg_of(img: &RgbImage) -> Vec<u8> {
    encoded(&DynamicImage::ImageRgb8(img.clone()), ImageFormat::Jpeg)
}

/// The picture's pixels, profile and which way up, as another decoder than
/// ours reads them.
fn drawn(b: &[u8]) -> (DynamicImage, Option<Vec<u8>>, image::metadata::Orientation) {
    let mut d = ImageReader::new(Cursor::new(b)).with_guessed_format().unwrap().into_decoder().unwrap();
    let (icc, turn) = (d.icc_profile().unwrap(), d.orientation().unwrap());
    (DynamicImage::from_decoder(d).unwrap(), icc, turn)
}

fn assert_same_picture(before: &[u8], after: &[u8], what: &str) {
    let (a, b) = (drawn(before), drawn(after));
    assert_eq!((a.0.width(), a.0.height()), (b.0.width(), b.0.height()), "{what}");
    assert!(a.0 == b.0, "{what}: the same pixels");
    // A display's own profile says less, but the same colours.
    let colours = a.1.map(|p| icc::anonymous(&p).unwrap_or(p));
    assert!((colours, a.2) == (b.1, b.2), "{what}: the same colours, the same way up");
}

/// A temporary folder, removed when it's dropped.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-clean-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn no_halt() -> bool {
    false
}

/// One of each, as they come from phones.
fn samples() -> Vec<(&'static str, Vec<u8>)> {
    let mut all = vec![
        ("jpeg", formats::jpeg(6, true)),
        ("png", formats::png(3)),
        ("apng", formats::apng()),
        ("webp", formats::webp(8)),
        ("gif", formats::gif()),
        ("heic", formats::heic(6)),
        ("mp4", movies::phone_video()),
        ("fragments", movies::fragments()),
        ("tiff", tiffs::tiff(false, false)),
        ("dng", tiffs::dng(true)),
        ("wav", others::wav()),
        ("avi", others::avi()),
        ("mp3", others::mp3()),
        ("flac", others::flac()),
        ("ogg", others::ogg()),
        ("webm", others::webm(false)),
        ("webm, open", others::webm(true)),
    ];
    all.extend(songs::samples());
    all.extend(lies::samples());
    all
}

#[test]
fn words_are_plain() {
    assert!(Trouble::Damaged.to_string().ends_with("It wasn't sent."));
    let full = Trouble::Io(io::Error::other("no space left"));
    assert_eq!(full.to_string(), "Couldn't make a copy of this file without its location and camera details, so it wasn't sent: no space left");
}

#[test]
fn other_files_go_as_they_are() {
    for b in [&b""[..], b"\xFF", b"%PDF-1.7 GPSLatitude", b"PK\x03\x04 a zip", b"hello", b"\xFF\xD8 only two bytes of a picture", b"RIFF\0\0\0\0WAVE"] {
        assert_eq!(clean(b.to_vec()).unwrap(), b);
    }
}

/// Cut short anywhere, a file goes without a trace of what was planted, or
/// doesn't go.
#[test]
fn cut_short_anywhere() {
    for (what, b) in samples() {
        let step = (b.len() / 700).max(1);
        for n in (0..b.len()).step_by(step) {
            if let Ok(out) = clean(b[..n].to_vec()) {
                assert_no_trace(&out, &format!("{what} cut at {n} of {}", b.len()));
                assert!(is_clean(&out).unwrap(), "{what} cut at {n}");
            }
        }
    }
}

/// The most a file can grow: a song's names, a thousand letters each,
/// written in two bytes a letter.
const MORE: usize = 16 << 10;

proptest! {
    /// Whatever it's given: an answer, soon, that's the same again.
    #[test]
    fn any_bytes(head in prop::sample::select(vec![
        &b"\xFF\xD8\xFF"[..], b"\x89PNG\r\n\x1a\n", b"GIF89a", b"RIFF\x40\0\0\0WEBP", b"\0\0\0\x10ftypisom", b"\0\0\0\x10ftypheic", b"\0\0\0\x0CJXL \r\n\x87\n", b"II*\0\x08\0\0\0",
        b"RIFF\x40\0\0\0WAVE", b"RIFF\x40\0\0\0AVI ", b"FORM\0\0\0\x40AIFF", b"caff\0\x01\0\0", b"ID3\x04\0\0\0\0\0\x20", b"fLaC", b"OggS\0\x02", b"\x1A\x45\xDF\xA3\x80\x18\x53\x80\x67\x01\xFF\xFF\xFF\xFF\xFF\xFF\xFF", b"",
    ]), rest in prop::collection::vec(any::<u8>(), 0..600)) {
        let b = [head, &rest].concat();
        if let Ok(out) = clean(b.clone()) {
            prop_assert!(is_clean(&out).unwrap());
            prop_assert!(out.len() <= b.len() + MORE);
        }
    }

    /// Real files with bytes changed: the same, and no crash in the parts
    /// that random bytes never reach.
    #[test]
    fn damaged_bytes(which in 0usize..samples().len(), hits in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..12)) {
        thread_local!(static MADE: Vec<(&'static str, Vec<u8>)> = samples());
        let (what, mut b) = MADE.with(|s| s[which].clone());
        for (at, v) in hits {
            let at = at.index(b.len());
            b[at] = v;
        }
        if let Ok(out) = clean(b.clone()) {
            prop_assert!(is_clean(&out).unwrap(), "{}", what);
            prop_assert!(out.len() <= b.len() + MORE);
        }
    }
}
