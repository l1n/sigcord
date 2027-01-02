//! A screen's frames on Windows; one window's are in
//! windows_screens/window.rs. Which one is asked in our own picker. Two
//! ways to them, tried in this order:
//!
//! - Windows.Graphics.Capture (Windows 10 1903 and later): each picture
//!   upright, with the pointer, whichever graphics card draws the screen,
//!   and Windows' own yellow border round the screen while it's shared;
//! - GDI, which every Windows has: the desktop copied, and the pointer
//!   drawn over it. Wine has only this one.

use super::{At, Grab, Shareable};
use crate::pixels::{self, Pixels, MAX_H, MAX_W};
use guild_core::capture::{ScreenTrouble, ShareChoice};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{Interface, BOOL};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, MONITORINFOEXW, SRCCOPY,
};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, GetCursorInfo, GetIconInfo, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, HICON, ICONINFO, MONITORINFOF_PRIMARY};

mod window;

fn failed(e: windows::core::Error) -> ScreenTrouble {
    ScreenTrouble::Failed(e.message())
}

/// One of the computer's screens, where it is on the desktop, in its own
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Monitor {
    handle: HMONITOR,
    /// Windows' number for it (`\\.\DISPLAY2`), as its Settings count them.
    number: u32,
    main: bool,
    at: RECT,
}

impl Monitor {
    fn name(&self) -> String {
        guild_core::capture::numbered(self.number as usize)
    }
    fn size(&self) -> (i32, i32) {
        (self.at.right - self.at.left, self.at.bottom - self.at.top)
    }
}

