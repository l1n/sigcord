//! Our own video player (see DESIGN.md, Videos and GIFs). On the Mac it's
//! AVFoundation's: an AVPlayer per video on screen, whose frames we pull
//! from an AVPlayerItemVideoOutput as CoreVideo pixel buffers (NV12, on the
//! GPU) that GPUI draws as they are (`surface()`), with no copy to RGBA.
//! AVFoundation decodes on its own threads, scaled to the size the video
//! is drawn at. A poster (the first frame), the size and the length come
//! from AVAssetImageGenerator, called off the UI thread. Elsewhere there's
//! no player: the app shows the poster's box and Save.
//!
//! Players are made and used on the main thread (GPUI's), as AVPlayer asks.

use std::path::Path;

/// How to play.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Opts {
    /// From the start again at the end (Signal's GIFs).
    pub looping: bool,
    pub muted: bool,
    /// The pixels it's drawn at; none: its own.
    pub size: Option<(u32, u32)>,
    /// Turned upright first (a phone's video, recorded on its side).
    pub turned: bool,
}

/// Where a player is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub ready: bool,
    pub failed: bool,
    pub playing: bool,
    /// At the end (and not looping).
    pub ended: bool,
    pub muted: bool,
    /// Seconds in.
    pub position: f64,
    pub duration: Option<f64>,
}

/// What a video file is, read off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    /// Upright pixels.
    pub width: u32,
    pub height: u32,
    pub duration: Option<f64>,
    /// Stored on its side, with a turn to apply.
    pub turned: bool,
    /// The first frame, fitted to the size asked: (w, h, BGRA).
    pub poster: Option<(u32, u32, Vec<u8>)>,
}

/// The decode size for a box `w`×`h` points on a screen of `scale`: even
/// (NV12's halves), never bigger than the video, at least 2.
pub fn decode_size(box_pts: (f32, f32), scale: f32, video: Option<(u32, u32)>) -> (u32, u32) {
    let (mut w, mut h) = ((box_pts.0 * scale).round().max(2.) as u32, (box_pts.1 * scale).round().max(2.) as u32);
    if let Some((vw, vh)) = video.filter(|v| v.0 > 0 && v.1 > 0) {
        if w > vw || h > vh {
            (w, h) = (vw, vh);
        }
    }
    (w.max(2) & !1, h.max(2) & !1)
}

