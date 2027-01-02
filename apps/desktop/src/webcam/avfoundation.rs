//! A Mac's cameras, through AVFoundation. Only the Signal build has this;
//! the demo makes its frames up and never opens the camera. The tests
//! hand it frames and errors made there, and ask it for no camera.

use super::{Access, CameraInfo, CameraTrouble, Frames, System};
use crate::mac_frames::{copy_buffer, Latest};
use crate::pixels::Pixels;
use dispatch2::DispatchQueue;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureDeviceWasDisconnectedNotification, AVCaptureOutput, AVCaptureSession, AVCaptureSessionErrorKey,
    AVCaptureSessionPreset1280x720, AVCaptureSessionPreset640x480, AVCaptureSessionRuntimeErrorNotification, AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate, AVError,
    AVFoundationErrorDomain, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{ns_string, NSDictionary, NSError, NSNotification, NSNotificationCenter, NSNotificationName, NSNumber, NSString};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Slot = Arc<Latest<CameraTrouble>>;

pub struct Devices;

impl System for Devices {
    fn access(&self) -> Access {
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

    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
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

    /// macOS's own default first, so it's the one until another's chosen.
    fn list(&self) -> Result<Vec<CameraInfo>, CameraTrouble> {
        autoreleasepool(|_| {
            // SAFETY: class methods and properties that only read. The
            // listing by media type is deprecated for one that takes kinds
            // of camera, but it finds every kind, those newer than macOS 12
            // (whose names we couldn't link) included.
            #[allow(deprecated)]
            let (default, all) = unsafe {
                let video = AVMediaTypeVideo.ok_or(CameraTrouble::None)?;
                (AVCaptureDevice::defaultDeviceWithMediaType(video), AVCaptureDevice::devicesWithMediaType(video))
            };
            // SAFETY: as above.
            let info = |d: &AVCaptureDevice| unsafe { CameraInfo { id: d.uniqueID().to_string(), name: d.localizedName().to_string() } };
            Ok(default_first(default.map(|d| info(&d)), all.iter().map(|d| info(&d)).collect()))
        })
    }

    fn open(&self, id: &str) -> Result<Box<dyn Frames>, CameraTrouble> {
        autoreleasepool(|_| Ok(Box::new(On::open(id)?) as _))
    }
}

fn default_first(default: Option<CameraInfo>, all: Vec<CameraInfo>) -> Vec<CameraInfo> {
    let rest: Vec<_> = all.into_iter().filter(|c| default.as_ref().is_none_or(|d| d.id != c.id)).collect();
    default.into_iter().chain(rest).collect()
}

/// AVFoundation's errors in core's words, where it has some.
fn trouble(e: &NSError) -> CameraTrouble {
    // SAFETY: a framework constant.
    let ours = unsafe { AVFoundationErrorDomain }.is_some_and(|d| *e.domain() == *d);
    match AVError(e.code()) {
        AVError::DeviceAlreadyUsedByAnotherSession | AVError::DeviceInUseByAnotherApplication | AVError::DeviceLockedForConfigurationByAnotherProcess if ours => CameraTrouble::Busy,
        AVError::DeviceWasDisconnected | AVError::DeviceNotConnected if ours => CameraTrouble::Unplugged,
        AVError::ApplicationIsNotAuthorized | AVError::ApplicationIsNotAuthorizedToUseDevice if ours => CameraTrouble::NotAllowed,
        _ => CameraTrouble::Failed(e.localizedDescription().to_string()),
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Taker has no
    // Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "SignalGuildsCameraFrames"]
    #[ivars = Slot]
    struct Taker;

    unsafe impl NSObjectProtocol for Taker {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Taker {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            take(sample, self.ivars());
        }
    }
);

fn take(sample: &CMSampleBuffer, slot: &Slot) {
    // SAFETY: the sample is valid for this call; its pixels are copied out
    // before it returns.
    if let Some(p) = unsafe { sample.image_buffer() }.and_then(|b| copy_buffer(&b, None)) {
        slot.put(p)
    }
}

/// Hears a notification about one object until dropped.
struct Hears(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Hears {
    fn on(name: &NSNotificationName, about: &AnyObject, then: impl Fn(&NSNotification) + 'static) -> Hears {
        // SAFETY: NSNotificationCenter gives a notification that lives for
        // the call.
        let block = block2::RcBlock::new(move |n: NonNull<NSNotification>| then(unsafe { n.as_ref() }));
        // SAFETY: with no queue the block runs where the notification is
        // posted, on any thread: what's captured (a Slot) may go there.
        Hears(unsafe { NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(name), Some(about), None, &block) })
    }

    /// The device is gone.
    fn unplugged(device: &AnyObject, slot: &Slot) -> Hears {
        let slot = slot.clone();
        // SAFETY: a framework constant.
        Hears::on(unsafe { AVCaptureDeviceWasDisconnectedNotification }, device, move |_| slot.end(CameraTrouble::Unplugged))
    }

    /// The session stopped by itself.
    fn failed(session: &AnyObject, slot: &Slot) -> Hears {
        let slot = slot.clone();
        // SAFETY: a framework constant.
        Hears::on(unsafe { AVCaptureSessionRuntimeErrorNotification }, session, move |n| {
            // SAFETY: as above.
            let e = n.userInfo().and_then(|i| i.objectForKey(unsafe { AVCaptureSessionErrorKey })).and_then(|e| e.downcast::<NSError>().ok());
            slot.end(e.map_or(CameraTrouble::NoPicture, |e| trouble(&e)));
        })
    }
}

impl Drop for Hears {
    fn drop(&mut self) {
        let one: &ProtocolObject<dyn NSObjectProtocol> = &self.0;
        // SAFETY: what addObserver gave.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(one.as_ref()) }
    }
}

/// A camera that's on. It lives on the camera's thread (webcam.rs), as
/// AVFoundation advises: starting and stopping block for a moment.
struct On {
    device: Retained<AVCaptureDevice>,
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    _taker: Retained<Taker>,
    _hears: [Hears; 2],
    slot: Slot,
}

impl On {
    /// At 1280×720 (or 640×480), in BGRA.
    fn open(id: &str) -> Result<On, CameraTrouble> {
        // SAFETY: AVFoundation's documented setup, on objects made here.
        unsafe {
            // Gone since it was listed.
            let device = AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)).ok_or(CameraTrouble::Unplugged)?;
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|e| trouble(&e))?;
            let session = AVCaptureSession::new();
            for preset in [AVCaptureSessionPreset1280x720, AVCaptureSessionPreset640x480] {
                if session.canSetSessionPreset(preset) {
                    session.setSessionPreset(preset);
                    break;
                }
            }
            if !session.canAddInput(&input) {
                return Err(CameraTrouble::Busy);
            }
            session.addInput(&input);
            let output = AVCaptureVideoDataOutput::new();
            // kCVPixelBufferPixelFormatTypeKey: BGRA, as GPUI draws.
            let bgra = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
            let value: &AnyObject = &bgra;
            let settings = NSDictionary::<NSString, AnyObject>::from_slices(&[ns_string!("PixelFormatType")], &[value]);
            output.setVideoSettings(Some(&settings));
            output.setAlwaysDiscardsLateVideoFrames(true);
            let slot = Slot::default();
            let taker = Taker::alloc().set_ivars(slot.clone());
            let taker: Retained<Taker> = msg_send![super(taker), init];
            let queue = DispatchQueue::new("signal-guilds.camera", None);
            output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*taker)), Some(&queue));
            if !session.canAddOutput(&output) {
                // Not translated: a cause for us.
                return Err(CameraTrouble::Failed("The camera's video couldn't be read.".into()));
            }
            session.addOutput(&output);
            let hears = [Hears::unplugged(&device, &slot), Hears::failed(&session, &slot)];
            session.startRunning();
            Ok(On { device, session, output, _taker: taker, _hears: hears, slot })
        }
    }
}

