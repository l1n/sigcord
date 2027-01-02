//! Windows' cameras, through Media Foundation, as Windows' own camera app
//! reads them. We take the camera's frames as it packs them and unpack
//! them ourselves (unpack.rs), as on Linux, so there's no codec of the
//! system's to be missing.
//!
//! Its libraries are loaded when a camera is asked for, never linked:
//! Windows' N editions come without them, and a program that links them
//! doesn't start there at all.
//!
//! Windows keeps the camera's permission in Settings › Privacy & security
//! › Camera. As with the microphone (voice_rec/device.rs) a desktop app
//! can only find it off, by the switches' registry values or an "access
//! denied", and say where to turn it on.

use super::{lock, unpack::unpack, Frames, System};
use crate::pixels::Pixels;
use guild_core::capture::{pick_mode, CameraFormat, CameraInfo, CameraMode, CameraTrouble};
use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{implement, s, w, Interface, Ref, GUID, HRESULT, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

#[cfg(any(test, feature = "screenshot"))]
pub mod stand_in;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;

#[derive(Default)]
pub struct Devices {
    /// Cameras made up for the tests and the shots, beside Windows' own.
    #[cfg(any(test, feature = "screenshot"))]
    pub stand_ins: Vec<(CameraInfo, std::sync::Arc<stand_in::Plan>)>,
}

/// Media Foundation's functions, from its libraries.
#[derive(Clone, Copy)]
struct Functions {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    attributes: unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT,
    devices: unsafe extern "system" fn(*mut c_void, *mut *mut Option<IMFActivate>, *mut u32) -> HRESULT,
    reader: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut Option<IMFSourceReader>) -> HRESULT,
}

impl Functions {
    /// None where a library isn't there. They stay loaded.
    fn load() -> Option<Functions> {
        fn find(dll: PCWSTR, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
            // SAFETY: names of Windows' own libraries, from its own folder.
            unsafe { GetProcAddress(LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, name) }
        }
        let plat = w!("mfplat.dll");
        // SAFETY: each function has the type its header gives it.
        unsafe {
            Some(Functions {
                startup: std::mem::transmute(find(plat, s!("MFStartup"))?),
                shutdown: std::mem::transmute(find(plat, s!("MFShutdown"))?),
                attributes: std::mem::transmute(find(plat, s!("MFCreateAttributes"))?),
                devices: std::mem::transmute(find(w!("mf.dll"), s!("MFEnumDeviceSources"))?),
                reader: std::mem::transmute(find(w!("mfreadwrite.dll"), s!("MFCreateSourceReaderFromMediaSource"))?),
            })
        }
    }
}

/// Media Foundation, started on this thread; dropped last, on the same.
struct Started {
    f: Functions,
    _here: std::marker::PhantomData<*const ()>,
}

impl Started {
    fn new() -> Result<Started, CameraTrouble> {
        let f = Functions::load().ok_or(CameraTrouble::NoMedia)?;
        // SAFETY: undone in Drop; a thread already set up another way
        // answers with an error, which is harmless here.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(e) = (f.startup)(MF_VERSION, MFSTARTUP_LITE).ok() {
                CoUninitialize();
                return Err(trouble(e.code()));
            }
        }
        Ok(Started { f, _here: std::marker::PhantomData })
    }

    fn attributes(&self) -> windows::core::Result<IMFAttributes> {
        let mut a = None;
        // SAFETY: gives an object or an error.
        unsafe { (self.f.attributes)(&mut a, 4).ok()? };
        a.ok_or_else(|| E_FAIL.into())
    }

    /// Windows' cameras, each with what turns it on.
    fn cameras(&self) -> windows::core::Result<Vec<(CameraInfo, IMFActivate)>> {
        let want = self.attributes()?;
        // SAFETY: the array it gives, and each name, are ours to free.
        unsafe {
            want.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
            let (mut list, mut n) = (std::ptr::null_mut(), 0u32);
            (self.f.devices)(want.as_raw(), &mut list, &mut n).ok()?;
            let mut out = vec![];
            for i in 0..n as usize {
                if let Some(a) = (*list.add(i)).take() {
                    let id = string(&a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK);
                    let name = string(&a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_else(|| guild_core::capture::camera_numbered(i + 1));
                    out.push((CameraInfo { id: id.unwrap_or_else(|| name.clone()), name }, a));
                }
            }
            CoTaskMemFree(Some(list as *const c_void));
            Ok(out)
        }
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        // SAFETY: undoes `new`, on the thread it ran on.
        unsafe {
            let _ = (self.f.shutdown)();
            CoUninitialize();
        }
    }
}

