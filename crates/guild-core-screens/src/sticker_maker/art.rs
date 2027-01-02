//! A sticker's pixels: the picked picture read once into a working copy,
//! the cut-out's mask applied, framed (the whole picture, a square
//! of it, or the cut-out subject), padded, scaled to Signal's 512 × 512,
//! outlined in white if asked, and encoded under Signal's 300 KB. All of it
//! here, so both apps (and guild-admind) make the same bytes from the same
//! picture and choices.
//!
//! Stills become lossless WebP, as Signal's sticker creator makes WebP;
//! when that's over the limit, the picture is reduced to 256 colours
//! (NeuQuant) and the smaller of WebP and an indexed PNG wins. An indexed
//! 512 × 512 PNG is at most about 264 KB however noisy the picture, so a
//! still always fits. Animations (APNG, GIF, animated WebP) become APNG,
//! looping forever, as Signal's creator requires of animated stickers,
//! made smaller step by step until they fit.

use super::{MakerError, StickerEdit, Frame, MAX_BYTES, MIN_SIDE, SIZE};
use crate::emoji::{image_format, ImageFormat};
use image::{AnimationDecoder as _, DynamicImage, GrayImage, Rgba, Rgba32FImage, RgbaImage};
use std::io::Cursor;

/// The biggest picked file we read.
pub const INPUT_MAX: usize = 40 << 20;
/// A still's working copy: its longer side at most this (enough for a
/// 512 px sticker from a square zoomed 3× in).
pub const WORK_MAX: u32 = 1536;
/// An animation's frames are kept at most this big.
pub const ANIM_WORK_MAX: u32 = 512;
/// An animation keeps at most this many frames (longer ones lose every
/// other one, their time going to the ones kept).
pub const MAX_FRAMES: usize = 50;
/// Frames read before giving up on an animation.
const READ_FRAMES: usize = 600;
/// The outline's width on a 512 px sticker.
pub const OUTLINE: u32 = 10;
/// The most space around the picture, as a share of the side.
pub const PADDING_MAX: f32 = 0.3;
/// Alpha at or above this counts as the subject (its box, its outline).
const SOLID: u8 = 128;
const SUBJECT: u8 = 16;

/// One frame of a picture and how long it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceFrame {
    pub image: RgbaImage,
    pub delay_ms: u32,
}

/// A picked picture, the right way up, at its working size: one frame
/// for a still.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub frames: Vec<SourceFrame>,
}

impl Source {
    pub fn width(&self) -> u32 {
        self.frames[0].image.width()
    }
    pub fn height(&self) -> u32 {
        self.frames[0].image.height()
    }
    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }
}

/// A picture's foreground mask, from the cut-out model (`cutout`): a byte
/// per pixel, row by row (255: the subject, 0: background), at the
/// picture's size or scaled from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

impl Mask {
    pub fn new(width: u32, height: u32, alpha: Vec<u8>) -> Result<Mask, MakerError> {
        if width == 0 || height == 0 || width > 8192 || height > 8192 || alpha.len() != (width * height) as usize {
            return Err(MakerError::BadMask);
        }
        Ok(Mask { width, height, alpha })
    }

    /// Scaled to `w` × `h` (smoothly, so edges stay soft).
    pub fn at(&self, w: u32, h: u32) -> GrayImage {
        let g = GrayImage::from_raw(self.width, self.height, self.alpha.clone()).expect("checked size");
        if (w, h) == (self.width, self.height) {
            return g;
        }
        image::imageops::resize(&g, w, h, image::imageops::FilterType::Triangle)
    }

    /// Kept as a greyscale PNG.
    pub fn to_png(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, self.width, self.height);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast);
        let mut w = e.write_header().expect("in memory");
        w.write_image_data(&self.alpha).expect("in memory");
        w.finish().expect("in memory");
        out
    }

    pub fn from_png(bytes: &[u8]) -> Result<Mask, MakerError> {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).map_err(|_| MakerError::BadMask)?.to_luma8();
        Mask::new(img.width(), img.height(), img.into_raw())
    }
}

fn unreadable(e: impl std::fmt::Display) -> MakerError {
    MakerError::Unreadable(e.to_string())
}

