//! Reactions drawn into our own video (a 1:1 call's), for the iPhone's
//! capturer: the guild-video-reactions crate the desktop draws with, behind
//! a small C ABI that draws into a pixel buffer's planes in place.
//!
//! ```text
//! SgVideoReactions *sg_video_reactions_new(void)
//! void sg_video_reactions_free(SgVideoReactions *)
//! bool sg_video_reactions_add(SgVideoReactions *, const u8 *png, usize len, u64 now_ms)
//! void sg_video_reactions_clear(SgVideoReactions *)
//! bool sg_video_reactions_showing(SgVideoReactions *, u64 now_ms)
//! bool sg_video_reactions_draw_nv12(SgVideoReactions *, u64 now_ms, u32 width, u32 height,
//!          u32 rotation, bool full_range, u8 *y, usize y_stride, usize y_len,
//!          u8 *uv, usize uv_stride, usize uv_len)
//! bool sg_video_reactions_draw_bgra(SgVideoReactions *, u64 now_ms, u32 width, u32 height,
//!          u32 rotation, u8 *px, usize stride, usize len)
//! ```
//!
//! `now_ms` is any steady clock in milliseconds, the same one for adding and
//! drawing (the iPhone uses CACurrentMediaTime). `rotation` is how far
//! clockwise the frame turns to be shown (WebRTC's), so the emoji is upright
//! as shown. Each plane is `*_len` bytes with rows `*_stride` apart. Drawing
//! returns true if anything was drawn; a NULL, a plane too short for the
//! size, a stride shorter than a row or overlapping planes draw nothing.
//! Any thread may call these, at once.

use guild_video_reactions::{Overlay, Picture, Planes, Sprite};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// What's floating up one video.
pub struct SgVideoReactions(Overlay);

/// The caller's milliseconds as an Instant (only differences matter).
fn at(now_ms: u64) -> Option<Instant> {
    static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
    EPOCH.checked_add(Duration::from_millis(now_ms))
}

/// A plane as a slice: None if NULL or too long to be one.
unsafe fn plane<'a>(p: *mut u8, len: usize) -> Option<&'a mut [u8]> {
    if p.is_null() || len > isize::MAX as usize {
        return None;
    }
    Some(std::slice::from_raw_parts_mut(p, len))
}

fn guarded(f: impl FnOnce() -> bool) -> bool {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn sg_video_reactions_new() -> *mut SgVideoReactions {
    Box::into_raw(Box::new(SgVideoReactions(Overlay::default())))
}

/// # Safety
/// `o` must come from `sg_video_reactions_new` (or be NULL), and not be
/// used again.
#[no_mangle]
pub unsafe extern "C" fn sg_video_reactions_free(o: *mut SgVideoReactions) {
    if !o.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(o))));
    }
}

/// Float the emoji whose picture is `png` (Twemoji's PNG) up the video from
/// `now_ms`. False: it isn't a picture.
///
/// # Safety
/// `o` must be live (or NULL); `png` must point to `len` readable bytes (or
/// be NULL).
#[no_mangle]
pub unsafe extern "C" fn sg_video_reactions_add(o: *const SgVideoReactions, png: *const u8, len: usize, now_ms: u64) -> bool {
    let (Some(o), Some(now)) = (o.as_ref(), at(now_ms)) else { return false };
    if png.is_null() || len > isize::MAX as usize {
        return false;
    }
    let png = std::slice::from_raw_parts(png, len);
    guarded(|| match Sprite::from_png(png) {
        Some(s) => {
            o.0.add_sprite(Arc::new(s), now);
            true
        }
        None => false,
    })
}

/// # Safety
/// `o` must be live (or NULL).
#[no_mangle]
pub unsafe extern "C" fn sg_video_reactions_clear(o: *const SgVideoReactions) {
    if let Some(o) = o.as_ref() {
        let _ = catch_unwind(AssertUnwindSafe(|| o.0.clear()));
    }
}

/// Whether any is showing at `now_ms` (none: frames can go untouched, with
/// no need to lock them).
///
/// # Safety
/// `o` must be live (or NULL).
#[no_mangle]
pub unsafe extern "C" fn sg_video_reactions_showing(o: *const SgVideoReactions, now_ms: u64) -> bool {
    let (Some(o), Some(now)) = (o.as_ref(), at(now_ms)) else { return false };
    guarded(|| o.0.showing(now))
}

