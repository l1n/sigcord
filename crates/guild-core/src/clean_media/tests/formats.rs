//! Pictures: JPEG, PNG and APNG, WebP, GIF, HEIC.

use super::super::png::chunk;
use super::*;

fn segment(mark: u8, data: &[u8]) -> Vec<u8> {
    [&[0xFF, mark][..], &(data.len() as u16 + 2).to_be_bytes(), data].concat()
}

/// A colour profile, as far as anyone here looks into one.
fn icc() -> Vec<u8> {
    others::everybodys()
}

/// A phone's photo, with everything one can have round it.
pub(super) fn jpeg(turn: u16, big: bool) -> Vec<u8> {
    let plain = jpeg_of(&picture(97, 61));
    assert!(plain.starts_with(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 16]));
    let (jfif, rest) = plain[2..].split_at(18);
    let small = [&jfif[4..16], &[2, 1], &[9; 6]].concat();
    [
        &[0xFF, 0xD8][..],
        &segment(0xE0, &small),
        &segment(0xE0, &[&b"JFXX\0\x10"[..], SERIAL.as_bytes()].concat()),
        &segment(0xE1, &[&b"Exif\0\0"[..], &exif(turn, big)].concat()),
        &segment(0xE1, &[&b"http://ns.adobe.com/xap/1.0/\0"[..], &xmp()].concat()),
        &segment(0xE1, &[&b"http://ns.adobe.com/xmp/extension/\0"[..], &xmp()].concat()),
        &segment(0xE2, &[&b"ICC_PROFILE\0\x01\x01"[..], &icc()].concat()),
        &segment(0xE2, &[&b"MPF\0"[..], PLACE.as_bytes()].concat()),
        &segment(0xE4, SERIAL.as_bytes()),
        &segment(0xED, &[&b"Photoshop 3.0\0"[..], PLACE.as_bytes()].concat()),
        &segment(0xFE, DATE.as_bytes()),
        rest,
        // A motion photo's video, and another whole picture.
        &movies::phone_video(),
        &segment(0xE1, &[&b"Exif\0\0"[..], &exif(1, true)].concat()),
        &plain,
    ]
    .concat()
}

#[test]
fn a_phones_photo() {
    for turn in 1..=8 {
        for big in [true, false] {
            let b = jpeg(turn, big);
            assert!(has(&b, &lat(big)) && has(&b, PLACE.as_bytes()));
            let out = cleaned(&b, &format!("turn {turn}"));
            assert_same_picture(&b, &out, &format!("turn {turn}, big {big}"));
            assert_eq!(drawn(&out).2.to_exif(), turn as u8, "the way up it was");
            assert_eq!(out.windows(4).filter(|w| w == b"Exif").count(), usize::from(turn > 1), "EXIF only where it's needed");
            assert!(out.ends_with(&[0xFF, 0xD9]), "nothing after the picture");
            assert!(!has(&out, &[9; 6]), "nor JFIF's own small copy");
        }
    }
}

#[test]
fn a_plain_photo_goes_as_it_is() {
    let b = jpeg_of(&picture(40, 30));
    assert!(is_clean(&b).unwrap());
    assert_eq!(clean(b.clone()).unwrap(), b);
}

/// Adobe RGB said only in EXIF, as cameras do: the colours would change.
#[test]
fn adobe_rgb_stays_said() {
    let d = exif::Drawn { turn: Some(6), adobe: true };
    assert_eq!(exif::drawn(&d.tiff()), d);
    let e = exif::Drawn { turn: None, adobe: true };
    assert_eq!(exif::drawn(&e.tiff()), e);
    let plain = jpeg_of(&picture(20, 20));
    let b = [&plain[..2], &segment(0xE1, &[&b"Exif\0\0"[..], &d.tiff()].concat()), &plain[2..]].concat();
    assert_eq!(cleaned(&b, "adobe"), b, "ours is as it should be");
}

/// Progressive ones have several scans, with tables between them, and what
/// some programs leave there.
#[test]
fn scans_and_what_is_between_them() {
    let plain = jpeg_of(&picture(64, 64));
    let sos = plain.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    let end = plain.len() - 2;
    let b = [&plain[..end], &segment(0xE1, PLACE.as_bytes()), &segment(0xC4, &[0; 17]), &plain[sos..end], b"\xFF\xFF\xFF\xD9", PLACE.as_bytes()].concat();
    let out = cleaned(&b, "two scans");
    assert_eq!(out.windows(2).filter(|w| w == &[0xFF, 0xDA]).count(), 2);
    assert!(out.ends_with(&[0xFF, 0xD9]));
    // Garbage between segments is stepped over, as decoders do.
    let b = [&plain[..20], PLACE.as_bytes(), &plain[20..]].concat();
    assert_eq!(cleaned(&b, "garbage"), plain);
}