/// Scale down (never up) so the longer side is at most `max`.
pub(crate) fn fit_within(img: RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img;
    }
    let s = max as f64 / w.max(h) as f64;
    let (nw, nh) = (((w as f64 * s).round() as u32).max(1), ((h as f64 * s).round() as u32).max(1));
    resize_premultiplied(&img, nw, nh)
}

/// Read a picked picture (JPEG, PNG, WebP or GIF; APNG, animated WebP and
/// GIF keep their frames) into its working copy.
pub fn open(bytes: &[u8]) -> Result<Source, MakerError> {
    if bytes.len() > INPUT_MAX {
        return Err(MakerError::TooBigToRead);
    }
    let frames = match image_format(bytes) {
        Some(ImageFormat::Apng) => {
            let d = image::codecs::png::PngDecoder::new(Cursor::new(bytes)).map_err(unreadable)?;
            Some(d.apng().map_err(unreadable)?.into_frames())
        }
        Some(ImageFormat::AnimatedWebp) => Some(image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).map_err(unreadable)?.into_frames()),
        _ if bytes.starts_with(b"GIF8") => Some(image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(unreadable)?.into_frames()),
        _ => None,
    };
    let Some(frames) = frames else {
        let img = crate::my_profile::decode(bytes).map_err(MakerError::from)?;
        return Ok(Source { frames: vec![SourceFrame { image: fit_within(img.to_rgba8(), WORK_MAX), delay_ms: 0 }] });
    };
    let mut out = vec![];
    for f in frames.take(READ_FRAMES + 1) {
        let f = f.map_err(unreadable)?;
        if out.len() == READ_FRAMES {
            return Err(MakerError::TooManyFrames);
        }
        let (n, d) = f.delay().numer_denom_ms();
        let delay_ms = if d == 0 { 100 } else { (n / d).max(20) };
        out.push(SourceFrame { image: fit_within(f.into_buffer(), ANIM_WORK_MAX), delay_ms });
    }
    if out.is_empty() {
        return Err(MakerError::Unreadable(crate::tr!("it has no frames", in "why an animated picture couldn't be read").into()));
    }
    // A GIF of one frame is a still.
    if out.len() == 1 {
        let f = out.pop().expect("one");
        return Ok(Source { frames: vec![SourceFrame { image: f.image, delay_ms: 0 }] });
    }
    Ok(Source { frames: thin(out) })
}

/// At most [`MAX_FRAMES`]: neighbours merged, keeping the first of each
/// pair and their time together.
fn thin(mut frames: Vec<SourceFrame>) -> Vec<SourceFrame> {
    while frames.len() > MAX_FRAMES {
        frames = frames
            .chunks(2)
            .map(|c| SourceFrame { image: c[0].image.clone(), delay_ms: c.iter().map(|f| f.delay_ms).sum() })
            .collect();
    }
    frames
}

/// The working copy as kept in a draft: a PNG, or an APNG for an animation.
pub fn save_source(src: &Source) -> Vec<u8> {
    let frames: Vec<(&RgbaImage, u32)> = src.frames.iter().map(|f| (&f.image, f.delay_ms)).collect();
    encode_png_rgba(&frames, src.animated(), png::Compression::Fast)
}

/// A kept working copy back (already the right way up and size).
pub fn load_source(bytes: &[u8]) -> Result<Source, MakerError> {
    if image_format(bytes) == Some(ImageFormat::Apng) {
        let d = image::codecs::png::PngDecoder::new(Cursor::new(bytes)).map_err(unreadable)?;
        let frames = d.apng().map_err(unreadable)?.into_frames().collect_frames().map_err(unreadable)?;
        return Ok(Source {
            frames: frames
                .into_iter()
                .map(|f| {
                    let (n, d) = f.delay().numer_denom_ms();
                    SourceFrame { delay_ms: if d == 0 { 100 } else { n / d }, image: f.into_buffer() }
                })
                .collect(),
        });
    }
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).map_err(unreadable)?;
    Ok(Source { frames: vec![SourceFrame { image: img.to_rgba8(), delay_ms: 0 }] })
}

/// The picture itself (its first frame, at most 1024 px), cut out if it
/// is, as a PNG: what a square is chosen from.
pub fn picture_png(src: &Source, mask: Option<&Mask>, cutout: bool) -> Vec<u8> {
    let (w, h) = (src.width(), src.height());
    let mask = mask.filter(|_| cutout && !src.animated()).map(|m| m.at(w, h));
    let img = fit_within(masked(&src.frames[0].image, mask.as_ref()), 1024);
    encode_png_rgba(&[(&img, 0)], false, png::Compression::Fast)
}