/// Draw what's showing into an NV12 frame (Y, then U and V interleaved).
///
/// # Safety
/// `o` must be live (or NULL); `y` and `uv` must each point to that many
/// writable bytes (or be NULL), which nothing else touches meanwhile.
#[no_mangle]
pub unsafe extern "C" fn sg_video_reactions_draw_nv12(
    o: *const SgVideoReactions,
    now_ms: u64,
    width: u32,
    height: u32,
    rotation: u32,
    full_range: bool,
    y: *mut u8,
    y_stride: usize,
    y_len: usize,
    uv: *mut u8,
    uv_stride: usize,
    uv_len: usize,
) -> bool {
    let (Some(o), Some(now)) = (o.as_ref(), at(now_ms)) else { return false };
    // Two slices over the same bytes can't both be written.
    let (ya, uva) = (y as usize, uv as usize);
    if ya < uva.saturating_add(uv_len) && uva < ya.saturating_add(y_len) {
        return false;
    }
    let (Some(y), Some(uv)) = (plane(y, y_len), plane(uv, uv_len)) else { return false };
    let planes = Planes::Nv12 { y, y_stride, uv, uv_stride };
    guarded(|| o.0.draw_at(Picture { w: width as usize, h: height as usize, planes, full_range, rotation }, now))
}

