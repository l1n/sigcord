//! Songs, which keep their names and cover, and recordings, whose title
//! can be where they were made.

use super::others::{mp3_sound, noise, ogg_of, riff};
use super::*;
use base64::Engine as _;

/// What a file says it is. The rest that's told in it is planted.
#[derive(Clone, Copy)]
struct Said {
    title: &'static str,
    artist: &'static str,
    album: &'static str,
}

const SONG: Said = Said { title: "Hoot at Midnight", artist: "Ōwls", album: "Night Shift" };
/// As a phone names one by the street.
const MEMO: Said = Said { title: PLACE, artist: "", album: "" };

/// Its cover is a photo with all a phone puts there.
fn cover() -> Vec<u8> {
    formats::jpeg(1, true)
}

/// An ID3 tag in one of its three ways.
fn id3(v: u8, s: Said) -> Vec<u8> {
    let frame = |old: &[u8; 3], new: &[u8; 4], b: Vec<u8>| -> Vec<u8> {
        let n = (b.len() as u32).to_be_bytes();
        let n4 = [(b.len() >> 21) as u8 & 127, (b.len() >> 14) as u8 & 127, (b.len() >> 7) as u8 & 127, b.len() as u8 & 127];
        match v {
            2 => [&old[..], &n[1..], &b].concat(),
            3 => [&new[..], &n, &[0; 2], &b].concat(),
            _ => [&new[..], &n4, &[0; 2], &b].concat(),
        }
    };
    let text = |s: &str| match v {
        4 => [&[3], s.as_bytes()].concat(),
        _ => [vec![1, 0xFE, 0xFF], s.encode_utf16().flat_map(u16::to_be_bytes).collect()].concat(),
    };
    let mut all = vec![];
    for (old, new, s) in [(b"TT2", b"TIT2", s.title), (b"TP1", b"TPE1", s.artist), (b"TAL", b"TALB", s.album)] {
        if !s.is_empty() {
            all.extend(frame(old, new, text(s)));
        }
    }
    all.extend(frame(b"TRK", b"TRCK", b"\x003/12".to_vec()));
    all.extend(frame(b"TYE", b"TDRC", [&[0], DATE.as_bytes()].concat()));
    all.extend(frame(b"COM", b"COMM", [&b"\0eng\0"[..], PLACE.as_bytes()].concat()));
    all.extend(frame(b"PIC", b"APIC", [if v == 2 { &b"\0JPG\x03\0"[..] } else { b"\0image/jpeg\0\x03\0" }, &cover()].concat()));
    all.extend(frame(b"UFI", b"PRIV", [&b"shop\0"[..], SERIAL.as_bytes()].concat()));
    all.extend([0; 64]);
    let n = all.len();
    [&[b'I', b'D', b'3', v, 0, 0, (n >> 21) as u8 & 127, (n >> 14) as u8 & 127, (n >> 7) as u8 & 127, n as u8 & 127][..], &all].concat()
}

/// The notes of FLAC and Ogg, their cover among them or not.
fn lines(s: Said, with_cover: bool) -> Vec<u8> {
    let mut all = vec![format!("Title={}", s.title), format!("DATE={DATE}"), format!("comment={PLACE}"), "TRACKNUMBER=3/12".into(), format!("PURCHASER={SERIAL}")];
    all.extend([("ARTIST", s.artist), ("album", s.album)].iter().filter(|x| !x.1.is_empty()).map(|(n, v)| format!("{n}={v}")));
    if with_cover {
        all.push(format!("METADATA_BLOCK_PICTURE={}", base64::engine::general_purpose::STANDARD.encode(flac_cover())));
    }
    let with = format!("reference libFLAC {DATE}");
    let mut out = [&(with.len() as u32).to_le_bytes()[..], with.as_bytes(), &(all.len() as u32).to_le_bytes()].concat();
    for l in all {
        out.extend((l.len() as u32).to_le_bytes());
        out.extend(l.as_bytes());
    }
    out
}

fn flac_cover() -> Vec<u8> {
    let c = cover();
    [&3u32.to_be_bytes()[..], &10u32.to_be_bytes(), b"image/jpeg", &(PHONE.len() as u32).to_be_bytes(), PHONE.as_bytes(), &[0; 16], &(c.len() as u32).to_be_bytes(), &c].concat()
}

