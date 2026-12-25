//! Reactions drawn into our own video, as Google Meet does (a 1:1 call has
//! no reactions of its own, unlike a group call's): an emoji floats up from
//! the bottom of the picture and fades, for [`LIFE`]. It's in the pixels we
//! send, so whoever we call sees it in any app, and our preview shows it
//! too. The emoji is Twemoji's PNG, never a font.
//!
//! [`draw`] does the drawing: a pure function of a frame, what's live and
//! the time. A frame is RGBA, BGRA, NV12 or I420, each plane with its own
//! stride (a phone's pixel buffers pad their rows), and may be stored turned
//! (a phone's camera): the emoji goes in upright as the frame is shown.
//! [`composite`] is the same for a tightly packed, upright frame. [`Overlay`]
//! holds what's live, shared with the threads frames come from.
//!
//! The desktop draws with this (apps/desktop/src/video_reactions.rs), and so
//! does the iPhone, through guild-ffi (`sg_video_reactions_*`). Android's
//! VideoReactions.kt has the same motion.

// A browser's files and clocks (docs/design/web.md, The platform layer).
#[cfg(target_arch = "wasm32")]
extern crate web_std as std;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a reaction shows.
pub const LIFE: Duration = Duration::from_millis(2500);
/// At most this many at once (the oldest goes).
const MAX: usize = 6;
/// Across the picture, so ones close together don't sit on each other.
const LANES: [f32; 6] = [0.12, 0.62, 0.32, 0.82, 0.22, 0.72];

/// An emoji's picture: premultiplied RGBA.
pub struct Sprite {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Sprite {
    /// From straight (not premultiplied) RGBA, `w`×`h`.
    pub fn from_rgba(w: usize, h: usize, rgba: &[u8]) -> Option<Sprite> {
        if w == 0 || h == 0 || rgba.len() < w * h * 4 {
            return None;
        }
        let mut px = rgba[..w * h * 4].to_vec();
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
        Some(Sprite { w, h, px })
    }

    pub fn from_png(bytes: &[u8]) -> Option<Sprite> {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.to_rgba8();
        Sprite::from_rgba(img.width() as usize, img.height() as usize, img.as_raw())
    }

    /// Its width and height in pixels.
    pub fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }

    /// Its pixels, premultiplied RGBA.
    pub fn pixels(&self) -> &[u8] {
        &self.px
    }

    /// Premultiplied RGBA at (`x`, `y`) in its own pixels (their centres at
    /// +0.5), blended between the four nearest; transparent outside.
    fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let at = |xi: i64, yi: i64| -> [f32; 4] {
            if xi < 0 || yi < 0 || xi >= self.w as i64 || yi >= self.h as i64 {
                return [0.; 4];
            }
            let i = (yi as usize * self.w + xi as usize) * 4;
            [self.px[i] as f32, self.px[i + 1] as f32, self.px[i + 2] as f32, self.px[i + 3] as f32]
        };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
        let mut out = [0f32; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            out[k] = top + (bottom - top) * fy;
        }
        out
    }
}

/// One reaction under way.
#[derive(Clone)]
pub struct Reaction {
    pub sprite: Arc<Sprite>,
    pub start: Instant,
    /// Where across the picture it rises (0: left, 1: right).
    pub lane: f32,
}

/// Where a reaction is in a picture: its square's corner and side (in
/// pixels), and how opaque it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub left: f32,
    pub top: f32,
    pub side: f32,
    pub alpha: f32,
}

/// Where `r` is in a `w`×`h` picture at `now`: rising from the bottom
/// (fast, then slowing), swaying a little, fading in at once and out over
/// its last 30%. None before it starts and once it's over.
pub fn place(r: &Reaction, w: usize, h: usize, now: Instant) -> Option<Placed> {
    let age = now.checked_duration_since(r.start)?;
    if age >= LIFE || w < 2 || h < 2 {
        return None;
    }
    let p = age.as_secs_f32() / LIFE.as_secs_f32();
    let (w, h) = (w as f32, h as f32);
    let short = w.min(h);
    let side = (short * 0.22).max(8.).min(short).floor();
    let ease = 1. - (1. - p).powi(3);
    let sway = (p * std::f32::consts::TAU).sin() * side * 0.12;
    let left = (r.lane.clamp(0., 1.) * (w - side) + sway).clamp(0., w - side);
    let top = (h - side - side * 0.1 - h * 0.45 * ease).clamp(0., h - side);
    let alpha = (p / 0.08).min(1.) * if p < 0.7 { 1. } else { (1. - p) / 0.3 };
    Some(Placed { left, top, side, alpha })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba,
    Bgra,
    I420,
    Nv12,
}

