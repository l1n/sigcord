//! macOS's picker and the frames of what was picked (ScreenCaptureKit).
//! Only the Signal build has this. The tests hand it frames, answers and
//! errors made there, and never put the picker up, list what's on the
//! screen or start a stream: each would ask the person, or read theirs.

use super::mac::{Chosen, Found, Source, System};
use super::*;
use crate::mac_frames::{copy_buffer, Latest, Part};
use crate::pixels;
use dispatch2::{DispatchQueue, MainThreadBound};
use guild_core::capture::screen_size;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread, DefinedClass, MainThreadMarker};
use objc2_app_kit::NSScreen;
use objc2_core_foundation::{CFDictionary, CGRect};
use objc2_core_graphics::{CGDisplayCopyDisplayMode, CGDisplayMode, CGRectMakeWithDictionaryRepresentation};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{ns_string, NSArray, NSDictionary, NSError, NSNumber, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCContentSharingPicker, SCContentSharingPickerConfiguration, SCContentSharingPickerMode, SCContentSharingPickerObserver, SCDisplay, SCFrameStatus, SCShareableContent,
    SCShareableContentStyle, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamErrorCode, SCStreamFrameInfoContentRect, SCStreamFrameInfoScaleFactor, SCStreamFrameInfoStatus,
    SCStreamOutput, SCStreamOutputType,
};
use std::sync::Mutex;

type Slot = Arc<Latest<ScreenTrouble>>;

pub struct Kit;

impl System for Kit {
    /// macOS 14 and later.
    fn asks(&self) -> bool {
        AnyClass::get(c"SCContentSharingPicker").is_some()
    }

    fn ask(&self, chosen: Chosen) -> Box<dyn Send> {
        let Some(main) = MainThreadMarker::new() else {
            // Not translated: for us.
            chosen(Err(ScreenTrouble::Failed("macOS asks only from the main thread.".into())));
            return Box::new(());
        };
        let observer = Observer::new(chosen);
        // SAFETY: the picker's documented use, on the main thread.
        unsafe {
            let picker = SCContentSharingPicker::sharedPicker();
            let only = SCContentSharingPickerConfiguration::new();
            only.setAllowedPickerModes(SCContentSharingPickerMode::SingleWindow | SCContentSharingPickerMode::SingleDisplay);
            // Another screen or window is another share, as on Linux.
            only.setAllowsChangingSelectedContent(false);
            picker.setDefaultConfiguration(&only);
            picker.setMaximumStreamCount(Some(&NSNumber::new_i32(1)));
            picker.addObserver(ProtocolObject::from_ref(&*observer));
            picker.setActive(true);
            picker.present();
        }
        Box::new(Asked(MainThreadBound::new(observer, main)))
    }

    /// macOS asks for Screen Recording the first time.
    fn screens(&self, found: Found) {
        let names = MainThreadMarker::new().map(screen_names).unwrap_or_default();
        let found = Mutex::new(Some(found));
        let block = block2::RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
            let Some(found) = found.lock().unwrap().take() else { return };
            // SAFETY: each is null or lives for this call.
            let (content, error) = unsafe { (content.as_ref(), error.as_ref()) };
            found(match (content, error) {
                (Some(c), None) => {
                    // SAFETY: a property that only reads.
                    let there: Vec<Shareable> = unsafe { c.displays() }.iter().enumerate().map(|(i, d)| screen(i, d, &names)).collect();
                    if there.is_empty() { Err(ScreenTrouble::Failed(guild_core::capture::NO_SCREEN.text().into())) } else { Ok(there) }
                }
                (_, Some(e)) => Err(ScreenTrouble::Failed(e.localizedDescription().to_string())),
                // Not translated: a cause for us.
                (None, None) => Err(ScreenTrouble::Failed("macOS gave no answer.".into())),
            })
        });
        // SAFETY: the block is copied, and what it holds may go to any thread.
        unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true, true, &block) };
    }
}

/// The screens' names by their display's number; the first is the one with
/// the menu bar.
fn screen_names(main: MainThreadMarker) -> Vec<(u32, String)> {
    let number = ns_string!("NSScreenNumber");
    let id = |s: &NSScreen| s.deviceDescription().objectForKey(number)?.downcast::<NSNumber>().ok().map(|n| n.as_u32());
    NSScreen::screens(main).iter().filter_map(|s| Some((id(&s)?, s.localizedName().to_string()))).collect()
}