/// Every table before the picture that isn't on the list goes.
#[test]
fn only_what_is_listed_stays() {
    let plain = jpeg_of(&picture(20, 20));
    for mark in (0xE0..=0xEF).chain([0xFE, 0xF0, 0xF7]) {
        let b = [&plain[..20], &segment(mark, PLACE.as_bytes()), &plain[20..]].concat();
        assert_eq!(cleaned(&b, "unknown"), plain, "{mark:x}");
    }
}

fn with_chunks(png: &[u8], after_header: &[Vec<u8>]) -> Vec<u8> {
    [&png[..33], &after_header.concat(), &png[33..]].concat()
}

fn told_chunks(turn: u16) -> Vec<Vec<u8>> {
    let text = [b"Comment\0", PLACE.as_bytes()].concat();
    vec![
        chunk(b"eXIf", &exif(turn, true)),
        chunk(b"tEXt", &text),
        chunk(b"zTXt", &text),
        chunk(b"iTXt", &[&b"XML:com.adobe.xmp\0\0\0\0\0"[..], &xmp()].concat()),
        chunk(b"tIME", &[7, 234, 3, 14, 15, 9, 26]),
        chunk(b"iDOT", SERIAL.as_bytes()),
        chunk(b"prVt", SERIAL.as_bytes()),
        chunk(b"pHYs", &[0, 0, 0, 144, 0, 0, 0, 144, 1]),
        chunk(b"gAMA", &45455u32.to_be_bytes()),
    ]
}

pub(super) fn png(turn: u16) -> Vec<u8> {
    let img = RgbaImage::from_fn(50, 40, |x, y| Rgba([(x * 5) as u8, (y * 6) as u8, 9, (x * y) as u8]));
    let b = encoded(&DynamicImage::ImageRgba8(img), ImageFormat::Png);
    [&with_chunks(&b, &told_chunks(turn))[..], PLACE.as_bytes()].concat()
}

pub(super) fn apng() -> Vec<u8> {
    let frame = |n: u8| -> Vec<u8> { (0..32 * 32).flat_map(|i| [n, i as u8, 0, 255]).collect() };
    let all = [frame(0), frame(80), frame(160)];
    let frames: Vec<(&[u8], u16)> = all.iter().map(|f| (&f[..], 100)).collect();
    with_chunks(&crate::png::encode_apng_timed(32, 32, &frames), &told_chunks(1))
}

#[test]
fn screenshots_and_animated_ones() {
    for turn in [1, 3, 6] {
        let b = png(turn);
        let out = cleaned(&b, "png");
        assert_same_picture(&b, &out, "png");
        assert_eq!(has(&out, b"eXIf"), turn != 1);
        assert_eq!(exif::drawn(&out[out.windows(4).position(|w| w == b"eXIf").map_or(0, |i| i + 4)..]).turn, (turn != 1).then_some(turn as u8));
        assert!(has(&out, b"pHYs") && has(&out, b"gAMA"), "its size and colours stay");
        for gone in [&b"tEXt"[..], b"zTXt", b"iTXt", b"tIME", b"iDOT", b"prVt"] {
            assert!(!has(&out, gone));
        }
    }
    let b = apng();
    let out = cleaned(&b, "apng");
    use image::AnimationDecoder;
    let frames = |b: &[u8]| -> Vec<(RgbaImage, image::Delay)> {
        let d = image::codecs::png::PngDecoder::new(Cursor::new(b.to_vec())).unwrap().apng().unwrap();
        d.into_frames().map(|f| f.unwrap()).map(|f| (f.buffer().clone(), f.delay())).collect()
    };
    assert_eq!(frames(&b).len(), 3);
    assert!(frames(&b) == frames(&out), "every frame, at its pace");
}

fn riff_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let pad = &[0][..data.len() % 2];
    [&kind[..], &(data.len() as u32).to_le_bytes(), data, pad].concat()
}

pub(super) fn webp(turn: u16) -> Vec<u8> {
    let plain = encoded(&DynamicImage::ImageRgb8(picture(33, 21)), ImageFormat::WebP);
    let wide = [&[0x2C, 0, 0, 0][..], &32u32.to_le_bytes()[..3], &20u32.to_le_bytes()[..3]].concat();
    let body = [riff_chunk(b"VP8X", &wide), riff_chunk(b"ICCP", &icc()), plain[12..].to_vec(), riff_chunk(b"EXIF", &exif(turn, false)), riff_chunk(b"XMP ", &xmp()), riff_chunk(b"NOTE", SERIAL.as_bytes())].concat();
    [&b"RIFF"[..], &(body.len() as u32 + 4).to_le_bytes(), b"WEBP", &body, PLACE.as_bytes()].concat()
}

