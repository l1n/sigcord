//! Files that aren't what they say: longer or shorter, with more before or
//! after, or of a kind nobody knows.

use super::others::{mp3_sound, noise, ogg_page, stream, told};
use super::songs::{id3_of_a_song, id3_told};
use super::*;

/// Those a camera or an app could have made, for the tests of all kinds.
pub(super) fn samples() -> Vec<(&'static str, Vec<u8>)> {
    let mut old = id3_told();
    old[6..10].copy_from_slice(&[0, 0, 1, 0x90]);
    vec![
        ("mp3, junk before it", [id3_told(), noise(50), told(), noise(300), mp3_sound(6)].concat()),
        ("mp3, old notes", [old, mp3_sound(6)].concat()),
        ("ogg, with a list", listed()),
        ("tiff, too long", tiffs::one_strip(1, 3200, 3000)),
        ("tiff, too long and packed", tiffs::one_strip(5, 3000, 3000)),
        ("tiff, a measured display's", tiffs::shot(&measured())),
    ]
}

fn opus() -> Vec<u8> {
    stream(5, b"OpusHead\x01\x01\0\0\x80\xBB\0\0\0\0\0", b"OpusTags\0\0\0\0\0\0\0\0")
}

/// With a stream that tells of the other.
fn listed() -> Vec<u8> {
    let index = |n| ogg_page(9, n, if n == 0 { 2 } else { 0 }, &[&[if n == 0 { &b"fishead\0"[..] } else { b"fisbone\0" }, &told()].concat()]);
    let sound = opus();
    let (first, rest) = sound.split_at(47);
    assert!(rest.starts_with(b"OggS"));
    [&index(0)[..], first, &index(1), rest].concat()
}

/// Letters of two bytes.
fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// A profile's list of names and values.
fn list() -> Vec<u8> {
    let (k, v) = (wide("EDID_serial"), wide(SERIAL));
    [&b"dict\0\0\0\0\0\0\0\x01\0\0\0\x10"[..], &[32u32, k.len() as u32, 32 + k.len() as u32, v.len() as u32].map(u32::to_be_bytes).concat(), &k, &v].concat()
}

pub(super) fn measured() -> Vec<u8> {
    others::named(&format!("{PHONE} {SERIAL} {DATE}"), &[(b"meta", list())])
}

fn refused(b: Vec<u8>, what: &str) {
    match clean(b) {
        Err(Trouble::Damaged) => {}
        Ok(out) => panic!("{what}: sent, {} long", out.len()),
        Err(e) => panic!("{what}: {e}"),
    }
}

/// What starts with ID3 is sound: its frames go, wherever they start.
#[test]
fn notes_that_dont_say_their_length() {
    let (tag, sound) = (id3_told(), mp3_sound(6));
    let junk = [noise(50), told(), noise(300)].concat();
    assert_eq!(cleaned(&[&tag[..], &junk, &sound].concat(), "junk after them"), sound);
    let long = |n: usize| {
        let mut t = tag.clone();
        for (i, b) in t[6..10].iter_mut().enumerate() {
            *b = (n >> (21 - 7 * i)) as u8 & 0x7F;
        }
        t
    };
    assert_eq!(cleaned(&[long(tag.len() - 50), sound.clone()].concat(), "longer than they say"), sound);
    assert_eq!(cleaned(&[long(1 << 20), sound.clone()].concat(), "longer than the file"), sound);
    for (what, at, new) in [("length in eights", 6, &[0, 0, 1, 0x90][..]), ("a version to come", 3, &[5]), ("one nobody made", 3, &[0xFF, 0xFF])] {
        let mut t = tag.clone();
        t[at..at + new.len()].copy_from_slice(new);
        assert_eq!(cleaned(&[t, sound.clone()].concat(), what), sound, "{what}");
    }
    // A song's names in one of those are read, as far as they're clear.
    let mut b = id3_of_a_song();
    b.resize(b.len().next_multiple_of(256), 0);
    let n = (b.len() as u32 - 10).to_be_bytes();
    assert!(n[3] > 0x7F, "one that can't be said in sevens");
    b[6..10].copy_from_slice(&n);
    assert!(has(&cleaned(&[b, sound.clone()].concat(), "a song's in eights"), b"Hoot at Midnight"));

    let other = [&b"MP+\x07"[..], &noise(2000)].concat();
    assert_eq!(cleaned(&[&tag[..], &other].concat(), "another kind"), other);
    refused([&tag[..], &told(), &noise(3000)].concat(), "nothing anyone knows after them");
    refused(tag, "nothing after them");
    // Words that begin with the same three letters.
    let words = b"ID3 tags, explained: GPS".to_vec();
    assert_eq!(clean(words.clone()).unwrap(), words);
}

/// Sound that starts in the middle of a frame, as a stream saved from the
/// net does, is known by the old notes at its end. A box with a song in it
/// isn't sound.
#[test]
fn sound_without_a_start() {
    let old = [&b"TAG"[..], PLACE.as_bytes(), &[0; 99]].concat();
    let sound = mp3_sound(9);
    assert_eq!(cleaned(&[&noise(30)[..], &sound, &old].concat(), "notes after it"), sound);
    for (what, b) in [
        ("a zip", [&b"PK\x03\x04 a.mp3"[..], &sound, b"PK\x05\x06", &[0; 18]].concat()),
        ("a zip of a song with notes", [&b"PK\x03\x04 a.mp3"[..], &sound, &old, b"PK\x05\x06", &[0; 18]].concat()),
        ("a file with TAG in it", [&noise(5000)[..], &old].concat()),
    ] {
        assert_eq!(clean(b.clone()).unwrap(), b, "{what}");
    }
}

