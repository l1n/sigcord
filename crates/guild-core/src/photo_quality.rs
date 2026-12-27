//! How big the photos we send are: Signal's Standard and High
//! (docs/design/storage-and-downloads.md, Photo quality). A photo that's
//! bigger is scaled down and encoded again as it goes, before
//! `clean_media` looks at it; one that fits already goes bit for bit, and
//! so does anything that moves or that we can't draw.

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::{DynamicImage, ImageDecoder as _, ImageEncoder as _, ImageFormat};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

/// Signal's two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    #[default]
    Standard,
    High,
}

impl Quality {
    pub const ALL: [Quality; 2] = [Quality::Standard, Quality::High];

    pub fn name(self) -> &'static str {
        match self {
            Quality::Standard => "Standard",
            Quality::High => "High",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Quality::Standard => "Faster, less data",
            Quality::High => "Slower, more data",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Quality::Standard => "standard",
            Quality::High => "high",
        }
    }

    fn size(self) -> Size {
        match self {
            // Signal has two Standards, 1600 and 2048 pixels, and its
            // servers say which by country. We don't ask them: the bigger.
            Quality::Standard => Size { side: 2048, bytes: MIB + MIB / 2, jpeg: 75 },
            Quality::High => Size { side: 4096, bytes: 3 * MIB, jpeg: 75 },
        }
    }
}

const MIB: usize = 1 << 20;

struct Size {
    /// The longer side, in pixels.
    side: u32,
    bytes: usize,
    jpeg: u8,
}

/// The sides tried, from the quality's own down, until it's small enough.
const SIDES: [u32; 7] = [4096, 3072, 2048, 1600, 1024, 768, 512];

/// The setting's title, and the choice's above the composer.
pub const TITLE: &str = "Sent media quality";
pub const NOTE: &str = "For photos you send. High uses more data. Videos and other files go as they are.";
pub const CHOICE: &str = "Media quality";

/// Decoding limits, so a huge or hostile picture can't take the phone's
/// memory: past them, it goes as it is.
const MAX_SIDE: u32 = 30_000;
const MAX_DECODE_BYTES: u64 = 320 << 20;
/// The biggest file looked at.
pub(crate) const MAX_INPUT: u64 = 100 << 20;

/// A photo made smaller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Smaller {
    pub bytes: Vec<u8>,
    /// "jpg" or "png": what it is now.
    pub ext: &'static str,
}