fn flac(s: Said) -> Vec<u8> {
    let block = |kind: u8, b: &[u8]| [&[kind][..], &(b.len() as u32).to_be_bytes()[1..], b].concat();
    [&b"fLaC"[..], &block(0, &[7; 34]), &block(4, &lines(s, false)), &block(3, &[8; 18]), &block(6, &flac_cover()), &block(0x82, SERIAL.as_bytes()), &[0xFF, 0xF8], &noise(300)].concat()
}

fn info(s: Said) -> Vec<u8> {
    let part = |k: &[u8; 4], s: &str| if s.is_empty() { vec![] } else { riff(k, &[s.as_bytes(), &[0]].concat()) };
    [&b"INFO"[..], &part(b"INAM", s.title), &part(b"ICRD", DATE), &part(b"IART", s.artist), &part(b"ICMT", PLACE), &part(b"IPRD", s.album)].concat()
}

fn wav(more: &[Vec<u8>]) -> Vec<u8> {
    let fmt = [&1u16.to_le_bytes()[..], &1u16.to_le_bytes(), &8000u32.to_le_bytes(), &8000u32.to_le_bytes(), &1u16.to_le_bytes(), &8u16.to_le_bytes()].concat();
    riff(b"RIFF", &[&b"WAVE"[..], &riff(b"fmt ", &fmt), &more.concat(), &riff(b"data", &noise(500))].concat())
}

pub(super) fn aiff(names: &[u8]) -> Vec<u8> {
    let part = |k: &[u8; 4], b: &[u8]| [&k[..], &(b.len() as u32).to_be_bytes(), b, &[0][..b.len() % 2]].concat();
    let b = [&b"AIFF"[..], &part(b"NAME", PLACE.as_bytes()), &part(b"COMM", &[5; 18]), &part(b"ID3 ", names), &part(b"SSND", &noise(501)), &part(b"ANNO", DATE.as_bytes())].concat();
    part(b"FORM", &b)
}

pub(super) fn caf() -> Vec<u8> {
    let part = |k: &[u8; 4], b: &[u8]| [&k[..], &(b.len() as u64).to_be_bytes(), b].concat();
    [&b"caff\0\x01\0\0"[..], &part(b"desc", &[6; 32]), &part(b"info", format!("\0\0\0\x02title\0{PLACE}\0recorded date\0{DATE}\0").as_bytes()), &part(b"free", SERIAL.as_bytes()), &part(b"data", &noise(300)), &part(b"uuid", &xmp())].concat()
}

/// M4A, with a shop's notes on who bought it.
fn m4a(s: Said, more: &[u8]) -> Vec<u8> {
    use movies::bx;
    let item = |k: &[u8; 4], kind: u32, b: &[u8]| bx(k, &bx(b"data", &[&kind.to_be_bytes(), &[0; 4], b].concat()));
    let names: Vec<u8> = [(b"\xA9nam", s.title), (b"\xA9ART", s.artist), (b"\xA9alb", s.album)].iter().filter(|x| !x.1.is_empty()).flat_map(|(k, s)| item(k, 1, s.as_bytes())).collect();
    let list = bx(b"ilst", &[&names[..], &item(b"trkn", 0, &[0, 0, 0, 3, 0, 12, 0, 0]), &item(b"gnre", 0, &[0, 18]), &item(b"\xA9day", 1, DATE.as_bytes()), &item(b"apID", 1, SERIAL.as_bytes()), &item(b"covr", 13, &cover()), more].concat());
    let kind = bx(b"hdlr", &[&[0; 8][..], b"mdirappl", &[0; 9]].concat());
    movies::sound(&bx(b"udta", &[bx(b"meta", &[&[0; 4][..], &kind, &list, &bx(b"free", PLACE.as_bytes())].concat()), bx(b"\xA9swr", PHONE.as_bytes())].concat()))
}

/// Only what's planted.
pub(super) fn id3_told() -> Vec<u8> {
    id3(3, MEMO)
}

pub(super) fn id3_of_a_song() -> Vec<u8> {
    id3(3, SONG)
}

pub(super) fn by(artist: &'static str) -> Vec<u8> {
    [id3(3, Said { title: "Hoot at Midnight", artist, album: "" }), mp3_sound(3)].concat()
}