/// A frame's planes, each with its stride (bytes from one row to the next).
/// NV12's and I420's chroma is half the size, rounded up.
pub enum Planes<'a> {
    Rgba { px: &'a mut [u8], stride: usize },
    Bgra { px: &'a mut [u8], stride: usize },
    /// Y, then U and V interleaved.
    Nv12 { y: &'a mut [u8], y_stride: usize, uv: &'a mut [u8], uv_stride: usize },
    I420 { y: &'a mut [u8], y_stride: usize, u: &'a mut [u8], u_stride: usize, v: &'a mut [u8], v_stride: usize },
}

impl Planes<'_> {
    /// Whether every plane holds a `w`×`h` picture at its stride.
    fn fit(&self, w: usize, h: usize) -> bool {
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        match self {
            Planes::Rgba { px, stride } | Planes::Bgra { px, stride } => w.checked_mul(4).is_some_and(|row| fits(px.len(), *stride, row, h)),
            Planes::Nv12 { y, y_stride, uv, uv_stride } => fits(y.len(), *y_stride, w, h) && fits(uv.len(), *uv_stride, cw * 2, ch),
            Planes::I420 { y, y_stride, u, u_stride, v, v_stride } => {
                fits(y.len(), *y_stride, w, h) && fits(u.len(), *u_stride, cw, ch) && fits(v.len(), *v_stride, cw, ch)
            }
        }
    }
}

/// Whether `len` bytes hold `rows` rows of `row` bytes, `stride` apart.
fn fits(len: usize, stride: usize, row: usize, rows: usize) -> bool {
    stride >= row && rows.checked_sub(1).and_then(|r| r.checked_mul(stride)).and_then(|n| n.checked_add(row)).is_some_and(|n| n <= len)
}

/// A frame to draw into, as it's stored.
pub struct Picture<'a> {
    pub w: usize,
    pub h: usize,
    pub planes: Planes<'a>,
    /// YUV in 0–255 (else video range, 16–235).
    pub full_range: bool,
    /// How far clockwise (0, 90, 180 or 270 degrees) the frame turns to be
    /// shown upright, as WebRTC's frames say: the emoji goes in upright as
    /// shown.
    pub rotation: u32,
}

/// Draw `live` into `pic` as they are at `now`; true if anything was. A
/// frame whose planes are too short (or strides too small) for its size,
/// or that's empty, is left alone.
pub fn draw(pic: Picture<'_>, live: &[Reaction], now: Instant) -> bool {
    let Picture { w, h, mut planes, full_range, rotation } = pic;
    if w == 0 || h == 0 || !planes.fit(w, h) {
        return false;
    }
    let turn = Turn::of(rotation);
    let (sw, sh) = turn.shown(w, h);
    let mut drew = false;
    for r in live {
        let Some(at) = place(r, sw, sh, now) else { continue };
        if at.alpha <= 0. {
            continue;
        }
        let to = Spot { at, turn, w, h };
        let s = &r.sprite;
        match &mut planes {
            Planes::Rgba { px, stride } => blend_rgb(px, *stride, s, &to, [0, 1, 2]),
            Planes::Bgra { px, stride } => blend_rgb(px, *stride, s, &to, [2, 1, 0]),
            Planes::Nv12 { y, y_stride, uv, uv_stride } => {
                blend_luma(y, *y_stride, s, &to, full_range);
                let us = *uv_stride;
                blend_chroma(s, &to, full_range, |cx, cy, u, v, a| {
                    let i = cy * us + cx * 2;
                    mix(&mut uv[i], u, a);
                    mix(&mut uv[i + 1], v, a);
                });
            }
            Planes::I420 { y, y_stride, u: up, u_stride, v: vp, v_stride } => {
                blend_luma(y, *y_stride, s, &to, full_range);
                let (us, vs) = (*u_stride, *v_stride);
                blend_chroma(s, &to, full_range, |cx, cy, u, v, a| {
                    mix(&mut up[cy * us + cx], u, a);
                    mix(&mut vp[cy * vs + cx], v, a);
                });
            }
        }
        drew = true;
    }
    drew
}

/// A frame to draw into, tightly packed and upright: `px` laid out as
/// `format` says (NV12's and I420's chroma rounded up for odd sizes).
/// `full_range`: YUV in 0–255 (else video range, 16–235).
pub struct Frame<'a> {
    pub w: usize,
    pub h: usize,
    pub format: PixelFormat,
    pub full_range: bool,
    pub px: &'a mut [u8],
}

/// How many bytes a tightly packed frame needs.
pub fn frame_len(format: PixelFormat, w: usize, h: usize) -> usize {
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    match format {
        PixelFormat::Rgba | PixelFormat::Bgra => w * h * 4,
        PixelFormat::Nv12 | PixelFormat::I420 => w * h + cw * ch * 2,
    }
}