fn string(a: &IMFAttributes, key: &GUID) -> Option<String> {
    let (mut s, mut n) = (PWSTR::null(), 0);
    // SAFETY: a NUL-terminated string of the system's, freed once read.
    unsafe {
        a.GetAllocatedString(key, &mut s, &mut n).ok()?;
        let out = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as *const c_void));
        out.filter(|s| !s.is_empty())
    }
}

/// Why, by the system's code. A switch that's off explains any of them.
fn trouble(e: HRESULT) -> CameraTrouble {
    const ACCESS_DENIED: HRESULT = HRESULT(0x8007_0005_u32 as i32);
    const SHARING_VIOLATION: HRESULT = HRESULT(0x8007_0020_u32 as i32);
    const RESOURCE_BUSY: HRESULT = HRESULT(0x8007_00AA_u32 as i32);
    const NOT_CONNECTED: HRESULT = HRESULT(0x8007_048F_u32 as i32);
    match e {
        ACCESS_DENIED => CameraTrouble::NotAllowed,
        _ if crate::windows_privacy::off("webcam") => CameraTrouble::NotAllowed,
        SHARING_VIOLATION | RESOURCE_BUSY | MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED | MF_E_HW_MFT_FAILED_START_STREAMING => CameraTrouble::Busy,
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED | NOT_CONNECTED => CameraTrouble::Unplugged,
        MF_E_NO_CAPTURE_DEVICES_AVAILABLE => CameraTrouble::None,
        _ => CameraTrouble::Failed(match e.message() {
            // Not translated: a cause for us.
            m if m.is_empty() => format!("Windows' error 0x{:08X}", e.0),
            m => m,
        }),
    }
}

impl System for Devices {
    fn list(&self) -> Result<Vec<CameraInfo>, CameraTrouble> {
        if crate::windows_privacy::off("webcam") {
            return Err(CameraTrouble::NotAllowed);
        }
        #[cfg(any(test, feature = "screenshot"))]
        if !self.stand_ins.is_empty() {
            return Ok(self.stand_ins.iter().map(|(c, _)| c.clone()).collect());
        }
        let mf = Started::new()?;
        let there = mf.cameras().map_err(|e| trouble(e.code()))?;
        Ok(there.into_iter().map(|(c, _)| c).collect())
    }

    fn open(&self, id: &str) -> Result<Box<dyn Frames>, CameraTrouble> {
        let mf = Started::new()?;
        #[cfg(any(test, feature = "screenshot"))]
        if let Some((_, plan)) = self.stand_ins.iter().find(|(c, _)| c.id == id) {
            let source = stand_in::source(plan.clone()).map_err(|e| trouble(e.code()))?;
            return Ok(Box::new(Stream::start(mf, source)?));
        }
        let there = mf.cameras().map_err(|e| trouble(e.code()))?;
        let (_, camera) = there.into_iter().find(|(c, _)| c.id == id).ok_or(CameraTrouble::Unplugged)?;
        // SAFETY: an object or an error.
        let source = unsafe { camera.ActivateObject::<IMFMediaSource>() }.map_err(|e| trouble(e.code()))?;
        Ok(Box::new(Stream::start(mf, source)?))
    }
}

/// What the reader gives, from a thread of Media Foundation's.
enum Got {
    Frame(Vec<u8>),
    /// A gap, or word that the format changed.
    Nothing { changed: bool },
    Failed(HRESULT),
}

#[implement(IMFSourceReaderCallback)]
struct Hears(Mutex<Sender<Got>>);