/// `img` scaled to `w` × `h` with its colours premultiplied, so transparent
/// pixels don't darken the edges.
pub(crate) fn resize_premultiplied(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    if img.dimensions() == (w, h) {
        return img.clone();
    }
    let pre = Rgba32FImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b, a] = img.get_pixel(x, y).0;
        let a = a as f32 / 255.0;
        Rgba([r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a])
    });
    let out = image::imageops::resize(&pre, w, h, image::imageops::FilterType::CatmullRom);
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    RgbaImage::from_fn(w, h, |x, y| {
        let [r, g, b, a] = out.get_pixel(x, y).0;
        let a = a.clamp(0.0, 1.0);
        if a < 0.5 / 255.0 {
            Rgba([0, 0, 0, 0])
        } else {
            Rgba([to8(r / a), to8(g / a), to8(b / a), to8(a)])
        }
    })
}

/// The pixels with the mask applied (if cut out).
fn masked(img: &RgbaImage, mask: Option<&GrayImage>) -> RgbaImage {
    let mut img = img.clone();
    if let Some(m) = mask {
        for (p, a) in img.pixels_mut().zip(m.pixels()) {
            p.0[3] = ((p.0[3] as u32 * a.0[0] as u32 + 127) / 255) as u8;
        }
    }
    img
}