#[cfg(target_os = "macos")]
pub use mac::{probe, Frame, Player};

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_av_foundation::{
        AVAssetImageGenerator, AVMediaTypeVideo, AVPlayer, AVPlayerActionAtItemEnd, AVPlayerItem, AVPlayerItemStatus, AVPlayerItemVideoOutput, AVURLAsset, AVVideoComposition,
    };
    use objc2_core_foundation::{CFRetained, CGAffineTransform, CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextGetBytesPerRow, CGBitmapContextGetData, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo};
    use objc2_core_media::{kCMTimeZero, CMTime, CMTimeFlags};
    use objc2_core_video::{kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, CVPixelBuffer};
    use objc2_foundation::{ns_string, NSDictionary, NSNumber, NSString, NSURL};
    use std::cell::{Cell, RefCell};

    /// A frame, as GPUI's `surface()` takes it.
    pub type Frame = CFRetained<CVPixelBuffer>;

    pub struct Player {
        player: Retained<AVPlayer>,
        item: Retained<AVPlayerItem>,
        output: Retained<AVPlayerItemVideoOutput>,
        /// The newest frame, kept to draw again until the next.
        frame: RefCell<Option<Frame>>,
        looping: bool,
        /// Asked to play (a looping one starts over at the end).
        wanted: Cell<bool>,
    }

    fn seconds(t: CMTime) -> Option<f64> {
        let ok = t.flags.contains(CMTimeFlags::Valid) && !t.flags.contains(CMTimeFlags::Indefinite) && t.timescale > 0;
        // SAFETY: a plain conversion of a valid time.
        ok.then(|| unsafe { t.seconds() }).filter(|s| s.is_finite())
    }

    fn url(path: &Path) -> Retained<NSURL> {
        NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
    }

    impl Player {
        /// Open `path` (paused). Main thread only.
        pub fn open(path: &Path, opts: Opts) -> Result<Player, String> {
            let mtm = MainThreadMarker::new().ok_or("players live on the main thread")?;
            // SAFETY: AVFoundation's documented calls on the main thread, with
            // a file URL; the dictionary holds the CoreVideo keys and values
            // the output expects.
            unsafe {
                let asset = AVURLAsset::URLAssetWithURL_options(&url(path), None);
                let item = AVPlayerItem::playerItemWithAsset(&asset, mtm);
                if opts.turned {
                    // Upright, as a player's layer would show it.
                    #[allow(deprecated)]
                    item.setVideoComposition(Some(&AVVideoComposition::videoCompositionWithPropertiesOfAsset(&asset)));
                }
                // NV12 in IOSurfaces Metal can read: what GPUI's surface() draws.
                let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
                let yes = NSNumber::new_bool(true);
                let empty = NSDictionary::<NSString, AnyObject>::new();
                let mut keys = vec![ns_string!("PixelFormatType"), ns_string!("MetalCompatibility"), ns_string!("IOSurfaceProperties")];
                let mut values: Vec<&AnyObject> = vec![&format, &yes, &empty];
                let size = opts.size.map(|(w, h)| (NSNumber::new_u32(w), NSNumber::new_u32(h)));
                if let Some((w, h)) = &size {
                    keys.extend([ns_string!("Width"), ns_string!("Height")]);
                    values.extend([&**w as &AnyObject, &**h as &AnyObject]);
                }
                let attrs = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
                let output = AVPlayerItemVideoOutput::initWithPixelBufferAttributes(AVPlayerItemVideoOutput::alloc(), Some(&attrs));
                item.addOutput(&output);
                let player = AVPlayer::playerWithPlayerItem(Some(&item), mtm);
                player.setActionAtItemEnd(AVPlayerActionAtItemEnd::Pause);
                player.setMuted(opts.muted);
                // A GIF in the chat doesn't keep the screen awake.
                player.setPreventsDisplaySleepDuringVideoPlayback(!opts.looping);
                Ok(Player { player, item, output, frame: RefCell::new(None), looping: opts.looping, wanted: Cell::new(false) })
            }
        }

        pub fn play(&self) {
            self.wanted.set(true);
            if self.status().ended {
                self.seek(0.);
            }
            // SAFETY: main thread (Player is made there and isn't Send).
            unsafe { self.player.play() }
        }

        pub fn pause(&self) {
            self.wanted.set(false);
            // SAFETY: as play.
            unsafe { self.player.pause() }
        }

        pub fn seek(&self, secs: f64) {
            // SAFETY: as play; a valid time.
            unsafe {
                let t = CMTime::with_seconds(secs.max(0.), 600);
                self.player.seekToTime_toleranceBefore_toleranceAfter(t, kCMTimeZero, kCMTimeZero);
            }
        }

        pub fn set_muted(&self, on: bool) {
            // SAFETY: as play.
            unsafe { self.player.setMuted(on) }
        }

        pub fn status(&self) -> Status {
            // SAFETY: as play; reading properties.
            unsafe {
                let st = self.item.status();
                let duration = seconds(self.item.duration());
                let position = seconds(self.player.currentTime()).unwrap_or(0.);
                let ended = !self.looping && duration.is_some_and(|d| position >= d - 0.05);
                Status {
                    ready: st == AVPlayerItemStatus::ReadyToPlay,
                    failed: st == AVPlayerItemStatus::Failed,
                    playing: self.player.rate() != 0.,
                    ended,
                    muted: self.player.isMuted(),
                    position: duration.map_or(position, |d| position.min(d)),
                    duration,
                }
            }
        }

        /// Keep going: a looping one starts over at its end. Call it as
        /// frames are drawn.
        pub fn tick(&self) {
            if !self.looping || !self.wanted.get() {
                return;
            }
            // SAFETY: as play.
            unsafe {
                let d = seconds(self.item.duration());
                let at = seconds(self.player.currentTime()).unwrap_or(0.);
                if self.player.rate() == 0. && d.is_some_and(|d| at >= d - 0.05) {
                    self.seek(0.);
                    self.player.play();
                }
            }
        }

        /// The picture to draw now: a new one if it's come, else the last.
        pub fn frame(&self) -> Option<Frame> {
            // SAFETY: as play; the output hands back a retained buffer.
            unsafe {
                let t = self.item.currentTime();
                if self.output.hasNewPixelBufferForItemTime(t) {
                    if let Some(b) = self.output.copyPixelBufferForItemTime_itemTimeForDisplay(t, std::ptr::null_mut()) {
                        *self.frame.borrow_mut() = Some(CFRetained::from(b));
                    }
                }
            }
            self.frame.borrow().clone()
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            // SAFETY: as play. Letting go of the item frees its decoder now.
            unsafe {
                self.player.pause();
                self.player.replaceCurrentItemWithPlayerItem(None);
            }
        }
    }

    fn is_identity(t: &CGAffineTransform) -> bool {
        t.a == 1. && t.b == 0. && t.c == 0. && t.d == 1.
    }

    /// Read a video file: its upright size, length and first frame, the
    /// frame fitted inside `max` pixels. Any thread; it blocks while
    /// AVFoundation decodes, so not the UI's.
    pub fn probe(path: &Path, max: (u32, u32)) -> Result<Probe, String> {
        // SAFETY: AVFoundation's asset and image calls, which may run off the
        // main thread; the bitmap context owns its memory, read only while
        // it lives and inside the rows it says it has.
        unsafe {
            let asset = AVURLAsset::URLAssetWithURL_options(&url(path), None);
            let video = AVMediaTypeVideo.ok_or("no video type")?;
            #[allow(deprecated)]
            let track = asset.tracksWithMediaType(video).firstObject().ok_or("no picture in it")?;
            let (n, t) = (track.naturalSize(), track.preferredTransform());
            let (w, h) = ((t.a * n.width + t.c * n.height).abs(), (t.b * n.width + t.d * n.height).abs());
            #[allow(deprecated)]
            let duration = seconds(asset.duration());
            let gen = AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset);
            gen.setAppliesPreferredTrackTransform(true);
            gen.setMaximumSize(CGSize { width: max.0 as f64, height: max.1 as f64 });
            #[allow(deprecated)]
            let poster = gen.copyCGImageAtTime_actualTime_error(kCMTimeZero, std::ptr::null_mut()).ok().and_then(|img| bgra(&img));
            Ok(Probe { width: w.round() as u32, height: h.round() as u32, duration, turned: !is_identity(&t), poster })
        }
    }

    /// A CGImage's pixels as GPUI's BGRA (premultiplied, as it draws them).
    fn bgra(img: &CGImage) -> Option<(u32, u32, Vec<u8>)> {
        let (w, h) = (CGImage::width(Some(img)), CGImage::height(Some(img)));
        if w == 0 || h == 0 {
            return None;
        }
        // SAFETY: see probe.
        unsafe {
            let space = CGColorSpace::new_device_rgb()?;
            let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
            let ctx: CFRetained<CGContext> = CGBitmapContextCreate(std::ptr::null_mut(), w, h, 8, 0, Some(&space), info)?;
            CGContext::draw_image(Some(&ctx), CGRect { origin: CGPoint { x: 0., y: 0. }, size: CGSize { width: w as f64, height: h as f64 } }, Some(img));
            let (data, stride) = (CGBitmapContextGetData(Some(&ctx)) as *const u8, CGBitmapContextGetBytesPerRow(Some(&ctx)));
            if data.is_null() || stride < w * 4 {
                return None;
            }
            let mut px = Vec::with_capacity(w * h * 4);
            for row in 0..h {
                px.extend_from_slice(std::slice::from_raw_parts(data.add(row * stride), w * 4));
            }
            Some((w as u32, h as u32, px))
        }
    }
}

