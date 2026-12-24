//! A camera's frame, in whichever way it packs one, as the pixels we send
//! and show (pixels.rs). The same code reads V4L2's frames on Linux and
//! Media Foundation's on Windows, so what's tried on one is what the other
//! runs. The bytes are the device's: every size is checked against how
//! many there are, and a frame cut short is no frame.

use crate::pixels::{self, Pixels, MAX_H, MAX_W};
use guild_core::capture::CameraFormat;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// No camera's picture is wider or higher; a frame that says so is junk.
const SIDE: usize = 8192;

/// `src`, a `w`×`h` picture whose rows are `stride` bytes apart (of its
/// first plane; 0 when tightly packed), in `format`. `full`: its Y, U and
/// V use all of 0-255, not video's 16-235. Raw formats come out as NV12
/// in video's range with even sides, as WebRTC takes it, JPEG and BGRx as
/// BGRA; nothing bigger than what we send.
pub fn unpack(format: CameraFormat, w: usize, h: usize, stride: usize, full: bool, src: &[u8]) -> Option<Pixels> {
    if !(2..=SIDE).contains(&w) || !(2..=SIDE).contains(&h) {
        return None;
    }
    let row = match format {
        CameraFormat::Nv12 | CameraFormat::I420 => w,
        CameraFormat::Yuyv => w.div_ceil(2) * 4,
        CameraFormat::Bgrx => w * 4,
        CameraFormat::Mjpg => return jpeg(w, h, src),
    };
    let stride = if stride == 0 { row } else { stride };
    if stride < row || stride > SIDE * 8 {
        return None;
    }
    let (w2, h2) = (w & !1, h & !1);
    let planes = match format {
        CameraFormat::Bgrx => {
            let src = src.get(..stride * (h - 1) + w * 4)?;
            let (w, h, mut px) = pixels::shrink4(src, w, h, stride, MAX_W, MAX_H);
            pixels::opaque(&mut px);
            return Some(Pixels::Bgra { w: w as u32, h: h as u32, px });
        }
        CameraFormat::Nv12 => {
            // The interleaved plane's rows are as long as the first's, one
            // pair more where the width is odd.
            let (y, uv) = src.split_at_checked(stride * h)?;
            uv.get(..stride * (h2 / 2 - 1) + w2)?;
            pixels::tight_nv12(y, stride, uv, stride, w2, h2)
        }
        CameraFormat::I420 => i420(w2, h, h2, stride, src)?,
        CameraFormat::Yuyv => {
            src.get(..stride * (h2 - 1) + w2 * 2)?;
            yuyv(w2, h2, stride, src)
        }
        CameraFormat::Mjpg => return None,
    };
    let mut px = planes;
    if full {
        to_video_range(&mut px, w2 * h2);
    }
    if w2 > MAX_W || h2 > MAX_H {
        let step = w2.div_ceil(MAX_W).max(h2.div_ceil(MAX_H));
        let (w, h, px) = pixels::nv12_to_bgra(&px, w2, h2, step, false);
        let (w, h, px) = pixels::shrink4(&px, w, h, w * 4, MAX_W, MAX_H);
        return Some(Pixels::Bgra { w: w as u32, h: h as u32, px });
    }
    Some(Pixels::Nv12 { w: w2 as u32, h: h2 as u32, px, full: false })
}

/// Y, U and V in planes of their own (`h` rows of Y in the source, `h2`
/// wanted) as NV12.
fn i420(w: usize, h: usize, h2: usize, stride: usize, src: &[u8]) -> Option<Vec<u8>> {
    let (cs, ch) = (stride.div_ceil(2), h.div_ceil(2));
    let (y, rest) = src.split_at_checked(stride * h)?;
    let (u, v) = rest.split_at_checked(cs * ch)?;
    v.get(..cs * (h2 / 2 - 1) + w / 2)?;
    let mut out = Vec::with_capacity(w * h2 * 3 / 2);
    for r in 0..h2 {
        out.extend_from_slice(&y[r * stride..r * stride + w]);
    }
    for r in 0..h2 / 2 {
        let (u, v) = (&u[r * cs..r * cs + w / 2], &v[r * cs..r * cs + w / 2]);
        out.extend(u.iter().zip(v).flat_map(|(u, v)| [*u, *v]));
    }
    Some(out)
}