/// The box around what's solid enough to be the subject, over every frame:
/// (left, top, width, height), or None if nothing is.
fn subject_box(frames: &[RgbaImage]) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for f in frames {
        for (x, y, p) in f.enumerate_pixels() {
            if p.0[3] >= SUBJECT {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0 <= x1).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// The outline's width on a sticker `side` px wide.
pub fn outline_width(side: u32) -> u32 {
    (OUTLINE * side).div_ceil(SIZE).max(1)
}

/// The room left around the picture: the padding, and the outline's width.
fn margin(edit: &StickerEdit, side: u32) -> u32 {
    let pad = (edit.padding.clamp(0.0, PADDING_MAX) * side as f32).round() as u32;
    pad + if edit.outline { outline_width(side) } else { 0 }
}

/// The sticker's frames at `side` × `side`, each with its time (a still
/// has one): masked if cut out, framed, padded, scaled and outlined.
pub fn compose(src: &Source, mask: Option<&Mask>, edit: &StickerEdit, side: u32) -> Vec<(RgbaImage, u32)> {
    let side = side.clamp(MIN_SIDE, SIZE);
    let (w, h) = (src.width(), src.height());
    let mask = mask.filter(|_| edit.cutout && !src.animated()).map(|m| m.at(w, h));
    let frames: Vec<RgbaImage> = src.frames.iter().map(|f| masked(&f.image, mask.as_ref())).collect();
    let (rx, ry, rw, rh) = match edit.frame {
        Frame::Whole => (0, 0, w, h),
        Frame::Subject => subject_box(&frames).unwrap_or((0, 0, w, h)),
        Frame::Square { crop } => {
            let (l, t, s) = crop.unwrap_or_else(|| crate::my_profile::SquareCrop::centred(w, h)).pixels(w, h);
            (l, t, s, s)
        }
    };
    let inner = side.saturating_sub(2 * margin(edit, side)).max(1) as f64;
    let scale = inner / rw.max(rh) as f64;
    let (dw, dh) = (((rw as f64 * scale).round() as u32).clamp(1, side), ((rh as f64 * scale).round() as u32).clamp(1, side));
    let (dx, dy) = ((side - dw) / 2, (side - dh) / 2);
    frames
        .iter()
        .zip(&src.frames)
        .map(|(f, s)| {
            let region = image::imageops::crop_imm(f, rx, ry, rw, rh).to_image();
            let placed = resize_premultiplied(&region, dw, dh);
            let mut canvas = RgbaImage::new(side, side);
            image::imageops::replace(&mut canvas, &placed, dx as i64, dy as i64);
            if edit.outline {
                canvas = outlined(&canvas, outline_width(side) as f64);
            }
            for p in canvas.pixels_mut() {
                if p.0[3] == 0 {
                    p.0 = [0, 0, 0, 0];
                }
            }
            (canvas, s.delay_ms)
        })
        .collect()
}

/// One line of the exact Euclidean distance transform (Felzenszwalb and
/// Huttenlocher): `f` squared distances in, `out` the lower envelope.
fn edt_line(f: &[f64], out: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    const BIG: f64 = 1e20;
    let n = f.len();
    let mut k = 0usize;
    v[0] = 0;
    z[0] = -BIG;
    z[1] = BIG;
    let meet = |q: usize, p: usize| ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
    for q in 1..n {
        let mut s = meet(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = meet(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = BIG;
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let d = q as f64 - v[k] as f64;
        *o = d * d + f[v[k]];
    }
}

/// The picture over a white outline `r` px wide around its solid parts,
/// as Signal's and Telegram's stickers often have. The outline's edge is
/// smoothed by its distance, so it doesn't step.
pub(crate) fn outlined(img: &RgbaImage, r: f64) -> RgbaImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut d: Vec<f64> = img.pixels().map(|p| if p.0[3] >= SOLID { 0.0 } else { 1e20 }).collect();
    let n = w.max(h);
    let (mut f, mut out, mut v, mut z) = (vec![0.0; n], vec![0.0; n], vec![0usize; n], vec![0.0; n + 1]);
    for x in 0..w {
        for y in 0..h {
            f[y] = d[y * w + x];
        }
        edt_line(&f[..h], &mut out[..h], &mut v, &mut z);
        for y in 0..h {
            d[y * w + x] = out[y];
        }
    }
    for y in 0..h {
        f[..w].copy_from_slice(&d[y * w..(y + 1) * w]);
        edt_line(&f[..w], &mut out[..w], &mut v, &mut z);
        d[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let p = img.get_pixel(x, y).0;
        let o = (r + 0.5 - d[y as usize * w + x as usize].sqrt()).clamp(0.0, 1.0) as f32;
        let a = p[3] as f32 / 255.0;
        let out_a = a + o * (1.0 - a);
        if out_a <= 0.0 {
            return Rgba([0, 0, 0, 0]);
        }
        let c = |v: u8| ((v as f32 * a + 255.0 * o * (1.0 - a)) / out_a).round().clamp(0.0, 255.0) as u8;
        Rgba([c(p[0]), c(p[1]), c(p[2]), (out_a * 255.0).round() as u8])
    })
}

/// A sticker's first frame at `side`, as a PNG (quick to make: for the
/// editor's live preview).
pub fn preview_png(src: &Source, mask: Option<&Mask>, edit: &StickerEdit, side: u32) -> Vec<u8> {
    let mut first = src.clone();
    first.frames.truncate(1);
    let frames = compose(&first, mask, edit, side);
    encode_png_rgba(&[(&frames[0].0, 0)], false, png::Compression::Fast)
}

/// A finished sticker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub format: ImageFormat,
    pub side: u32,
}

/// The sticker Signal gets: [`compose`]d at 512 and encoded under
/// [`MAX_BYTES`]; an animation that won't fit is made smaller until it does.
pub fn render(src: &Source, mask: Option<&Mask>, edit: &StickerEdit) -> Result<Encoded, MakerError> {
    if !src.animated() {
        let frames = compose(src, mask, edit, SIZE);
        let bytes = encode_still(&frames[0].0)?;
        return Ok(Encoded { format: image_format(&bytes).unwrap_or(ImageFormat::Png), bytes, side: SIZE });
    }
    for side in [512, 448, 384, 320, 256, 192, 160, 128, 96, 64] {
        let frames = compose(src, mask, edit, side);
        if let Some(bytes) = encode_animation(&frames) {
            return Ok(Encoded { bytes, format: ImageFormat::Apng, side });
        }
    }
    Err(MakerError::AnimationTooBig)
}

fn webp_lossless(img: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .encode(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)
        .expect("in memory");
    out
}

/// A still under the limit: lossless WebP, else 256 colours as WebP or an
/// indexed PNG, whichever is smaller.
pub fn encode_still(img: &RgbaImage) -> Result<Vec<u8>, MakerError> {
    let full = webp_lossless(img);
    if full.len() <= MAX_BYTES {
        return Ok(full);
    }
    let q = Quantized::of(&[img]).dithered(img);
    let webp = webp_lossless(&q.rgba(0));
    let png = q.png(&[0], png::Compression::High);
    let best = if webp.len() <= png.len() { webp } else { png };
    if best.len() > MAX_BYTES {
        return Err(MakerError::TooBig);
    }
    Ok(best)
}

/// An animation as an APNG under the limit (all colours, then 256 shared
/// by every frame), or None if it won't fit at this size.
fn encode_animation(frames: &[(RgbaImage, u32)]) -> Option<Vec<u8>> {
    // All colours: the bridge's encoder for Discord's animated emoji.
    let (w, h) = frames[0].0.dimensions();
    let timed: Vec<(&[u8], u16)> = frames.iter().map(|(f, d)| (f.as_raw().as_slice(), (*d).clamp(10, u16::MAX as u32) as u16)).collect();
    let full = crate::png::encode_apng_timed(w, h, &timed);
    if full.len() <= MAX_BYTES {
        return Some(full);
    }
    let imgs: Vec<&RgbaImage> = frames.iter().map(|(f, _)| f).collect();
    let q = Quantized::of(&imgs);
    let delays: Vec<u32> = frames.iter().map(|(_, d)| *d).collect();
    let indexed = q.png(&delays, png::Compression::High);
    (indexed.len() <= MAX_BYTES).then_some(indexed)
}

/// RGBA frames as a PNG, or an APNG that loops forever.
fn encode_png_rgba(frames: &[(&RgbaImage, u32)], animated: bool, level: png::Compression) -> Vec<u8> {
    let (w, h) = frames[0].0.dimensions();
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(level);
    if animated {
        e.set_animated(frames.len() as u32, 0).expect("frames");
    }
    let mut wr = e.write_header().expect("in memory");
    for (img, delay) in frames {
        if animated {
            set_frame(&mut wr, *delay);
        }
        wr.write_image_data(img.as_raw()).expect("in memory");
    }
    wr.finish().expect("in memory");
    out
}

fn set_frame<W: std::io::Write>(wr: &mut png::Writer<W>, delay_ms: u32) {
    let ms = delay_ms.clamp(10, 65_535) as u16;
    wr.set_frame_delay(ms, 1000).expect("animated");
    wr.set_blend_op(png::BlendOp::Source).expect("animated");
    wr.set_dispose_op(png::DisposeOp::None).expect("animated");
}

/// Frames reduced to one palette of at most 256 colours (with alpha).
struct Quantized {
    nq: color_quant::NeuQuant,
    palette: Vec<[u8; 4]>,
    /// A palette index per pixel, per frame.
    frames: Vec<Vec<u8>>,
    width: u32,
    height: u32,
}

impl Quantized {
    fn of(frames: &[&RgbaImage]) -> Quantized {
        let (width, height) = frames[0].dimensions();
        let all: Vec<u8> = frames.iter().flat_map(|f| f.as_raw().iter().copied()).collect();
        // NeuQuant samples every `fac`th pixel: about 26k samples at 512².
        let fac = ((all.len() / 4) / 26_000).clamp(1, 30) as i32;
        let nq = color_quant::NeuQuant::new(fac, 256, &all);
        let palette: Vec<[u8; 4]> = nq.color_map_rgba().chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        // Fully transparent pixels share one entry, whatever their colour.
        let clear = palette.iter().position(|c| c[3] == 0);
        let index = |p: &[u8]| -> u8 {
            match clear {
                Some(i) if p[3] == 0 => i as u8,
                _ => nq.index_of(p) as u8,
            }
        };
        let frames = frames.iter().map(|f| f.as_raw().chunks(4).map(index).collect()).collect();
        Quantized { nq, palette, frames, width, height }
    }

    /// A still's indices again, Floyd–Steinberg dithered, so a photo's
    /// smooth shades don't band. Only colour carries error, and only
    /// between solid pixels; an animation isn't dithered (it would shimmer).
    fn dithered(mut self, img: &RgbaImage) -> Quantized {
        let (w, h) = (self.width as usize, self.height as usize);
        let clear = self.palette.iter().position(|c| c[3] == 0);
        // Error in sixteenths, this row and the next, one pixel of room each side.
        let mut err = vec![[0i32; 3]; (w + 2) * 2];
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            let (cur, next) = ((y % 2) * (w + 2), ((y + 1) % 2) * (w + 2));
            err[next..next + w + 2].fill([0; 3]);
            for x in 0..w {
                let p = img.get_pixel(x as u32, y as u32).0;
                if let (Some(i), 0) = (clear, p[3]) {
                    out.push(i as u8);
                    continue;
                }
                let e = err[cur + x + 1];
                let c = [0, 1, 2].map(|k| (p[k] as i32 + e[k] / 16).clamp(0, 255));
                let i = self.nq.index_of(&[c[0] as u8, c[1] as u8, c[2] as u8, p[3]]);
                out.push(i as u8);
                if p[3] < SOLID {
                    continue;
                }
                let q = self.palette[i];
                for k in 0..3 {
                    let d = c[k] - q[k] as i32;
                    err[cur + x + 2][k] += d * 7;
                    err[next + x][k] += d * 3;
                    err[next + x + 1][k] += d * 5;
                    err[next + x + 2][k] += d;
                }
            }
        }
        self.frames = vec![out];
        self
    }

    fn rgba(&self, frame: usize) -> RgbaImage {
        let px: Vec<u8> = self.frames[frame].iter().flat_map(|&i| self.palette[i as usize]).collect();
        RgbaImage::from_raw(self.width, self.height, px).expect("size")
    }

    /// An indexed PNG (one frame) or APNG (with these delays).
    fn png(&self, delays: &[u32], level: png::Compression) -> Vec<u8> {
        let animated = self.frames.len() > 1;
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, self.width, self.height);
        e.set_color(png::ColorType::Indexed);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(level);
        e.set_palette(self.palette.iter().flat_map(|c| [c[0], c[1], c[2]]).collect::<Vec<u8>>());
        e.set_trns(self.palette.iter().map(|c| c[3]).collect::<Vec<u8>>());
        if animated {
            e.set_animated(self.frames.len() as u32, 0).expect("frames");
        }
        let mut wr = e.write_header().expect("in memory");
        for (i, f) in self.frames.iter().enumerate() {
            if animated {
                set_frame(&mut wr, delays.get(i).copied().unwrap_or(100));
            }
            wr.write_image_data(f).expect("in memory");
        }
        wr.finish().expect("in memory");
        out
    }
}

