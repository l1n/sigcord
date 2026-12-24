//! Frames as AVFoundation and ScreenCaptureKit give them, made here: no
//! camera and no screen is asked for one.

use super::*;
use core::prelude::v1::test;
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMSampleBuffer, CMSampleTimingInfo, CMVideoFormatDescription, CMVideoFormatDescriptionCreateForImageBuffer};
use objc2_core_video::CVPixelBufferCreate;
use std::ptr::{null, null_mut, NonNull};

/// A BGRA buffer, each pixel by `colour(x, y)`; its spare byte is 0.
pub fn buffer(w: usize, h: usize, colour: impl Fn(usize, usize) -> [u8; 3]) -> CFRetained<CVPixelBuffer> {
    let mut out: *mut CVPixelBuffer = null_mut();
    // SAFETY: a new buffer, written inside its rows while it's locked.
    unsafe {
        assert_eq!(CVPixelBufferCreate(None, w, h, kCVPixelFormatType_32BGRA, None, NonNull::from(&mut out)), kCVReturnSuccess);
        let buf = CFRetained::from_raw(NonNull::new(out).unwrap());
        assert_eq!(CVPixelBufferLockBaseAddress(&buf, CVPixelBufferLockFlags(0)), kCVReturnSuccess);
        let (base, stride) = (CVPixelBufferGetBaseAddress(&buf) as *mut u8, CVPixelBufferGetBytesPerRow(&buf));
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = colour(x, y);
                std::ptr::copy_nonoverlapping([b, g, r, 0].as_ptr(), base.add(y * stride + x * 4), 4);
            }
        }
        CVPixelBufferUnlockBaseAddress(&buf, CVPixelBufferLockFlags(0));
        buf
    }
}

/// That buffer as a sample, which is what's handed over.
pub fn sample(buf: &CVPixelBuffer) -> CFRetained<CMSampleBuffer> {
    let mut format: *const CMVideoFormatDescription = null();
    let mut out: *mut CMSampleBuffer = null_mut();
    // SAFETY: CoreMedia's documented making of one, from what's made here.
    unsafe {
        assert_eq!(CMVideoFormatDescriptionCreateForImageBuffer(None, buf, NonNull::from(&mut format)), 0);
        let format = CFRetained::from_raw(NonNull::new(format.cast_mut()).unwrap());
        let mut timing: CMSampleTimingInfo = std::mem::zeroed();
        assert_eq!(CMSampleBuffer::create_ready_with_image_buffer(None, buf, &format, NonNull::from(&mut timing), NonNull::from(&mut out)), 0);
        CFRetained::from_raw(NonNull::new(out).unwrap())
    }
}

fn first(p: &Pixels) -> (u32, u32, [u8; 3]) {
    let Pixels::Bgra { w, h, px } = p else { panic!("not BGRA") };
    assert_eq!(px.len(), (w * h * 4) as usize);
    (*w, *h, [px[2], px[1], px[0]])
}

#[test]
fn a_buffer_or_a_part_of_it() {
    // Every pixel tells where it is.
    let buf = buffer(30, 20, |x, y| [x as u8, y as u8, 7]);
    assert_eq!(first(&copy_buffer(&buf, None).unwrap()), (30, 20, [0, 0, 7]));
    let part = |x, y, w, h| copy_buffer(&buf, Some(Part { x, y, w, h }));
    assert_eq!(first(&part(4, 6, 10, 8).unwrap()), (10, 8, [4, 6, 7]));
    let Some(Pixels::Bgra { px, .. }) = part(4, 6, 10, 8) else { panic!() };
    assert_eq!(&px[px.len() - 4..px.len() - 1], &[7, 13, 13], "its last pixel");
    // One that says more than there is stops at the edge.
    assert_eq!(first(&part(20, 10, 500, 500).unwrap()), (10, 10, [20, 10, 7]));
    assert!(part(30, 0, 5, 5).is_none() && part(0, 0, 0, 5).is_none() && part(usize::MAX, usize::MAX, 4, 4).is_none());
}

#[test]
fn the_newest_then_the_end() {
    let l = Latest::<&str>::default();
    let p = |v: u8| Pixels::Bgra { w: 1, h: 1, px: vec![v; 4] };
    assert!(l.next(Duration::ZERO) == Ok(None));
    l.put(p(1));
    l.put(p(2));
    assert!(l.next(Duration::ZERO) == Ok(Some(p(2))), "only the newest");
    assert!(l.next(Duration::from_millis(5)) == Ok(None), "and once");
    l.put(p(3));
    l.end("gone");
    l.end("again");
    assert!(l.next(Duration::ZERO) == Err("gone"), "the end goes first, for its first reason");
    assert!(l.next(Duration::ZERO) == Err("gone"));
}

#[test]
fn a_frame_wakes_who_waits() {
    let l = std::sync::Arc::new(Latest::<()>::default());
    let l2 = l.clone();
    let t = std::thread::spawn(move || l2.next(crate::test_wait::WAIT));
    std::thread::sleep(Duration::from_millis(20));
    l.put(Pixels::Bgra { w: 1, h: 1, px: vec![0; 4] });
    assert!(t.join().unwrap().unwrap().is_some());
}