#[test]
fn webp_pictures() {
    for turn in [1, 6, 8] {
        let b = webp(turn);
        let out = cleaned(&b, "webp");
        assert_same_picture(&b, &out, "webp");
        assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize, out.len() - 8, "the length it says");
        assert_eq!(out[20], 0x20 | if turn > 1 { 8 } else { 0 }, "its flags say what's there");
    }
    // Without the wide header there's no EXIF to say which way up.
    let plain = encoded(&DynamicImage::ImageRgb8(picture(33, 21)), ImageFormat::WebP);
    let mut b = [&plain[..], &riff_chunk(b"EXIF", &exif(6, true))].concat();
    let len = b.len() as u32 - 8;
    b[4..8].copy_from_slice(&len.to_le_bytes());
    assert_eq!(cleaned(&b, "plain webp"), plain);
}

pub(super) fn gif() -> Vec<u8> {
    let mut b = vec![];
    {
        let mut e = image::codecs::gif::GifEncoder::new(&mut b);
        e.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        for n in 0..3u8 {
            let f = RgbaImage::from_fn(20, 20, |x, _| Rgba([n * 90, (x * 10) as u8, 0, 255]));
            e.encode_frame(image::Frame::from_parts(f, 0, 0, image::Delay::from_numer_denom_ms(120, 1))).unwrap();
        }
    }
    let said = |label: u8, app: &[u8], text: &[u8]| {
        let mut out = vec![b'!', label];
        if !app.is_empty() {
            out.push(app.len() as u8);
            out.extend(app);
        }
        for c in text.chunks(200) {
            out.push(c.len() as u8);
            out.extend(c);
        }
        out.push(0);
        out
    };
    let head = 13 + if b[10] & 0x80 != 0 { 3 << ((b[10] & 7) + 1) } else { 0 };
    [&b[..head], &said(0xFF, b"ICCRGBG1012", &lies::measured()), &said(0xFE, b"", PLACE.as_bytes()), &said(0xFF, b"XMP DataXMP", &xmp()), &b[head..b.len() - 1], &said(0xFE, b"", DATE.as_bytes()), &said(0xFF, b"CAMERA__1.0", SERIAL.as_bytes()), b";", PLACE.as_bytes()].concat()
}

#[test]
fn gifs() {
    let b = gif();
    let out = cleaned(&b, "gif");
    use image::AnimationDecoder;
    let frames = |b: &[u8]| -> Vec<(RgbaImage, image::Delay)> {
        let d = image::codecs::gif::GifDecoder::new(Cursor::new(b.to_vec())).unwrap();
        d.into_frames().map(|f| f.unwrap()).map(|f| (f.buffer().clone(), f.delay())).collect()
    };
    assert_eq!(frames(&b).len(), 3);
    assert!(frames(&b) == frames(&out), "every frame, at its pace");
    assert!(has(&out, b"NETSCAPE2.0"), "it still loops");
    assert_eq!(drawn(&out).1, icc::anonymous(&lies::measured()), "its display's colours");
    assert!(out.ends_with(b";"));
}

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    movies::bx(kind, body)
}