fn screen(i: usize, display: Retained<SCDisplay>, names: &[(u32, String)]) -> Shareable {
    // SAFETY: a property that only reads.
    let id = unsafe { display.displayID() };
    let mode = CGDisplayCopyDisplayMode(id);
    let (w, h) = (CGDisplayMode::pixel_width(mode.as_deref()) as u32, CGDisplayMode::pixel_height(mode.as_deref()) as u32);
    // SAFETY: a new filter, of a display that was listed.
    let filter = unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &NSArray::new()) };
    let name = names.iter().find(|n| n.0 == id).map_or_else(|| guild_core::capture::numbered(i + 1), |n| n.1.clone());
    Shareable {
        choice: ShareChoice::screen(name, w, h, names.first().is_some_and(|n| n.0 == id)),
        source: Arc::new(Picked { filter, size: (w, h), window: false }),
    }
}

/// The picker, up or picked from. It stays active while the share runs, as
/// macOS's menu for the share wants.
struct Asked(MainThreadBound<Retained<Observer>>);

impl Drop for Asked {
    fn drop(&mut self) {
        // Straight away on the main thread, where the app drops it.
        self.0.get_on_main(|o| {
            // Whoever asked has gone.
            o.ivars().lock().unwrap().take();
            // SAFETY: the picker's documented use, on the main thread, and
            // not while it calls the observer: its answers only go on a
            // channel to the app (own_video.rs).
            unsafe {
                let picker = SCContentSharingPicker::sharedPicker();
                picker.removeObserver(ProtocolObject::from_ref(&**o));
                picker.setActive(false);
            }
        });
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Observer has no
    // Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "SignalGuildsPickerObserver"]
    #[ivars = Mutex<Option<Chosen>>]
    struct Observer;

    unsafe impl NSObjectProtocol for Observer {}

    unsafe impl SCContentSharingPickerObserver for Observer {
        #[unsafe(method(contentSharingPicker:didCancelForStream:))]
        fn cancelled(&self, _picker: &SCContentSharingPicker, _stream: Option<&SCStream>) {
            self.answer(|| Err(ScreenTrouble::Cancelled));
        }

        #[unsafe(method(contentSharingPicker:didUpdateWithFilter:forStream:))]
        fn picked(&self, _picker: &SCContentSharingPicker, filter: &SCContentFilter, _stream: Option<&SCStream>) {
            self.answer(|| Ok(Arc::new(Picked::by_person(filter))));
        }

        #[unsafe(method(contentSharingPickerStartDidFailWithError:))]
        fn failed(&self, error: Option<&NSError>) {
            self.answer(|| Err(ScreenTrouble::Failed(words(error))));
        }
    }
);

impl Observer {
    fn new(chosen: Chosen) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Mutex::new(Some(chosen)));
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }

    /// The first answer counts; what the picker says of a share that's on
    /// changes nothing.
    fn answer(&self, what: impl FnOnce() -> Result<Arc<dyn Source>, ScreenTrouble>) {
        // Not held while it's told.
        let chosen = self.ivars().lock().unwrap().take();
        if let Some(chosen) = chosen {
            chosen(what())
        }
    }
}

/// What the person picked.
struct Picked {
    filter: Retained<SCContentFilter>,
    /// In its pixels.
    size: (u32, u32),
    window: bool,
}
// SAFETY: a filter isn't changed once made, and ScreenCaptureKit itself
// hands it from thread to thread.
unsafe impl Send for Picked {}
// SAFETY: as above.
unsafe impl Sync for Picked {}

impl Picked {
    /// From macOS's picker, so on macOS 14, where a filter says these.
    fn by_person(filter: &SCContentFilter) -> Picked {
        // SAFETY: properties that only read.
        let (rect, scale, style) = unsafe { (filter.contentRect(), f64::from(filter.pointPixelScale()), filter.style()) };
        let px = |v: f64| (v * scale).round().max(1.) as u32;
        Picked { filter: retained(filter), size: (px(rect.size.width), px(rect.size.height)), window: style == SCShareableContentStyle::Window }
    }
}

fn retained(filter: &SCContentFilter) -> Retained<SCContentFilter> {
    use objc2::Message as _;
    filter.retain()
}

impl Source for Picked {
    fn open(&self) -> Result<Box<dyn Grab>, ScreenTrouble> {
        autoreleasepool(|_| Ok(Box::new(On::start(self)?) as _))
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Taker has no
    // Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "SignalGuildsScreenFrames"]
    #[ivars = (Slot, bool)]
    struct Taker;

    unsafe impl NSObjectProtocol for Taker {}

    unsafe impl SCStreamOutput for Taker {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn did_output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Screen {
                if let Some(p) = take(sample) {
                    self.ivars().0.put(p)
                }
            }
        }
    }

    unsafe impl SCStreamDelegate for Taker {
        /// macOS's own Stop button, and whatever else ends it.
        #[unsafe(method(stream:didStopWithError:))]
        fn did_stop(&self, _stream: &SCStream, error: Option<&NSError>) {
            self.ivars().0.end(why_stopped(error));
        }

