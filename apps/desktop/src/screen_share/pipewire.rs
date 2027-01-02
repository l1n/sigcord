//! A screen's frames from PipeWire, which is how a desktop's portal gives
//! them (portal.rs). The library is loaded when a share is asked for,
//! never linked: a desktop without PipeWire has none, and the app must
//! start and call there all the same. So its few functions and structures
//! that we use are written out here, from pipewire/stream.h and
//! spa/buffer/buffer.h (they're PipeWire's stable interface, 0.3 on).
//!
//! Frames are asked for in shared memory, which every compositor can
//! give; graphics memory (DMA-BUF) would need a GPU context to read.
//!
//! Not translated: PipeWire's own properties, and causes for us.

use super::spa::{self, May, Value};
use super::Grab;
use crate::pixels::{self, Pixels, MAX_H, MAX_W};
use guild_core::capture::{ScreenTrouble, SCREEN_FPS};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

type P = *mut c_void;

/// libpipewire's functions, by their names there.
struct Lib {
    thread_loop_new: unsafe extern "C" fn(*const c_char, *const c_void) -> P,
    thread_loop_get_loop: unsafe extern "C" fn(P) -> P,
    thread_loop_start: unsafe extern "C" fn(P) -> c_int,
    thread_loop_stop: unsafe extern "C" fn(P),
    thread_loop_lock: unsafe extern "C" fn(P),
    thread_loop_unlock: unsafe extern "C" fn(P),
    thread_loop_destroy: unsafe extern "C" fn(P),
    context_new: unsafe extern "C" fn(P, P, usize) -> P,
    context_connect_fd: unsafe extern "C" fn(P, c_int, P, usize) -> P,
    context_destroy: unsafe extern "C" fn(P),
    core_disconnect: unsafe extern "C" fn(P) -> c_int,
    properties_new_dict: unsafe extern "C" fn(*const Dict) -> P,
    stream_new: unsafe extern "C" fn(P, *const c_char, P) -> P,
    stream_add_listener: unsafe extern "C" fn(P, *mut Hook, *const Events, P),
    stream_connect: unsafe extern "C" fn(P, c_int, u32, c_int, *const *const u64, u32) -> c_int,
    stream_update_params: unsafe extern "C" fn(P, *const *const u64, u32) -> c_int,
    stream_dequeue_buffer: unsafe extern "C" fn(P) -> *mut Buffer,
    stream_queue_buffer: unsafe extern "C" fn(P, *mut Buffer) -> c_int,
    stream_destroy: unsafe extern "C" fn(P),
}

/// PipeWire's library, or None where it isn't installed.
fn lib() -> Option<&'static Lib> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(|| load(c"libpipewire-0.3.so.0")).as_ref()
}

/// Whether this computer has PipeWire's library.
pub fn installed() -> bool {
    lib().is_some()
}

fn load(name: &CStr) -> Option<Lib> {
    // SAFETY: each function has the type PipeWire's headers give it. It's
    // never unloaded. pw_init may run once per process, which this is.
    unsafe {
        let so = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if so.is_null() {
            return None;
        }
        macro_rules! f {
            ($name:literal) => {{
                let at = libc::dlsym(so, $name.as_ptr());
                if at.is_null() {
                    tracing::warn!("PipeWire has no {}", $name.to_string_lossy());
                    return None;
                }
                std::mem::transmute(at)
            }};
        }
        let init: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char) = f!(c"pw_init");
        let lib = Lib {
            thread_loop_new: f!(c"pw_thread_loop_new"),
            thread_loop_get_loop: f!(c"pw_thread_loop_get_loop"),
            thread_loop_start: f!(c"pw_thread_loop_start"),
            thread_loop_stop: f!(c"pw_thread_loop_stop"),
            thread_loop_lock: f!(c"pw_thread_loop_lock"),
            thread_loop_unlock: f!(c"pw_thread_loop_unlock"),
            thread_loop_destroy: f!(c"pw_thread_loop_destroy"),
            context_new: f!(c"pw_context_new"),
            context_connect_fd: f!(c"pw_context_connect_fd"),
            context_destroy: f!(c"pw_context_destroy"),
            core_disconnect: f!(c"pw_core_disconnect"),
            properties_new_dict: f!(c"pw_properties_new_dict"),
            stream_new: f!(c"pw_stream_new"),
            stream_add_listener: f!(c"pw_stream_add_listener"),
            stream_connect: f!(c"pw_stream_connect"),
            stream_update_params: f!(c"pw_stream_update_params"),
            stream_dequeue_buffer: f!(c"pw_stream_dequeue_buffer"),
            stream_queue_buffer: f!(c"pw_stream_queue_buffer"),
            stream_destroy: f!(c"pw_stream_destroy"),
        };
        init(null_mut(), null_mut());
        Some(lib)
    }
}