/// An iPhone's photo in small: two pictures' items, EXIF and XMP beside
/// them, and a motion photo's video after.
pub(super) fn heic(turn: u16) -> Vec<u8> {
    let full = |v: u8, flags: u8, rest: &[u8]| [&[v, 0, 0, flags][..], rest].concat();
    let e = [&[0, 0, 0, 6][..], b"Exif\0\0", &exif(turn, true)].concat();
    let x = xmp();
    let (one, two) = (vec![0xA1u8; 500], vec![0xB2u8; 300]);
    let infe = |id: u16, kind: &[u8; 4], more: &[u8]| bx(b"infe", &full(2, 0, &[&id.to_be_bytes()[..], &[0, 0], kind, b"\0", more].concat()));
    let items = [infe(1, b"hvc1", b""), infe(2, b"hvc1", b""), infe(3, b"Exif", b""), infe(4, b"mime", b"application/rdf+xml\0"), infe(5, b"mime", b"text/plain\0")].concat();
    let parts = [&one, &two, &e, &x, &SERIAL.as_bytes().to_vec()];
    let meta = |places: &[u8]| {
        let props = bx(b"ipco", &[bx(b"ispe", &full(0, 0, &[0, 0, 0, 8, 0, 0, 0, 8])), bx(b"crtt", &full(0, 0, DATE.as_bytes())), bx(b"irot", &[3]), bx(b"udes", &full(0, 0, PLACE.as_bytes())), bx(b"colr", &[b"prof", &lies::measured()[..]].concat())].concat());
        bx(
            b"meta",
            &full(
                0,
                0,
                &[
                    bx(b"hdlr", &full(0, 0, &[&[0; 4][..], b"pict", &[0; 13]].concat())),
                    bx(b"pitm", &full(0, 0, &[0, 1])),
                    bx(b"iinf", &full(0, 0, &[&5u16.to_be_bytes()[..], &items].concat())),
                    bx(b"iprp", &props),
                    bx(b"uuid", &[&[7; 16][..], PLACE.as_bytes()].concat()),
                    bx(b"iloc", &full(1, 0, places)),
                ]
                .concat(),
            ),
        )
    };
    let table = |start: u32| {
        let mut at = start;
        let mut t = [&[0x44, 0][..], &5u16.to_be_bytes()].concat();
        for (i, p) in parts.iter().enumerate() {
            t.extend([&(i as u16 + 1).to_be_bytes()[..], &[0; 4], &1u16.to_be_bytes(), &at.to_be_bytes(), &(p.len() as u32).to_be_bytes()].concat());
            at += p.len() as u32;
        }
        t
    };
    let head = bx(b"ftyp", b"heic\0\0\0\0mif1heic");
    let start = head.len() + meta(&table(0)).len() + 8;
    let motion = movies::phone_video();
    [head, meta(&table(start as u32)), bx(b"mdat", &parts.iter().flat_map(|p| p.to_vec()).collect::<Vec<u8>>()), bx(b"mpvd", &motion), bx(b"sefd", SERIAL.as_bytes())].concat()
}

#[test]
fn an_iphones_photo() {
    for turn in [1, 6] {
        let b = heic(turn);
        let out = cleaned(&b, "heic");
        let at = |b: &[u8], what: &[u8]| b.windows(what.len()).position(|w| w == what).unwrap();
        assert_eq!(at(&b, &[0xA1; 500]), at(&out, &[0xA1; 500]), "its pictures are where they were");
        assert_eq!(at(&b, &[0xB2; 300]), at(&out, &[0xB2; 300]));
        assert_eq!(at(&b, b"irot"), at(&out, b"irot"), "it turns as it did");
        assert!(!has(&out, b"mpvd") && !has(&out, b"sefd"), "the motion photo's video is cut off");
        // Its EXIF still opens, and says only which way up.
        let e = at(&b, b"Exif\0\0MM") - 4;
        assert_eq!(exif::drawn(&out[e + 4..]).turn, (turn > 1).then_some(turn as u8));
        assert!(has(&out, b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>  "));
    }
}

/// EXIF kept as a part of another item, or a list that doesn't add up:
/// where it is can't be told, so it doesn't go.
#[test]
fn a_photo_whose_list_is_wrong() {
    let b = heic(1);
    let iloc = b.windows(4).position(|w| w == b"iloc").unwrap();
    let mut other = b.clone();
    // The third item's way of being kept (each is 16 long, from 12 in).
    other[iloc + 12 + 2 * 16 + 3] = 2;
    assert!(matches!(clean(other), Err(Trouble::Damaged)));
    let mut short = b.clone();
    short[iloc + 10] = 9;
    assert!(matches!(clean(short), Err(Trouble::Damaged)), "more items than there's room for");
    let mut none = b;
    none[iloc..iloc + 4].copy_from_slice(b"free");
    assert!(matches!(clean(none), Err(Trouble::Damaged)));
}

#[test]
fn jpeg_xl_and_2000() {
    let b = [&b"\0\0\0\x0CJXL \r\n\x87\n"[..], &bx(b"ftyp", b"jxl \0\0\0\0jxl "), &bx(b"Exif", &exif(6, true)), &bx(b"xml ", &xmp()), &bx(b"jxlc", &[7; 99]), &bx(b"jbrd", SERIAL.as_bytes())].concat();
    let out = cleaned(&b, "jxl");
    assert_eq!(out, [&b[..32], &bx(b"jxlc", &[7; 99])].concat());
    let b = [&b"\0\0\0\x0CjP  \r\n\x87\n"[..], &bx(b"ftyp", b"jp2 \0\0\0\0jp2 "), &bx(b"jp2h", &[3; 30]), &bx(b"uuid", PLACE.as_bytes()), &bx(b"jp2c", &[7; 99])].concat();
    assert!(!has(&cleaned(&b, "jp2"), b"uuid"));
}