/// Y U Y V as NV12: each U and V is the mean of two rows'. `src` has every
/// row whole.
fn yuyv(w: usize, h: usize, stride: usize, src: &[u8]) -> Vec<u8> {
    let row = |r: usize| &src[r * stride..r * stride + w * 2];
    let mut out = Vec::with_capacity(w * h * 3 / 2);
    for r in 0..h {
        out.extend(row(r).chunks_exact(2).map(|p| p[0]));
    }
    for r in (0..h).step_by(2) {
        let (a, b) = (row(r), row(r + 1));
        out.extend(a.chunks_exact(2).zip(b.chunks_exact(2)).map(|(a, b)| (u16::from(a[1]) + u16::from(b[1])).div_ceil(2) as u8));
    }
    out
}

/// NV12 (`luma` bytes of Y first) from 0-255 to video's range.
fn to_video_range(px: &mut [u8], luma: usize) {
    let (y, uv) = px.split_at_mut(luma);
    for v in y {
        *v = (16 + (u32::from(*v) * 219 + 127) / 255) as u8;
    }
    for v in uv {
        *v = (16 + (u32::from(*v) * 224 + 127) / 255) as u8;
    }
}

/// A camera's JPEG, by the decoder GPUI's pictures use (zune-jpeg, Rust),
/// at the size the camera was set to and no bigger. Cameras may leave out
/// the Huffman tables every Motion JPEG shares; the decoder fills those in
/// for files marked as an AVI's frames, so ours says it's one.
fn jpeg(w: usize, h: usize, src: &[u8]) -> Option<Pixels> {
    const AVI_FRAME: [u8; 11] = [0xFF, 0xD8, 0xFF, 0xE0, 0, 7, b'A', b'V', b'I', b'1', 0];
    let rest = src.strip_prefix(&[0xFF, 0xD8])?;
    // Whole only if it has its end, after which a driver may leave zeros.
    let end = rest.iter().rposition(|b| *b != 0)?;
    if rest[..=end].last() != Some(&0xD9) || end == 0 || rest[end - 1] != 0xFF {
        return None;
    }
    let mut file = Vec::with_capacity(AVI_FRAME.len() + end + 1);
    file.extend_from_slice(&AVI_FRAME);
    file.extend_from_slice(&rest[..=end]);
    // Some pad their picture to whole blocks of 16.
    let options = DecoderOptions::new_fast()
        .set_max_width(w.next_multiple_of(16))
        .set_max_height(h.next_multiple_of(16))
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let decoded = std::panic::catch_unwind(move || {
        let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(file), options);
        let px = d.decode().ok()?;
        let i = d.info()?;
        Some((usize::from(i.width), usize::from(i.height), px))
    });
    let (jw, jh, px) = decoded.ok()??;
    let (w, h) = (w.min(jw), h.min(jh));
    if w < 2 || h < 2 || px.len() < jw * jh * 4 {
        return None;
    }
    let (w, h, px) = pixels::shrink4(&px, w, h, jw * 4, MAX_W, MAX_H);
    Some(Pixels::Bgra { w: w as u32, h: h as u32, px })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// The test picture's corners: red, green, blue and white.
    pub const CORNERS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];

    /// Y, U and V (BT.601, video's range or full) of a colour.
    pub fn yuv([r, g, b]: [u8; 3], full: bool) -> [u8; 3] {
        let (r, g, b) = (f64::from(r), f64::from(g), f64::from(b));
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let (u, v) = ((b - y) * 0.564, (r - y) * 0.713);
        let (ys, cs, y0) = if full { (1., 1., 0.) } else { (219. / 255., 224. / 255., 16.) };
        [(y0 + y * ys).round() as u8, (128. + u * cs).round().clamp(0., 255.) as u8, (128. + v * cs).round().clamp(0., 255.) as u8]
    }

    fn colour_at(x: usize, y: usize, w: usize, h: usize) -> [u8; 3] {
        CORNERS[usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2)]
    }

    /// The test picture packed as a camera would, its rows `stride` apart
    /// with 0xEE between them, which must never show.
    pub fn packed(format: CameraFormat, w: usize, h: usize, stride: usize, full: bool) -> Vec<u8> {
        let c = |x: usize, y: usize| colour_at(x.min(w - 1), y.min(h - 1), w, h);
        let at = |x: usize, y: usize| yuv(c(x, y), full);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        match format {
            CameraFormat::Yuyv => {
                let mut out = vec![0xEE; stride * h];
                for y in 0..h {
                    for x in 0..cw {
                        let (a, b) = (at(x * 2, y), at(x * 2 + 1, y));
                        out[y * stride + x * 4..][..4].copy_from_slice(&[a[0], a[1], b[0], a[2]]);
                    }
                }
                out
            }
            CameraFormat::Bgrx => {
                let mut out = vec![0xEE; stride * h];
                for y in 0..h {
                    for x in 0..w {
                        let [r, g, b] = c(x, y);
                        // The spare byte is 0, as screens and cameras leave it.
                        out[y * stride + x * 4..][..4].copy_from_slice(&[b, g, r, 0]);
                    }
                }
                out
            }
            CameraFormat::Nv12 | CameraFormat::I420 => {
                let mut out = vec![0xEE; stride * h];
                for y in 0..h {
                    for x in 0..w {
                        out[y * stride + x] = at(x, y)[0];
                    }
                }
                let one = |which: usize, step: usize, stride: usize, from: usize, out: &mut Vec<u8>| {
                    for y in 0..ch {
                        for x in 0..cw {
                            out[from + y * stride + x * step] = at(x * 2, y * 2)[which];
                        }
                    }
                };
                let y_len = out.len();
                if format == CameraFormat::Nv12 {
                    out.resize(y_len + stride.max(cw * 2) * ch, 0xEE);
                    one(1, 2, stride, y_len, &mut out);
                    one(2, 2, stride, y_len + 1, &mut out);
                } else {
                    let cs = stride.div_ceil(2);
                    out.resize(y_len + 2 * cs * ch, 0xEE);
                    one(1, 1, cs, y_len, &mut out);
                    one(2, 1, cs, y_len + cs * ch, &mut out);
                }
                out
            }
            CameraFormat::Mjpg => JPEG.to_vec(),
        }
    }

    /// The test picture as JPEG, 64×48 (ffmpeg's mjpeg encoder, whose
    /// tables are the standard ones).
    pub const JPEG: &[u8] = include_bytes!("corners.jpg");

    /// A frame as BGRA, whichever way it came out.
    pub fn bgra(p: &Pixels) -> (usize, usize, Vec<u8>) {
        match p {
            Pixels::Bgra { w, h, px } => (*w as usize, *h as usize, px.clone()),
            Pixels::Nv12 { w, h, px, full } => pixels::nv12_to_bgra(px, *w as usize, *h as usize, 1, *full),
        }
    }

    /// Each corner's middle is its colour, and see-through nowhere.
    pub fn assert_corners(p: &Pixels, what: &str) {
        let (w, h, px) = bgra(p);
        assert_eq!(px.len(), w * h * 4, "{what}");
        assert!(px.chunks_exact(4).all(|p| p[3] == 255), "{what}: see-through");
        for (i, want) in CORNERS.iter().enumerate() {
            let (x, y) = (w / 4 + (i % 2) * w / 2, h / 4 + (i / 2) * h / 2);
            let p = &px[(y * w + x) * 4..][..4];
            let got = [p[2], p[1], p[0]];
            assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(*b) <= 12), "{what}: corner {i} is {got:?}, not {want:?}");
        }
    }

    const RAW: [CameraFormat; 4] = [CameraFormat::Nv12, CameraFormat::I420, CameraFormat::Yuyv, CameraFormat::Bgrx];

    fn tight(format: CameraFormat, w: usize) -> usize {
        match format {
            CameraFormat::Yuyv => w.div_ceil(2) * 4,
            CameraFormat::Bgrx => w * 4,
            _ => w,
        }
    }

    #[test]
    fn every_format_keeps_its_colours() {
        for f in RAW {
            for full in [false, true] {
                for pad in [0, 2, 38] {
                    let stride = tight(f, 64) + pad;
                    let src = packed(f, 64, 48, stride, full);
                    let p = unpack(f, 64, 48, stride, full, &src).unwrap_or_else(|| panic!("{f:?}"));
                    assert_corners(&p, &format!("{f:?} full={full} padded by {pad}"));
                }
            }
            // A stride of 0 is a tight one.
            assert_corners(&unpack(f, 64, 48, 0, false, &packed(f, 64, 48, tight(f, 64), false)).unwrap(), "tight");
        }
    }

    #[test]
    fn odd_sizes_come_out_even() {
        for f in RAW {
            let stride = tight(f, 63) + 1;
            let stride = if f == CameraFormat::Yuyv { stride + 3 } else { stride };
            let src = packed(f, 63, 47, stride, false);
            let p = unpack(f, 63, 47, stride, false, &src).unwrap_or_else(|| panic!("{f:?}"));
            let (w, h, _) = bgra(&p);
            assert_eq!((w, h), (62, 46), "{f:?}");
            assert_corners(&p, &format!("{f:?} odd"));
        }
    }

    #[test]
    fn a_frame_cut_short_is_none() {
        for f in RAW {
            let stride = tight(f, 64) + 6;
            let src = packed(f, 64, 48, stride, false);
            for keep in [0, 1, stride, src.len() / 2, src.len() - stride - 1] {
                assert!(unpack(f, 64, 48, stride, false, &src[..keep]).is_none(), "{f:?} with {keep} of {}", src.len());
            }
            // Rows that overlap, and sizes no camera has.
            assert!(unpack(f, 64, 48, tight(f, 64) - 2, false, &src).is_none());
            assert!(unpack(f, 100_000, 48, 0, false, &src).is_none());
            assert!(unpack(f, 0, 0, 0, false, &src).is_none());
        }
    }

    #[test]
    fn nothing_bigger_than_we_send() {
        for f in RAW {
            let (w, h) = (3840, 2160);
            let p = unpack(f, w, h, 0, false, &packed(f, w, h, tight(f, w), false)).unwrap();
            let (w, h, _) = bgra(&p);
            assert_eq!((w, h), (1920, 1080), "{f:?}");
            assert_corners(&p, &format!("4K {f:?}"));
        }
    }

    /// `JPEG` without the segments whose marker is `gone`.
    fn without(gone: u8) -> Vec<u8> {
        let (mut out, mut i) = (JPEG[..2].to_vec(), 2);
        while JPEG[i + 1] != 0xDA {
            let len = 2 + usize::from(u16::from_be_bytes([JPEG[i + 2], JPEG[i + 3]]));
            if JPEG[i + 1] != gone {
                out.extend_from_slice(&JPEG[i..i + len]);
            }
            i += len;
        }
        out.extend_from_slice(&JPEG[i..]);
        out
    }

    #[test]
    fn a_jpeg_with_and_without_its_tables() {
        let f = CameraFormat::Mjpg;
        assert_corners(&unpack(f, 64, 48, 0, false, JPEG).unwrap(), "whole");
        let bare = without(0xC4);
        assert!(bare.len() < JPEG.len(), "it had tables to leave out");
        assert_corners(&unpack(f, 64, 48, 0, false, &bare).unwrap(), "no Huffman tables");
        // The driver's buffer, longer than the frame.
        let mut padded = JPEG.to_vec();
        padded.resize(JPEG.len() + 500, 0);
        assert_corners(&unpack(f, 64, 48, 0, false, &padded).unwrap(), "zeros after it");
    }

    #[test]
    fn a_bad_jpeg_is_no_frame() {
        let f = CameraFormat::Mjpg;
        for keep in [0, 1, 2, 3, 20, JPEG.len() / 2, JPEG.len() - 2] {
            assert!(unpack(f, 64, 48, 0, false, &JPEG[..keep]).is_none(), "{keep} bytes");
        }
        // Bigger than the camera was set to: not decoded.
        assert!(unpack(f, 32, 24, 0, false, JPEG).is_none());
        // Cut short, with an end put on it: whatever the decoder makes of
        // it, it's no panic and no wrong size.
        let mut stump = JPEG[..JPEG.len() / 2].to_vec();
        stump.extend_from_slice(&[0xFF, 0xD9]);
        let _ = unpack(f, 64, 48, 0, false, &stump).map(|p| assert_eq!(bgra(&p).2.len(), 64 * 48 * 4));
        // Every byte wrong in turn.
        for i in 2..JPEG.len() - 2 {
            let mut bad = JPEG.to_vec();
            bad[i] ^= 0x5A;
            if let Some(p) = unpack(f, 64, 48, 0, false, &bad) {
                let (w, h, px) = bgra(&p);
                assert!(w <= 64 && h <= 48 && px.len() == w * h * 4);
            }
        }
    }
}