/// Draw what's showing into a BGRA frame.
///
/// # Safety
/// `o` must be live (or NULL); `px` must point to `len` writable bytes (or
/// be NULL), which nothing else touches meanwhile.
#[no_mangle]
pub unsafe extern "C" fn sg_video_reactions_draw_bgra(
    o: *const SgVideoReactions,
    now_ms: u64,
    width: u32,
    height: u32,
    rotation: u32,
    px: *mut u8,
    stride: usize,
    len: usize,
) -> bool {
    let (Some(o), Some(now)) = (o.as_ref(), at(now_ms)) else { return false };
    let Some(px) = plane(px, len) else { return false };
    let planes = Planes::Bgra { px, stride };
    guarded(|| o.0.draw_at(Picture { w: width as usize, h: height as usize, planes, full_range: true, rotation }, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};

    /// A 4×4 PNG, opaque red.
    const RED: [u8; 75] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 6, 0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 18,
        73, 68, 65, 84, 120, 218, 99, 248, 207, 192, 240, 31, 25, 51, 144, 46, 0, 0, 60, 64, 31, 225, 26, 243, 165, 72, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ];

    /// An NV12 frame's planes, grey, with rows padded (as a CVPixelBuffer's
    /// are); the padding is 9s.
    fn nv12(w: usize, h: usize, y_stride: usize, uv_stride: usize) -> (Vec<u8>, Vec<u8>) {
        let row = |len, stride, v| (0..stride).map(move |i| if i < len { v } else { 9 });
        let y = (0..h).flat_map(|_| row(w, y_stride, 100u8)).collect();
        let uv = (0..h.div_ceil(2)).flat_map(|_| row(w.div_ceil(2) * 2, uv_stride, 128u8)).collect();
        (y, uv)
    }

    #[test]
    fn an_nv12_frame_gets_the_emoji_while_it_shows() {
        unsafe {
            let o = sg_video_reactions_new();
            assert!(!sg_video_reactions_showing(o, 1000));
            assert!(sg_video_reactions_add(o, RED.as_ptr(), RED.len(), 1000));
            assert!(sg_video_reactions_showing(o, 1400));
            // 640×480 stored, shown turned (a phone held upright).
            let (w, h, ys, uvs) = (640, 480, 704, 672);
            let (mut y, mut uv) = nv12(w, h, ys, uvs);
            let drawn = |y: &mut Vec<u8>, uv: &mut Vec<u8>, ms| {
                sg_video_reactions_draw_nv12(o, ms, w as u32, h as u32, 90, false, y.as_mut_ptr(), ys, y.len(), uv.as_mut_ptr(), uvs, uv.len())
            };
            assert!(drawn(&mut y, &mut uv, 1400));
            // Red's luma (video range) and chroma somewhere; the padding as it was.
            assert!(y.chunks(ys).any(|r| r[..w].contains(&81)));
            assert!(uv.chunks(uvs).any(|r| r[..w].chunks(2).any(|c| c[0] < 128 && c[1] > 200)));
            assert!(y.chunks(ys).all(|r| r[w..].iter().all(|&b| b == 9)));
            assert!(uv.chunks(uvs).all(|r| r[w..].iter().all(|&b| b == 9)));
            // Over: frames go untouched.
            let (mut y2, mut uv2) = nv12(w, h, ys, uvs);
            let before = (y2.clone(), uv2.clone());
            assert!(!drawn(&mut y2, &mut uv2, 1000 + 2500));
            assert!(!sg_video_reactions_showing(o, 1000 + 2500));
            assert_eq!((y2, uv2), before);
            // Cleared: likewise.
            assert!(sg_video_reactions_add(o, RED.as_ptr(), RED.len(), 5000));
            sg_video_reactions_clear(o);
            assert!(!sg_video_reactions_showing(o, 5100));
            sg_video_reactions_free(o);
        }
    }

    #[test]
    fn a_bgra_frame_gets_it_in_its_order() {
        unsafe {
            let o = sg_video_reactions_new();
            assert!(sg_video_reactions_add(o, RED.as_ptr(), RED.len(), 0));
            let (w, h, stride) = (360usize, 640usize, 360 * 4 + 32);
            let mut px = vec![0u8; stride * h];
            assert!(sg_video_reactions_draw_bgra(o, 600, w as u32, h as u32, 0, px.as_mut_ptr(), stride, px.len()));
            assert!(px.chunks(stride).any(|r| r[..w * 4].chunks(4).any(|p| p == [0, 0, 255, 255])));
            assert!(px.chunks(stride).all(|r| r[w * 4..].iter().all(|&b| b == 0)));
            sg_video_reactions_free(o);
        }
    }

    #[test]
    fn bad_input_draws_nothing() {
        unsafe {
            let o = sg_video_reactions_new();
            // Not pictures.
            assert!(!sg_video_reactions_add(o, b"not a png".as_ptr(), 9, 0));
            assert!(!sg_video_reactions_add(o, RED.as_ptr(), RED.len() - 10, 0));
            assert!(!sg_video_reactions_add(o, null(), 75, 0));
            assert!(!sg_video_reactions_add(null(), RED.as_ptr(), RED.len(), 0));
            assert!(!sg_video_reactions_showing(o, 100));
            assert!(sg_video_reactions_add(o, RED.as_ptr(), RED.len(), 0));
            let (w, h) = (64usize, 48usize);
            let (mut y, mut uv) = nv12(w, h, w, w);
            let before = (y.clone(), uv.clone());
            let (yp, uvp) = (y.as_mut_ptr(), uv.as_mut_ptr());
            let (yl, uvl) = (y.len(), uv.len());
            let draw = |o, ms, w: usize, h: usize, yp, ys, yl, uvp, uvs, uvl| sg_video_reactions_draw_nv12(o, ms, w as u32, h as u32, 0, false, yp, ys, yl, uvp, uvs, uvl);
            for refused in [
                draw(null(), 500, w, h, yp, w, yl, uvp, w, uvl),
                draw(o, 500, w, h, null_mut(), w, yl, uvp, w, uvl),
                draw(o, 500, w, h, yp, w, yl, null_mut(), w, uvl),
                // Too short, strides under a row, no size, absurd sizes.
                draw(o, 500, w, h, yp, w, yl - 1, uvp, w, uvl),
                draw(o, 500, w, h, yp, w, yl, uvp, w, uvl - 1),
                draw(o, 500, w, h, yp, w - 1, yl, uvp, w, uvl),
                draw(o, 500, w, h, yp, w, yl, uvp, w - 2, uvl),
                draw(o, 500, 0, h, yp, w, yl, uvp, w, uvl),
                draw(o, 500, w, 0, yp, w, yl, uvp, w, uvl),
                draw(o, 500, u32::MAX as usize, u32::MAX as usize, yp, usize::MAX, yl, uvp, usize::MAX, uvl),
                // The planes overlapping.
                draw(o, 500, w, h / 2, yp, w, yl / 2, yp.add(yl / 4), w, yl / 4),
            ] {
                assert!(!refused);
            }
            assert_eq!((&y, &uv), (&before.0, &before.1));
            let mut px = vec![0u8; w * h * 4];
            assert!(!sg_video_reactions_draw_bgra(o, 500, w as u32, h as u32, 0, px.as_mut_ptr(), w * 4, px.len() - 1));
            assert!(!sg_video_reactions_draw_bgra(o, 500, w as u32, h as u32, 0, null_mut(), w * 4, px.len()));
            assert!(px.iter().all(|&b| b == 0));
            // The same frame, right: drawn. Then a time far off: nothing showing.
            assert!(draw(o, 500, w, h, yp, w, yl, uvp, w, uvl));
            assert!(!draw(o, u64::MAX, w, h, yp, w, yl, uvp, w, uvl));
            sg_video_reactions_clear(null());
            sg_video_reactions_free(o);
            sg_video_reactions_free(null_mut());
        }
    }
}