/// Every kind, saying this of itself.
fn all(s: Said) -> Vec<(&'static str, Vec<u8>)> {
    let opus = |v: &[u8]| [&b"OpusTags"[..], v].concat();
    vec![
        ("mp3 with ID3 2.2", [id3(2, s), mp3_sound(3)].concat()),
        ("mp3 with ID3 2.3", [id3(3, s), mp3_sound(3)].concat()),
        ("mp3 with ID3 2.4", [id3(4, s), mp3_sound(3)].concat()),
        ("flac with lines", flac(s)),
        ("opus", ogg_of(b"OpusHead\x01\x01\0\0\x80\xBB\0\0\0\0\0", &opus(&lines(s, true)))),
        ("vorbis", ogg_of(&[&b"\x01vorbis"[..], &[1; 23]].concat(), &[&b"\x03vorbis"[..], &lines(s, true), &[1]].concat())),
        ("wav with its own", wav(&[riff(b"LIST", &info(s))])),
        ("wav with ID3", wav(&[riff(b"id3 ", &id3(4, s))])),
        ("aiff", aiff(&id3(3, s))),
        ("m4a", m4a(s, b"")),
    ]
}

pub(super) fn samples() -> Vec<(&'static str, Vec<u8>)> {
    [all(SONG), vec![("a recording's aiff", aiff(&id3(3, MEMO))), ("caf", caf())]].concat()
}

/// The words, in any of the ways these files write them.
fn says(b: &[u8], s: &str) -> bool {
    let wide = |f: fn(u16) -> [u8; 2]| s.encode_utf16().flat_map(f).collect::<Vec<u8>>();
    has(b, s.as_bytes()) || has(b, &wide(u16::to_le_bytes)) || has(b, &wide(u16::to_be_bytes))
}

#[test]
fn a_song_keeps_its_names_and_cover() {
    let picture = clean(cover()).unwrap();
    assert_no_trace(&picture, "the cover");
    for (what, b) in all(SONG) {
        let out = cleaned(&b, what);
        for s in [SONG.title, SONG.artist, SONG.album] {
            assert!(says(&out, s), "{what}: {s}");
        }
        assert!(!has(&out, b"PURCHASER") && !has(&out, b"apID") && !has(&out, b"PRIV") && !has(&out, b"COMM\0\0\0\x05"), "{what}: nothing else");
        // WAV's own way has no place for a picture.
        if what != "wav with its own" {
            let coded = base64::engine::general_purpose::STANDARD.encode(&picture);
            let whole = has(&out, &picture) || lines_of(&out).iter().any(|p| p.windows(picture.len()).any(|w| w == picture));
            assert!(whole, "{what}: its cover ({} long, {})", picture.len(), &coded[..8]);
        }
    }
}

/// The covers in an Ogg file's notes, across its pages.
fn lines_of(b: &[u8]) -> Vec<Vec<u8>> {
    let mut notes = vec![];
    let mut at = 0;
    while b[at..].starts_with(b"OggS") {
        let table = &b[at + 27..at + 27 + b[at + 26] as usize];
        let from = at + 27 + table.len();
        at = from + table.iter().map(|n| usize::from(*n)).sum::<usize>();
        notes.extend(&b[from..at]);
    }
    let word = b"METADATA_BLOCK_PICTURE=";
    let Some(from) = notes.windows(word.len()).position(|w| w == word) else { return vec![] };
    let len = u32::from_le_bytes(notes[from - 4..from].try_into().unwrap()) as usize;
    vec![base64::engine::general_purpose::STANDARD.decode(&notes[from + word.len()..from + len]).unwrap()]
}

/// A title alone can be the street, and goes. So can one a recorder made,
/// whatever it says is the artist, and one in a file that says where.
#[test]
fn a_recording_keeps_no_title() {
    for (what, b) in all(MEMO) {
        cleaned(&b, what);
    }
    let by_a_phone = Said { title: PLACE, artist: "A phone", album: "Voice Memos" };
    for (what, b) in all(by_a_phone) {
        assert!(!says(&cleaned(&b, what), "A phone"), "{what}");
    }
    use movies::bx;
    let with = |k: &[u8; 4], v: &str| bx(k, &bx(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0][..], v.as_bytes()].concat()));
    let placed = Said { title: PLACE, ..SONG };
    for (what, b) in [
        ("by a recorder", m4a(placed, &with(b"\xA9too", "com.apple.VoiceMemos (15.2)"))),
        ("with its place", m4a(placed, &with(b"\xA9xyz", PLACE))),
        ("a studio's", wav(&[riff(b"LIST", &info(placed)), riff(b"bext", PLACE.as_bytes())])),
    ] {
        assert!(!says(&cleaned(&b, what), SONG.album), "{what}");
    }
}