impl IMFSourceReaderCallback_Impl for Hears_Impl {
    fn OnReadSample(&self, status: HRESULT, _stream: u32, flags: u32, _at: i64, sample: Ref<IMFSample>) -> windows::core::Result<()> {
        let is = |f: MF_SOURCE_READER_FLAG| flags & f.0 as u32 != 0;
        let got = match sample.as_ref() {
            _ if status.is_err() => Got::Failed(status),
            _ if is(MF_SOURCE_READERF_ERROR) => Got::Failed(E_FAIL),
            // A live camera has no end but going away.
            _ if is(MF_SOURCE_READERF_ENDOFSTREAM) => Got::Failed(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED),
            _ if is(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) => Got::Nothing { changed: true },
            Some(s) => bytes(s).map_or_else(|e| Got::Failed(e.code()), Got::Frame),
            None => Got::Nothing { changed: false },
        };
        let _ = lock(&self.0).send(got);
        Ok(())
    }
    fn OnFlush(&self, _stream: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnEvent(&self, _stream: u32, event: Ref<IMFMediaEvent>) -> windows::core::Result<()> {
        // SAFETY: reads a number of the event's.
        if let Some(status) = event.as_ref().and_then(|e| unsafe { e.GetStatus() }.ok()).filter(|s| s.is_err()) {
            let _ = lock(&self.0).send(Got::Failed(status));
        }
        Ok(())
    }
}

/// A sample's bytes, copied out.
fn bytes(s: &IMFSample) -> windows::core::Result<Vec<u8>> {
    // SAFETY: the buffer is locked while it's read, and is as long as it
    // says.
    unsafe {
        let b = s.ConvertToContiguousBuffer()?;
        let (mut at, mut len) = (std::ptr::null_mut(), 0);
        b.Lock(&mut at, None, Some(&mut len))?;
        let out = if at.is_null() { vec![] } else { std::slice::from_raw_parts(at, len as usize).to_vec() };
        b.Unlock()?;
        Ok(out)
    }
}

/// How the camera packs its picture now.
#[derive(Clone, Copy)]
struct Packed {
    mode: CameraMode,
    stride: usize,
    full: bool,
}

impl Packed {
    fn of(t: &IMFMediaType) -> Option<Packed> {
        // SAFETY: reads of numbers from an object we hold.
        unsafe {
            let kind = t.GetGUID(&MF_MT_SUBTYPE).ok()?;
            let formats = [
                (MFVideoFormat_NV12, CameraFormat::Nv12),
                (MFVideoFormat_I420, CameraFormat::I420),
                (MFVideoFormat_IYUV, CameraFormat::I420),
                (MFVideoFormat_YUY2, CameraFormat::Yuyv),
                (MFVideoFormat_MJPG, CameraFormat::Mjpg),
            ];
            let format = formats.iter().find(|(g, _)| *g == kind)?.1;
            // Two numbers in one: the first is the high half.
            let pair = |key: &GUID| t.GetUINT64(key).ok().map(|v| ((v >> 32) as u32, v as u32));
            let (w, h) = pair(&MF_MT_FRAME_SIZE)?;
            let fps = pair(&MF_MT_FRAME_RATE).filter(|(_, den)| *den > 0).map_or(0, |(num, den)| (f64::from(num) / f64::from(den)).round() as u32);
            let stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(0, |s| (s as i32).max(0) as usize);
            let full = t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
            Some(Packed { mode: CameraMode { format, w, h, fps }, stride, full })
        }
    }