#[test]
fn more_notes_in_flac_than_it_says() {
    let b = others::flac();
    let whole = clean(b.clone()).unwrap();
    // One of its notes says it's the last, and isn't.
    refused([&b[..4], &[b[4] | 0x80], &b[5..]].concat(), "notes where the sound should be");
    let ape = [&told()[..], b"APETAGEX", &2000u32.to_le_bytes(), &(told().len() as u32 + 32).to_le_bytes(), &1u32.to_le_bytes(), &0u32.to_le_bytes(), &[0; 8]].concat();
    assert_eq!(cleaned(&[b, ape].concat(), "flac"), whole);
}

/// APE's notes can be at a file's start, too.
#[test]
fn apes_notes_first() {
    let head = [b"APETAGEX", &2000u32.to_le_bytes()[..], &(told().len() as u32 + 32).to_le_bytes(), &1u32.to_le_bytes(), &0xA000_0000u32.to_le_bytes(), &[0; 8]].concat();
    let foot = [b"APETAGEX", &2000u32.to_le_bytes()[..], &(told().len() as u32 + 32).to_le_bytes(), &1u32.to_le_bytes(), &0x8000_0000u32.to_le_bytes(), &[0; 8]].concat();
    let sound = mp3_sound(6);
    assert_eq!(cleaned(&[&head[..], &told(), &foot, &sound].concat(), "first"), sound);
    assert_eq!(cleaned(&[&sound[..], &head, &told(), &foot].concat(), "last"), sound);
}

/// Ogg's streams of other kinds: one that only tells of the others goes, a
/// file with one nobody here knows isn't sent.
#[test]
fn streams_of_other_kinds() {
    assert_eq!(cleaned(&listed(), "a list of its streams"), opus());
    refused([stream(6, b"\x80daala\x01", &told()), opus()].concat(), "a kind nobody knows");
}

/// A picture that says it's longer than it is, over what follows it.
#[test]
fn a_tiff_whose_picture_says_too_much() {
    let right = tiffs::one_strip(1, 3000, 3000);
    let out = cleaned(&right, "right");
    for more in [1, 60, 200] {
        let b = tiffs::one_strip(1, 3000 + more, 3000);
        let new = cleaned(&b, "plain");
        assert_eq!(new[tiffs::STRIP..tiffs::STRIP + 3000], out[tiffs::STRIP..tiffs::STRIP + 3000]);
    }
    // EXIF, or GPS, at no place at all isn't in the picture.
    for (tag, at) in [(34665u16, 0u32), (34853, 2), (34853, tiffs::STRIP as u32 + 11)] {
        let mut b = right.clone();
        b[10 + 5 * 12..][..12].copy_from_slice(&[&tag.to_le_bytes()[..], &[4, 0, 1, 0, 0, 0], &at.to_le_bytes()].concat());
        b.truncate(tiffs::STRIP + 3000);
        cleaned(&b, "a place that's wrong");
    }
    // Packed, only a reader that unpacks it could say where it ends.
    refused(tiffs::one_strip(5, 3200, 3000), "packed");
    cleaned(&tiffs::one_strip(5, 3000, 3000), "packed, and right");
}

/// A display's profile made by a program that measured it, with no `mmod`.
#[test]
fn a_measured_displays_profile() {
    let words = format!("{PHONE} {SERIAL} {DATE}");
    let text = [&b"text\0\0\0\0"[..], words.as_bytes(), b"\0"].concat();
    let setup = [&b"vcgt\0\0\0\0"[..], &[7; 20]].concat();
    for (what, name, more) in [
        ("its list", &words[..], vec![(b"meta", list())]),
        ("only its name", &words, vec![]),
        ("its list, by everybody's name", "sRGB IEC61966-2.1", vec![(b"meta", list())]),
        ("how to set it up", "sRGB", vec![(b"vcgt", setup.clone()), (b"cprt", text.clone())]),
        ("what was measured", &words, vec![(b"targ", text.clone()), (b"DevD", text.clone()), (b"cprt", text.clone())]),
        ("a tag nobody here knows", "Display P3", vec![(b"zzzz", text.clone())]),
    ] {
        let had = more.iter().any(|t| t.0 == b"vcgt");
        let p = others::named(name, &more);
        let new = icc::anonymous(&p).unwrap_or_else(|| panic!("{what}"));
        assert_no_trace(&new, what);
        assert!(!has(&new, &wide(SERIAL)) && !has(&new, b"SN7QK91X"), "{what}");
        assert!(has(&new, &[8; 12]) && has(&new, &[7; 20]) == had, "{what}: the same colours");
        assert_eq!((new.len(), icc::anonymous(&new)), (p.len(), None), "{what}: once");
    }
    // Two tags, one value: the colours win.
    let mut p = others::named(&words, &[(b"rTRC", setup)]);
    let at = p.windows(4).rposition(|w| w == b"rTRC").unwrap();
    let (a, b) = p.split_at_mut(at);
    a[136..144].copy_from_slice(&b[4..12]);
    assert!(has(&icc::anonymous(&p).unwrap(), &[7; 20]), "shared");

    for p in [others::everybodys(), others::named("Display P3", &[(b"cprt", text.clone())])] {
        assert_eq!(icc::anonymous(&p), None, "everybody's stays as it is");
    }
    // Not a profile at all.
    assert!(icc::anonymous(&text).unwrap().iter().all(|b| *b == 0));
}

/// Words a recorder gives what it records, in the places of a song's.
#[test]
fn recorders_names() {
    for (artist, song) in [("Recorder", false), ("My recordings", false), ("Recording 12", false), ("Voice Recorder Pro", false), ("The Recorders", true), ("Prerecorded", true), ("Ōwls", true)] {
        let out = cleaned(&songs::by(artist), artist);
        assert_eq!(has(&out, b"Hoot at Midnight"), song, "{artist}");
    }
}