#[repr(C)]
struct DictItem {
    key: *const c_char,
    value: *const c_char,
}
#[repr(C)]
struct Dict {
    flags: u32,
    n: u32,
    items: *const DictItem,
}
/// The library's own, only given room here.
#[repr(C, align(8))]
struct Hook([u8; 48]);

#[repr(C)]
struct Events {
    version: u32,
    destroy: Option<unsafe extern "C" fn(P)>,
    state_changed: Option<unsafe extern "C" fn(P, c_int, c_int, *const c_char)>,
    control_info: Option<unsafe extern "C" fn()>,
    io_changed: Option<unsafe extern "C" fn()>,
    param_changed: Option<unsafe extern "C" fn(P, u32, *const u8)>,
    add_buffer: Option<unsafe extern "C" fn()>,
    remove_buffer: Option<unsafe extern "C" fn(P, *mut Buffer)>,
    process: Option<unsafe extern "C" fn(P)>,
    drained: Option<unsafe extern "C" fn()>,
    command: Option<unsafe extern "C" fn()>,
    trigger_done: Option<unsafe extern "C" fn()>,
}

#[repr(C)]
struct Buffer {
    buffer: *mut SpaBuffer,
    // Fields we don't use follow.
}
#[repr(C)]
struct SpaBuffer {
    n_metas: u32,
    n_datas: u32,
    metas: *const Meta,
    datas: *const Data,
}
#[repr(C)]
struct Meta {
    kind: u32,
    size: u32,
    data: *const c_void,
}
#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    offset: u32,
    max: u32,
    data: *const u8,
    chunk: *const Chunk,
}
#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}
const CHUNK_CORRUPTED: i32 = 1;

const _: () = {
    assert!(size_of::<Events>() == 96 && size_of::<SpaBuffer>() == 24 && size_of::<Data>() == 40);
    assert!(size_of::<Chunk>() == 16 && size_of::<Meta>() == 16 && size_of::<Dict>() == 16);
    assert!(std::mem::offset_of!(Data, data) == 24 && std::mem::offset_of!(Data, chunk) == 32);
};

/// How the frames are packed, once settled.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Packed {
    w: usize,
    h: usize,
    /// Red first, as RGBA; else blue.
    red_first: bool,
}

/// What the library's thread keeps between its calls, under its lock.
struct Heard {
    lib: &'static Lib,
    stream: P,
    packed: Option<Packed>,
    /// The newest frame, kept back until it's read or a newer one comes.
    /// The rest go straight back: a desktop with no buffer to draw into
    /// leaves the last change of a screen that then stands still unsent.
    newest: *mut Buffer,
    streamed: bool,
    over: Option<ScreenTrouble>,
}

/// One stream of frames, until dropped.
pub struct Stream {
    lib: &'static Lib,
    thread: P,
    context: P,
    core: P,
    stream: P,
    // The library holds pointers to these while the stream lives.
    heard: *mut Heard,
    hook: *mut Hook,
}
// SAFETY: the library's objects are used only under its loop's lock, or
// once the loop has stopped.
unsafe impl Send for Stream {}

static EVENTS: Events = Events {
    version: 2,
    destroy: None,
    state_changed: Some(state_changed),
    control_info: None,
    io_changed: None,
    param_changed: Some(param_changed),
    add_buffer: None,
    remove_buffer: Some(remove_buffer),
    process: Some(process),
    drained: None,
    command: None,
    trigger_done: None,
};

const STATE_ERROR: c_int = -1;
const STATE_UNCONNECTED: c_int = 0;
const STATE_STREAMING: c_int = 3;

// Each of these runs on the library's thread, under its lock, with the
// `Heard` it was given.

unsafe extern "C" fn state_changed(data: P, _old: c_int, new: c_int, error: *const c_char) {
    let h = &mut *(data as *mut Heard);
    match new {
        STATE_STREAMING => h.streamed = true,
        // Once it's run, whatever ended it was the other side's doing.
        STATE_ERROR | STATE_UNCONNECTED if h.streamed => h.over = Some(ScreenTrouble::Ended),
        STATE_ERROR => {
            let why = if error.is_null() { "PipeWire refused".into() } else { CStr::from_ptr(error).to_string_lossy().into_owned() };
            h.over = Some(ScreenTrouble::Failed(why));
        }
        _ => {}
    }
}