        /// macOS 15.2: every window shared is closed.
        #[unsafe(method(streamDidBecomeInactive:))]
        fn inactive(&self, _stream: &SCStream) {
            self.gone();
        }
    }
);

impl Taker {
    fn new(slot: Slot, window: bool) -> Retained<Self> {
        let this = Self::alloc().set_ivars((slot, window));
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }

    /// A screen has no window that could close.
    fn gone(&self) {
        let (slot, window) = self.ivars();
        if *window {
            slot.end(ScreenTrouble::Ended)
        }
    }
}

fn words(e: Option<&NSError>) -> String {
    // macOS has been seen to give none.
    // Not translated: a cause for us.
    e.map_or_else(|| "macOS didn't say why.".into(), |e| e.localizedDescription().to_string())
}

fn why_stopped(e: Option<&NSError>) -> ScreenTrouble {
    match e.map(|e| SCStreamErrorCode(e.code())) {
        None | Some(SCStreamErrorCode::UserStopped | SCStreamErrorCode::SystemStoppedStream | SCStreamErrorCode::NoCaptureSource) => ScreenTrouble::Ended,
        Some(_) => ScreenTrouble::Failed(words(e)),
    }
}

/// A new picture's pixels: the part of the buffer the window or screen is
/// drawn in (a window that changed its shape leaves some empty). None when
/// nothing changed.
fn take(sample: &CMSampleBuffer) -> Option<pixels::Pixels> {
    // SAFETY: the sample is valid for this call and its pixels are copied
    // out before it returns; its attachments are dictionaries keyed by
    // strings, and each value's type is checked.
    unsafe {
        let all = sample.sample_attachments_array(false)?;
        let all: &NSArray<NSDictionary<NSString, AnyObject>> = &*(&*all as *const _ as *const _);
        let about = all.firstObject()?;
        let number = |k: &NSString| about.objectForKey(k)?.downcast::<NSNumber>().ok();
        let status = SCFrameStatus(number(SCStreamFrameInfoStatus)?.as_isize());
        if !matches!(status, SCFrameStatus::Complete | SCFrameStatus::Started) {
            return None;
        }
        let part = about.objectForKey(SCStreamFrameInfoContentRect).filter(|r| r.downcast_ref::<NSDictionary>().is_some()).and_then(|r| {
            let mut rect = CGRect::ZERO;
            let dict: &CFDictionary = &*(&*r as *const AnyObject as *const CFDictionary);
            CGRectMakeWithDictionaryRepresentation(Some(dict), &mut rect).then(|| part(rect, number(SCStreamFrameInfoScaleFactor).map_or(1., |s| s.as_f64())))
        });
        let buf = sample.image_buffer()?;
        let mut p = copy_buffer(&buf, part)?;
        // A window's round corners are see-through.
        if let pixels::Pixels::Bgra { px, .. } = &mut p {
            pixels::opaque(px);
        }
        Some(p)
    }
}

/// ScreenCaptureKit says where in points; `scale` pixels each.
fn part(r: CGRect, scale: f64) -> Part {
    let px = |v: f64| (v * scale).round().max(0.) as usize;
    Part { x: px(r.origin.x), y: px(r.origin.y), w: px(r.size.width), h: px(r.size.height) }
}

/// A share that's on, on its own thread.
struct On {
    stream: Retained<SCStream>,
    taker: Retained<Taker>,
    slot: Slot,
}

impl On {
    fn start(what: &Picked) -> Result<On, ScreenTrouble> {
        // SAFETY: ScreenCaptureKit's documented setup, on objects made here.
        unsafe {
            let config = SCStreamConfiguration::new();
            let (w, h) = screen_size(what.size.0, what.size.1);
            config.setWidth(w as usize);
            config.setHeight(h as usize);
            config.setScalesToFit(true);
            config.setPixelFormat(kCVPixelFormatType_32BGRA);
            config.setShowsCursor(true);
            config.setMinimumFrameInterval(CMTime::new(1, SCREEN_FPS as i32));
            // macOS 14: the window without the shadow round it.
            if what.window && config.respondsToSelector(sel!(setIgnoreShadowsSingleWindow:)) {
                config.setIgnoreShadowsSingleWindow(true);
            }
            let slot = Slot::default();
            let taker = Taker::new(slot.clone(), what.window);
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &what.filter, &config, Some(ProtocolObject::from_ref(&*taker)));
            let queue = DispatchQueue::new("signal-guilds.screen", None);
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*taker), SCStreamOutputType::Screen, Some(&queue))
                .map_err(|e| ScreenTrouble::Failed(words(Some(&e))))?;
            let s = slot.clone();
            let started = block2::RcBlock::new(move |e: *mut NSError| {
                // SAFETY: null or an error that lives for this call.
                if let Some(e) = e.as_ref() {
                    s.end(why_stopped(Some(e)))
                }
            });
            stream.startCaptureWithCompletionHandler(Some(&started));
            Ok(On { stream, taker, slot })
        }
    }
}