/// [`draw`] for a tightly packed, upright frame. One too short for its
/// size, or empty, is left alone.
pub fn composite(frame: Frame<'_>, live: &[Reaction], now: Instant) -> bool {
    let Frame { w, h, format, full_range, px } = frame;
    if w == 0 || h == 0 || px.len() < frame_len(format, w, h) {
        return false;
    }
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let planes = match format {
        PixelFormat::Rgba => Planes::Rgba { px, stride: w * 4 },
        PixelFormat::Bgra => Planes::Bgra { px, stride: w * 4 },
        PixelFormat::Nv12 => {
            let (y, uv) = px.split_at_mut(w * h);
            Planes::Nv12 { y, y_stride: w, uv, uv_stride: cw * 2 }
        }
        PixelFormat::I420 => {
            let (y, chroma) = px.split_at_mut(w * h);
            let (u, v) = chroma.split_at_mut(cw * ch);
            Planes::I420 { y, y_stride: w, u, u_stride: cw, v, v_stride: cw }
        }
    };
    draw(Picture { w, h, planes, full_range, rotation: 0 }, live, now)
}

/// How far clockwise a stored frame turns to be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    No,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    /// Anything but a quarter's multiple counts as upright.
    fn of(degrees: u32) -> Turn {
        match degrees % 360 {
            90 => Turn::Quarter,
            180 => Turn::Half,
            270 => Turn::ThreeQuarters,
            _ => Turn::No,
        }
    }

    /// A stored `w`×`h` frame's size as shown.
    fn shown(self, w: usize, h: usize) -> (usize, usize) {
        match self {
            Turn::Quarter | Turn::ThreeQuarters => (h, w),
            Turn::No | Turn::Half => (w, h),
        }
    }
}

/// A placed reaction in a stored `w`×`h` frame that turns as `turn` says.
struct Spot {
    at: Placed,
    turn: Turn,
    w: usize,
    h: usize,
}

impl Spot {
    /// Where the stored frame's point (`x`, `y`) is as shown.
    fn shown(&self, x: f32, y: f32) -> (f32, f32) {
        let (w, h) = (self.w as f32, self.h as f32);
        match self.turn {
            Turn::No => (x, y),
            Turn::Quarter => (h - y, x),
            Turn::Half => (w - x, h - y),
            Turn::ThreeQuarters => (y, w - x),
        }
    }

    /// The stored pixels the placed square covers, clipped to the frame:
    /// columns `x0..x1`, rows `y0..y1`.
    fn span(&self) -> (usize, usize, usize, usize) {
        let Placed { left: l, top: t, side: s, .. } = self.at;
        let (w, h) = (self.w as f32, self.h as f32);
        let (left, right, top, bottom) = match self.turn {
            Turn::No => (l, l + s, t, t + s),
            Turn::Quarter => (t, t + s, h - l - s, h - l),
            Turn::Half => (w - l - s, w - l, h - t - s, h - t),
            Turn::ThreeQuarters => (w - t - s, w - t, l, l + s),
        };
        let x0 = left.floor().max(0.) as usize;
        let y0 = top.floor().max(0.) as usize;
        let x1 = (right.ceil().max(0.) as usize).min(self.w);
        let y1 = (bottom.ceil().max(0.) as usize).min(self.h);
        (x0, x1, y0, y1)
    }

    /// The sprite's premultiplied colour, scaled by the reaction's opacity,
    /// at the stored frame's point (`x`, `y`).
    fn colour(&self, s: &Sprite, x: f32, y: f32) -> [f32; 4] {
        let at = self.at;
        let (x, y) = self.shown(x, y);
        let c = s.sample((x - at.left) / at.side * s.w as f32, (y - at.top) / at.side * s.h as f32);
        [c[0] * at.alpha, c[1] * at.alpha, c[2] * at.alpha, c[3] * at.alpha]
    }
}

/// RGBA or BGRA (`order`: where red, green and blue are).
fn blend_rgb(px: &mut [u8], stride: usize, s: &Sprite, to: &Spot, order: [usize; 3]) {
    let (x0, x1, y0, y1) = to.span();
    for y in y0..y1 {
        for x in x0..x1 {
            let c = to.colour(s, x as f32 + 0.5, y as f32 + 0.5);
            if c[3] <= 0. {
                continue;
            }
            let keep = 1. - c[3] / 255.;
            let i = y * stride + x * 4;
            for (k, &o) in order.iter().enumerate() {
                px[i + o] = (c[k] + px[i + o] as f32 * keep).round().clamp(0., 255.) as u8;
            }
            px[i + 3] = (c[3] + px[i + 3] as f32 * keep).round().clamp(0., 255.) as u8;
        }
    }
}

