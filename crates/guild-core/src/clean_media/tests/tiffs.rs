//! TIFF and DNG, both ways round, and with places of eight bytes.

use super::*;
use std::collections::BTreeMap;

/// A file being written, its numbers its own way.
struct T {
    b: Vec<u8>,
    big: bool,
    wide: bool,
}

/// An entry's type and value: words, numbers of 2 or 4 bytes, or bytes.
enum V {
    Text(&'static str),
    Short(Vec<u16>),
    Long(Vec<u32>),
    Bytes(Vec<u8>),
}

impl T {
    fn new(big: bool, wide: bool) -> T {
        let mut t = T { b: if big { b"MM".to_vec() } else { b"II".to_vec() }, big, wide };
        let mark = t.n(if wide { 43 } else { 42 }, 2);
        t.b.extend(mark);
        if wide {
            let rest = [t.n(8, 2), t.n(0, 2)].concat();
            t.b.extend(rest);
        }
        // Where the first directory is: said at the end.
        t.b.extend(vec![0; if wide { 8 } else { 4 }]);
        t
    }

    fn n(&self, v: u64, long: usize) -> Vec<u8> {
        if self.big { v.to_be_bytes()[8 - long..].to_vec() } else { v.to_le_bytes()[..long].to_vec() }
    }

    fn place(&self) -> usize {
        if self.wide { 8 } else { 4 }
    }

    /// `b` at the end, and where that is.
    fn blob(&mut self, b: &[u8]) -> u32 {
        if self.b.len() % 2 == 1 {
            self.b.push(0);
        }
        self.b.extend(b);
        (self.b.len() - b.len()) as u32
    }

    /// A directory at the end, before the one at `next`.
    fn directory(&mut self, entries: Vec<(u16, V)>, next: u32) -> u32 {
        let mut list = self.n(entries.len() as u64, if self.wide { 8 } else { 2 });
        for (tag, v) in entries {
            let (kind, count, value) = match v {
                V::Text(s) => (2, s.len() + 1, [s.as_bytes(), b"\0"].concat()),
                V::Short(v) => (3, v.len(), v.iter().flat_map(|n| self.n((*n).into(), 2)).collect()),
                V::Long(v) => (4, v.len(), v.iter().flat_map(|n| self.n((*n).into(), 4)).collect()),
                V::Bytes(v) => (7, v.len(), v),
            };
            let value = match value.len() <= self.place() {
                true => [value.clone(), vec![0; self.place() - value.len()]].concat(),
                false => {
                    let at = self.blob(&value);
                    self.n(at.into(), self.place())
                }
            };
            list.extend([self.n(tag.into(), 2), self.n(kind, 2), self.n(count as u64, self.place()), value].concat());
        }
        list.extend(self.n(next.into(), self.place()));
        self.blob(&list)
    }

    fn done(mut self, first: u32) -> Vec<u8> {
        let (at, first) = (if self.wide { 8 } else { 4 }, self.n(first.into(), self.place()));
        self.b[at..at + first.len()].copy_from_slice(&first);
        self.b
    }