/// Sizes and places in real pixels on this thread, however the screens are
/// scaled.
fn real_pixels() {
    // SAFETY: about this thread alone. Windows before 1703 says no, and
    // then the app's own setting holds.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// The screens there are, the main one first.
fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(handle: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        // SAFETY: the Vec `monitors` passed, which outlives the call.
        let out = unsafe { &mut *(out.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: a MONITORINFOEXW, as its size says.
        if unsafe { GetMonitorInfoW(handle, (&raw mut info).cast::<MONITORINFO>()) }.as_bool() {
            let device = String::from_utf16_lossy(&info.szDevice);
            let number = number_of(&device).unwrap_or(out.len() as u32 + 1);
            out.push(Monitor { handle, number, main: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0, at: info.monitorInfo.rcMonitor });
        }
        true.into()
    }
    let mut out: Vec<Monitor> = vec![];
    // SAFETY: `each` runs only during this call, with our Vec.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut out as isize)) };
    out.retain(|m| m.size().0 > 1 && m.size().1 > 1);
    out.sort_by_key(|m| (!m.main, m.number));
    out
}

/// `\\.\DISPLAY2` is 2.
fn number_of(device: &str) -> Option<u32> {
    let name = device.trim_end_matches('\0');
    name[name.trim_end_matches(|c: char| c.is_ascii_digit()).len()..].parse().ok()
}

/// What there is, for the picker.
pub fn list() -> Result<Vec<Shareable>, ScreenTrouble> {
    real_pixels();
    let screens: Vec<ShareChoice> = monitors().iter().map(|m| ShareChoice::screen(m.name(), m.size().0 as u32, m.size().1 as u32, m.main)).collect();
    if screens.is_empty() {
        return Err(ScreenTrouble::Failed(guild_core::capture::NO_SCREEN.text().into()));
    }
    Ok(super::listed(screens, window::seen()))
}

/// One of them, on the thread that asks for the frames.
pub fn open(what: &Shareable) -> Result<Box<dyn Grab>, ScreenTrouble> {
    real_pixels();
    Ok(match what.at {
        At::Screen => Box::new(Grabber::open(&what.choice.name)?),
        At::Window { id, owner } => Box::new(window::Grabber::open(id, owner)?),
    })
}

/// One screen's frames.
struct Grabber {
    name: String,
    by: By,
}

enum By {
    Capture(Capture),
    Gdi(Gdi),
}

impl Grabber {
    fn open(name: &str) -> Result<Grabber, ScreenTrouble> {
        let m = Self::find(name)?;
        let by = match Capture::open(Subject::Screen(m.handle)) {
            Ok(c) => By::Capture(c),
            Err(e) => {
                tracing::info!("the screen is read with GDI: {}", e.message());
                By::Gdi(Gdi::open(m).map_err(failed)?)
            }
        };
        Ok(Grabber { name: name.into(), by })
    }

    fn find(name: &str) -> Result<Monitor, ScreenTrouble> {
        monitors().into_iter().find(|m| m.name() == name).ok_or(ScreenTrouble::Ended)
    }
}

impl Grab for Grabber {
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        match &mut self.by {
            By::Capture(c) => {
                if c.closed.load(Ordering::Relaxed) {
                    return Err(ScreenTrouble::Ended);
                }
                match c.look() {
                    Ok(p) => Ok(p),
                    // The graphics card was reset, say: once more from the
                    // start, if the screen's still there.
                    Err(e) => {
                        tracing::info!("the screen's capture starts again: {}", e.message());
                        *c = Capture::open(Subject::Screen(Self::find(&self.name)?.handle)).map_err(failed)?;
                        Ok(None)
                    }
                }
            }
            By::Gdi(g) => {
                // Its size or place may have changed.
                let m = Self::find(&self.name)?;
                if m.at != g.monitor.at {
                    *g = Gdi::open(m).map_err(failed)?;
                }
                match g.look() {
                    Ok(p) => {
                        g.seen = true;
                        Ok(Some(p))
                    }
                    // While Windows asks for a password it lets nobody
                    // look; the last picture stays meanwhile.
                    Err(_) if g.seen => Ok(None),
                    Err(e) => Err(failed(e)),
                }
            }
        }
    }
}

/// What Windows.Graphics.Capture is asked for.
#[derive(Clone, Copy)]
enum Subject {
    Screen(HMONITOR),
    Window(HWND),
}

/// Windows.Graphics.Capture of one screen or window.
struct Capture {
    /// The same device as its WinRT and its Direct3D self.
    winrt: IDirect3DDevice,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    /// The screen or window has gone.
    closed: Arc<AtomicBool>,
    /// Held for its event.
    _item: GraphicsCaptureItem,
}

// SAFETY: only `Grabber` uses it, on the one thread that opened it; its
// objects are free-threaded or used by that thread alone.
unsafe impl Send for Capture {}

impl Capture {
    fn open(what: Subject) -> windows::core::Result<Capture> {
        // SAFETY: this thread's own; one that's set up already says so.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        if !GraphicsCaptureSession::IsSupported()? {
            return Err(windows::Win32::Foundation::E_NOTIMPL.into());
        }
        let (device, context) = device()?;
        // SAFETY: a live device; the interop gives a WinRT object for it.
        let winrt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }.cast()?;
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: a handle Windows listed; one that has gone is an error.
        let item: GraphicsCaptureItem = unsafe {
            match what {
                Subject::Screen(m) => interop.CreateForMonitor(m)?,
                Subject::Window(w) => interop.CreateForWindow(w)?,
            }
        };
        let closed = Arc::new(AtomicBool::new(false));
        let c = closed.clone();
        item.Closed(&TypedEventHandler::new(move |_, _| {
            c.store(true, Ordering::Relaxed);
            Ok(())
        }))?;
        let size = item.Size()?;
        // Free-threaded: we ask for frames ourselves, with no message loop.
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        session.StartCapture()?;
        Ok(Capture { winrt, device, context, pool, session, size, closed, _item: item })
    }

    /// The newest picture since the last look, or None.
    fn look(&mut self) -> windows::core::Result<Option<Pixels>> {
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        // No frame is a null one, which reads as an error that isn't one.
        while let Ok(f) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(f) {
                old.Close()?;
            }
        }
        let Some(frame) = newest else { return Ok(None) };
        let size = frame.ContentSize()?;
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: the frame's own texture, alive until its Close below.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let got = read_texture(&self.device, &self.context, &texture, (size.Width.max(0) as u32, size.Height.max(0) as u32));
        frame.Close()?;
        if size != self.size && size.Width > 0 && size.Height > 0 {
            self.size = size;
            self.pool.Recreate(&self.winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        }
        got
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // The border goes with the session.
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let make = |kind: D3D_DRIVER_TYPE| {
        let (mut device, mut context) = (None, None);
        // SAFETY: two places of our own for what it makes.
        unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))? };
        device.zip(context).ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))
    };
    // With no graphics card that will do, Windows' own software one.
    make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))
}

