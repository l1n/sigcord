//! The camera and the screen's pixels, for video calls on real Signal
//! (macOS). Only the Signal build has this; the demo makes its frames up
//! and never opens the camera or captures the screen.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput, AVCaptureSession, AVCaptureSessionPreset1280x720, AVCaptureSessionPreset640x480,
    AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    kCVPixelFormatType_32BGRA, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVReturnSuccess, CVPixelBuffer,
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRow, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{ns_string, NSDictionary, NSNumber, NSString};

use crate::pixels::{shrink4, tight_nv12, Pixels, MAX_H, MAX_W};

/// The camera's frames: at most 30 a second.
const CAMERA_GAP: Duration = Duration::from_millis(33);

/// A captured buffer's pixels, copied out: BGRA (shrunk to 1920×1080 at
/// most) or NV12 as it came. Other layouts: None.
pub fn copy_buffer(buf: &CVPixelBuffer) -> Option<Pixels> {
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
            (!base.is_null() && stride >= w * 4).then(|| {
                let src = std::slice::from_raw_parts(base, stride * (h - 1) + w * 4);
                let (w2, h2, px) = shrink4(src, w, h, stride, MAX_W, MAX_H);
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

/// Whether we may use the camera.
pub enum Access {
    Granted,
    /// Not asked yet: macOS asks the person.
    Ask,
    Denied,
}

pub fn camera_access() -> Access {
    // SAFETY: a framework constant, and a class method that only reads.
    let status = unsafe {
        let Some(video) = AVMediaTypeVideo else { return Access::Denied };
        AVCaptureDevice::authorizationStatusForMediaType(video)
    };
    if status == AVAuthorizationStatus::Authorized {
        Access::Granted
    } else if status == AVAuthorizationStatus::NotDetermined {
        Access::Ask
    } else {
        Access::Denied
    }
}

/// Ask for the camera (macOS asks once). `done` hears on another thread.
pub fn ask_camera(done: impl FnOnce(bool) + Send + 'static) {
    // SAFETY: a framework constant.
    let Some(video) = (unsafe { AVMediaTypeVideo }) else { return done(false) };
    let done = Mutex::new(Some(done));
    let block = block2::RcBlock::new(move |ok: Bool| {
        if let Some(d) = done.lock().unwrap().take() {
            d(ok.as_bool())
        }
    });
    // SAFETY: the block lives as long as AVFoundation keeps it (it copies it).
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &block) };
}

type OnFrame = Box<dyn Fn(Pixels) + Send + Sync>;

pub struct FrameIvars {
    on_frame: OnFrame,
    last: Mutex<Option<Instant>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Frames has no
    // Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "SignalGuildsCameraFrames"]
    #[ivars = FrameIvars]
    pub struct Frames;

    unsafe impl NSObjectProtocol for Frames {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Frames {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            let ivars = self.ivars();
            {
                let mut last = ivars.last.lock().unwrap();
                if last.is_some_and(|t| t.elapsed() < CAMERA_GAP) {
                    return;
                }
                *last = Some(Instant::now());
            }
            // SAFETY: the sample is valid for this call; its pixels are
            // copied out before it returns.
            if let Some(buf) = unsafe { sample.image_buffer() } {
                if let Some(p) = copy_buffer(&buf) {
                    (ivars.on_frame)(p)
                }
            }
        }
    }
);

impl Frames {
    fn new(on_frame: OnFrame) -> Retained<Self> {
        let this = Self::alloc().set_ivars(FrameIvars { on_frame, last: Mutex::new(None) });
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}

/// The camera's objects, to start and stop on the camera's own queue
/// (AVFoundation's advice: both block for a moment). The delegate goes last,
/// after the session has stopped calling it.
struct Running {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    _frames: Retained<Frames>,
}
// SAFETY: AVCaptureSession may be started and stopped from any queue; the
// output and delegate are only touched there and then released.
unsafe impl Send for Running {}

/// The camera, running until dropped.
pub struct Camera {
    running: Option<Running>,
    queue: DispatchRetained<DispatchQueue>,
}

impl Camera {
    /// The default camera at 1280×720 (or 640×480), in BGRA; each frame
    /// goes to `on_frame` on the camera's queue, at most 30 a second.
    pub fn open(on_frame: impl Fn(Pixels) + Send + Sync + 'static) -> Result<Camera, String> {
        // SAFETY: AVFoundation's documented setup, on objects made here.
        unsafe {
            let video = AVMediaTypeVideo.ok_or("This Mac has no video capture.")?;
            let device = AVCaptureDevice::defaultDeviceWithMediaType(video).ok_or("No camera was found.")?;
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|e| e.localizedDescription().to_string())?;
            let session = AVCaptureSession::new();
            for preset in [AVCaptureSessionPreset1280x720, AVCaptureSessionPreset640x480] {
                if session.canSetSessionPreset(preset) {
                    session.setSessionPreset(preset);
                    break;
                }
            }
            if !session.canAddInput(&input) {
                return Err("The camera is in use.".into());
            }
            session.addInput(&input);
            let output = AVCaptureVideoDataOutput::new();
            // kCVPixelBufferPixelFormatTypeKey: BGRA, as GPUI draws.
            let bgra = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
            let value: &AnyObject = &bgra;
            let settings = NSDictionary::<NSString, AnyObject>::from_slices(&[ns_string!("PixelFormatType")], &[value]);
            output.setVideoSettings(Some(&settings));
            output.setAlwaysDiscardsLateVideoFrames(true);
            let frames = Frames::new(Box::new(on_frame));
            let queue = DispatchQueue::new("signal-guilds.camera", None);
            output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*frames)), Some(&queue));
            if !session.canAddOutput(&output) {
                return Err("The camera's video couldn't be read.".into());
            }
            session.addOutput(&output);
            let start = Running { session: session.clone(), output: output.clone(), _frames: frames.clone() };
            queue.exec_async(move || {
                let start = start;
                start.session.startRunning()
            });
            Ok(Camera { running: Some(Running { session, output, _frames: frames }), queue })
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        let Some(r) = self.running.take() else { return };
        self.queue.exec_async(move || {
            let r = r;
            // SAFETY: see Running.
            unsafe {
                r.session.stopRunning();
                r.output.setSampleBufferDelegate_queue(None, None);
            }
        });
    }
}