    /// What says who, where, when and with what in a first directory.
    fn told(&mut self, note: &[u8]) -> Vec<(u16, V)> {
        let place = lat(self.big);
        let place = self.blob(&place);
        let gps = self.directory(vec![(1, V::Text("N")), (2, V::Long(vec![place])), (29, V::Text(DATE))], 0);
        let exif = self.directory(vec![(36867, V::Text(DATE)), (37500, V::Bytes(note.to_vec())), (42033, V::Text(SERIAL))], 0);
        vec![
            (270, V::Text(PLACE)),
            (271, V::Text(PHONE)),
            (272, V::Text(PHONE)),
            (305, V::Text(PHONE)),
            (306, V::Text(DATE)),
            (315, V::Text(SERIAL)),
            (700, V::Bytes(xmp())),
            (33723, V::Bytes(PLACE.as_bytes().to_vec())),
            (34377, V::Bytes(PLACE.as_bytes().to_vec())),
            (34665, V::Long(vec![exif])),
            (34737, V::Text(PLACE)),
            (34853, V::Long(vec![gps])),
            (40094, V::Text(PLACE)),
            (65000, V::Text(SERIAL)),
        ]
    }
}

/// Everything in order, as a directory has it.
fn sorted(mut all: Vec<(u16, V)>) -> Vec<(u16, V)> {
    all.sort_by_key(|e| e.0);
    all
}

/// Two pages, each in two strips, turned; and a stray note that nothing
/// points at.
pub(super) fn tiff(big: bool, wide: bool) -> Vec<u8> {
    let mut t = T::new(big, wide);
    let page = |t: &mut T, seed: u8, next: u32, first: bool| {
        let rows: Vec<u32> = (0..2).map(|i| t.blob(&vec![seed + i; 20 * 5 * 3])).collect();
        let mut all = if first { t.told(PLACE.as_bytes()) } else { vec![(306, V::Text(DATE))] };
        all.extend([
            (256, V::Long(vec![20])),
            (257, V::Long(vec![10])),
            (258, V::Short(vec![8, 8, 8])),
            (259, V::Short(vec![1])),
            (262, V::Short(vec![2])),
            (273, V::Long(rows)),
            (274, V::Short(vec![6])),
            (277, V::Short(vec![3])),
            (278, V::Short(vec![5])),
            (279, V::Short(vec![300, 300])),
            (34675, V::Bytes(others::everybodys())),
        ]);
        t.directory(sorted(all), next)
    };
    let second = page(&mut t, 30, 0, false);
    t.blob(format!("{PLACE} {SERIAL}").as_bytes());
    let first = page(&mut t, 10, second, true);
    t.done(first)
}

/// A picture with this colour profile.
pub(super) fn shot(profile: &[u8]) -> Vec<u8> {
    let mut t = T::new(false, false);
    let at = t.blob(&[7; 300]);
    let first = t.directory(
        vec![
            (256, V::Long(vec![10])),
            (257, V::Long(vec![10])),
            (258, V::Short(vec![8, 8, 8])),
            (262, V::Short(vec![2])),
            (273, V::Long(vec![at])),
            (277, V::Short(vec![3])),
            (279, V::Long(vec![300])),
            (34675, V::Bytes(profile.to_vec())),
        ],
        0,
    );
    t.done(first)
}

/// Where [`one_strip`] has its picture.
pub(super) const STRIP: usize = 8 + 2 + 10 * 12 + 4;

/// 50 by 20 in one strip that says it's `long`, with a note that a tag
/// names right after `real` of it, and one that nothing does.
pub(super) fn one_strip(packed: u16, long: u32, real: usize) -> Vec<u8> {
    let entry = |tag: u16, kind: u16, many: u32, v: u32| [&tag.to_le_bytes()[..], &kind.to_le_bytes(), &many.to_le_bytes(), &v.to_le_bytes()].concat();
    let at = STRIP as u32;
    let list = [
        entry(256, 3, 1, 50),
        entry(257, 3, 1, 20),
        entry(258, 3, 1, 8),
        entry(259, 3, 1, packed.into()),
        entry(262, 3, 1, 2),
        entry(270, 2, PLACE.len() as u32, at + real as u32),
        entry(273, 4, 1, at),
        entry(277, 3, 1, 3),
        entry(278, 3, 1, 20),
        entry(279, 4, 1, long),
    ];
    let mut b = [&b"II*\0\x08\0\0\0\x0A\0"[..], &list.concat(), &[0; 4]].concat();
    assert_eq!(b.len(), STRIP);
    b.extend((0..real).map(|i| (i * 37 % 251) as u8));
    b.extend(PLACE.as_bytes());
    b.extend(SERIAL.as_bytes());
    b.resize(b.len() + 400, 0);
    b
}

/// A phone's raw photo: a small JPEG with notes of its own, and the
/// sensor's picture in tiles, in a directory below.
pub(super) fn dng(big: bool) -> Vec<u8> {
    let mut t = T::new(big, false);
    let small = formats::jpeg(1, big);
    let small = (t.blob(&small), small.len() as u32);
    let tiles: Vec<u32> = (0..4).map(|i| t.blob(&[100 + i; 64])).collect();
    let raw = t.directory(
        vec![
            (254, V::Long(vec![0])),
            (256, V::Long(vec![16])),
            (257, V::Long(vec![16])),
            (258, V::Short(vec![8])),
            (259, V::Short(vec![1])),
            (262, V::Short(vec![32803])),
            (322, V::Long(vec![8])),
            (323, V::Long(vec![8])),
            (324, V::Long(tiles)),
            (325, V::Long(vec![64; 4])),
            (33422, V::Bytes(vec![0, 1, 1, 2])),
            (51022, V::Bytes(vec![5; 30])),
        ],
        0,
    );
    // An iPhone's, whose note says a serial number as well.
    let note = [&b"Apple iOS\0\0\x01MM\0\x01\0\x2B\0\x02\0\0\0\x0B\0\0\0\x20\0\0\0\0"[..], SERIAL.as_bytes()].concat();
    let mut all = t.told(if big { &note } else { PLACE.as_bytes() });
    all.extend([
        (254, V::Long(vec![1])),
        (256, V::Long(vec![97])),
        (257, V::Long(vec![61])),
        (259, V::Short(vec![7])),
        (262, V::Short(vec![6])),
        (273, V::Long(vec![small.0])),
        (274, V::Short(vec![6])),
        (279, V::Long(vec![small.1])),
        (330, V::Long(vec![raw])),
        (50706, V::Bytes(vec![1, 4, 0, 0])),
        (50708, V::Text(PHONE)),
        (50721, V::Bytes(vec![7; 72])),
        (50735, V::Text(SERIAL)),
        (50740, V::Bytes(PLACE.as_bytes().to_vec())),
        (50827, V::Text("PXL_2026:03:14 15:09:26.dng")),
    ]);
    let first = t.directory(sorted(all), 0);
    t.done(first)
}

/// Every directory's tags with their values, by where they're pointed at
/// from: as a reader that isn't ours would go.
fn read(b: &[u8]) -> Vec<BTreeMap<u16, Vec<u8>>> {
    let big = b[0] == b'M';
    let n = |at: usize, long: usize| {
        let s = &b[at..at + long];
        s.iter().enumerate().fold(0u64, |t, (i, v)| t | u64::from(*v) << (8 * if big { long - 1 - i } else { i })) as usize
    };
    let wide = n(2, 2) == 43;
    let (place, count) = if wide { (8, 8) } else { (4, 2) };
    let mut todo = vec![n(place, place)];
    let mut out = vec![];
    while let Some(at) = todo.pop() {
        if at == 0 {
            continue;
        }
        let many = n(at, count);
        let mut d = BTreeMap::new();
        for e in (0..many).map(|i| at + count + i * (4 + 2 * place)) {
            let (tag, kind, long) = (n(e, 2) as u16, n(e + 2, 2), n(e + 4, place));
            let long = long * [0, 1, 1, 2, 4, 8, 1, 1][kind];
            let v = if long <= place { e + 4 + place } else { n(e + 4 + place, place) };
            assert!(d.insert(tag, b[v..v + long].to_vec()).is_none());
            if tag == 330 {
                todo.push(n(v, 4));
            }
        }
        todo.push(n(at + count + many * (4 + 2 * place), place));
        out.push(d);
    }
    out
}

/// What a directory's picture is made of.
fn strips(b: &[u8], d: &BTreeMap<u16, Vec<u8>>) -> Vec<Vec<u8>> {
    let big = b[0] == b'M';
    let n = |v: &[u8]| v.iter().enumerate().fold(0usize, |t, (i, x)| t | usize::from(*x) << (8 * if big { v.len() - 1 - i } else { i }));
    let (at, long) = if d.contains_key(&273) { (&d[&273], &d[&279]) } else { (&d[&324], &d[&325]) };
    let count = at.len() / 4;
    at.chunks(4).zip(long.chunks(long.len() / count)).map(|(a, l)| b[n(a)..n(a) + n(l)].to_vec()).collect()
}

#[test]
fn scans_and_pages() {
    for (big, wide) in [(true, false), (false, false), (true, true), (false, true)] {
        let what = format!("big {big}, wide {wide}");
        let b = tiff(big, wide);
        assert!(has(&b, &lat(big)) && has(&b, PLACE.as_bytes()));
        let out = cleaned(&b, &what);
        assert_eq!(out.len(), b.len(), "{what}: nothing moves");
        let (was, is) = (read(&b), read(&out));
        assert_eq!(is.len(), 2, "{what}: both pages");
        for (was, is) in was.iter().zip(&is) {
            let tags: Vec<u16> = is.keys().copied().collect();
            assert_eq!(tags, [256, 257, 258, 259, 262, 273, 274, 277, 278, 279, 34675], "{what}");
            assert!(is.iter().all(|(t, v)| was[t] == *v), "{what}: each as it was");
            assert_eq!(strips(&b, was), strips(&out, is), "{what}: the picture");
        }
    }
}

#[test]
fn a_phones_raw_photo() {
    for big in [true, false] {
        let b = dng(big);
        let out = cleaned(&b, &format!("big {big}"));
        let (was, is) = (read(&b), read(&out));
        // Of EXIF, only that an iPhone wrote a note.
        let exif = if big { &[34665][..] } else { &[] };
        assert_eq!(is.iter().map(|d| d.keys().copied().collect::<Vec<_>>()).collect::<Vec<_>>(), [
            [&[254, 256, 257, 259, 262, 273, 274, 279, 330], exif, &[50706, 50708, 50721]].concat(),
            vec![254, 256, 257, 258, 259, 262, 322, 323, 324, 325, 33422, 51022],
        ]);
        assert_eq!(has(&out, b"Apple iOS\0\0\x01MM\0\0\0\0\0\0"), big, "empty");
        assert_eq!(is[0][&50708], b"Digital Negative\0", "DNG wants a camera");
        assert_eq!(strips(&b, &was[1]), strips(&out, &is[1]), "the sensor's picture");
        // The small one is a JPEG, where its notes are blanked.
        let (was, is) = (&strips(&b, &was[0])[0], &strips(&out, &is[0])[0]);
        assert_same_picture(was, is, "the small one");
    }
}

/// Raws of makers' own, which need the notes with the serial number.
#[test]
fn makers_raws_are_not_sent() {
    let raw = |b: Vec<u8>, what: &str| assert!(matches!(clean(b), Err(Trouble::Raw)), "{what}");
    // A sensor's picture in a file that isn't a DNG.
    let one = |tags: Vec<(u16, V)>| {
        let mut t = T::new(true, false);
        let at = t.blob(&[1; 40]);
        let mut all = vec![(256, V::Long(vec![5])), (257, V::Long(vec![8])), (273, V::Long(vec![at])), (279, V::Long(vec![40]))];
        all.extend(tags);
        let first = t.directory(sorted(all), 0);
        t.done(first)
    };
    raw(one(vec![(262, V::Short(vec![32803]))]), "a sensor's colours");
    raw(one(vec![(259, V::Short(vec![34713]))]), "Nikon's own way to pack it");
    raw(one(vec![(33422, V::Bytes(vec![0, 1, 1, 2]))]), "a sensor's colour filter");
    assert!(clean(one(vec![(262, V::Short(vec![1]))])).is_ok(), "a scan in grey");
    let mut t = T::new(false, false);
    let first = t.directory(vec![(259, V::Short(vec![1])), (64772, V::Long(vec![8]))], 0);
    raw(t.done(first), "a picture whose place only the maker knows");
    for head in [&b"II*\0\x10\0\0\0CR\x02\0"[..], b"II*\0pw\xAA\0IIII", b"IIU\0\x18\0\0\0", b"IIRO\x08\0\0\0", b"MMOR\0\0\0\x08", b"FUJIFILMCCD-RAW 0201", b"FOVb\x02\0\x02\0", b"\0MRM\0\x01\x1D\xF8", b"II\x1A\0\0\0HEAPCCDR\x02\0"] {
        raw([head, &[0; 40]].concat(), &format!("{head:?}"));
    }
}

#[test]
fn damaged_ones() {
    // In a ring: each directory once.
    let mut t = T::new(true, false);
    let first = t.directory(vec![(256, V::Long(vec![5])), (306, V::Text(DATE))], 0);
    let at = first as usize + 2 + 24;
    t.b[at..at + 4].copy_from_slice(&first.to_be_bytes());
    cleaned(&t.done(first), "a ring");
    // Its picture on top of the directory, a value past the end, strips
    // that say no length.
    for (tags, what) in [
        (vec![(273, V::Long(vec![0])), (279, V::Long(vec![9000]))], "over everything"),
        (vec![(273, V::Long(vec![8]))], "no length"),
        (vec![(273, V::Long(vec![8, 9])), (279, V::Long(vec![2]))], "one length for two"),
        (vec![(519, V::Long(vec![8]))], "JPEG the oldest way"),
    ] {
        let mut t = T::new(false, false);
        t.blob(&[1; 40]);
        let first = t.directory(tags, 0);
        assert!(matches!(clean(t.done(first)), Err(Trouble::Damaged)), "{what}");
    }
    let mut b = tiff(true, false);
    b.truncate(b.len() - 6);
    assert!(matches!(clean(b), Err(Trouble::Damaged)), "its first directory cut short");
}
