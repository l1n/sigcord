//! Videos: a phone's, with its notes and its log of where it went; an
//! action camera's; ones recorded in stretches.

use super::*;

pub(super) fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
}

fn full(v: u8, flags: u32, rest: &[u8]) -> Vec<u8> {
    [&(u32::from(v) << 24 | flags).to_be_bytes()[..], rest].concat()
}

fn u32s(n: &[u32]) -> Vec<u8> {
    n.iter().flat_map(|n| n.to_be_bytes()).collect()
}

/// When it was made, as these files count: a number nothing else here is.
const MADE: u32 = 0xE5B7_A3C6;

struct T {
    id: u32,
    kind: &'static [u8; 4],
    entry: &'static [u8; 4],
    /// Each chunk's samples.
    chunks: Vec<Vec<Vec<u8>>>,
    /// Every sample as long, said once.
    even: bool,
    goes_with: Option<(&'static [u8; 4], u32)>,
}

fn track(t: &T, places: &[u32], long: bool) -> Vec<u8> {
    let made = |v: u8, rest: &[u32]| {
        let when = if v == 1 { u32s(&[0, MADE, 0, MADE]) } else { u32s(&[MADE, MADE]) };
        full(v, 0, &[when, u32s(rest)].concat())
    };
    let v = u8::from(long);
    let samples: Vec<&Vec<u8>> = t.chunks.iter().flatten().collect();
    // Sound as QuickTime first had it: each sample is one long by its size,
    // and four bytes by its description (two channels of two).
    let old = t.entry == b"sowt";
    let count = |c: &Vec<Vec<u8>>| if old { c.concat().len() / 4 } else { c.len() } as u32;
    let sizes = match t.even {
        _ if old => u32s(&[1, t.chunks.iter().map(count).sum()]),
        true => u32s(&[samples[0].len() as u32, samples.len() as u32]),
        false => [u32s(&[0, samples.len() as u32]), u32s(&samples.iter().map(|s| s.len() as u32).collect::<Vec<_>>())].concat(),
    };
    let per = t.chunks.iter().enumerate().flat_map(|(i, c)| [i as u32 + 1, count(c), 1]).collect::<Vec<_>>();
    let place = match long {
        true => bx(b"co64", &full(0, 0, &[u32s(&[places.len() as u32]), places.iter().flat_map(|p| u64::from(*p).to_be_bytes()).collect()].concat())),
        false => bx(b"stco", &full(0, 0, &[u32s(&[places.len() as u32]), u32s(places)].concat())),
    };
    let mut entry = vec![0; 78];
    entry[12..16].copy_from_slice(b"appl");
    entry[42] = PHONE.len() as u8;
    entry[43..43 + PHONE.len()].copy_from_slice(PHONE.as_bytes());
    let entry = match t.kind {
        b"vide" => [entry, bx(b"avcC", &[1; 20]), bx(b"colr", &[b"prof", &lies::measured()[..]].concat())].concat(),
        b"soun" => [&[0; 16][..], &[0, 2, 0, 16], &[0; 8]].concat(),
        _ => vec![0; 28],
    };
    let stbl = [
        bx(b"stsd", &full(0, 0, &[u32s(&[1]), bx(t.entry, &entry), vec![0; 4]].concat())),
        bx(b"stts", &full(0, 0, &u32s(&[1, samples.len() as u32, 10]))),
        bx(b"stsz", &full(0, 0, &sizes)),
        bx(b"stsc", &full(0, 0, &[u32s(&[t.chunks.len() as u32]), u32s(&per)].concat())),
        place,
        bx(b"gps0", PLACE.as_bytes()),
    ]
    .concat();
    let hdlr = [&[0; 4][..], t.kind, b"appl", &[0; 8], &[PHONE.len() as u8], PHONE.as_bytes()].concat();
    let alias = bx(b"dref", &full(0, 0, &[u32s(&[1]), bx(b"alis", &full(0, 1, SERIAL.as_bytes()))].concat()));
    let minf = [bx(b"hdlr", &full(0, 0, &hdlr)), bx(b"dinf", &alias), bx(b"stbl", &stbl)].concat();
    let mdia = [bx(b"mdhd", &made(v, &[600, 100, 0])), bx(b"hdlr", &full(0, 0, &hdlr)), bx(b"minf", &minf)].concat();
    let turned = [0, 0, 0, 0, 0, 0x1_0000, 0, 0xFFFF_0000, 0, 0, 0, 0, 0x4000_0000, 640 << 16, 480 << 16];
    let with = t.goes_with.map(|(k, id)| bx(b"tref", &[bx(k, &u32s(&[id])), bx(b"sync", &u32s(&[1]))].concat())).unwrap_or_default();
    [bx(b"tkhd", &made(v, &[&[t.id, 0, 100], &turned[..]].concat())), bx(b"edts", &bx(b"elst", &full(0, 0, &u32s(&[1, 100, 20, 0x1_0000])))), with, bx(b"udta", &bx(b"name", PHONE.as_bytes())), bx(b"meta", PLACE.as_bytes()), bx(b"mdia", &mdia)].concat()
}

/// QuickTime's own notes: a list of names, and their values.
fn notes() -> Vec<u8> {
    let all = [("location.ISO6709", PLACE), ("make", PHONE), ("creationdate", DATE), ("software", SERIAL)];
    let keys = all.iter().map(|(k, _)| bx(b"mdta", format!("com.apple.quicktime.{k}").as_bytes())).collect::<Vec<_>>().concat();
    let list = all.iter().enumerate().map(|(i, (_, v))| bx(&(i as u32 + 1).to_be_bytes(), &bx(b"data", &[&u32s(&[1, 0])[..], v.as_bytes()].concat()))).collect::<Vec<_>>().concat();
    bx(b"meta", &[bx(b"hdlr", &full(0, 0, &[&[0; 4][..], b"mdta", &[0; 13]].concat())), bx(b"keys", &full(0, 0, &[u32s(&[4]), keys].concat())), bx(b"ilst", &list)].concat())
}

/// `first`: its index before the data, as a download is; else after, as
/// phones write it.
///
/// In the data are also a dash camera's blocks of positions, one that its
/// index names and one that nothing does.
fn movie(tracks: Vec<T>, long: bool, first: bool) -> Vec<u8> {
    build(tracks, long, first, true)
}

/// `named`: whether the index names the dash camera's block.
fn build(tracks: Vec<T>, long: bool, first: bool, named: bool) -> Vec<u8> {
    let block = [&[0, 0, 0, 90][..], b"freeGPS ", PLACE.as_bytes(), &lat(false), &[0; 16]].concat();
    let blocks = [&block[..], DATE.as_bytes(), &lat(true)].concat();
    let index = |start: u32| -> Vec<u8> {
        let mut at = start + blocks.len() as u32;
        let mut all = vec![];
        for t in &tracks {
            let places: Vec<u32> = t
                .chunks
                .iter()
                .map(|c| {
                    let here = at;
                    at += c.iter().map(Vec::len).sum::<usize>() as u32;
                    here
                })
                .collect();
            all.extend(bx(b"trak", &track(t, &places, long)));
        }
        let when = if long { full(1, 0, &u32s(&[0, MADE, 0, MADE, 600, 0, 100])) } else { full(0, 0, &u32s(&[MADE, MADE, 600, 100])) };
        let said = [bx(b"\xA9xyz", PLACE.as_bytes()), bx(b"loci", PLACE.as_bytes()), bx(b"\xA9mod", PHONE.as_bytes()), bx(b"\xA9day", DATE.as_bytes()), vec![0; 4]].concat();
        bx(b"moov", &[bx(b"mvhd", &[when, vec![0; 80]].concat()), all, bx(b"udta", &said), notes(), if named { bx(b"gps ", &u32s(&[0, 1, start, block.len() as u32])) } else { vec![] }, bx(b"uuid", &[&[0xBE; 16][..], &xmp()].concat()), bx(b"free", SERIAL.as_bytes())].concat())
    };
    let data: Vec<u8> = blocks.iter().copied().chain(tracks.iter().flat_map(|t| t.chunks.iter().flatten().flatten().copied())).chain(xmp()).collect();
    let ftyp = bx(b"ftyp", b"qt  \0\0\0\0qt  ");
    let gps = bx(b"free", format!("GPS {PLACE}").as_bytes());
    let start = (ftyp.len() + gps.len() + 8) as u32;
    let two = match first {
        true => [index(start + index(0).len() as u32), bx(b"mdat", &data)].concat(),
        false => [bx(b"mdat", &data), index(start)].concat(),
    };
    [ftyp, gps, two, bx(b"meta", xmp().as_slice()), bx(b"moof", &bx(b"mfhd", &[0; 8])), bx(b"SEFT", SERIAL.as_bytes()), PLACE.as_bytes().to_vec()].concat()
}

/// A frame's bytes: long enough to find again.
fn frame(n: u8, len: usize) -> Vec<u8> {
    vec![n; len]
}

fn position() -> Vec<u8> {
    [PLACE.as_bytes(), &lat(true), SERIAL.as_bytes()].concat()
}

fn tracks() -> Vec<T> {
    let t = |id, kind, entry, chunks, even, goes_with| T { id, kind, entry, chunks, even, goes_with };
    vec![
        t(1, b"vide", b"hvc1", vec![vec![frame(0xC1, 90), frame(0xC2, 70)], vec![frame(0xC3, 80)]], false, Some((b"tmcd", 5))),
        t(2, b"meta", b"camm", vec![vec![position(), DATE.as_bytes().to_vec()], vec![position()]], false, Some((b"cdsc", 1))),
        t(3, b"soun", b"mp4a", vec![vec![frame(0xD1, 40); 3]], true, None),
        t(4, b"meta", b"mebx", vec![vec![position(); 4], vec![position(); 2]], true, Some((b"cdsc", 1))),
        t(5, b"tmcd", b"tmcd", vec![vec![DATE.as_bytes().to_vec()]], false, None),
        t(6, b"sbtl", b"tx3g", vec![vec![b"Hello there".to_vec()]], false, None),
        t(8, b"soun", b"sowt", vec![vec![frame(0xD2, 80)], vec![frame(0xD3, 120)]], true, None),
        t(7, b"text", b"text", vec![vec![format!("F/2.8 GPS ({PLACE})").into_bytes()]], false, None),
    ]
}

/// Ones that are changed where they are: the index after the data, before
/// it, and in stretches.
pub(super) fn kinds() -> Vec<(&'static str, Vec<u8>)> {
    let phone = || tracks().into_iter().filter(|t| t.kind != b"text").collect();
    vec![("index last", build(phone(), false, false, false)), ("index first", build(phone(), true, true, false)), ("stretches", fragments())]
}

/// One with a picture track of about `len` bytes.
pub(super) fn long(len: usize) -> Vec<u8> {
    let mut all = tracks();
    all[0].chunks = (0..200).map(|_| vec![frame(0xC1, len / 200)]).collect();
    all.retain(|t| t.kind != b"text");
    build(all, false, false, false)
}

/// Sound alone, with this in its index.
pub(super) fn sound(notes: &[u8]) -> Vec<u8> {
    let t = T { id: 1, kind: b"soun", entry: b"mp4a", chunks: vec![vec![frame(0xD1, 40); 3]], even: true, goes_with: None };
    let ftyp = bx(b"ftyp", b"M4A \0\0\0\0M4A ");
    let index = |at: u32| bx(b"moov", &[&bx(b"mvhd", &[full(0, 0, &u32s(&[MADE, MADE, 600, 100])), vec![0; 80]].concat())[..], &bx(b"trak", &track(&t, &[at], false)), notes].concat());
    let start = (ftyp.len() + index(0).len() + 8) as u32;
    [ftyp, index(start), bx(b"mdat", &t.chunks.concat().concat())].concat()
}

pub(super) fn phone_video() -> Vec<u8> {
    movie(tracks(), false, false)
}

#[test]
fn a_phones_video() {
    for (long, first) in [(false, false), (true, false), (false, true)] {
        let b = movie(tracks(), long, first);
        assert!(has(&b, &MADE.to_be_bytes()));
        let out = cleaned(&b, "video");
        assert!(!has(&out, &MADE.to_be_bytes()), "when it was made");
        assert!(!has(&out, b"quicktime") && !has(&out, b"\xA9xyz") && !has(&out, b"SEFT"));
        // What's shown and heard is where it was, and as it was.
        for (n, len) in [(0xC1u8, 90), (0xC2, 70), (0xC3, 80), (0xD1, 120), (0xD2, 80), (0xD3, 120)] {
            let at = |b: &[u8]| b.windows(len).position(|w| w.iter().all(|x| *x == n)).unwrap_or_else(|| panic!("{n:x}"));
            assert_eq!(at(&b), at(&out));
        }
        assert!(has(&out, b"Hello there"), "its subtitles stay");
        // Two tracks of positions, a clock's and a drone's gone; four left.
        let count = |b: &[u8], w: &[u8]| b.windows(4).filter(|x| x == &w).count();
        assert_eq!((count(&b, b"trak"), count(&out, b"trak")), (8, 4));
        assert_eq!(count(&out, b"tmcd"), 0, "the picture names no track that's gone");
        assert_eq!(count(&out, b"sync"), 1, "but still one that's there");
        assert_eq!(count(&out, b"elst"), 4, "it starts and ends where it did");
        let turned = u32s(&[0, 0x1_0000, 0, 0xFFFF_0000]);
        assert_eq!(out.windows(16).filter(|w| *w == turned).count(), 4, "it turns as it did");
        assert_eq!(b.len() - out.len(), bx(b"SEFT", SERIAL.as_bytes()).len() + PLACE.len(), "only its tail is cut off");
    }
}

/// A recording in stretches, as browsers and screen recorders make: one
/// stretch each of picture and of positions.
pub(super) fn fragments() -> Vec<u8> {
    let head = |id: u32, kind: &'static [u8; 4]| bx(b"trak", &track(&T { id, kind, entry: b"hvc1", chunks: vec![vec![vec![1]]], even: true, goes_with: None }, &[], false));
    let trex = |id: u32, size: u32| bx(b"trex", &full(0, 0, &u32s(&[id, 1, 10, size, 0])));
    let pos = position();
    let moov = bx(b"moov", &[bx(b"mvhd", &full(0, 0, &[u32s(&[MADE, MADE, 600, 100]), vec![0; 80]].concat())), head(1, b"vide"), head(2, b"meta"), bx(b"mvex", &[trex(1, 0), trex(2, pos.len() as u32)].concat())].concat());
    let part = |sized: bool| {
        let film = frame(0xC1, 64);
        // And after them, one that no track has.
        let data = [film.clone(), pos.clone(), pos.clone(), pos.clone()].concat();
        let moof = |at: u32| {
            let run = |from: u32, sizes: &[u32], sized: bool| match sized {
                true => bx(b"trun", &full(0, 0x201, &[u32s(&[sizes.len() as u32, from]), u32s(sizes)].concat())),
                false => bx(b"trun", &full(0, 0x001, &u32s(&[sizes.len() as u32, from]))),
            };
            let traf = |id: u32, run: Vec<u8>| bx(b"traf", &[bx(b"tfhd", &full(0, 0x2_0000, &u32s(&[id]))), run, bx(b"uuid", PLACE.as_bytes())].concat());
            bx(b"moof", &[bx(b"mfhd", &full(0, 0, &u32s(&[1]))), traf(1, run(at, &[64], true)), traf(2, run(at + 64, &[pos.len() as u32; 2], sized)), bx(b"free", DATE.as_bytes())].concat())
        };
        let at = moof(0).len() as u32 + 8;
        [moof(at), bx(b"mdat", &data)].concat()
    };
    [bx(b"ftyp", b"iso5\0\0\0\0iso5"), moov, part(true), bx(b"prft", DATE.as_bytes()), part(false)].concat()
}

#[test]
fn recorded_in_stretches() {
    let b = fragments();
    let out = cleaned(&b, "fragments");
    assert_eq!(b.len(), out.len());
    assert_eq!(out.windows(64).filter(|w| *w == [0xC1; 64]).count(), 2, "both stretches of the picture");
}

/// One whose index can't be followed isn't sent, nor one cut off before
/// its index was written; one whose data was cut short is.
#[test]
fn damaged_ones() {
    let b = phone_video();
    let at = |w: &[u8; 4]| b.windows(4).position(|x| x == w).unwrap();
    let refused = |b: Vec<u8>, why: &str| assert!(matches!(clean(b), Err(Trouble::Damaged)), "{why}");
    let mut x = b.clone();
    x[at(b"trak") - 4] = 1;
    refused(x, "a track longer than the file");
    refused(b[..at(b"moov") + 90].to_vec(), "its index is cut short");
    refused(b[..at(b"moov") - 4].to_vec(), "no index at all");
    let mut x = b.clone();
    let stsz = b.windows(4).enumerate().filter(|(_, w)| *w == b"stsz").nth(1).unwrap().0;
    // The second track's: `camm`.
    x[stsz + 12] = 0x7F;
    refused(x, "a list of positions longer than itself");
    refused(bx(b"moov", &bx(b"cmov", &[1; 50])), "a packed index");
    // The index first, and the data cut short, as an unfinished download is.
    let b = movie(tracks(), false, true);
    let film = b.windows(4).position(|x| x == b"mdat").unwrap() + 4;
    for n in [0, 60, 250, 300, 420] {
        assert_no_trace(&clean(b[..film + n].to_vec()).unwrap(), "cut data");
    }
}

/// A box's length in eight bytes, or none said: to the end.
#[test]
fn other_ways_to_say_a_length() {
    let head = [bx(b"ftyp", b"isom\0\0\0\0isom"), bx(b"moov", &bx(b"mvhd", &full(0, 0, &[u32s(&[MADE, MADE, 600, 100]), vec![0; 80]].concat())))].concat();
    let film = frame(0xC1, 50);
    let long = [&[0, 0, 0, 1][..], b"mdat", &66u64.to_be_bytes(), &film].concat();
    let open = [&[0; 4][..], b"mdat", &film].concat();
    for (tail, stays) in [(long.clone(), long.len()), (open.clone(), open.len()), ([&long[..], PLACE.as_bytes()].concat(), long.len())] {
        let b = [&head[..], &tail].concat();
        let out = cleaned(&b, "lengths");
        // No track says it's its own: it's blanked, and as long as it was.
        let start = head.len() + tail.windows(4).position(|w| *w == film[..4]).unwrap();
        assert_eq!(out[head.len()..start], b[head.len()..start]);
        assert!(out[start..].iter().all(|b| *b == 0) && out.len() == head.len() + stays);
        assert!(!has(&out, &MADE.to_be_bytes()));
    }
}

/// Where a track's data is counted from when nothing says: in its first
/// fragment from the `moof`, else from where the one before ended.
#[test]
fn stretches_that_say_little() {
    let head = |id: u32, kind: &'static [u8; 4]| bx(b"trak", &track(&T { id, kind, entry: b"hvc1", chunks: vec![vec![vec![1]]], even: true, goes_with: None }, &[], false));
    let moov = bx(b"moov", &[bx(b"mvhd", &full(0, 0, &[0; 96])), head(1, b"vide"), head(2, b"meta"), head(3, b"soun")].concat());
    let traf = |id: u32, each: u32, more: &[u32]| {
        let run = [&[1][..], more].concat();
        bx(b"traf", &[bx(b"tfhd", &full(0, 0x10, &u32s(&[id, each]))), bx(b"trun", &full(0, u32::from(!more.is_empty()), &u32s(&run)))].concat())
    };
    let pos = position();
    let made = |order: [(u32, Vec<u8>); 3]| {
        let moof = |at: u32| {
            let each = order.iter().enumerate().map(|(i, (id, b))| traf(*id, b.len() as u32, &[at][..usize::from(i == 0)]));
            bx(b"moof", &[vec![bx(b"mfhd", &full(0, 0, &u32s(&[1])))], each.collect()].concat().concat())
        };
        let at = moof(0).len() as u32 + 8;
        [bx(b"ftyp", b"iso5\0\0\0\0iso5"), moov.clone(), moof(at), bx(b"mdat", &order.iter().flat_map(|o| o.1.clone()).collect::<Vec<u8>>())].concat()
    };
    let (film, sound) = ((1, frame(0xC1, 64)), (3, frame(0xD1, 50)));
    let out = cleaned(&made([film.clone(), sound.clone(), (2, pos.clone())]), "little said");
    assert!(has(&out, &[&[0xC1; 64][..], &[0xD1; 50], &vec![0; pos.len()]].concat()));
    // The sound is where the positions ended: without those, nowhere.
    assert!(matches!(clean(made([film, (2, pos), sound])), Err(Trouble::Damaged)));
}

/// Encrypted sound and pictures keep more in the data than their samples:
/// what a dash camera's index names still goes.
#[test]
fn what_cannot_be_told_stays() {
    let mut b = phone_video();
    let at = b.windows(4).position(|w| w == b"stts").unwrap();
    // The first track's timing under another name: it isn't looked into.
    b[at..at + 4].copy_from_slice(b"saio");
    let out = clean(b).unwrap();
    assert!(!has(&out, b"freeGPS") && has(&out, DATE.as_bytes()), "only what's known to be a position");
}