impl Frames for On {
    fn next(&mut self, wait: Duration) -> Result<Option<Pixels>, CameraTrouble> {
        let got = self.slot.next(wait)?;
        // SAFETY: a property that only reads. In case the notification
        // didn't come.
        if got.is_none() && !unsafe { self.device.isConnected() } {
            return Err(CameraTrouble::Unplugged);
        }
        Ok(got)
    }
}

impl Drop for On {
    fn drop(&mut self) {
        // SAFETY: on the thread that started it; the delegate goes last,
        // after the session has stopped calling it.
        autoreleasepool(|_| unsafe {
            self.session.stopRunning();
            self.output.setSampleBufferDelegate_queue(None, None);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac_frames::tests::{buffer, sample};
    use core::prelude::v1::test;

    fn cam(id: &str) -> CameraInfo {
        CameraInfo { id: id.into(), name: id.to_uppercase() }
    }

    #[test]
    fn macos_default_goes_first() {
        let ids = |v: Vec<CameraInfo>| v.into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(default_first(Some(cam("b")), vec![cam("a"), cam("b"), cam("c")])), ["b", "a", "c"]);
        assert_eq!(ids(default_first(None, vec![cam("a"), cam("b")])), ["a", "b"]);
        assert_eq!(ids(default_first(Some(cam("b")), vec![])), ["b"]);
    }

    fn error(code: isize, domain: &NSString) -> Retained<NSError> {
        NSError::new(code, domain)
    }

    #[test]
    fn its_errors_in_cores_words() {
        // SAFETY: a framework constant.
        let av = unsafe { AVFoundationErrorDomain }.unwrap();
        let of = |e: AVError| trouble(&error(e.0, av));
        assert_eq!(of(AVError::DeviceInUseByAnotherApplication), CameraTrouble::Busy);
        assert_eq!(of(AVError::DeviceAlreadyUsedByAnotherSession), CameraTrouble::Busy);
        assert_eq!(of(AVError::DeviceWasDisconnected), CameraTrouble::Unplugged);
        assert_eq!(of(AVError::ApplicationIsNotAuthorizedToUseDevice), CameraTrouble::NotAllowed);
        assert!(matches!(of(AVError::Unknown), CameraTrouble::Failed(w) if !w.is_empty()));
        // The same number from somewhere else means something else.
        assert!(matches!(trouble(&error(AVError::DeviceWasDisconnected.0, ns_string!("elsewhere"))), CameraTrouble::Failed(_)));
    }

    #[test]
    fn a_sample_becomes_the_newest_frame() {
        let slot = Slot::default();
        take(&sample(&buffer(8, 6, |x, _| if x < 4 { [255, 0, 0] } else { [0, 0, 255] })), &slot);
        let Ok(Some(Pixels::Bgra { w: 8, h: 6, px })) = slot.next(Duration::ZERO) else { panic!("no frame") };
        assert_eq!((&px[..3], &px[28..31]), (&[0u8, 0, 255][..], &[255u8, 0, 0][..]));
    }

    /// The notifications themselves, about a device and a session that are
    /// only names here.
    #[test]
    fn unplugged_and_failed_end_it() {
        let post = |name: &NSNotificationName, about: &AnyObject, info: Option<&NSDictionary>| unsafe {
            NSNotificationCenter::defaultCenter().postNotificationName_object_userInfo(name, Some(about), info)
        };
        let (gone, failed) = unsafe { (AVCaptureDeviceWasDisconnectedNotification, AVCaptureSessionRuntimeErrorNotification) };
        let (ours, other) = (NSObject::new(), NSObject::new());
        let slot = Slot::default();
        let hears = Hears::unplugged(&ours, &slot);
        post(gone, &other, None);
        assert!(slot.next(Duration::ZERO) == Ok(None), "another camera's going is nothing to ours");
        post(gone, &ours, None);
        assert!(slot.next(Duration::ZERO) == Err(CameraTrouble::Unplugged));
        drop(hears);

        let slot = Slot::default();
        let hears = Hears::failed(&ours, &slot);
        let e = error(AVError::DeviceInUseByAnotherApplication.0, unsafe { AVFoundationErrorDomain }.unwrap());
        let e: &AnyObject = &e;
        let info = NSDictionary::<NSString, AnyObject>::from_slices(&[unsafe { AVCaptureSessionErrorKey }], &[e]);
        // SAFETY: only its type's parameters go.
        post(failed, &ours, Some(unsafe { info.cast_unchecked::<AnyObject, AnyObject>() }));
        assert!(slot.next(Duration::ZERO) == Err(CameraTrouble::Busy));
        // Heard no more once it's dropped.
        drop(hears);
        let slot2 = Slot::default();
        drop(Hears::failed(&ours, &slot2));
        post(failed, &ours, None);
        assert!(slot2.next(Duration::ZERO) == Ok(None));
    }
}