/// BT.601 YUV of straight RGB (0–255).
fn yuv(r: f32, g: f32, b: f32, full: bool) -> [f32; 3] {
    if full {
        [0.299 * r + 0.587 * g + 0.114 * b, 128. - 0.168736 * r - 0.331264 * g + 0.5 * b, 128. + 0.5 * r - 0.418688 * g - 0.081312 * b]
    } else {
        [
            16. + (65.481 * r + 128.553 * g + 24.966 * b) / 255.,
            128. + (-37.797 * r - 74.203 * g + 112. * b) / 255.,
            128. + (112. * r - 93.786 * g - 18.214 * b) / 255.,
        ]
    }
}

/// A premultiplied colour's opacity (0–1) and straight YUV.
fn straight(c: [f32; 4], full: bool) -> (f32, [f32; 3]) {
    let a = c[3] / 255.;
    (a, yuv(c[0] / a.max(1e-6), c[1] / a.max(1e-6), c[2] / a.max(1e-6), full))
}

fn mix(d: &mut u8, v: f32, a: f32) {
    *d = (*d as f32 + (v - *d as f32) * a).round().clamp(0., 255.) as u8;
}

/// Luma, per pixel.
fn blend_luma(luma: &mut [u8], stride: usize, s: &Sprite, to: &Spot, full: bool) {
    let (x0, x1, y0, y1) = to.span();
    for y in y0..y1 {
        for x in x0..x1 {
            let c = to.colour(s, x as f32 + 0.5, y as f32 + 0.5);
            if c[3] <= 0. {
                continue;
            }
            let (a, [yy, _, _]) = straight(c, full);
            mix(&mut luma[y * stride + x], yy, a);
        }
    }
}

/// Chroma, per 2×2 block, from the sprite at the block's centre: `put(cx,
/// cy, u, v, opacity)` blends it into the block's samples.
fn blend_chroma(s: &Sprite, to: &Spot, full: bool, mut put: impl FnMut(usize, usize, f32, f32, f32)) {
    let (x0, x1, y0, y1) = to.span();
    let (cw, ch) = (to.w.div_ceil(2), to.h.div_ceil(2));
    for cy in y0 / 2..y1.div_ceil(2).min(ch) {
        for cx in x0 / 2..x1.div_ceil(2).min(cw) {
            let c = to.colour(s, cx as f32 * 2. + 1., cy as f32 * 2. + 1.);
            if c[3] <= 0. {
                continue;
            }
            let (a, [_, u, v]) = straight(c, full);
            put(cx, cy, u, v, a);
        }
    }
}

/// What's floating up a video now, shared with the threads its frames come
/// from.
#[derive(Default)]
pub struct Overlay {
    live: Mutex<Vec<Reaction>>,
    count: AtomicUsize,
}