/// Not a Mac: no player (the chat shows the poster's box and Save).
#[cfg(not(target_os = "macos"))]
mod none {
    use super::*;

    pub type Frame = ();

    pub struct Player;

    impl Player {
        pub fn open(_: &Path, _: Opts) -> Result<Player, String> {
            Err("no video player here".into())
        }
        pub fn play(&self) {}
        pub fn pause(&self) {}
        pub fn seek(&self, _: f64) {}
        pub fn set_muted(&self, _: bool) {}
        pub fn status(&self) -> Status {
            Status::default()
        }
        pub fn tick(&self) {}
        pub fn frame(&self) -> Option<Frame> {
            None
        }
    }

    pub fn probe(_: &Path, _: (u32, u32)) -> Result<Probe, String> {
        Err("no video player here".into())
    }
}

#[cfg(not(target_os = "macos"))]
pub use none::{probe, Frame, Player};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_at_the_size_drawn_never_bigger_than_the_video() {
        // 240×135 points on a 2× screen: 480×270.
        assert_eq!(decode_size((240., 135.), 2., Some((1920, 1080))), (480, 270));
        // Bigger than the video: the video's own.
        assert_eq!(decode_size((400., 300.), 2., Some((480, 270))), (480, 270));
        // Odd sizes round down to even, for NV12's half-size colour.
        assert_eq!(decode_size((100.5, 50.5), 1., None), (100, 50));
        assert_eq!(decode_size((0., 0.), 2., None), (2, 2));
    }

    /// AVFoundation reads the demo's video: its size, length and poster.
    #[cfg(target_os = "macos")]
    #[test]
    fn probes_the_demo_video() {
        let dir = std::env::temp_dir().join(format!("sg-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("owl-flight.mp4");
        std::fs::write(&path, guild_core::demo::clips::FLIGHT).unwrap();
        let p = probe(&path, (240, 240)).unwrap();
        assert_eq!((p.width, p.height), guild_core::demo::clips::FLIGHT_SIZE);
        assert!(!p.turned);
        assert!((p.duration.unwrap() - 4.).abs() < 0.1, "{:?}", p.duration);
        let (w, h, px) = p.poster.unwrap();
        // Fitted inside 240×240, its shape kept.
        assert_eq!((w, h), (240, 135));
        assert_eq!(px.len(), (w * h * 4) as usize);
        // The first frame: the moon low on the left, a dark sky round it.
        let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..][..4];
        let sky = at(200, 10);
        assert!(sky[2] < 60 && sky[0] > 60, "a night sky (BGRA): {sky:?}");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(probe(&dir.join("missing.mp4"), (10, 10)).is_err());
    }
}
