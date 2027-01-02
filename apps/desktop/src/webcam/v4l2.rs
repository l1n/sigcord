//! Linux's cameras, through the kernel itself (V4L2, linux/videodev2.h):
//! `/dev/video*`, as browsers read them. Not through PipeWire's camera
//! portal, which needs PipeWire, its session manager and a desktop's
//! portal all running, where a camera's device file is there on any Linux
//! (docs/design/desktop-capture.md says what that leaves out). An app that
//! isn't sandboxed is let in by the file's owner: the person signed in at
//! the computer, or the "video" group.
//!
//! What a driver says is checked before it's used: which buffer, how many
//! bytes, how big a picture.

use super::{unpack::unpack, Frames, System};
use crate::pixels::Pixels;
use guild_core::capture::{pick_mode, CameraFormat, CameraInfo, CameraMode, CameraTrouble, CAMERA_FPS, CAMERA_SIZE};
use std::ffi::{c_int, c_ulong, c_void, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

pub struct Devices;

/// The kernel's structures, only as far as we use them; the sizes are part
/// of each request's number, so they're checked below.
mod sys {
    use std::ffi::c_ulong;

    pub const CAPTURE: u32 = 1;
    pub const MMAP: u32 = 1;
    pub const CAP_CAPTURE: u32 = 0x1;
    pub const CAP_STREAMING: u32 = 0x0400_0000;
    pub const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
    pub const FLAG_ERROR: u32 = 0x40;
    pub const FULL_RANGE: u32 = 1;
    pub const COLORSPACE_JPEG: u32 = 7;
    pub const DISCRETE: u32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Capability {
        pub driver: [u8; 16],
        pub card: [u8; 32],
        pub bus_info: [u8; 32],
        pub version: u32,
        pub capabilities: u32,
        pub device_caps: u32,
        pub reserved: [u32; 3],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct FmtDesc {
        pub index: u32,
        pub kind: u32,
        pub flags: u32,
        pub description: [u8; 32],
        pub pixelformat: u32,
        pub mbus_code: u32,
        pub reserved: [u32; 3],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct PixFormat {
        pub width: u32,
        pub height: u32,
        pub pixelformat: u32,
        pub field: u32,
        pub bytesperline: u32,
        pub sizeimage: u32,
        pub colorspace: u32,
        pub private: u32,
        pub flags: u32,
        pub ycbcr_enc: u32,
        pub quantization: u32,
        pub xfer_func: u32,
    }

    /// The union beside `pix` is 200 bytes and holds pointers.
    #[repr(C, align(8))]
    #[derive(Clone, Copy)]
    pub struct Format {
        pub kind: u32,
        pub align: u32,
        pub pix: PixFormat,
        pub rest: [u8; 200 - 48],
    }

    /// `a`: a discrete size, or the least, most and step of each side.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct FrameSize {
        pub index: u32,
        pub pixelformat: u32,
        pub kind: u32,
        pub a: [u32; 6],
        pub reserved: [u32; 2],
    }

    /// `a`: a discrete interval, or the least, most and step.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct FrameInterval {
        pub index: u32,
        pub pixelformat: u32,
        pub width: u32,
        pub height: u32,
        pub kind: u32,
        pub a: [[u32; 2]; 3],
        pub reserved: [u32; 2],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct RequestBuffers {
        pub count: u32,
        pub kind: u32,
        pub memory: u32,
        pub capabilities: u32,
        pub flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Buffer {
        pub index: u32,
        pub kind: u32,
        pub bytesused: u32,
        pub flags: u32,
        pub field: u32,
        pub timestamp: [i64; 2],
        pub timecode: [u32; 4],
        pub sequence: u32,
        pub memory: u32,
        pub offset: u64,
        pub length: u32,
        pub reserved2: u32,
        pub request_fd: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct StreamParm {
        pub kind: u32,
        pub capability: u32,
        pub capturemode: u32,
        pub timeperframe: [u32; 2],
        pub rest: [u8; 200 - 16],
    }

    const _: () = {
        assert!(size_of::<Capability>() == 104 && size_of::<FmtDesc>() == 64 && size_of::<Format>() == 208);
        assert!(size_of::<FrameSize>() == 44 && size_of::<FrameInterval>() == 52 && size_of::<RequestBuffers>() == 20);
        assert!(size_of::<StreamParm>() == 204);
        #[cfg(target_pointer_width = "64")]
        assert!(size_of::<Buffer>() == 88 && std::mem::offset_of!(Buffer, offset) == 64);
        assert!(std::mem::offset_of!(Format, pix) == 8);
    };

    const fn request(dir: c_ulong, nr: c_ulong, size: usize) -> c_ulong {
        (dir << 30) | ((size as c_ulong) << 16) | ((b'V' as c_ulong) << 8) | nr
    }
    const W: c_ulong = 1;
    const R: c_ulong = 2;
    pub const QUERYCAP: c_ulong = request(R, 0, size_of::<Capability>());
    pub const ENUM_FMT: c_ulong = request(R | W, 2, size_of::<FmtDesc>());
    pub const G_FMT: c_ulong = request(R | W, 4, size_of::<Format>());
    pub const S_FMT: c_ulong = request(R | W, 5, size_of::<Format>());
    pub const REQBUFS: c_ulong = request(R | W, 8, size_of::<RequestBuffers>());
    pub const QUERYBUF: c_ulong = request(R | W, 9, size_of::<Buffer>());
    pub const QBUF: c_ulong = request(R | W, 15, size_of::<Buffer>());
    pub const DQBUF: c_ulong = request(R | W, 17, size_of::<Buffer>());
    pub const STREAMON: c_ulong = request(W, 18, 4);
    pub const STREAMOFF: c_ulong = request(W, 19, 4);
    pub const S_PARM: c_ulong = request(R | W, 22, size_of::<StreamParm>());
    pub const ENUM_FRAMESIZES: c_ulong = request(R | W, 74, size_of::<FrameSize>());
    pub const ENUM_FRAMEINTERVALS: c_ulong = request(R | W, 75, size_of::<FrameInterval>());
}

/// The kernel's names of the formats we read.
const FORMATS: [(&[u8; 4], CameraFormat); 6] = [
    (b"NV12", CameraFormat::Nv12),
    (b"YU12", CameraFormat::I420),
    (b"YUYV", CameraFormat::Yuyv),
    (b"XR24", CameraFormat::Bgrx),
    (b"MJPG", CameraFormat::Mjpg),
    (b"JPEG", CameraFormat::Mjpg),
];

fn format_of(fourcc: u32) -> Option<CameraFormat> {
    FORMATS.iter().find(|(f, _)| u32::from_le_bytes(**f) == fourcc).map(|(_, f)| *f)
}

fn zeroed<T: Copy>() -> T {
    // SAFETY: used only with the structs of `sys`, which are plain numbers.
    unsafe { std::mem::zeroed() }
}

/// A camera's device file.
struct Device(OwnedFd);

impl Device {
    fn open(path: &str) -> io::Result<Device> {
        let path = CString::new(path)?;
        // SAFETY: a NUL-terminated path; the descriptor is ours if it's one.
        unsafe {
            let fd = libc::open(path.as_ptr(), libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Device(OwnedFd::from_raw_fd(fd)))
        }
    }

    /// `request`, whose number holds the size of `arg`.
    fn ask<T: Copy>(&self, request: c_ulong, arg: &mut T) -> io::Result<()> {
        debug_assert_eq!((request >> 16) & 0x3fff, size_of::<T>() as c_ulong);
        loop {
            // SAFETY: the kernel reads and writes no more than the size in
            // `request`, which is T's.
            if unsafe { libc::ioctl(self.0.as_raw_fd(), request as _, std::ptr::from_mut(arg)) } >= 0 {
                return Ok(());
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }

    /// Its name and place, if it takes pictures we can read: a webcam also
    /// has files for its metadata, and some an infrared camera for signing
    /// in with your face.
    fn camera(&self) -> Option<(String, String)> {
        let mut cap: sys::Capability = zeroed();
        self.ask(sys::QUERYCAP, &mut cap).ok()?;
        let caps = if cap.capabilities & sys::CAP_DEVICE_CAPS != 0 { cap.device_caps } else { cap.capabilities };
        let wanted = sys::CAP_CAPTURE | sys::CAP_STREAMING;
        (caps & wanted == wanted && !self.formats().is_empty()).then(|| (text(&cap.card), text(&cap.bus_info)))
    }

    /// The formats of its that we read.
    fn formats(&self) -> Vec<u32> {
        let mut out = vec![];
        for index in 0..64 {
            let mut d: sys::FmtDesc = zeroed();
            (d.index, d.kind) = (index, sys::CAPTURE);
            if self.ask(sys::ENUM_FMT, &mut d).is_err() {
                break;
            }
            if format_of(d.pixelformat).is_some() && !out.contains(&d.pixelformat) {
                out.push(d.pixelformat);
            }
        }
        out
    }

    /// Every way it can work that we read, with the format's own name. A
    /// driver that lists no sizes is asked for ours and gives its nearest.
    fn modes(&self) -> Vec<(u32, CameraMode)> {
        let mut out = vec![];
        for fourcc in self.formats() {
            let Some(format) = format_of(fourcc) else { continue };
            for (w, h) in self.sizes(fourcc) {
                out.push((fourcc, CameraMode { format, w, h, fps: self.fps(fourcc, w, h) }));
            }
        }
        out
    }

    fn sizes(&self, fourcc: u32) -> Vec<(u32, u32)> {
        let mut out = vec![];
        for index in 0..256 {
            let mut s: sys::FrameSize = zeroed();
            (s.index, s.pixelformat) = (index, fourcc);
            if self.ask(sys::ENUM_FRAMESIZES, &mut s).is_err() {
                break;
            }
            if s.kind == sys::DISCRETE {
                out.push((s.a[0], s.a[1]));
                continue;
            }
            // Any size between two, in steps: ours, or the nearest.
            let [min_w, max_w, step_w, min_h, max_h, step_h] = s.a;
            let near = |want: u32, min: u32, max: u32, step: u32| {
                let v = want.clamp(min, max.max(min));
                v - (v - min) % step.max(1)
            };
            for (w, h) in [CAMERA_SIZE, (640, 480)] {
                out.push((near(w, min_w, max_w, step_w), near(h, min_h, max_h, step_h)));
            }
            break;
        }
        if out.is_empty() {
            out.push(CAMERA_SIZE);
        }
        out
    }

    /// The nearest it comes to our rate at that size; 0 if it doesn't say.
    fn fps(&self, fourcc: u32, w: u32, h: u32) -> u32 {
        let mut best = 0u32;
        for index in 0..64 {
            let mut i: sys::FrameInterval = zeroed();
            (i.index, i.pixelformat, i.width, i.height) = (index, fourcc, w, h);
            if self.ask(sys::ENUM_FRAMEINTERVALS, &mut i).is_err() {
                break;
            }
            // Seconds a frame, as a fraction; of a range the shortest.
            let [num, den] = i.a[0];
            let fps = (f64::from(den) / f64::from(num.max(1))).round() as u32;
            if i.kind != sys::DISCRETE {
                return fps.min(CAMERA_FPS);
            }
            if best == 0 || fps.abs_diff(CAMERA_FPS) < best.abs_diff(CAMERA_FPS) {
                best = fps;
            }
        }
        best
    }
}

/// A name out of the kernel's fixed-size field.
fn text(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

/// The cameras' files with their names and places, the kernel's order.
fn devices() -> Result<Vec<(String, CameraInfo)>, CameraTrouble> {
    let mut numbers: Vec<u32> = std::fs::read_dir("/dev")
        .map(|d| d.flatten().filter_map(|e| e.file_name().to_str()?.strip_prefix("video")?.parse().ok()).collect())
        .unwrap_or_default();
    numbers.sort_unstable();
    let (mut out, mut refused) = (Vec::<(String, CameraInfo)>::new(), false);
    for n in numbers {
        let path = format!("/dev/video{n}");
        match Device::open(&path) {
            Ok(d) => {
                let Some((name, place)) = d.camera() else { continue };
                let mut id = format!("{place} {name}");
                // Two of one device, told apart by their order.
                let same = out.iter().filter(|(_, c)| c.id.starts_with(&id)).count();
                if same > 0 {
                    id = format!("{id} {}", same + 1);
                }
                let name = if name.is_empty() { guild_core::capture::camera_numbered(out.len() + 1) } else { name };
                out.push((path, CameraInfo { id, name }));
            }
            Err(e) => refused |= e.kind() == io::ErrorKind::PermissionDenied,
        }
    }
    if out.is_empty() && refused {
        return Err(CameraTrouble::NotAllowed);
    }
    Ok(out)
}

fn trouble(e: io::Error) -> CameraTrouble {
    match e.raw_os_error() {
        Some(libc::EBUSY) => CameraTrouble::Busy,
        Some(libc::EACCES | libc::EPERM) => CameraTrouble::NotAllowed,
        // What a driver says of a device that's no longer there.
        Some(libc::ENODEV | libc::ENXIO | libc::ENOENT | libc::EIO | libc::ESHUTDOWN) => CameraTrouble::Unplugged,
        _ => CameraTrouble::Failed(e.to_string()),
    }
}

impl System for Devices {
    fn list(&self) -> Result<Vec<CameraInfo>, CameraTrouble> {
        Ok(devices()?.into_iter().map(|(_, c)| c).collect())
    }

    fn open(&self, id: &str) -> Result<Box<dyn Frames>, CameraTrouble> {
        let (path, _) = devices()?.into_iter().find(|(_, c)| c.id == id).ok_or(CameraTrouble::Unplugged)?;
        let device = Device::open(&path).map_err(trouble)?;
        Ok(Box::new(Stream::start(device)?))
    }
}

/// The kernel's memory for one frame, mapped here.
struct Mapped {
    at: *mut c_void,
    len: usize,
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: what mmap gave, once.
        unsafe { libc::munmap(self.at, self.len) };
    }
}

struct Stream {
    // Its memory goes before the device closes.
    buffers: Vec<Mapped>,
    device: Device,
    format: CameraFormat,
    w: usize,
    h: usize,
    stride: usize,
    full: bool,
}

impl Stream {
    /// Set it to the mode core picks, map its buffers and start it.
    fn start(device: Device) -> Result<Stream, CameraTrouble> {
        let modes = device.modes();
        let choice = pick_mode(&modes.iter().map(|(_, m)| *m).collect::<Vec<_>>()).ok_or(CameraTrouble::Unreadable)?;
        let (fourcc, mode) = modes[choice];

        let mut f: sys::Format = zeroed();
        f.kind = sys::CAPTURE;
        // What it's set to now, for the fields we leave alone.
        let _ = device.ask(sys::G_FMT, &mut f);
        (f.pix.width, f.pix.height, f.pix.pixelformat) = (mode.w, mode.h, fourcc);
        // The driver's own: its rows, sizes and colours.
        (f.pix.field, f.pix.bytesperline, f.pix.sizeimage, f.pix.private) = (0, 0, 0, 0);
        device.ask(sys::S_FMT, &mut f).map_err(trouble)?;
        // It may have set something near instead.
        let format = format_of(f.pix.pixelformat).ok_or(CameraTrouble::Unreadable)?;

        let mut p: sys::StreamParm = zeroed();
        p.kind = sys::CAPTURE;
        p.timeperframe = [1, CAMERA_FPS];
        let _ = device.ask(sys::S_PARM, &mut p);

        let mut stream = Stream {
            buffers: vec![],
            device,
            format,
            w: f.pix.width as usize,
            h: f.pix.height as usize,
            stride: if format == CameraFormat::Mjpg { 0 } else { f.pix.bytesperline as usize },
            full: f.pix.quantization == sys::FULL_RANGE || (f.pix.quantization == 0 && f.pix.colorspace == sys::COLORSPACE_JPEG),
        };
        stream.map().map_err(trouble)?;
        let mut kind = sys::CAPTURE;
        stream.device.ask(sys::STREAMON, &mut kind).map_err(trouble)?;
        tracing::info!("the camera is on: {}×{} {:?}", stream.w, stream.h, stream.format);
        Ok(stream)
    }

    fn map(&mut self) -> io::Result<()> {
        let mut r: sys::RequestBuffers = zeroed();
        (r.count, r.kind, r.memory) = (4, sys::CAPTURE, sys::MMAP);
        self.device.ask(sys::REQBUFS, &mut r)?;
        if r.count == 0 {
            // Not translated: a cause for us.
            return Err(io::Error::other("it has no memory for its picture"));
        }
        for index in 0..r.count.min(32) {
            let mut b = Self::buffer(index);
            self.device.ask(sys::QUERYBUF, &mut b)?;
            let len = b.length as usize;
            // SAFETY: a new mapping of the length the driver says, on the
            // device it's of; `offset` is the driver's word for which.
            let at = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, self.device.0.as_raw_fd(), (b.offset & 0xffff_ffff) as libc::off_t) };
            if at == libc::MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            self.buffers.push(Mapped { at, len });
            self.device.ask(sys::QBUF, &mut Self::buffer(index))?;
        }
        Ok(())
    }

    fn buffer(index: u32) -> sys::Buffer {
        let mut b: sys::Buffer = zeroed();
        (b.index, b.kind, b.memory) = (index, sys::CAPTURE, sys::MMAP);
        b
    }
}

impl Frames for Stream {
    fn next(&mut self, wait: Duration) -> Result<Option<Pixels>, CameraTrouble> {
        let mut fd = libc::pollfd { fd: self.device.0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one pollfd, ours.
        let n = unsafe { libc::poll(&mut fd, 1, wait.as_millis() as c_int) };
        if n <= 0 {
            return Ok(None);
        }
        let mut b = Self::buffer(0);
        if let Err(e) = self.device.ask(sys::DQBUF, &mut b) {
            return match e.raw_os_error() {
                Some(libc::EAGAIN) if fd.revents & (libc::POLLERR | libc::POLLHUP) == 0 => Ok(None),
                Some(libc::EAGAIN) => Err(CameraTrouble::Unplugged),
                _ => Err(trouble(e)),
            };
        }
        let mut out = None;
        if let Some(m) = self.buffers.get(b.index as usize) {
            let used = (b.bytesused as usize).min(m.len);
            if b.flags & sys::FLAG_ERROR == 0 {
                // SAFETY: `used` bytes of a live mapping, which the driver
                // leaves alone until the buffer is queued again, below.
                let src = unsafe { std::slice::from_raw_parts(m.at as *const u8, used) };
                out = unpack(self.format, self.w, self.h, self.stride, self.full, src);
            }
            self.device.ask(sys::QBUF, &mut Self::buffer(b.index)).map_err(trouble)?;
        }
        Ok(out)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut kind = sys::CAPTURE;
        let _ = self.device.ask(sys::STREAMOFF, &mut kind);
        tracing::info!("the camera is off");
    }
}