/// Whether the choice says anything about this file: a photo it may make
/// smaller, by its name (the composers show the choice where one waits).
pub fn applies(name_or_path: &str) -> bool {
    let ext = std::path::Path::new(name_or_path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp")
}

/// [`applies`], for a picked file whose path may say nothing: its name and
/// type too.
pub fn applies_to(f: &crate::staging::File) -> bool {
    applies(&f.path) || applies(&f.name) || matches!(f.mime.trim().to_ascii_lowercase().as_str(), "image/jpeg" | "image/jpg" | "image/png" | "image/webp")
}

/// `bytes` at `q`, or None if it goes as it is: it's small enough already,
/// it moves, or it isn't a picture we can draw.
pub fn shrink(bytes: &[u8], q: Quality) -> Option<Smaller> {
    let size = q.size();
    let format = image::guess_format(bytes).ok().filter(|f| matches!(f, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP))?;
    if moves(bytes, format) {
        return None;
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || (w.max(h) <= size.side && bytes.len() <= size.bytes) {
        return None;
    }
    // Its colours are in this: without it a phone's photo comes out dull.
    // `clean_media` takes who made it out again.
    let icc = decoder.icc_profile().ok().flatten();
    let turn = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    img.apply_orientation(turn);
    let clear = img.color().has_alpha() && see_through(&img);
    let mut last = None;
    for side in SIDES.into_iter().filter(|s| *s <= size.side) {
        let small = if img.width().max(img.height()) > side { img.resize(side, side, image::imageops::FilterType::CatmullRom) } else { img.clone() };
        // A drawing or a screenshot stays sharp as PNG, if that's small
        // enough; what's see-through stays so.
        let png = clear || format != ImageFormat::Jpeg && last.is_none();
        for ext in ["png", "jpg"] {
            if ext == "png" && !png || ext == "jpg" && clear {
                continue;
            }
            let made = match ext {
                "png" => as_png(&small, clear, icc.clone()),
                _ => as_jpeg(&small, size.jpeg, icc.clone()),
            }?;
            let fits = made.len() <= size.bytes;
            last = Some(Smaller { bytes: made, ext });
            if fits {
                return last.filter(|m| better(m, bytes, &small, w.max(h)));
            }
        }
    }
    last.filter(|m| m.bytes.len() < bytes.len())
}

/// Not worth it if it's the same picture in more bytes.
fn better(made: &Smaller, was: &[u8], small: &DynamicImage, side: u32) -> bool {
    small.width().max(small.height()) < side || made.bytes.len() < was.len()
}

fn moves(bytes: &[u8], format: ImageFormat) -> bool {
    match format {
        ImageFormat::Png => image::codecs::png::PngDecoder::new(Cursor::new(bytes)).and_then(|d| d.is_apng()).unwrap_or(false),
        ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|d| d.has_animation()),
        _ => false,
    }
}

fn see_through(img: &DynamicImage) -> bool {
    img.to_rgba8().pixels().any(|p| p.0[3] < 255)
}

fn as_png(img: &DynamicImage, clear: bool, icc: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = PngEncoder::new_with_quality(&mut out, CompressionType::Default, PngFilter::Adaptive);
    if let Some(icc) = icc {
        let _ = enc.set_icc_profile(icc);
    }
    match clear {
        true => img.to_rgba8().write_with_encoder(enc).ok()?,
        false => img.to_rgb8().write_with_encoder(enc).ok()?,
    }
    Some(out)
}

fn as_jpeg(img: &DynamicImage, quality: u8, icc: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, quality);
    if let Some(icc) = icc {
        let _ = enc.set_icc_profile(icc);
    }
    img.to_rgb8().write_with_encoder(enc).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A photo-like picture: smooth, with a little of everything.
    fn picture(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, ((x / 7 + y / 5) % 40) as u8])))
    }

    /// Nothing in it repeats: hard to make small.
    fn noise(w: u32, h: u32, alpha: bool) -> DynamicImage {
        let mut n = 1u32;
        let mut next = move || {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (n >> 24) as u8
        };
        DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w, h, |_, _| image::Rgba([next(), next(), next(), if alpha { next() } else { 255 }])))
    }

    fn encoded(img: &DynamicImage, f: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        match f {
            ImageFormat::Jpeg => img.to_rgb8().write_to(&mut out, f).unwrap(),
            _ => img.write_to(&mut out, f).unwrap(),
        }
        out.into_inner()
    }

    fn dims(b: &[u8]) -> (u32, u32) {
        image::ImageReader::new(Cursor::new(b)).with_guessed_format().unwrap().into_dimensions().unwrap()
    }

    #[test]
    fn a_cameras_photo_is_signals_size() {
        let photo = encoded(&picture(4608, 3456), ImageFormat::Jpeg);
        let s = shrink(&photo, Quality::Standard).unwrap();
        assert_eq!((dims(&s.bytes), s.ext), ((2048, 1536), "jpg"));
        assert!(s.bytes.len() <= 3 << 19 && s.bytes.len() < photo.len());
        let h = shrink(&photo, Quality::High).unwrap();
        assert_eq!((dims(&h.bytes), h.ext), ((4096, 3072), "jpg"));
        assert!(h.bytes.len() > s.bytes.len());
    }

    #[test]
    fn a_small_one_goes_bit_for_bit() {
        for f in [ImageFormat::Jpeg, ImageFormat::Png] {
            let small = encoded(&picture(1200, 900), f);
            assert!(small.len() < 1 << 20);
            assert_eq!(shrink(&small, Quality::Standard), None);
            assert_eq!(shrink(&small, Quality::High), None);
        }
        // Big enough for Standard to touch, not for High.
        let mid = encoded(&picture(3000, 1000), ImageFormat::Jpeg);
        assert!(shrink(&mid, Quality::Standard).is_some());
        assert_eq!(shrink(&mid, Quality::High), None);
    }

    /// A photo with much in it is made smaller until it's within the bytes.
    #[test]
    fn a_heavy_one_gets_smaller_until_it_fits() {
        let heavy = encoded(&noise(2400, 2400, false), ImageFormat::Jpeg);
        let s = shrink(&heavy, Quality::Standard).unwrap();
        assert!(s.bytes.len() <= 3 << 19, "{} bytes", s.bytes.len());
        assert!(dims(&s.bytes).0 < 2048);
    }

    #[test]
    fn a_screenshot_stays_png_and_a_photo_in_one_doesnt() {
        let screen = DynamicImage::ImageRgb8(image::RgbImage::from_fn(3000, 2000, |x, y| if x / 300 % 2 == y / 200 % 2 { image::Rgb([240, 240, 240]) } else { image::Rgb([20, 30, 40]) }));
        let s = shrink(&encoded(&screen, ImageFormat::Png), Quality::Standard).unwrap();
        assert_eq!((dims(&s.bytes), s.ext), ((2048, 1365), "png"));
        let photo = shrink(&encoded(&noise(2100, 1000, false), ImageFormat::Png), Quality::Standard).unwrap();
        assert_eq!(photo.ext, "jpg");
    }

    #[test]
    fn whats_see_through_stays_so() {
        let s = shrink(&encoded(&noise(2500, 2500, true), ImageFormat::Png), Quality::Standard).unwrap();
        assert_eq!(s.ext, "png");
        assert!(s.bytes.len() <= 3 << 19, "{} bytes", s.bytes.len());
        assert!(see_through(&image::load_from_memory(&s.bytes).unwrap()));
    }

    /// A phone's photo says which way up it is in its EXIF, which goes.
    #[test]
    fn its_the_right_way_up() {
        let mut jpeg = encoded(&picture(3000, 1000), ImageFormat::Jpeg);
        // Orientation 6: turn it a quarter clockwise to see it.
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut seg = vec![0xFF, 0xE1];
        seg.extend(((exif.len() + 2) as u16).to_be_bytes());
        seg.extend(exif);
        jpeg.splice(2..2, seg);
        let s = shrink(&jpeg, Quality::Standard).unwrap();
        assert_eq!(dims(&s.bytes), (683, 2048));
        assert!(crate::my_profile::jpeg_info(&s.bytes).unwrap().clean, "and nothing says how it was turned");
    }

    /// The colours a phone's camera takes are named in the file; ours says
    /// the same.
    #[test]
    fn its_colours_stay_what_they_were() {
        let icc = vec![7u8; 300];
        let mut jpeg = vec![];
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg, 80);
        enc.set_icc_profile(icc.clone()).unwrap();
        picture(2600, 600).to_rgb8().write_with_encoder(enc).unwrap();
        let s = shrink(&jpeg, Quality::Standard).unwrap();
        let mut d = image::ImageReader::with_format(Cursor::new(&s.bytes), ImageFormat::Jpeg).into_decoder().unwrap();
        assert_eq!(d.icc_profile().unwrap(), Some(icc));
    }

    #[test]
    fn what_moves_or_cant_be_drawn_is_left_alone() {
        let mut gif = vec![];
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut gif);
            for _ in 0..2 {
                enc.encode_frame(image::Frame::new(noise(600, 600, false).to_rgba8())).unwrap();
            }
        }
        assert_eq!(shrink(&gif, Quality::Standard), None);
        assert_eq!(shrink(b"%PDF-1.7 not a picture", Quality::Standard), None);
        let mut cut = encoded(&picture(4000, 3000), ImageFormat::Png);
        cut.truncate(cut.len() / 2);
        assert_eq!(shrink(&cut, Quality::Standard), None, "damaged: clean_media says what of it");
        assert_eq!(shrink(b"", Quality::High), None);
    }

    #[test]
    fn where_the_choice_shows() {
        assert!(applies("/a/IMG_1.JPG") && applies("x.webp"));
        assert!(!applies("a.gif") && !applies("a.mp4") && !applies("notes") && !applies("a.heic"));
        let f = |path: &str, name: &str, mime: &str| crate::staging::File { path: path.into(), name: name.into(), size: 1, mime: mime.into() };
        assert!(applies_to(&f("/cache/123", "IMG.jpg", "")) && applies_to(&f("/cache/123", "", "image/png")));
        assert!(!applies_to(&f("/cache/123", "a.mov", "video/quicktime")));
    }

    #[test]
    fn standard_unless_said() {
        assert_eq!(Quality::default(), Quality::Standard, "as Signal's");
        assert_eq!(serde_json::to_value(Quality::High).unwrap(), "high");
        for q in Quality::ALL {
            assert_eq!(serde_json::from_value::<Quality>(q.id().into()).unwrap(), q);
        }
    }
}
