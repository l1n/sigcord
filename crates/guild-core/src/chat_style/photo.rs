//! A photo as a wallpaper: our own copy of it, no bigger than the screen
//! needs and with nothing but its pixels in it, a blurred one beside it,
//! and how bright and dark it gets, which is what says how much of it can
//! show behind words (ink.rs).

use crate::my_profile::{decode_with, ProfileError};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::RgbImage;
use serde::{Deserialize, Serialize};

/// The longer side at most, whatever the screen.
pub const MAX_SIDE: u32 = 2560;
/// And the most bytes, both copies together.
pub const MAX_BYTES: usize = 1 << 20;
/// JPEG's qualities tried, until it's small enough.
const QUALITIES: [u8; 5] = [85, 75, 60, 45, 30];
/// The blurred copy: small, as nothing in it is sharp, and stretched back
/// smoothly as it's drawn. Blurred by a fiftieth of its longer side, about
/// what Signal's "Blur photo" does.
const BLURRED_SIDE: u32 = 320;
const BLUR: f32 = BLURRED_SIDE as f32 / 50.0;

/// The least and most red, green and blue anywhere in a picture, and the
/// colour of all of it together (0xRRGGBB).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Reach {
    pub lo: u32,
    pub hi: u32,
    pub mean: u32,
}

/// What we keep about a photo beside its bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub width: u32,
    pub height: u32,
    pub plain: Reach,
    pub blurred: Reach,
}

/// Its two copies, JPEGs with no metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copies {
    pub plain: Vec<u8>,
    pub blurred: Vec<u8>,
}

impl Copies {
    pub fn len(&self) -> usize {
        self.plain.len() + self.blurred.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The size it's kept at: what fills a `screen` (in its own pixels), never
/// bigger than it is, nor than [`MAX_SIDE`].
fn size(w: u32, h: u32, screen: (u32, u32)) -> (u32, u32) {
    let (w, h) = (w as f64, h as f64);
    let fill = (screen.0.max(1) as f64 / w).max(screen.1.max(1) as f64 / h);
    let by = fill.min(MAX_SIDE as f64 / w.max(h)).min(1.0);
    (((w * by).round() as u32).max(1), ((h * by).round() as u32).max(1))
}

/// A picked picture (JPEG, PNG, WebP or GIF) made ready. Decodes and
/// encodes it: run it off the async threads.
pub fn make(bytes: &[u8], screen: (u32, u32)) -> Result<(Copies, About), ProfileError> {
    let (img, icc) = decode_with(bytes)?;
    let (w, h) = size(img.width(), img.height(), screen);
    let img = if (w, h) == (img.width(), img.height()) { img } else { img.resize_exact(w, h, FilterType::Triangle) };
    // What's see-through is on black, as a photo's edges are on a screen.
    let mut rgb = if img.color().has_alpha() {
        let from = img.to_rgba8();
        RgbImage::from_fn(w, h, |x, y| {
            let [r, g, b, a] = from.get_pixel(x, y).0;
            image::Rgb([r, g, b].map(|c| (c as u32 * a as u32 / 255) as u8))
        })
    } else {
        img.to_rgb8()
    };
    if let Some(icc) = icc {
        as_srgb(&mut rgb, &icc);
    }
    let small = {
        let by = (BLURRED_SIDE as f64 / w.max(h) as f64).min(1.0);
        let (w, h) = (((w as f64 * by).round() as u32).max(1), ((h as f64 * by).round() as u32).max(1));
        image::imageops::blur(&image::imageops::resize(&rgb, w, h, FilterType::Triangle), BLUR)
    };
    let blurred = jpeg(&small, 80)?;
    let mut plain = vec![];
    let mut kept = rgb;
    loop {
        for q in QUALITIES {
            plain = jpeg(&kept, q)?;
            if plain.len() + blurred.len() <= MAX_BYTES {
                break;
            }
        }
        if plain.len() + blurred.len() <= MAX_BYTES {
            break;
        }
        // Nothing but noise is this big: smaller, then.
        kept = image::imageops::resize(&kept, (kept.width() * 3 / 4).max(1), (kept.height() * 3 / 4).max(1), FilterType::Triangle);
    }
    let about = About { width: kept.width(), height: kept.height(), plain: reach(&plain)?, blurred: reach(&blurred)? };
    Ok((Copies { plain, blurred }, about))
}

/// A camera's colours (Display P3, say) as the screen's plain ones: the
/// copy names none, so every device draws the same, and what we measure is
/// what's drawn. A profile we can't follow is left out.
fn as_srgb(rgb: &mut RgbImage, icc: &[u8]) {
    use moxcms::{ColorProfile, Layout, TransformOptions};
    let Ok(from) = ColorProfile::new_from_slice(icc) else { return };
    let Ok(to) = from.create_transform_8bit(Layout::Rgb, &ColorProfile::new_srgb(), Layout::Rgb, TransformOptions::default()) else { return };
    let mut out = vec![0; rgb.as_raw().len()];
    if to.transform(rgb.as_raw(), &mut out).is_ok() {
        rgb.copy_from_slice(&out);
    }
}

fn jpeg(rgb: &RgbImage, quality: u8) -> Result<Vec<u8>, ProfileError> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality).encode_image(rgb).map_err(|e| ProfileError::PhotoUnreadable(e.to_string()))?;
    Ok(out)
}