unsafe extern "C" fn param_changed(data: P, id: u32, param: *const u8) {
    let h = &mut *(data as *mut Heard);
    if id != spa::PARAM_FORMAT {
        return;
    }
    h.packed = None;
    if param.is_null() {
        return;
    }
    let len = 8 + (param as *const u32).read() as usize;
    let Some(p) = packed(std::slice::from_raw_parts(param, len)) else { return };
    h.packed = Some(p);
    // In memory we can read, and which part of it is the window.
    let buffers = spa::object(spa::OBJECT_BUFFERS, spa::PARAM_BUFFERS, &[(spa::BUFFERS_DATA_TYPE, May::Flags(Value::Int((1 << spa::DATA_MEM_PTR) | (1 << spa::DATA_MEM_FD))))]);
    let crop = spa::object(spa::OBJECT_META, spa::PARAM_META, &[(spa::META_TYPE, May::Be(Value::Id(spa::META_VIDEO_CROP))), (spa::META_SIZE, May::Be(Value::Int(16)))]);
    let params = [buffers.as_ptr(), crop.as_ptr()];
    (h.lib.stream_update_params)(h.stream, params.as_ptr(), 2);
}

fn packed(format: &[u8]) -> Option<Packed> {
    let (kind, props) = spa::read_object(format)?;
    let get = |k: u32| props.iter().find(|(key, _)| *key == k).map(|(_, v)| *v);
    let Some(Value::Rectangle(w, h)) = get(spa::FORMAT_VIDEO_SIZE) else { return None };
    let red_first = match get(spa::FORMAT_VIDEO_FORMAT)? {
        Value::Id(spa::VIDEO_RGBX | spa::VIDEO_RGBA) => true,
        Value::Id(spa::VIDEO_BGRX | spa::VIDEO_BGRA) => false,
        _ => return None,
    };
    let fits = |v: u32| (1..=16_384).contains(&v);
    (kind == spa::OBJECT_FORMAT && fits(w) && fits(h)).then_some(Packed { w: w as usize, h: h as usize, red_first })
}

unsafe extern "C" fn remove_buffer(data: P, b: *mut Buffer) {
    let h = &mut *(data as *mut Heard);
    if h.newest == b {
        h.newest = null_mut();
    }
}

unsafe extern "C" fn process(data: P) {
    let h = &mut *(data as *mut Heard);
    loop {
        let b = (h.lib.stream_dequeue_buffer)(h.stream);
        if b.is_null() {
            return;
        }
        // One without a picture says only that the pointer moved.
        let back = if picture(b).is_some() { std::mem::replace(&mut h.newest, b) } else { b };
        if !back.is_null() {
            (h.lib.stream_queue_buffer)(h.stream, back);
        }
    }
}

/// A buffer's bytes, how far apart its rows are, and the part of it that's
/// shown, if it says.
struct Picture<'a> {
    bytes: &'a [u8],
    stride: usize,
    crop: Option<[u32; 4]>,
}

/// # Safety
/// `b` is a buffer dequeued and not queued again while the result lives.
unsafe fn picture<'a>(b: *mut Buffer) -> Option<Picture<'a>> {
    let b = (*b).buffer.as_ref()?;
    if b.n_datas == 0 {
        return None;
    }
    let d = b.datas.as_ref()?;
    let c = d.chunk.as_ref()?;
    if d.data.is_null() || c.size == 0 || c.flags & CHUNK_CORRUPTED != 0 || c.stride < 0 || c.offset > d.max {
        return None;
    }
    let len = c.size.min(d.max - c.offset) as usize;
    let metas = if b.metas.is_null() { &[][..] } else { std::slice::from_raw_parts(b.metas, b.n_metas as usize) };
    let crop = metas.iter().find(|m| m.kind == spa::META_VIDEO_CROP && m.size >= 16 && !m.data.is_null()).map(|m| (m.data as *const [u32; 4]).read_unaligned());
    Some(Picture { bytes: std::slice::from_raw_parts(d.data.add(c.offset as usize), len), stride: c.stride as usize, crop })
}