impl Overlay {
    /// Float `sprite` up the video from `now`, in the next lane.
    pub fn add_sprite(&self, sprite: Arc<Sprite>, now: Instant) {
        let lane = LANES[self.count.fetch_add(1, Ordering::Relaxed) % LANES.len()];
        let mut live = self.lock();
        live.retain(|r| now.saturating_duration_since(r.start) < LIFE);
        if live.len() >= MAX {
            live.remove(0);
        }
        live.push(Reaction { sprite, start: now, lane });
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    /// Whether any is showing at `now` (none: frames can go untouched).
    pub fn showing(&self, now: Instant) -> bool {
        !self.live_at(now).is_empty()
    }

    /// Draw what's live into a tightly packed `frame` (nothing to do:
    /// untouched); true if anything was drawn.
    pub fn paint_at(&self, frame: Frame<'_>, now: Instant) -> bool {
        let live = self.live_at(now);
        !live.is_empty() && composite(frame, &live, now)
    }

    /// Draw what's live into `pic`, as [`draw`]; true if anything was.
    pub fn draw_at(&self, pic: Picture<'_>, now: Instant) -> bool {
        let live = self.live_at(now);
        !live.is_empty() && draw(pic, &live, now)
    }

    /// Those still showing at `now` (the rest let go), copied so frames are
    /// drawn without holding the lock.
    fn live_at(&self, now: Instant) -> Vec<Reaction> {
        let mut live = self.lock();
        live.retain(|r| now.saturating_duration_since(r.start) < LIFE);
        live.clone()
    }

    /// A panic elsewhere while holding it leaves the list as it was, so
    /// it's still good.
    fn lock(&self) -> MutexGuard<'_, Vec<Reaction>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sprite all one colour, opaque.
    fn solid(rgb: [u8; 3]) -> Arc<Sprite> {
        let px: Vec<u8> = (0..16 * 16).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
        Arc::new(Sprite::from_rgba(16, 16, &px).unwrap())
    }

    /// A sprite with a different colour in each quarter (red, green over
    /// blue, white), so a wrong turn or flip shows.
    fn quarters() -> Arc<Sprite> {
        let px: Vec<u8> = (0..16 * 16)
            .flat_map(|i| match ((i % 16) >= 8, (i / 16) >= 8) {
                (false, false) => [255, 0, 0, 255],
                (true, false) => [0, 255, 0, 255],
                (false, true) => [0, 0, 255, 255],
                (true, true) => [255, 255, 255, 200],
            })
            .collect();
        Arc::new(Sprite::from_rgba(16, 16, &px).unwrap())
    }

    fn reaction(sprite: Arc<Sprite>, start: Instant) -> Reaction {
        Reaction { sprite, start, lane: 0.5 }
    }

    /// A grey frame.
    fn frame(format: PixelFormat, w: usize, h: usize) -> Vec<u8> {
        match format {
            PixelFormat::Rgba | PixelFormat::Bgra => (0..w * h).flat_map(|_| [100, 100, 100, 255]).collect(),
            _ => {
                let mut v = vec![100u8; w * h];
                v.resize(frame_len(format, w, h), 128);
                v
            }
        }
    }

    const FORMATS: [PixelFormat; 4] = [PixelFormat::Rgba, PixelFormat::Bgra, PixelFormat::Nv12, PixelFormat::I420];

    #[test]
    fn a_reaction_changes_the_frame_where_it_is() {
        let t0 = Instant::now();
        let live = [reaction(solid([255, 0, 0]), t0)];
        let now = t0 + Duration::from_millis(400);
        let (w, h) = (320, 240);
        let at = place(&live[0], w, h, now).unwrap();
        let (cx, cy) = ((at.left + at.side / 2.) as usize, (at.top + at.side / 2.) as usize);
        // RGBA: red where it is, the corner (far from it) as it was.
        let mut px = frame(PixelFormat::Rgba, w, h);
        assert!(composite(Frame { w, h, format: PixelFormat::Rgba, full_range: false, px: &mut px }, &live, now));
        let i = (cy * w + cx) * 4;
        assert_eq!(&px[i..i + 4], &[255, 0, 0, 255]);
        assert_eq!(&px[..4], &[100, 100, 100, 255]);
        // BGRA: the same red, in its order.
        let mut px = frame(PixelFormat::Bgra, w, h);
        assert!(composite(Frame { w, h, format: PixelFormat::Bgra, full_range: false, px: &mut px }, &live, now));
        assert_eq!(&px[i..i + 4], &[0, 0, 255, 255]);
        // NV12 and I420: red's luma, and V up, U down, under it.
        for format in [PixelFormat::Nv12, PixelFormat::I420] {
            let mut px = frame(format, w, h);
            assert!(composite(Frame { w, h, format, full_range: false, px: &mut px }, &live, now));
            assert_eq!(px[cy * w + cx], 81, "BT.601 red, video range");
            assert_eq!(px[0], 100);
            let cw = w / 2;
            let (u, v) = match format {
                PixelFormat::Nv12 => (px[w * h + (cy / 2 * cw + cx / 2) * 2], px[w * h + (cy / 2 * cw + cx / 2) * 2 + 1]),
                _ => (px[w * h + cy / 2 * cw + cx / 2], px[w * h + cw * (h / 2) + cy / 2 * cw + cx / 2]),
            };
            assert!(u < 128 && v > 200, "u {u} v {v}");
        }
        // Full range: red's full-range luma.
        let mut px = frame(PixelFormat::Nv12, w, h);
        composite(Frame { w, h, format: PixelFormat::Nv12, full_range: true, px: &mut px }, &live, now);
        assert_eq!(px[cy * w + cx], 76);
    }

    #[test]
    fn it_rises_and_fades() {
        let t0 = Instant::now();
        let r = reaction(solid([0, 0, 255]), t0);
        let at = |ms| place(&r, 640, 480, t0 + Duration::from_millis(ms)).unwrap();
        let (early, mid, late) = (at(50), at(1200), at(2400));
        assert!(mid.top < early.top && late.top < mid.top, "it rises");
        assert!(early.top + early.side <= 480. && late.top >= 0.);
        assert!(early.alpha < 1. && mid.alpha == 1. && late.alpha < 0.2, "in, held, out");
        // Before it starts and once it's over: nowhere.
        assert!(place(&r, 640, 480, t0 + LIFE).is_none());
        let later = Reaction { start: t0 + Duration::from_secs(1), ..r.clone() };
        assert!(place(&later, 640, 480, t0).is_none());
    }

    #[test]
    fn expired_reactions_leave_the_frame_alone() {
        let t0 = Instant::now();
        let live = [reaction(solid([255, 255, 0]), t0)];
        for format in FORMATS {
            let mut px = frame(format, 64, 48);
            let before = px.clone();
            assert!(!composite(Frame { w: 64, h: 48, format, full_range: false, px: &mut px }, &live, t0 + LIFE + Duration::from_millis(1)));
            assert_eq!(px, before);
        }
        // And nothing live: untouched too.
        let mut px = frame(PixelFormat::Rgba, 64, 48);
        let before = px.clone();
        assert!(!composite(Frame { w: 64, h: 48, format: PixelFormat::Rgba, full_range: false, px: &mut px }, &[], t0));
        assert_eq!(px, before);
    }

    #[test]
    fn transparent_pixels_change_nothing() {
        let t0 = Instant::now();
        let clear = Arc::new(Sprite::from_rgba(4, 4, &[0u8; 4 * 4 * 4]).unwrap());
        let mut px = frame(PixelFormat::Rgba, 100, 80);
        let before = px.clone();
        composite(Frame { w: 100, h: 80, format: PixelFormat::Rgba, full_range: false, px: &mut px }, &[reaction(clear, t0)], t0 + Duration::from_millis(500));
        assert_eq!(px, before);
    }

    #[test]
    fn odd_sizes_and_short_frames_never_panic() {
        let t0 = Instant::now();
        let live: Vec<Reaction> = (0..MAX).map(|i| Reaction { sprite: solid([10, 200, 30]), start: t0, lane: i as f32 / 5. }).collect();
        let now = t0 + Duration::from_millis(900);
        for format in FORMATS {
            for (w, h) in [(0, 0), (1, 1), (1, 7), (2, 2), (3, 5), (7, 3), (9, 9), (17, 1), (33, 21), (641, 359)] {
                let mut px = frame(format, w, h);
                composite(Frame { w, h, format, full_range: false, px: &mut px }, &live, now);
                assert_eq!(px.len(), frame_len(format, w, h));
                // Too short for its size: left alone.
                let mut short = frame(format, w, h);
                short.truncate(short.len().saturating_sub(1));
                let before = short.clone();
                assert!(!composite(Frame { w, h, format, full_range: false, px: &mut short }, &live, now));
                assert_eq!(short, before);
            }
        }
        // Off the edges (lanes past 0 and 1) and a sprite of one pixel.
        let one = Arc::new(Sprite::from_rgba(1, 1, &[1, 2, 3, 255]).unwrap());
        let wild = [Reaction { sprite: one.clone(), start: t0, lane: -3. }, Reaction { sprite: one, start: t0, lane: 9. }];
        let mut px = frame(PixelFormat::I420, 31, 17);
        assert!(composite(Frame { w: 31, h: 17, format: PixelFormat::I420, full_range: false, px: &mut px }, &wild, now));
    }

    #[test]
    fn the_overlay_keeps_a_few_and_lets_them_go() {
        let o = Overlay::default();
        let t0 = Instant::now();
        let mut px = frame(PixelFormat::Rgba, 80, 60);
        assert!(!o.paint_at(Frame { w: 80, h: 60, format: PixelFormat::Rgba, full_range: false, px: &mut px }, t0));
        assert!(!o.showing(t0));
        for _ in 0..MAX + 3 {
            o.add_sprite(solid([200, 0, 200]), t0);
        }
        assert_eq!(o.live.lock().unwrap().len(), MAX);
        assert!(o.showing(t0 + Duration::from_millis(300)));
        assert!(o.paint_at(Frame { w: 80, h: 60, format: PixelFormat::Rgba, full_range: false, px: &mut px }, t0 + Duration::from_millis(300)));
        // Over: gone, and the frame's left alone.
        let mut px = frame(PixelFormat::Rgba, 80, 60);
        assert!(!o.paint_at(Frame { w: 80, h: 60, format: PixelFormat::Rgba, full_range: false, px: &mut px }, t0 + LIFE));
        assert!(o.live.lock().unwrap().is_empty());
        assert!(!o.showing(t0 + LIFE));
        o.add_sprite(solid([1, 1, 1]), t0);
        o.clear();
        assert!(o.live.lock().unwrap().is_empty());
    }

    /// `px` (a `w`×`h` plane of `bpp`-byte samples, tightly packed) turned
    /// clockwise by `turn`, as it's shown.
    fn turned(px: &[u8], w: usize, h: usize, bpp: usize, turn: Turn) -> Vec<u8> {
        let (sw, sh) = turn.shown(w, h);
        let mut out = vec![0u8; px.len()];
        for dy in 0..sh {
            for dx in 0..sw {
                let (x, y) = match turn {
                    Turn::No => (dx, dy),
                    Turn::Quarter => (dy, h - 1 - dx),
                    Turn::Half => (w - 1 - dx, h - 1 - dy),
                    Turn::ThreeQuarters => (w - 1 - dy, dx),
                };
                let (from, to) = ((y * w + x) * bpp, (dy * sw + dx) * bpp);
                out[to..to + bpp].copy_from_slice(&px[from..from + bpp]);
            }
        }
        out
    }

    #[test]
    fn a_turned_frame_gets_it_upright_as_shown() {
        let t0 = Instant::now();
        let live = [reaction(quarters(), t0), Reaction { sprite: solid([250, 200, 0]), start: t0, lane: 0.1 }];
        let now = t0 + Duration::from_millis(700);
        // Stored 320×240 (as a phone's camera is), shown 240×320 when turned a quarter.
        let (w, h) = (320, 240);
        for degrees in [0, 90, 180, 270, 360 + 90] {
            let turn = Turn::of(degrees);
            let (sw, sh) = turn.shown(w, h);
            // RGBA: turning the drawn frame gives what drawing upright gives.
            let mut stored = frame(PixelFormat::Rgba, w, h);
            assert!(draw(Picture { w, h, planes: Planes::Rgba { px: &mut stored, stride: w * 4 }, full_range: false, rotation: degrees }, &live, now));
            let mut upright = frame(PixelFormat::Rgba, sw, sh);
            assert!(composite(Frame { w: sw, h: sh, format: PixelFormat::Rgba, full_range: false, px: &mut upright }, &live, now));
            assert_eq!(turned(&stored, w, h, 4, turn), upright, "{degrees}°");
            // NV12: luma per pixel, chroma per 2×2 block, likewise.
            let mut stored = frame(PixelFormat::Nv12, w, h);
            let (y, uv) = stored.split_at_mut(w * h);
            let planes = Planes::Nv12 { y, y_stride: w, uv, uv_stride: w };
            assert!(draw(Picture { w, h, planes, full_range: true, rotation: degrees }, &live, now));
            let mut upright = frame(PixelFormat::Nv12, sw, sh);
            assert!(composite(Frame { w: sw, h: sh, format: PixelFormat::Nv12, full_range: true, px: &mut upright }, &live, now));
            assert_eq!(turned(&stored[..w * h], w, h, 1, turn), &upright[..sw * sh], "{degrees}° luma");
            assert_eq!(turned(&stored[w * h..], w / 2, h / 2, 2, turn), &upright[sw * sh..], "{degrees}° chroma");
        }
    }

    #[test]
    fn padded_rows_draw_the_same_and_keep_their_padding() {
        let t0 = Instant::now();
        let live = [reaction(quarters(), t0)];
        let now = t0 + Duration::from_millis(1100);
        let (w, h): (usize, usize) = (97, 61);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        for format in FORMATS {
            let mut tight = frame(format, w, h);
            assert!(composite(Frame { w, h, format, full_range: false, px: &mut tight }, &live, now));
            // The same picture with rows padded (7 or 5 bytes, filled with 9).
            let pad = |px: &[u8], row: usize, rows: usize, extra: usize| -> Vec<u8> {
                px.chunks(row).take(rows).flat_map(|r| r.iter().copied().chain(std::iter::repeat_n(9, extra))).collect()
            };
            let unpad = |px: &[u8], row: usize, extra: usize| -> (Vec<u8>, bool) {
                let rows: Vec<&[u8]> = px.chunks(row + extra).collect();
                (rows.iter().flat_map(|r| r[..row].iter().copied()).collect(), rows.iter().all(|r| r[row..].iter().all(|&b| b == 9)))
            };
            let before = frame(format, w, h);
            let (got, kept) = match format {
                PixelFormat::Rgba | PixelFormat::Bgra => {
                    let mut px = pad(&before, w * 4, h, 7);
                    let stride = w * 4 + 7;
                    let planes = if format == PixelFormat::Rgba { Planes::Rgba { px: &mut px, stride } } else { Planes::Bgra { px: &mut px, stride } };
                    assert!(draw(Picture { w, h, planes, full_range: false, rotation: 0 }, &live, now));
                    unpad(&px, w * 4, 7)
                }
                PixelFormat::Nv12 => {
                    let mut y = pad(&before[..w * h], w, h, 7);
                    let mut uv = pad(&before[w * h..], cw * 2, ch, 5);
                    let planes = Planes::Nv12 { y: &mut y, y_stride: w + 7, uv: &mut uv, uv_stride: cw * 2 + 5 };
                    assert!(draw(Picture { w, h, planes, full_range: false, rotation: 0 }, &live, now));
                    let ((mut y, a), (uv, b)) = (unpad(&y, w, 7), unpad(&uv, cw * 2, 5));
                    y.extend(uv);
                    (y, a && b)
                }
                PixelFormat::I420 => {
                    let mut y = pad(&before[..w * h], w, h, 7);
                    let mut u = pad(&before[w * h..w * h + cw * ch], cw, ch, 5);
                    let mut v = pad(&before[w * h + cw * ch..], cw, ch, 3);
                    let planes = Planes::I420 { y: &mut y, y_stride: w + 7, u: &mut u, u_stride: cw + 5, v: &mut v, v_stride: cw + 3 };
                    assert!(draw(Picture { w, h, planes, full_range: false, rotation: 0 }, &live, now));
                    let ((mut y, a), (u, b), (v, c)) = (unpad(&y, w, 7), unpad(&u, cw, 5), unpad(&v, cw, 3));
                    y.extend(u);
                    y.extend(v);
                    (y, a && b && c)
                }
            };
            assert_eq!(got, tight, "{format:?}");
            assert!(kept, "{format:?}: padding untouched");
        }
    }

    #[test]
    fn planes_too_small_for_the_frame_are_left_alone() {
        let t0 = Instant::now();
        let live = [reaction(solid([255, 0, 0]), t0)];
        let now = t0 + Duration::from_millis(500);
        let (w, h) = (64, 48);
        let check = |planes: Planes<'_>| assert!(!draw(Picture { w, h, planes, full_range: false, rotation: 90 }, &live, now));
        // A stride shorter than a row; a plane a byte short; an empty one.
        let mut px = vec![7u8; w * h * 4];
        check(Planes::Bgra { px: &mut px, stride: w * 4 - 1 });
        check(Planes::Rgba { px: &mut px[..w * h * 4 - 1], stride: w * 4 });
        check(Planes::Rgba { px: &mut [], stride: w * 4 });
        assert!(px.iter().all(|&b| b == 7));
        let (mut y, mut uv) = (vec![7u8; w * h], vec![7u8; w * h / 2]);
        check(Planes::Nv12 { y: &mut y, y_stride: w, uv: &mut uv, uv_stride: w - 2 });
        check(Planes::Nv12 { y: &mut y[..w * h - 1], y_stride: w, uv: &mut uv, uv_stride: w });
        check(Planes::Nv12 { y: &mut y, y_stride: w, uv: &mut uv[..w * h / 2 - 1], uv_stride: w });
        let (mut u, mut v) = (vec![7u8; w * h / 4], vec![7u8; w * h / 4]);
        check(Planes::I420 { y: &mut y, y_stride: w, u: &mut u, u_stride: w / 2, v: &mut v[..1], v_stride: w / 2 });
        check(Planes::I420 { y: &mut y, y_stride: usize::MAX, u: &mut u, u_stride: w / 2, v: &mut v, v_stride: w / 2 });
        assert!(y.iter().chain(&uv).chain(&u).chain(&v).all(|&b| b == 7));
        // Odd sizes at every turn, with padded rows: never out of bounds.
        let many: Vec<Reaction> = (0..MAX).map(|i| Reaction { sprite: quarters(), start: t0, lane: i as f32 / 5. }).collect();
        for degrees in [0, 90, 180, 270, 45] {
            for (w, h) in [(1usize, 1usize), (2, 3), (3, 2), (9, 31), (31, 9), (641, 359)] {
                let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
                let mut y = vec![0u8; (w + 3) * h];
                let mut uv = vec![0u8; (cw * 2 + 1) * ch];
                let planes = Planes::Nv12 { y: &mut y, y_stride: w + 3, uv: &mut uv, uv_stride: cw * 2 + 1 };
                draw(Picture { w, h, planes, full_range: false, rotation: degrees }, &many, now);
                let mut px = vec![0u8; (w * 4 + 2) * h];
                draw(Picture { w, h, planes: Planes::Bgra { px: &mut px, stride: w * 4 + 2 }, full_range: false, rotation: degrees }, &many, now);
            }
        }
    }

    #[test]
    fn a_png_becomes_a_sprite() {
        let mut png = Vec::new();
        let img = image::RgbaImage::from_fn(5, 3, |x, _| image::Rgba([200, 100, 0, if x == 0 { 0 } else { 255 }]));
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let s = Sprite::from_png(&png).unwrap();
        assert_eq!(s.size(), (5, 3));
        // Premultiplied: the clear column is black, the rest as it was.
        assert_eq!(&s.pixels()[..4], &[0, 0, 0, 0]);
        assert_eq!(&s.pixels()[4..8], &[200, 100, 0, 255]);
        assert!(Sprite::from_png(b"not a png").is_none());
        assert!(Sprite::from_png(&png[..png.len() / 2]).is_none());
    }
}