/// What a finished sticker file is, as Signal's rules see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickerInfo {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

/// Check a finished sticker against Signal's rules (its sticker creator's):
/// PNG, APNG or WebP; square, 10 to 512 px; at most 300 KB; an APNG loops
/// forever.
pub fn check_sticker(bytes: &[u8]) -> Result<StickerInfo, MakerError> {
    let format = match image_format(bytes) {
        Some(ImageFormat::AnimatedWebp) => return Err(MakerError::AnimatedWebp),
        Some(f) => f,
        None => return Err(MakerError::NotStickerFormat),
    };
    if bytes.len() > MAX_BYTES {
        return Err(MakerError::TooBig);
    }
    let img = image::load_from_memory(bytes).map_err(unreadable)?;
    let (width, height) = (img.width(), img.height());
    if width != height {
        return Err(MakerError::NotSquare);
    }
    if !(MIN_SIDE..=SIZE).contains(&width) {
        return Err(MakerError::WrongSize);
    }
    if format == ImageFormat::Apng && apng_plays(bytes) != Some(0) {
        return Err(MakerError::MustLoop);
    }
    Ok(StickerInfo { format, width, height, bytes: bytes.len() })
}

/// An APNG's play count (0: forever), from its acTL chunk.
fn apng_plays(b: &[u8]) -> Option<u32> {
    let mut i = 8;
    while i + 8 <= b.len() {
        let len = u32::from_be_bytes(b[i..i + 4].try_into().ok()?) as usize;
        if &b[i + 4..i + 8] == b"acTL" {
            return Some(u32::from_be_bytes(b.get(i + 12..i + 16)?.try_into().ok()?));
        }
        i = i.checked_add(12 + len)?;
    }
    None
}

/// A decoded frame as a still image (for tests and the apps' thumbnails).
pub fn first_frame(bytes: &[u8]) -> Result<RgbaImage, MakerError> {
    Ok(image::load_from_memory(bytes).map_err(unreadable)?.to_rgba8())
}

impl From<DynamicImage> for Source {
    fn from(img: DynamicImage) -> Source {
        Source { frames: vec![SourceFrame { image: img.to_rgba8(), delay_ms: 0 }] }
    }
}