/// Out of the buffer, no bigger than we send, blue first and solid.
fn copy(p: &Packed, pic: &Picture) -> Option<Pixels> {
    let stride = if pic.stride == 0 { p.w * 4 } else { pic.stride };
    if stride < p.w * 4 || pic.bytes.len() < stride * (p.h - 1) + p.w * 4 {
        return None;
    }
    // The shown part, as x, y (signed in C), width and height.
    let (x, y, w, h) = match pic.crop.map(|c| c.map(|v| v as usize)) {
        Some([x, y, w, h]) if w > 0 && h > 0 && x < p.w && y < p.h => (x, y, w.min(p.w - x), h.min(p.h - y)),
        _ => (0, 0, p.w, p.h),
    };
    let from = &pic.bytes[y * stride + x * 4..];
    let (w, h, mut px) = pixels::shrink4(from, w, h, stride, MAX_W, MAX_H);
    if p.red_first {
        pixels::swap_red_blue(&mut px);
    }
    pixels::opaque(&mut px);
    Some(Pixels::Bgra { w: w as u32, h: h as u32, px })
}

impl Stream {
    /// The frames of `node`, on the connection the portal gave.
    pub fn open(remote: OwnedFd, node: u32) -> Result<Stream, ScreenTrouble> {
        let lib = lib().ok_or(ScreenTrouble::NoPipeWire)?;
        let failed = |what: &str| ScreenTrouble::Failed(format!("PipeWire couldn't {what}."));
        // SAFETY: the library's documented setup, on objects made here;
        // `Stream` takes each apart in its Drop as soon as there's one.
        unsafe {
            let mut s = Stream { lib, thread: null_mut(), context: null_mut(), core: null_mut(), stream: null_mut(), heard: null_mut(), hook: Box::into_raw(Box::new(Hook([0; 48]))) };
            s.thread = (lib.thread_loop_new)(c"sigcord-screen".as_ptr(), null());
            if s.thread.is_null() {
                return Err(failed("start"));
            }
            s.context = (lib.context_new)((lib.thread_loop_get_loop)(s.thread), null_mut(), 0);
            if s.context.is_null() || (lib.thread_loop_start)(s.thread) < 0 {
                return Err(failed("start"));
            }
            (lib.thread_loop_lock)(s.thread);
            let connected = s.connect(remote, node);
            (lib.thread_loop_unlock)(s.thread);
            connected.map_err(failed)?;
            Ok(s)
        }
    }

    unsafe fn connect(&mut self, remote: OwnedFd, node: u32) -> Result<(), &'static str> {
        let lib = self.lib;
        // It closes the descriptor, also where it fails.
        self.core = (lib.context_connect_fd)(self.context, remote.into_raw_fd(), null_mut(), 0);
        if self.core.is_null() {
            return Err("connect");
        }
        let item = |key: &'static CStr, value: &'static CStr| DictItem { key: key.as_ptr(), value: value.as_ptr() };
        // Not `async`, which PipeWire (1.2 on) makes a stream like ours by
        // itself: each frame then waits for the next, and on a screen that
        // stands still there is no next (seen with wlroots' portal, whose
        // first frame never came).
        let items = [item(c"media.type", c"Video"), item(c"media.category", c"Capture"), item(c"media.role", c"Screen"), item(c"node.async", c"false")];
        let props = (lib.properties_new_dict)(&Dict { flags: 0, n: items.len() as u32, items: items.as_ptr() });
        self.stream = (lib.stream_new)(self.core, c"sigcord screen share".as_ptr(), props);
        if self.stream.is_null() {
            return Err("make a stream");
        }
        self.heard = Box::into_raw(Box::new(Heard { lib, stream: self.stream, packed: None, newest: null_mut(), streamed: false, over: None }));
        (lib.stream_add_listener)(self.stream, self.hook, &EVENTS, self.heard as P);
        let id = |v: u32| Value::Id(v);
        let formats = [spa::VIDEO_BGRX, spa::VIDEO_BGRA, spa::VIDEO_RGBX, spa::VIDEO_RGBA].map(id).to_vec();
        // A rate of 0 is "as it changes", which most desktops give.
        let want = spa::object(
            spa::OBJECT_FORMAT,
            spa::PARAM_ENUM_FORMAT,
            &[
                (spa::FORMAT_MEDIA_TYPE, May::Be(id(spa::MEDIA_VIDEO))),
                (spa::FORMAT_MEDIA_SUBTYPE, May::Be(id(spa::MEDIA_RAW))),
                (spa::FORMAT_VIDEO_FORMAT, May::OneOf(formats)),
                (spa::FORMAT_VIDEO_SIZE, May::Range(Value::Rectangle(1920, 1080), Value::Rectangle(1, 1), Value::Rectangle(16_384, 16_384))),
                (spa::FORMAT_VIDEO_FRAMERATE, May::Range(Value::Fraction(SCREEN_FPS, 1), Value::Fraction(0, 1), Value::Fraction(240, 1))),
            ],
        );
        const INPUT: c_int = 0;
        // Connect to it, map its memory, and end with it.
        const FLAGS: c_int = 1 | (1 << 2) | (1 << 7);
        if (lib.stream_connect)(self.stream, INPUT, node, FLAGS, [want.as_ptr()].as_ptr(), 1) < 0 {
            return Err("connect to the screen");
        }
        Ok(())
    }
}

