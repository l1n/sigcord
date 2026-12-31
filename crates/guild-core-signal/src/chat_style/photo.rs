//! A photo as a wallpaper: our own copy of it, no bigger than the screen
//! needs and with nothing but its pixels in it, a blurred one beside it,
//! and how bright and dark it gets, which is what says how much of it can
//! show behind words (ink.rs).

use super::deep::{deepen, Depth};
use super::oklch::Lch;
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

/// The colours a photo is known by (0xRRGGBB).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hues {
    /// The one most of it has: what's round it is a tint of that.
    pub tint: u32,
    /// The one it's most colourful in, for what's ours there. None where
    /// it's grey.
    pub accent: Option<u32>,
}

/// What we keep about a photo beside its bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub width: u32,
    pub height: u32,
    pub plain: Reach,
    pub blurred: Reach,
    /// Not there for one made before they were: measured as the app starts
    /// (engine/chat_style.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hues: Option<Hues>,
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
    let about = About { width: kept.width(), height: kept.height(), plain: reach(&plain)?, blurred: reach(&blurred)?, hues: hues(&blurred) };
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

/// The colours of a photo, out of its small copy.
pub fn hues(blurred: &[u8]) -> Option<Hues> {
    /// So many hues, each `360 / N` wide.
    const N: usize = 36;
    let rgb = image::load_from_memory(blurred).ok()?.to_rgb8();
    // By hue: how much there is of it, by how colourful it is, and its
    // lightness and colourfulness, summed.
    let (mut much, mut light, mut full) = ([0.0f64; N], [0.0f64; N], [0.0f64; N]);
    let mut sum = [0.0f64; 3];
    for p in rgb.pixels() {
        let c = Lch::of(u32::from_be_bytes([0, p.0[0], p.0[1], p.0[2]]));
        let i = ((c.h / 360.0 * N as f64) as usize).min(N - 1);
        // Shadows and highlights have a hue too, hardly to be seen.
        let w = if c.c < 0.02 { 0.0 } else { c.c * (c.l * (1.0 - c.l) * 4.0).max(0.05) };
        (much[i], light[i], full[i]) = (much[i] + w, light[i] + w * c.l, full[i] + w * c.c);
        let (sin, cos) = c.h.to_radians().sin_cos();
        (sum[0], sum[1], sum[2]) = (sum[0] + c.l, sum[1] + c.c * cos, sum[2] + c.c * sin);
    }
    let n = (rgb.width() as f64 * rgb.height() as f64).max(1.0);
    // With its neighbours: a sky isn't one hue.
    let near = |of: &[f64; N], i: usize| (N - 2..=N + 2).map(|d| of[(i + d) % N]).sum::<f64>();
    // The one there's most of, or a lighter one there's nearly as much of:
    // of a red sky over blue hills, the sky.
    let all = |i: usize| near(&much, i);
    let most = (0..N).map(all).fold(0.0, f64::max);
    let peak = |i: &usize| all(*i) >= all((i + 1) % N) && all(*i) >= all((i + N - 1) % N) && all(*i) >= most * 0.45;
    let top = (0..N).filter(|i| most > 0.0 && peak(i)).max_by(|a, b| (near(&light, *a) / all(*a)).total_cmp(&(near(&light, *b) / all(*b)))).unwrap_or(0);
    let all = near(&much, top);
    let accent = (all / n > 0.008).then(|| {
        let hue = (N - 2..=N + 2).map(|d| much[(top + d) % N] * (d as f64 - N as f64)).sum::<f64>() / all;
        let h = ((top as f64 + 0.5 + hue) * 360.0 / N as f64).rem_euclid(360.0);
        // Its middle is washed out by what's round it: a little fuller.
        Lch { l: near(&light, top) / all, c: (near(&full, top) / all * 1.3).clamp(0.09, 0.19), h }.rgb()
    });
    // All of it together, where opposite hues cancel out; the strongest one
    // where hardly any is left.
    let mean = Lch { l: sum[0] / n, c: (sum[1] / n).hypot(sum[2] / n), h: sum[2].atan2(sum[1]).to_degrees().rem_euclid(360.0) };
    let tint = match accent {
        Some(a) if mean.c < 0.02 => Lch { l: mean.l, c: 0.05, h: Lch::of(a).h },
        Some(_) => Lch { c: mean.c * 1.6, ..mean },
        None => mean,
    };
    Some(Hues { tint: tint.rgb(), accent })
}

