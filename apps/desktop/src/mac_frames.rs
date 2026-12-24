//! What macOS's camera and screen capture have in common: they hand their
//! frames over on threads of their own, where ours are asked for one at a
//! time (webcam.rs, screen_share.rs). The newest waits in [`Latest`], with
//! the end when it comes; [`copy_buffer`] reads a frame's memory.

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use objc2_core_video::{
    kCVPixelFormatType_32BGRA, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVReturnSuccess, CVPixelBuffer,
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRow, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
};

use crate::pixels::{shrink4, tight_nv12, Pixels, MAX_H, MAX_W};

/// The newest frame nobody has taken yet, and why there'll be no more.
pub struct Latest<T> {
    now: Mutex<(Option<Pixels>, Option<T>)>,
    changed: Condvar,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Latest { now: Mutex::new((None, None)), changed: Condvar::new() }
    }
}

impl<T: Clone> Latest<T> {
    fn lock(&self) -> MutexGuard<'_, (Option<Pixels>, Option<T>)> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// In the place of one not taken.
    pub fn put(&self, p: Pixels) {
        self.lock().0 = Some(p);
        self.changed.notify_all();
    }

    /// No more: the first reason given stays.
    pub fn end(&self, why: T) {
        self.lock().1.get_or_insert(why);
        self.changed.notify_all();
    }

    /// The newest, waiting for one up to `wait`; the end goes before it.
    pub fn next(&self, wait: Duration) -> Result<Option<Pixels>, T> {
        let (mut now, _) = self.changed.wait_timeout_while(self.lock(), wait, |n| n.0.is_none() && n.1.is_none()).unwrap_or_else(|e| e.into_inner());
        match &now.1 {
            Some(why) => Err(why.clone()),
            None => Ok(now.0.take()),
        }
    }
}

/// A part of a frame, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// A captured buffer's pixels, copied out: BGRA (`part` of it, or all;
/// shrunk to 1920×1080 at most) or NV12 as it came. Other layouts: None.
pub fn copy_buffer(buf: &CVPixelBuffer, part: Option<Part>) -> Option<Pixels> {
    let format = CVPixelBufferGetPixelFormatType(buf);
    // SAFETY: the buffer is locked while its memory is read, and each read
    // stays inside the rows CoreVideo says it has.
    unsafe {
        if CVPixelBufferLockBaseAddress(buf, CVPixelBufferLockFlags::ReadOnly) != kCVReturnSuccess {
            return None;
        }
        let (w, h) = (CVPixelBufferGetWidth(buf), CVPixelBufferGetHeight(buf));
        let out = if w == 0 || h == 0 {
            None
        } else if format == kCVPixelFormatType_32BGRA {
            let base = CVPixelBufferGetBaseAddress(buf) as *const u8;
            let stride = CVPixelBufferGetBytesPerRow(buf);
            let all = Part { x: 0, y: 0, w, h };
            // Never past what's there, whatever the part says.
            let p = part.map_or(all, |p| {
                let (x, y) = (p.x.min(w), p.y.min(h));
                Part { x, y, w: p.w.min(w - x), h: p.h.min(h - y) }
            });
            (!base.is_null() && stride >= w * 4 && p.w > 0 && p.h > 0).then(|| {
                let src = std::slice::from_raw_parts(base, stride * (h - 1) + w * 4);
                let (w2, h2, px) = shrink4(&src[p.y * stride + p.x * 4..], p.w, p.h, stride, MAX_W, MAX_H);
                Pixels::Bgra { w: w2 as u32, h: h2 as u32, px }
            })
        } else if format == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange || format == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange {
            let (y, uv) = (CVPixelBufferGetBaseAddressOfPlane(buf, 0) as *const u8, CVPixelBufferGetBaseAddressOfPlane(buf, 1) as *const u8);
            let (ys, uvs) = (CVPixelBufferGetBytesPerRowOfPlane(buf, 0), CVPixelBufferGetBytesPerRowOfPlane(buf, 1));
            let (cw, ch) = (w.div_ceil(2) * 2, h.div_ceil(2));
            (!y.is_null() && !uv.is_null() && ys >= w && uvs >= cw).then(|| {
                let y = std::slice::from_raw_parts(y, ys * (h - 1) + w);
                let uv = std::slice::from_raw_parts(uv, uvs * (ch - 1) + cw);
                Pixels::Nv12 { w: w as u32, h: h as u32, px: tight_nv12(y, ys, uv, uvs, w, h), full: format == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange }
            })
        } else {
            None
        };
        CVPixelBufferUnlockBaseAddress(buf, CVPixelBufferLockFlags::ReadOnly);
        out
    }
}

#[cfg(test)]
pub mod tests;