impl Grab for Stream {
    /// The newest frame since the last look.
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        // SAFETY: under the loop's lock, so none of the calls above is
        // running; the buffer is ours until it's queued.
        unsafe {
            (self.lib.thread_loop_lock)(self.thread);
            let h = &mut *self.heard;
            let b = std::mem::replace(&mut h.newest, null_mut());
            let mut out = None;
            if !b.is_null() {
                out = h.packed.as_ref().zip(picture(b)).and_then(|(p, pic)| copy(p, &pic));
                (self.lib.stream_queue_buffer)(self.stream, b);
            }
            let over = h.over.clone();
            (self.lib.thread_loop_unlock)(self.thread);
            match over {
                Some(t) => Err(t),
                None => Ok(out),
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: once the thread has stopped nothing else runs; each is
        // taken apart once, what's held by another first.
        unsafe {
            if !self.thread.is_null() {
                (self.lib.thread_loop_stop)(self.thread);
            }
            if !self.stream.is_null() {
                (self.lib.stream_destroy)(self.stream);
            }
            if !self.core.is_null() {
                (self.lib.core_disconnect)(self.core);
            }
            if !self.context.is_null() {
                (self.lib.context_destroy)(self.context);
            }
            if !self.thread.is_null() {
                (self.lib.thread_loop_destroy)(self.thread);
            }
            drop(Box::from_raw(self.hook));
            if !self.heard.is_null() {
                drop(Box::from_raw(self.heard));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_missing_library_is_no_trouble() {
        assert!(load(c"libpipewire-not-installed-here.so.0").is_none());
        // One that isn't PipeWire.
        assert!(load(c"libc.so.6").is_none());
    }

    fn at(p: &Pixels, x: usize, y: usize) -> [u8; 4] {
        let Pixels::Bgra { w, px, .. } = p else { panic!("not BGRA") };
        px[(y * *w as usize + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn rows_order_and_crop() {
        // 6×4, 8 spare bytes a row; each pixel says where it is.
        let (w, h, stride) = (6, 4, 32);
        let mut bytes = vec![0xEE; stride * h];
        for y in 0..h {
            for x in 0..w {
                bytes[y * stride + x * 4..][..4].copy_from_slice(&[x as u8, y as u8, 200, 0]);
            }
        }
        let p = Packed { w, h, red_first: false };
        let pic = |crop| Picture { bytes: &bytes, stride, crop };
        let whole = copy(&p, &pic(None)).unwrap();
        assert_eq!(at(&whole, 5, 3), [5, 3, 200, 255], "and solid, though the desktop left it 0");
        assert_eq!(at(&copy(&Packed { red_first: true, ..p }, &pic(None)).unwrap(), 5, 3), [200, 3, 5, 255]);
        // A window's part of it.
        let part = copy(&p, &pic(Some([2, 1, 4, 2]))).unwrap();
        assert!(matches!(part, Pixels::Bgra { w: 4, h: 2, .. }));
        assert_eq!(at(&part, 0, 0), [2, 1, 200, 255]);
        // A part that sticks out is cut, one outside (or a negative
        // corner) is the whole.
        assert!(matches!(copy(&p, &pic(Some([4, 0, 100, 100]))).unwrap(), Pixels::Bgra { w: 2, h: 4, .. }));
        assert!(matches!(copy(&p, &pic(Some([u32::MAX, 0, 4, 2]))).unwrap(), Pixels::Bgra { w: 6, h: 4, .. }));
        // Fewer bytes than its rows need.
        assert!(copy(&p, &Picture { bytes: &bytes[..stride * 3], stride, crop: None }).is_none());
        assert!(copy(&p, &Picture { bytes: &bytes, stride: 20, crop: None }).is_none());
    }
}