impl Grab for On {
    fn grab(&mut self) -> Result<Option<pixels::Pixels>, ScreenTrouble> {
        self.slot.next(Duration::ZERO)
    }
}

impl Drop for On {
    fn drop(&mut self) {
        // SAFETY: what start set up. One that has stopped already says so,
        // which is no news.
        autoreleasepool(|_| unsafe {
            let _ = self.stream.removeStreamOutput_type_error(ProtocolObject::from_ref(&*self.taker), SCStreamOutputType::Screen);
            self.stream.stopCaptureWithCompletionHandler(None);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac_frames::tests::{buffer, sample};
    use crate::pixels::Pixels;
    use core::prelude::v1::test;
    use objc2_core_foundation::{CFMutableDictionary, CFRetained};
    use objc2_core_graphics::CGRectCreateDictionaryRepresentation;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect { origin: objc2_core_foundation::CGPoint { x, y }, size: objc2_core_foundation::CGSize { width: w, height: h } }
    }

    /// A sample as a stream gives them: red where the window is, green
    /// round it.
    fn given(status: SCFrameStatus, at: Option<(CGRect, f64)>) -> CFRetained<CMSampleBuffer> {
        let s = sample(&buffer(40, 30, |x, y| if (10..30).contains(&x) && (6..18).contains(&y) { [255, 0, 0] } else { [0, 255, 0] }));
        // SAFETY: CoreMedia's own dictionary, which may be written to.
        unsafe {
            let all = s.sample_attachments_array(true).unwrap();
            let dict = &*(all.value_at_index(0) as *const CFMutableDictionary);
            let set = |k: &NSString, v: &AnyObject| CFMutableDictionary::set_value(Some(dict), k as *const _ as *const _, v as *const _ as *const _);
            set(SCStreamFrameInfoStatus, &NSNumber::new_isize(status.0));
            if let Some((r, scale)) = at {
                let r = CGRectCreateDictionaryRepresentation(r);
                set(SCStreamFrameInfoContentRect, &*(&*r as *const _ as *const AnyObject));
                set(SCStreamFrameInfoScaleFactor, &NSNumber::new_f64(scale));
            }
        }
        s
    }

    #[test]
    fn only_the_part_the_window_is_in() {
        let Some(Pixels::Bgra { w: 20, h: 12, px }) = take(&given(SCFrameStatus::Complete, Some((rect(5., 3., 10., 6.), 2.)))) else { panic!("not the window") };
        assert!(px.chunks_exact(4).all(|p| p == [0, 0, 255, 255]), "red, and solid");
        // Nothing said: all of it.
        assert!(matches!(take(&given(SCFrameStatus::Started, None)), Some(Pixels::Bgra { w: 40, h: 30, .. })));
        // A still screen's samples have nothing new.
        for s in [SCFrameStatus::Idle, SCFrameStatus::Blank, SCFrameStatus::Suspended, SCFrameStatus::Stopped] {
            assert!(take(&given(s, None)).is_none());
        }
        // Nor is one without a word about it read.
        assert!(take(&sample(&buffer(4, 4, |_, _| [0; 3]))).is_none());
    }

    #[test]
    fn why_it_ended() {
        let of = |c: SCStreamErrorCode| why_stopped(Some(&NSError::new(c.0, ns_string!("com.apple.ScreenCaptureKit.SCStreamErrorDomain"))));
        for c in [SCStreamErrorCode::UserStopped, SCStreamErrorCode::SystemStoppedStream, SCStreamErrorCode::NoCaptureSource] {
            assert_eq!(of(c), ScreenTrouble::Ended);
        }
        assert_eq!(why_stopped(None), ScreenTrouble::Ended);
        assert!(matches!(of(SCStreamErrorCode::UserDeclined), ScreenTrouble::Failed(w) if !w.is_empty()));
    }

    #[test]
    fn a_closed_window_ends_it_and_a_screen_has_none() {
        let slot = Slot::default();
        Taker::new(slot.clone(), false).gone();
        assert!(slot.next(Duration::ZERO) == Ok(None));
        Taker::new(slot.clone(), true).gone();
        assert!(slot.next(Duration::ZERO) == Err(ScreenTrouble::Ended));
    }

    #[test]
    fn the_pickers_first_answer_counts() {
        let heard = Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        let o = Observer::new(Box::new(move |r| h.lock().unwrap().push(r.err())));
        o.answer(|| Err(ScreenTrouble::Cancelled));
        o.answer(|| Err(ScreenTrouble::Ended));
        assert_eq!(*heard.lock().unwrap(), [Some(ScreenTrouble::Cancelled)]);
    }
}