    fn unpack(&self, src: &[u8]) -> Option<Pixels> {
        let (w, h) = (self.mode.w as usize, self.mode.h as usize);
        // A frame of exactly its size has no spare bytes in its rows,
        // whatever stride the camera says it uses inside.
        let tight = match self.mode.format {
            CameraFormat::Nv12 | CameraFormat::I420 => w * h * 3 / 2,
            CameraFormat::Yuyv => w * h * 2,
            _ => src.len(),
        };
        unpack(self.mode.format, w, h, if src.len() == tight { 0 } else { self.stride }, self.full, src)
    }
}

struct Stream {
    reader: Option<IMFSourceReader>,
    source: IMFMediaSource,
    packed: Packed,
    got: Receiver<Got>,
    /// A frame has been asked for and not come yet.
    asked: bool,
    // Last: Media Foundation ends after everything of its.
    _mf: Started,
}

impl Stream {
    /// Read `source` in the mode core picks. It starts with the first
    /// frame asked for, so what's wrong with it (in use, not allowed) may
    /// only be heard then.
    fn start(mf: Started, source: IMFMediaSource) -> Result<Stream, CameraTrouble> {
        let (tx, got) = mpsc::channel();
        let hears: IMFSourceReaderCallback = Hears(Mutex::new(tx)).into();
        let made = (|| {
            let how = mf.attributes()?;
            let mut reader = None;
            // SAFETY: objects of ours, and one back or an error.
            unsafe {
                how.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &hears)?;
                how.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
                (mf.f.reader)(source.as_raw(), how.as_raw(), &mut reader).ok()?;
            }
            let reader: IMFSourceReader = reader.ok_or(windows::core::Error::from(E_FAIL))?;
            let mut modes = vec![];
            // SAFETY: as above; the list ends with an error.
            unsafe {
                while let Ok(t) = reader.GetNativeMediaType(VIDEO, modes.len() as u32) {
                    modes.push(t);
                    if modes.len() > 1024 {
                        break;
                    }
                }
            }
            let readable: Vec<(Packed, IMFMediaType)> = modes.into_iter().filter_map(|t| Some((Packed::of(&t)?, t))).collect();
            let Some(i) = pick_mode(&readable.iter().map(|(p, _)| p.mode).collect::<Vec<_>>()) else {
                return Ok((reader, None));
            };
            let (packed, kind) = &readable[i];
            // SAFETY: as above.
            unsafe {
                reader.SetCurrentMediaType(VIDEO, None, kind)?;
                reader.SetStreamSelection(ALL, false)?;
                reader.SetStreamSelection(VIDEO, true)?;
            }
            Ok((reader, Some(*packed)))
        })();
        // SAFETY: the camera is let go where it can't be read.
        let gone = |t: CameraTrouble| unsafe {
            let _ = source.Shutdown();
            t
        };
        let (reader, packed) = made.map_err(|e: windows::core::Error| gone(trouble(e.code())))?;
        let packed = packed.ok_or_else(|| gone(CameraTrouble::Unreadable))?;
        tracing::info!("the camera is on: {}×{} {:?}", packed.mode.w, packed.mode.h, packed.mode.format);
        Ok(Stream { reader: Some(reader), source, packed, got, asked: false, _mf: mf })
    }
}

impl Frames for Stream {
    fn next(&mut self, wait: Duration) -> Result<Option<Pixels>, CameraTrouble> {
        let Some(reader) = &self.reader else { return Err(CameraTrouble::Unplugged) };
        if !self.asked {
            // SAFETY: the answer goes to `Hears`, so no pointers here.
            unsafe { reader.ReadSample(VIDEO, 0, None, None, None, None) }.map_err(|e| trouble(e.code()))?;
            self.asked = true;
        }
        let got = match self.got.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => return Ok(None),
            Err(RecvTimeoutError::Disconnected) => Got::Failed(E_FAIL),
            Ok(g) => g,
        };
        self.asked = false;
        match got {
            Got::Frame(b) => Ok(self.packed.unpack(&b)),
            Got::Failed(e) => Err(trouble(e)),
            Got::Nothing { changed } => {
                // SAFETY: an object or an error.
                if let (true, Some(p)) = (changed, unsafe { reader.GetCurrentMediaType(VIDEO) }.ok().and_then(|t| Packed::of(&t))) {
                    self.packed = p;
                }
                Ok(None)
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: turns the camera off, whatever it's doing, before the
        // reader waits for what it asked for.
        unsafe {
            let _ = self.source.Shutdown();
        }
        self.reader = None;
        tracing::info!("the camera is off");
    }
}

#[cfg(test)]
mod tests;
