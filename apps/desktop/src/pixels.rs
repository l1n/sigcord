//! Pixel shuffling for call video: shrinking captured frames, NV12 to
//! BGRA, and the BGRA order GPUI draws in.

/// The biggest frame we send of a screen (bigger ones are shrunk).
#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
pub const MAX_W: usize = 1920;
#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
pub const MAX_H: usize = 1080;

/// A captured frame, tightly packed.
#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
#[derive(Clone, PartialEq)]
pub enum Pixels {
    /// 4 bytes a pixel: B, G, R, A.
    Bgra { w: u32, h: u32, px: Vec<u8> },
    /// The Y plane, then the half-size interleaved U/V plane. `full`: full
    /// range (else video range).
    Nv12 { w: u32, h: u32, px: Vec<u8>, full: bool },
}

/// 4-byte pixels shrunk (nearest pixel, whole steps) to fit `max_w`×`max_h`,
/// tightly packed; even sizes, as encoders like.
#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
pub fn shrink4(src: &[u8], w: usize, h: usize, stride: usize, max_w: usize, max_h: usize) -> (usize, usize, Vec<u8>) {
    let step = w.div_ceil(max_w.max(1)).max(h.div_ceil(max_h.max(1))).max(1);
    let (w2, h2) = (((w / step) & !1).max(2).min(w), ((h / step) & !1).max(2).min(h));
    let mut out = Vec::with_capacity(w2 * h2 * 4);
    for y in 0..h2 {
        let row = &src[y * step * stride..];
        if step == 1 {
            out.extend_from_slice(&row[..w2 * 4]);
        } else {
            for x in 0..w2 {
                let i = x * step * 4;
                out.extend_from_slice(&row[i..i + 4]);
            }
        }
    }
    (w2, h2, out)
}

/// NV12 planes (with their row strides) as tightly packed NV12.
#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
pub fn tight_nv12(y: &[u8], y_stride: usize, uv: &[u8], uv_stride: usize, w: usize, h: usize) -> Vec<u8> {
    let cw = w.div_ceil(2) * 2;
    let ch = h.div_ceil(2);
    let mut out = Vec::with_capacity(w * h + cw * ch);
    for r in 0..h {
        out.extend_from_slice(&y[r * y_stride..r * y_stride + w]);
    }
    for r in 0..ch {
        out.extend_from_slice(&uv[r * uv_stride..r * uv_stride + cw]);
    }
    out
}

/// Tightly packed NV12 as BGRA, every `step`th pixel (BT.601).
pub fn nv12_to_bgra(px: &[u8], w: usize, h: usize, step: usize, full: bool) -> (usize, usize, Vec<u8>) {
    let step = step.max(1);
    let (w2, h2) = (w / step, h / step);
    let cw = w.div_ceil(2) * 2;
    let (ys, uvs) = px.split_at(w * h);
    let mut out = Vec::with_capacity(w2 * h2 * 4);
    for r in 0..h2 {
        let (sy, cy) = (r * step, (r * step) / 2);
        for c in 0..w2 {
            let sx = c * step;
            let y = ys[sy * w + sx] as i32;
            let ui = cy * cw + (sx / 2) * 2;
            let (u, v) = (uvs[ui] as i32 - 128, uvs[ui + 1] as i32 - 128);
            let (r8, g8, b8) = if full {
                (y + ((359 * v) >> 8), y - ((88 * u + 183 * v) >> 8), y + ((454 * u) >> 8))
            } else {
                let c = 298 * (y - 16);
                ((c + 409 * v + 128) >> 8, (c - 100 * u - 208 * v + 128) >> 8, (c + 516 * u + 128) >> 8)
            };
            out.extend_from_slice(&[b8.clamp(0, 255) as u8, g8.clamp(0, 255) as u8, r8.clamp(0, 255) as u8, 255]);
        }
    }
    (w2, h2, out)
}

/// 4-byte pixels, solid: cameras and screens leave their spare byte 0,
/// which would show as see-through.
#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
pub fn opaque(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        p[3] = 255;
    }
}

/// RGBA to BGRA (or back): red and blue change places.
pub fn swap_red_blue(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
}

/// Flipped left to right (our own camera, as a mirror shows it).
pub fn mirror4(px: &mut [u8], w: usize) {
    if w == 0 {
        return;
    }
    for row in px.chunks_exact_mut(w * 4) {
        for x in 0..w / 2 {
            let (a, b) = (x * 4, (w - 1 - x) * 4);
            for k in 0..4 {
                row.swap(a + k, b + k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn shrinking() {
        // 8×4, a stride with padding; each pixel's bytes are (x, y, 0, 255).
        let (w, h, stride) = (8, 4, 40);
        let mut src = vec![0u8; stride * h];
        for y in 0..h {
            for x in 0..w {
                src[y * stride + x * 4..y * stride + x * 4 + 4].copy_from_slice(&[x as u8, y as u8, 0, 255]);
            }
        }
        // Fits already: just the padding goes.
        let (w2, h2, px) = shrink4(&src, w, h, stride, 8, 4);
        assert_eq!((w2, h2, px.len()), (8, 4, 8 * 4 * 4));
        assert_eq!(&px[(1 * 8 + 3) * 4..(1 * 8 + 3) * 4 + 2], &[3, 1]);
        // Half: every other pixel and row.
        let (w2, h2, px) = shrink4(&src, w, h, stride, 4, 4);
        assert_eq!((w2, h2), (4, 2));
        assert_eq!(&px[(1 * 4 + 1) * 4..(1 * 4 + 1) * 4 + 2], &[2, 2]);
        // A 5K screen fits in 1920×1080.
        let (w, h) = (5120usize, 2880usize);
        let big = vec![7u8; w * h * 4];
        let (w2, h2, px) = shrink4(&big, w, h, w * 4, MAX_W, MAX_H);
        assert!(w2 <= MAX_W && h2 <= MAX_H && w2 % 2 == 0 && h2 % 2 == 0);
        assert_eq!(px.len(), w2 * h2 * 4);
    }

    #[test]
    fn nv12_colours() {
        // 2×2 of one colour: video-range white, black, and pure-ish red.
        let one = |y: u8, u: u8, v: u8, full: bool| {
            let px = vec![y, y, y, y, u, v];
            let (_, _, out) = nv12_to_bgra(&px, 2, 2, 1, full);
            [out[0], out[1], out[2]]
        };
        assert_eq!(one(235, 128, 128, false), [255, 255, 255]);
        assert_eq!(one(16, 128, 128, false), [0, 0, 0]);
        assert_eq!(one(255, 128, 128, true), [255, 255, 255]);
        let [b, g, r] = one(81, 90, 240, false);
        assert!(r > 240 && g < 20 && b < 20, "{r} {g} {b}");
        // Planes with padded rows pack tight.
        let y = [1, 2, 0, 3, 4, 0];
        let uv = [5, 6, 0];
        assert_eq!(tight_nv12(&y, 3, &uv, 3, 2, 2), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn swaps_and_mirrors() {
        let mut px = vec![1, 2, 3, 4, 5, 6, 7, 8];
        swap_red_blue(&mut px);
        assert_eq!(px, vec![3, 2, 1, 4, 7, 6, 5, 8]);
        mirror4(&mut px, 2);
        assert_eq!(px, vec![7, 6, 5, 8, 3, 2, 1, 4]);
    }
}
