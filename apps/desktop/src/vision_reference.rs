//! Apple's Vision cut-out (`VNGenerateForegroundInstanceMaskRequest`,
//! macOS 14), kept only as a reference to compare our own against (DESIGN.md,
//! Making sticker packs, The model). Remove background in the app is core's
//! model on every platform; this never ships.
//!
//! No objc2-vision crate is in our lockfile, so Vision is called through
//! objc2's `msg_send!` on classes looked up by name.
//!
//! Not translated: only a test of ours runs it.

use guild_core::sticker_maker::Mask;

/// Whether this Mac can cut a subject out (macOS 14 or later).
pub fn available() -> bool {
    imp::available()
}

/// The subject's mask for a picture (PNG or JPEG bytes), the picture's
/// size: 255 where the subject is. Blocks: run it off the UI thread.
pub fn foreground_mask(picture: &[u8]) -> Result<Mask, String> {
    imp::foreground_mask(picture)
}

mod imp {
    use guild_core::sticker_maker::Mask;
    use objc2::rc::{autoreleasepool, Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::msg_send;
    use objc2_core_video::{
        kCVPixelFormatType_OneComponent32Float, kCVPixelFormatType_OneComponent8, kCVReturnSuccess, CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
        CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    };
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSIndexSet, NSString};

    // Vision's classes are found by name, so the framework must be loaded.
    #[link(name = "Vision", kind = "framework")]
    extern "C" {}

    const REQUEST: &std::ffi::CStr = c"VNGenerateForegroundInstanceMaskRequest";
    const HANDLER: &std::ffi::CStr = c"VNImageRequestHandler";

    pub fn available() -> bool {
        AnyClass::get(REQUEST).is_some() && AnyClass::get(HANDLER).is_some()
    }

    fn said(e: Retained<NSError>) -> String {
        e.localizedDescription().to_string()
    }

    pub fn foreground_mask(picture: &[u8]) -> Result<Mask, String> {
        let (Some(request_class), Some(handler_class)) = (AnyClass::get(REQUEST), AnyClass::get(HANDLER)) else {
            return Err("Removing backgrounds needs macOS 14 or later.".into());
        };
        autoreleasepool(|_| {
            // SAFETY: each message is Vision's documented API on objects of
            // the classes named, with the argument and return types its
            // headers give (checked against the runtime in debug builds).
            unsafe {
                let data = NSData::with_bytes(picture);
                let options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
                let handler: Allocated<AnyObject> = msg_send![handler_class, alloc];
                let handler: Option<Retained<AnyObject>> = msg_send![handler, initWithData: &*data, options: &*options];
                let handler = handler.ok_or("Vision couldn't read the picture.")?;
                let request: Retained<AnyObject> = msg_send![request_class, new];
                let requests = NSArray::from_retained_slice(&[request.clone()]);
                let done: Result<(), Retained<NSError>> = msg_send![&*handler, performRequests: &*requests, error: _];
                done.map_err(said)?;
                let results: Option<Retained<NSArray<AnyObject>>> = msg_send![&*request, results];
                let Some(observation) = results.and_then(|r| r.firstObject()) else {
                    return Err("No subject found in that picture.".into());
                };
                let all: Retained<NSIndexSet> = msg_send![&*observation, allInstances];
                let mut error: Option<Retained<NSError>> = None;
                let buffer: *mut CVPixelBuffer = msg_send![
                    &*observation,
                    generateScaledMaskForImageForInstances: &*all,
                    fromRequestHandler: &*handler,
                    error: Some(&mut error)
                ];
                match buffer.as_ref() {
                    Some(b) => read_mask(b),
                    None => Err(error.map(said).unwrap_or_else(|| "Vision made no mask.".into())),
                }
            }
        })
    }