/// The oldest notes alone, at the end of the file.
#[test]
fn the_oldest_kind() {
    let mut end = b"TAG".to_vec();
    for (s, n) in [("Hoot at Midnight", 30), ("Owls", 30), ("Night Shift", 30), ("2026", 4), ("Main Street 1", 28)] {
        end.extend(s.as_bytes());
        end.resize(end.len() + n - s.len(), 0);
    }
    end.extend([0, 3, 17]);
    assert_eq!(end.len(), 128);
    let out = cleaned(&[mp3_sound(3), end].concat(), "ID3 1.1");
    assert!(out.starts_with(b"ID3\x03") && out.ends_with(&mp3_sound(3)));
    assert!(has(&out, b"TIT2\0\0\0\x11\0\0\0Hoot at Midnight") && has(&out, b"TRCK\0\0\0\x02\0\0\x003") && has(&out, b"TCON\0\0\0\x05\0\0\0(17)"));
    assert!(!has(&out, b"Main Street") && !has(&out, b"2026"));
}

/// Before another kind of file, notes don't hide what's in that.
#[test]
fn notes_before_another_kind() {
    for (what, b) in [("flac", flac(MEMO)), ("jpeg", cover())] {
        let out = cleaned(&[id3(3, SONG), b.clone()].concat(), what);
        assert_eq!(out, clean(b).unwrap());
    }
}

/// Notes in pieces, packed, or with lengths that lead nowhere.
#[test]
fn odd_notes() {
    // Zeros in it keep it from looking like sound; a group and a length
    // come before the words.
    let frame = |how: u8, b: &[u8]| [&b"TPE1\0\0\0"[..], &[b.len() as u8, 0, how], b].concat();
    let tag = |b: &[u8]| [&b"ID3\x04\0\0\0\0\0"[..], &[b.len() as u8], b, &mp3_sound(3)].concat();
    let out = cleaned(&tag(&frame(0x43, b"\x07\0\0\0\x07\x01\xFF\0\xFEO\0w\0l\0")), "apart");
    assert!(has(&out, b"TPE1\0\0\0\x04\0\0\0Owl"));
    for (what, b) in [("locked", frame(0x04, b"\x03Owls")), ("too long", b"TPE1\0\0\x7F\x7F\0\0\x03Owls".to_vec())] {
        assert_eq!(cleaned(&tag(&b), what), mp3_sound(3), "{what}");
    }
    // As many artists as there are.
    let many = [&b"\0\0\0\0\x02\0\0\0"[..], b"\x0B\0\0\0artist=Hoot", b"\x0B\0\0\0ARTIST=Toot"].concat();
    let block = |kind: u8, b: &[u8]| [&[kind][..], &(b.len() as u32).to_be_bytes()[1..], b].concat();
    let out = cleaned(&[&b"fLaC"[..], &block(0, &[7; 34]), &block(0x84, &many), &[0xFF, 0xF8]].concat(), "two artists");
    assert!(has(&out, b"ARTIST=Hoot, Toot"));
}

#[test]
fn apples_recordings() {
    let out = cleaned(&caf(), "caf");
    assert!(has(&out, &noise(300)) && has(&out, &[6; 32]) && !has(&out, b"info") && !has(&out, b"uuid"));
    // Still being recorded: its length is to come.
    let b = caf();
    let at = b.windows(4).position(|w| w == b"data").unwrap();
    let open = [&b[..at + 4], &[0xFF; 8], &noise(77)].concat();
    assert!(cleaned(&open, "cut off").ends_with(&noise(77)));
    assert!(matches!(clean([&b"caff\0\x01\0\0desc"[..], &[0x7F; 8]].concat()), Err(Trouble::Damaged)));

    let b = aiff(&id3(3, MEMO));
    let out = cleaned(&b, "aiff");
    assert!(has(&out, &noise(501)) && !has(&out, b"NAME") && !has(&out, b"ID3"));
    assert_eq!(out.len() - 8, u32::from_be_bytes(out[4..8].try_into().unwrap()) as usize);
    // Its sound cut short.
    assert!(cleaned(&b[..b.len() - 200], "cut short").ends_with(&noise(501)[..501 - 200 + DATE.len() + 10]));
}