/// A copy as deep as `depth` says (deep.rs), so that it's done once and
/// not as every frame is drawn. JPEG makes edges a little brighter than
/// they were: it's looked at again, and deeper by as much if need be.
pub fn deep_copy(jpeg_: &[u8], depth: Depth) -> Option<Vec<u8>> {
    let was = image::load_from_memory(jpeg_).ok()?.to_rgb8();
    let mut at = depth;
    for _ in 0..8 {
        let mut rgb = was.clone();
        deepen(&mut rgb, at);
        let out = jpeg(&rgb, 95).ok()?;
        let over = depth.over(&image::load_from_memory(&out).ok()?.to_rgb8());
        if over == 0 {
            return Some(out);
        }
        at = at.tighter(over);
    }
    None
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

    /// Hard ones, through JPEG and back: snow, noise, neon at its fullest,
    /// a chequerboard, whose edges JPEG makes brighter. Words are readable
    /// on every pixel of the copy.
    #[test]
    fn a_deep_copy_is_deep_everywhere() {
        let neon = [[255, 0, 255], [0, 255, 255], [255, 255, 0], [0, 255, 0], [255, 0, 0], [0, 0, 255]];
        let hard = [
            RgbImage::from_pixel(200, 160, image::Rgb([255, 255, 255])),
            noise(300, 200),
            RgbImage::from_fn(240, 160, |x, y| image::Rgb(if (y / 9) % 2 == 0 { neon[(x / 40) as usize] } else { [4, 4, 12] })),
            RgbImage::from_fn(200, 200, |x, y| image::Rgb(if (x + y) % 2 == 0 { [255; 3] } else { [0; 3] })),
            RgbImage::from_fn(256, 100, |x, _| image::Rgb([x as u8, (x / 2) as u8, 255 - x as u8])),
            // Salmon, yellow and white; and the mock-up's sky, sun and trees.
            RgbImage::from_fn(240, 160, |x, _| image::Rgb([[250, 128, 114], [255, 225, 53], [255, 255, 255]][(x / 80) as usize])),
            RgbImage::from_fn(240, 160, |x, y| image::Rgb([[59, 95, 168], [231, 154, 141], [255, 243, 207], [255, 213, 155], [28, 39, 66], [125, 106, 147]][(x / 40 + y / 40) as usize % 6])),
        ];
        for (i, img) in hard.into_iter().enumerate() {
            let (c, about) = make(&png(img), (400, 400)).unwrap();
            for d in [Depth { dark: true, grey: 82 }, Depth { dark: true, grey: 40 }, Depth { dark: false, grey: 187 }, Depth { dark: false, grey: 225 }] {
                for jpeg in [&c.plain, &c.blurred] {
                    let out = deep_copy(jpeg, d).unwrap_or_else(|| panic!("{i} {d:?}"));
                    let rgb = image::load_from_memory(&out).unwrap().to_rgb8();
                    assert_eq!(d.over(&rgb), 0, "{i} {d:?}");
                    assert!(crate::clean_media::is_clean(&out).unwrap());
                    if i == 0 {
                        // Snow at night is no darker than it must be; by day
                        // it stays.
                        let p = rgb.get_pixel(100.min(rgb.width() - 1), 60).0;
                        assert!(if d.dark { d.tighter(8).over(&rgb) > 0 } else { p.iter().all(|v| *v > 243) }, "{d:?} {p:?}");
                    }
                }
            }
            assert!(about.hues.is_some());
        }
    }

    /// What's round a photo is of its colour, and what's ours there of its
    /// strongest: of a red sky over blue hills, the sky.
    #[test]
    fn it_has_its_colours_known() {
        let of = |f: fn(u32, u32) -> [u8; 3]| make(&png(RgbImage::from_fn(200, 200, |x, y| image::Rgb(f(x, y)))), (200, 200)).unwrap().1.hues.unwrap();
        let hue = |c: u32| Lch::of(c).h;
        let sky = of(|_, y| if y < 110 { [240, 130, 90] } else { [30, 40, 90] });
        assert!((20.0..70.0).contains(&hue(sky.accent.unwrap())), "{sky:x?}");
        let leaf = of(|x, _| if x % 50 < 45 { [40, 120, 30] } else { [200, 200, 190] });
        assert!((125.0..155.0).contains(&hue(leaf.accent.unwrap())) && (120.0..160.0).contains(&hue(leaf.tint)), "{leaf:x?}");
        let fog = of(|_, y| [120 + (y / 4) as u8; 3]);
        assert!(fog.accent.is_none() && Lch::of(fog.tint).c < 0.01, "{fog:x?}");
    }

    #[test]
    fn what_isnt_a_picture_isnt_taken() {
        assert_eq!(make(b"%PDF-1.7", (100, 100)).unwrap_err(), ProfileError::PhotoFormat);
        let mut cut = png(noise(300, 300));
        cut.truncate(2000);
        assert!(matches!(make(&cut, (100, 100)).unwrap_err(), ProfileError::PhotoUnreadable(_)));
    }
}