    /// The mask's pixels as bytes: Vision gives one float (0 to 1) per
    /// pixel, the picture's size.
    fn read_mask(buf: &CVPixelBuffer) -> Result<Mask, String> {
        let format = CVPixelBufferGetPixelFormatType(buf);
        // SAFETY: the buffer is locked while its memory is read, and each
        // read stays inside the rows CoreVideo says it has.
        unsafe {
            if CVPixelBufferLockBaseAddress(buf, CVPixelBufferLockFlags::ReadOnly) != kCVReturnSuccess {
                return Err("Couldn't read Vision's mask.".into());
            }
            let (w, h, stride) = (CVPixelBufferGetWidth(buf), CVPixelBufferGetHeight(buf), CVPixelBufferGetBytesPerRow(buf));
            let base = CVPixelBufferGetBaseAddress(buf) as *const u8;
            let px = match format {
                _ if base.is_null() || w == 0 || h == 0 => None,
                f if f == kCVPixelFormatType_OneComponent32Float && stride >= w * 4 => Some(
                    (0..h)
                        .flat_map(|y| {
                            let row = std::slice::from_raw_parts(base.add(y * stride) as *const f32, w);
                            row.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect::<Vec<u8>>()
                        })
                        .collect::<Vec<u8>>(),
                ),
                f if f == kCVPixelFormatType_OneComponent8 && stride >= w => {
                    Some((0..h).flat_map(|y| std::slice::from_raw_parts(base.add(y * stride), w).to_vec()).collect())
                }
                _ => None,
            };
            CVPixelBufferUnlockBaseAddress(buf, CVPixelBufferLockFlags::ReadOnly);
            let px = px.ok_or_else(|| format!("Vision's mask came in a layout we don't read ({format:#x})."))?;
            Mask::new(w as u32, h as u32, px).map_err(|e| e.to_string())
        }
    }
}

mod tests {
    /// Vision on this Mac, on the test picture (an owl drawn on a busy
    /// background): it must find the owl and not the background. Needs
    /// macOS 14 and Vision's model on the machine, so it's run by hand:
    /// `cargo test -p guild-desktop cutout -- --ignored --nocapture`.
    #[test]
    #[ignore = "runs Apple's Vision: by hand, on a Mac with macOS 14"]
    fn vision_cuts_the_owl_out_of_the_test_picture() {
        assert!(super::available(), "this Mac has no VNGenerateForegroundInstanceMaskRequest");
        let picture = include_bytes!("../../../crates/guild-core/tests/fixtures/sticker_subject.png");
        let t = std::time::Instant::now();
        let mask = super::foreground_mask(picture).unwrap();
        let (w, h) = (mask.width as usize, mask.height as usize);
        let at = |x: usize, y: usize| mask.alpha[y * w + x];
        let kept = mask.alpha.iter().filter(|&&a| a >= 128).count() as f64 / mask.alpha.len() as f64;
        println!("Vision: {w}×{h} mask in {} ms, {:.0}% kept, centre {}, corners {} {} {} {}", t.elapsed().as_millis(), kept * 100.0, at(w / 2, h / 2), at(4, 4), at(w - 5, 4), at(4, h - 5), at(w - 5, h - 5));
        assert_eq!((w, h), (480, 360), "the picture's size");
        assert!(at(w / 2, h / 2) >= 200, "the owl's middle is kept");
        for (x, y) in [(4, 4), (w - 5, 4), (4, h - 5), (w - 5, h - 5)] {
            assert!(at(x, y) <= 30, "the background's corner ({x},{y}) goes");
        }
        assert!((0.1..0.6).contains(&kept), "about the owl's share of the picture: {kept:.2}");
    }

    /// Vision's cut-outs of the pictures in `SG_CUTOUT_PICTURES`, saved in
    /// `SG_CUTOUT_OUT` beside the models' (guild-core's `compare_models`),
    /// to look at side by side.
    #[test]
    #[ignore = "runs Apple's Vision: by hand, on a Mac with macOS 14"]
    fn vision_reference_cutouts() {
        let dir = |k: &str| std::path::PathBuf::from(std::env::var(k).unwrap_or_else(|_| panic!("set {k}")));
        let (pictures, out) = (dir("SG_CUTOUT_PICTURES"), dir("SG_CUTOUT_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        for p in std::fs::read_dir(&pictures).unwrap().flatten().map(|e| e.path()) {
            let Ok(bytes) = std::fs::read(&p) else { continue };
            let Ok(img) = image::load_from_memory(&bytes) else { continue };
            let t = std::time::Instant::now();
            let Ok(mask) = super::foreground_mask(&bytes) else {
                println!("{}: Vision found nothing", p.display());
                continue;
            };
            let ms = t.elapsed().as_millis();
            let mut shown = img.to_rgba8();
            let w = shown.width();
            let mask = image::imageops::resize(&image::GrayImage::from_raw(mask.width, mask.height, mask.alpha).unwrap(), w, shown.height(), image::imageops::FilterType::Triangle);
            for (i, px) in shown.pixels_mut().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let check = if ((x / 16) + (y / 16)) % 2 == 0 { 200.0 } else { 120.0 };
                let a = mask.as_raw()[i] as f32 / 255.0;
                for k in 0..3 {
                    px.0[k] = (px.0[k] as f32 * a + check * (1.0 - a)).round() as u8;
                }
                px.0[3] = 255;
            }
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            shown.save(out.join(format!("{name}--vision.png"))).unwrap();
            println!("{name}: {ms} ms");
        }
    }
}