/// Of the copy as it's kept: JPEG itself makes edges a little brighter and
/// darker.
fn reach(jpeg: &[u8]) -> Result<Reach, ProfileError> {
    let rgb = image::load_from_memory(jpeg).map_err(|e| ProfileError::PhotoUnreadable(e.to_string()))?.to_rgb8();
    let (mut lo, mut hi, mut sum) = ([255u8; 3], [0u8; 3], [0u64; 3]);
    for p in rgb.pixels() {
        for i in 0..3 {
            lo[i] = lo[i].min(p.0[i]);
            hi[i] = hi[i].max(p.0[i]);
            sum[i] += p.0[i] as u64;
        }
    }
    let n = (rgb.width() as u64 * rgb.height() as u64).max(1);
    let word = |c: [u8; 3]| u32::from_be_bytes([0, c[0], c[1], c[2]]);
    Ok(Reach { lo: word(lo), hi: word(hi), mean: word(sum.map(|s| (s / n) as u8)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::my_profile::jpeg_info;
    use image::{DynamicImage, ImageFormat};
    use std::io::Cursor;

    fn png(img: RgbImage) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        DynamicImage::ImageRgb8(img).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn noise(w: u32, h: u32) -> RgbImage {
        let mut n = 1u32;
        RgbImage::from_fn(w, h, |_, _| {
            image::Rgb([(); 3].map(|_| {
                n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (n >> 24) as u8
            }))
        })
    }

    #[test]
    fn it_fills_the_screen_and_is_no_bigger() {
        // A phone's: a wide photo is as tall as the screen, a tall one as wide.
        assert_eq!(size(4000, 3000, (1080, 2400)), (2560, 1920), "and never over the longest side");
        assert_eq!(size(3000, 4000, (1080, 2400)), (1800, 2400));
        assert_eq!(size(1200, 5000, (1080, 1920)), (614, 2560));
        // A small one stays as it is.
        assert_eq!(size(300, 200, (1080, 2400)), (300, 200));
        assert_eq!(size(1, 9000, (1080, 2400)), (1, 2560));
    }

    #[test]
    fn its_two_copies_are_small_and_say_nothing_about_who_took_it() {
        // Turned by its EXIF, which goes.
        let mut b = Cursor::new(vec![]);
        DynamicImage::ImageRgb8(RgbImage::from_fn(1200, 800, |x, y| image::Rgb([(x / 5) as u8, (y / 4) as u8, 90]))).write_to(&mut b, ImageFormat::Jpeg).unwrap();
        let mut b = b.into_inner();
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut seg = vec![0xFF, 0xE1];
        seg.extend(((exif.len() + 2) as u16).to_be_bytes());
        seg.extend(exif);
        b.splice(2..2, seg);
        let (c, about) = make(&b, (1080, 2400)).unwrap();
        assert_eq!((about.width, about.height), (800, 1200));
        for (copy, side) in [(&c.plain, 1200), (&c.blurred, BLURRED_SIDE)] {
            let j = jpeg_info(copy).unwrap();
            assert!(j.clean);
            assert_eq!(j.width.max(j.height), side);
            assert!(crate::clean_media::is_clean(copy).unwrap());
        }
        assert!(c.len() <= MAX_BYTES);
    }

    #[test]
    fn noise_fits_too() {
        let (c, about) = make(&png(noise(2000, 2400)), (1080, 2400)).unwrap();
        assert!(c.len() <= MAX_BYTES, "{}", c.len());
        assert!(about.plain.lo < 0x101010 && about.plain.hi > 0xf0f0f0, "{about:x?}");
        // Blurred, it's about grey: more of it can show.
        let [lo, hi] = [about.blurred.lo, about.blurred.hi].map(|c| c >> 8 & 0xff);
        assert!(lo > 0x40 && hi < 0xc0, "{about:x?}");
    }

    #[test]
    fn how_bright_and_dark_it_gets_is_measured_channel_by_channel() {
        let two = RgbImage::from_fn(64, 64, |x, _| if x < 32 { image::Rgb([200, 0, 0]) } else { image::Rgb([0, 0, 220]) });
        let r = make(&png(two), (64, 64)).unwrap().1.plain;
        let near = |a: u32, b: [i32; 3]| [16, 8, 0].iter().zip(b).all(|(s, v)| ((a >> s & 0xff) as i32 - v).abs() < 24);
        assert!(near(r.hi, [200, 0, 220]) && near(r.lo, [0, 0, 0]) && near(r.mean, [100, 0, 110]), "{r:x?}");
    }

    /// A Mac's or iPhone's photo names Display P3: its red is redder than
    /// the same numbers are without it.
    #[test]
    fn a_cameras_colours_are_kept() {
        let icc = moxcms::ColorProfile::new_display_p3().encode().unwrap();
        let mut jpeg = vec![];
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg, 95);
        image::ImageEncoder::set_icc_profile(&mut enc, icc).unwrap();
        RgbImage::from_pixel(64, 64, image::Rgb([200, 80, 80])).write_with_encoder(enc).unwrap();
        let r = make(&jpeg, (64, 64)).unwrap().1.plain;
        assert!((r.mean >> 16) as i32 > 208 && (r.mean >> 8 & 0xff) < 78, "{r:x?}");
    }

    #[test]
    fn what_isnt_a_picture_isnt_taken() {
        assert_eq!(make(b"%PDF-1.7", (100, 100)).unwrap_err(), ProfileError::PhotoFormat);
        let mut cut = png(noise(300, 300));
        cut.truncate(2000);
        assert!(matches!(make(&cut, (100, 100)).unwrap_err(), ProfileError::PhotoUnreadable(_)));
    }
}