/// The `size` corner of a BGRA texture on the graphics card, no bigger
/// than we send. None if there's no picture in it.
fn read_texture(device: &ID3D11Device, context: &ID3D11DeviceContext, texture: &ID3D11Texture2D, size: (u32, u32)) -> windows::core::Result<Option<Pixels>> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: a live texture and our own description.
    unsafe { texture.GetDesc(&mut desc) };
    let (w, h) = (size.0.min(desc.Width) as usize, size.1.min(desc.Height) as usize);
    if w < 2 || h < 2 {
        return Ok(None);
    }
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    desc.MiscFlags = 0;
    let mut ours = None;
    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: a texture of our own, the same size and kind, copied into and
    // mapped; the rows are read before it's unmapped, no more than there are.
    unsafe {
        device.CreateTexture2D(&desc, None, Some(&mut ours))?;
        let ours = ours.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))?;
        context.CopyResource(&ours, texture);
        context.Map(&ours, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let stride = map.RowPitch as usize;
        let src = std::slice::from_raw_parts(map.pData as *const u8, stride * (h - 1) + w * 4);
        let got = pixels::shrink4(src, w, h, stride, MAX_W, MAX_H);
        context.Unmap(&ours, 0);
        Ok(Some(finish(got)))
    }
}

fn finish((w, h, mut px): (usize, usize, Vec<u8>)) -> Pixels {
    pixels::opaque(&mut px);
    Pixels::Bgra { w: w as u32, h: h as u32, px }
}

/// A bitmap of our own that GDI draws in.
struct Bitmap {
    w: i32,
    h: i32,
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
}
// SAFETY: only its `Grabber` uses it, on the one thread that opened it.
unsafe impl Send for Bitmap {}

impl Bitmap {
    fn new(w: i32, h: i32) -> windows::core::Result<Bitmap> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Its top row first.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a drawing context and a bitmap of our own, let go in
        // `drop`, or here where the second can't be made.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) => {
                    let before = SelectObject(dc, bitmap.into());
                    Ok(Bitmap { w, h, dc, bitmap, before, bits: bits.cast() })
                }
                Err(e) => {
                    let _ = DeleteDC(dc);
                    Err(e)
                }
            }
        }
    }

    /// `part` of it (all of which is inside), as it's sent.
    fn pixels(&self, part: RECT) -> Pixels {
        let (w, h, stride) = ((part.right - part.left) as usize, (part.bottom - part.top) as usize, self.w as usize * 4);
        // SAFETY: our own bitmap is w×h×4 bytes, and GDI has finished with
        // it after the flush.
        let all = unsafe {
            let _ = windows::Win32::Graphics::Gdi::GdiFlush();
            std::slice::from_raw_parts(self.bits, stride * self.h as usize)
        };
        finish(pixels::shrink4(&all[part.top as usize * stride + part.left as usize * 4..], w, h, stride, MAX_W, MAX_H))
    }

    fn all(&self) -> RECT {
        RECT { left: 0, top: 0, right: self.w, bottom: self.h }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: what `new` made, once.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The desktop copied into a bitmap of our own.
struct Gdi {
    monitor: Monitor,
    into: Bitmap,
    seen: bool,
}

impl Gdi {
    fn open(monitor: Monitor) -> windows::core::Result<Gdi> {
        let (w, h) = monitor.size();
        Ok(Gdi { monitor, into: Bitmap::new(w, h)?, seen: false })
    }

    fn look(&mut self) -> windows::core::Result<Pixels> {
        let (into, at) = (&self.into, self.monitor.at);
        // SAFETY: the whole desktop's context, given back at once, into
        // our own.
        unsafe {
            let desktop = GetDC(None);
            let copied = BitBlt(into.dc, 0, 0, into.w, into.h, Some(desktop), at.left, at.top, SRCCOPY | CAPTUREBLT);
            ReleaseDC(None, desktop);
            copied?;
        }
        draw_pointer(into.dc, (at.left, at.top));
        Ok(into.pixels(into.all()))
    }
}

/// GDI's copies are without the pointer: drawn in `dc`, whose corner is at
/// `corner` of the desktop.
fn draw_pointer(dc: HDC, corner: (i32, i32)) {
    let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    let mut about = ICONINFO::default();
    // SAFETY: structures of our own; the two bitmaps GetIconInfo makes are
    // ours to delete.
    unsafe {
        if GetCursorInfo(&mut c).is_err() || c.flags != CURSOR_SHOWING {
            return;
        }
        let icon = HICON(c.hCursor.0);
        if GetIconInfo(icon, &mut about).is_err() {
            return;
        }
        for b in [about.hbmMask, about.hbmColor] {
            if !b.is_invalid() {
                let _ = DeleteObject(b.into());
            }
        }
        let (x, y) = (c.ptScreenPos.x - about.xHotspot as i32 - corner.0, c.ptScreenPos.y - about.yHotspot as i32 - corner.1);
        let _ = DrawIconEx(dc, x, y, icon, 0, 0, 0, None, DI_NORMAL);
    }
}

#[cfg(test)]
mod tests;
