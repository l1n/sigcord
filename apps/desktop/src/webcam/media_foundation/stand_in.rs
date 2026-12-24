//! A camera that isn't there, as Media Foundation sees one: a live media
//! source with a webcam's kinds of picture, for the tests and the shots
//! (Wine has no camera to give). What reads it is the system's own source
//! reader, as with a real one.

use crate::webcam::lock;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{implement, IUnknown, IUnknownImpl, Interface, Ref, Result, GUID, HRESULT};
use windows::Win32::Foundation::{E_NOTIMPL, S_OK};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

/// One of its kinds of picture: the format, its size, how many a second,
/// and its frame.
pub type Kind = (GUID, u32, u32, u32, Vec<u8>);

/// How it behaves; changed while it runs.
#[derive(Default)]
pub struct Plan {
    pub kinds: Vec<Kind>,
    /// It won't open. (Not "won't start": Wine's reader says nothing of
    /// that, so it could only be waited out here.)
    pub refuses: Mutex<Option<HRESULT>>,
    /// It fails at its next frame.
    pub fails: Mutex<Option<HRESULT>>,
    /// What's been done to it.
    pub log: Mutex<Vec<&'static str>>,
}

pub fn source(plan: Arc<Plan>) -> Result<IMFMediaSource> {
    if let Some(e) = *lock(&plan.refuses) {
        return Err(e.into());
    }
    // SAFETY: Media Foundation is started; each call gives an object or an
    // error.
    unsafe {
        let mut types = vec![];
        for (kind, w, h, fps, _) in &plan.kinds {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, kind)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(*w) << 32 | u64::from(*h))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, u64::from(*fps) << 32 | 1)?;
            types.push(Some(t));
        }
        let what = MFCreateStreamDescriptor(1, &types)?;
        what.GetMediaTypeHandler()?.SetCurrentMediaType(types[0].as_ref())?;
        let shared = Arc::new(Shared { plan, what, events: MFCreateEventQueue()?, stream: Mutex::new(None) });
        Ok(Source(shared).into())
    }
}

struct Shared {
    plan: Arc<Plan>,
    what: IMFStreamDescriptor,
    events: IMFMediaEventQueue,
    stream: Mutex<Option<(IMFMediaStream, IMFMediaEventQueue)>>,
}
// SAFETY: Media Foundation's objects may be used from any thread.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

fn say(q: &IMFMediaEventQueue, what: MF_EVENT_TYPE, status: HRESULT, with: Option<&IUnknown>) -> Result<()> {
    // SAFETY: the queue keeps what it's given.
    unsafe {
        match with {
            Some(u) => q.QueueEventParamUnk(what.0 as u32, &GUID::zeroed(), status, u),
            None => q.QueueEventParamVar(what.0 as u32, &GUID::zeroed(), status, &PROPVARIANT::default()),
        }
    }
}

/// Events go by Media Foundation's own queue.
macro_rules! events {
    ($t:ident, $q:expr) => {
        impl IMFMediaEventGenerator_Impl for $t {
            fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
                // SAFETY: passed on as they came, here and below.
                unsafe { $q(self).GetEvent(flags.0) }
            }
            fn BeginGetEvent(&self, callback: Ref<IMFAsyncCallback>, state: Ref<IUnknown>) -> Result<()> {
                unsafe { $q(self).BeginGetEvent(callback.as_ref(), state.as_ref()) }
            }
            fn EndGetEvent(&self, result: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
                unsafe { $q(self).EndGetEvent(result.as_ref()) }
            }
            fn QueueEvent(&self, what: u32, kind: *const GUID, status: HRESULT, value: *const PROPVARIANT) -> Result<()> {
                unsafe { $q(self).QueueEventParamVar(what, kind, status, value) }
            }
        }
    };
}

#[implement(IMFMediaSource)]
struct Source(Arc<Shared>);
events!(Source_Impl, |s: &Source_Impl| s.0.events.clone());

impl IMFMediaSource_Impl for Source_Impl {
    fn GetCharacteristics(&self) -> Result<u32> {
        Ok(MFMEDIASOURCE_IS_LIVE.0 as u32)
    }
    fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
        // SAFETY: objects of ours.
        unsafe {
            let p = MFCreatePresentationDescriptor(Some(&[Some(self.0.what.clone())]))?;
            p.SelectStream(0)?;
            Ok(p)
        }
    }
    fn Start(&self, _what: Ref<IMFPresentationDescriptor>, _format: *const GUID, _from: *const PROPVARIANT) -> Result<()> {
        lock(&self.0.plan.log).push("on");
        // SAFETY: gives an object or an error.
        let q = unsafe { MFCreateEventQueue()? };
        let stream: IMFMediaStream = Pictures { shared: self.0.clone(), source: self.to_interface(), events: q.clone() }.into();
        *lock(&self.0.stream) = Some((stream.clone(), q.clone()));
        say(&self.0.events, MENewStream, S_OK, Some(&stream.cast()?))?;
        say(&self.0.events, MESourceStarted, S_OK, None)?;
        say(&q, MEStreamStarted, S_OK, None)
    }
    fn Stop(&self) -> Result<()> {
        Ok(())
    }
    fn Pause(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Shutdown(&self) -> Result<()> {
        // SAFETY: the queues are done with.
        unsafe {
            if let Some((_, q)) = lock(&self.0.stream).take() {
                lock(&self.0.plan.log).push("off");
                let _ = q.Shutdown();
            }
            let _ = self.0.events.Shutdown();
        }
        Ok(())
    }
}

#[implement(IMFMediaStream)]
struct Pictures {
    shared: Arc<Shared>,
    source: IMFMediaSource,
    events: IMFMediaEventQueue,
}
events!(Pictures_Impl, |s: &Pictures_Impl| s.events.clone());

impl IMFMediaStream_Impl for Pictures_Impl {
    fn GetMediaSource(&self) -> Result<IMFMediaSource> {
        Ok(self.source.clone())
    }
    fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
        Ok(self.shared.what.clone())
    }
    fn RequestSample(&self, token: Ref<IUnknown>) -> Result<()> {
        // About 30 a second.
        std::thread::sleep(Duration::from_millis(30));
        if let Some(e) = *lock(&self.shared.plan.fails) {
            // As a camera that's pulled out: an error, and no more. Wine's
            // reader passes on only the end.
            say(&self.shared.events, MEError, e, None)?;
            say(&self.events, MEError, e, None)?;
            return say(&self.events, MEEndOfStream, S_OK, None);
        }
        // SAFETY: a buffer of the frame's size, filled while it's locked.
        unsafe {
            let now = self.shared.what.GetMediaTypeHandler()?.GetCurrentMediaType()?;
            let (kind, size) = (now.GetGUID(&MF_MT_SUBTYPE)?, now.GetUINT64(&MF_MT_FRAME_SIZE)?);
            let frame = self.shared.plan.kinds.iter().find(|k| k.0 == kind && size == (u64::from(k.1) << 32 | u64::from(k.2))).map_or(&[][..], |k| &k.4);
            let buffer = MFCreateMemoryBuffer(frame.len() as u32)?;
            let mut at = std::ptr::null_mut();
            buffer.Lock(&mut at, None, None)?;
            std::ptr::copy_nonoverlapping(frame.as_ptr(), at, frame.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(frame.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            if let Some(t) = token.as_ref() {
                sample.SetUnknown(&MFSampleExtension_Token, t)?;
            }
            say(&self.events, MEMediaSample, S_OK, Some(&sample.cast()?))
        }
    }
}
