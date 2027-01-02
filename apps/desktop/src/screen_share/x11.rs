//! A screen's frames from the X server itself, for an X11 desktop with no
//! portal (most plain window managers): X lets any of its programs read
//! the screen, so what's asked is which one, in the app's own picker. One
//! window's are in x11/window.rs. Never under Wayland, whose X server
//! shows only the windows of X's own programs, on black.

use super::{At, Grab, Shareable};
use crate::pixels::{self, Pixels, MAX_H, MAX_W};
use guild_core::capture::{ScreenTrouble, ShareChoice};
use std::ffi::c_void;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, ImageOrder, Window};
use x11rb::rust_connection::RustConnection;

mod window;

/// Where a screen is on the X server's whole picture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: i16,
    y: i16,
    w: u16,
    h: u16,
}

fn failed(e: impl std::fmt::Display) -> ScreenTrouble {
    ScreenTrouble::Failed(e.to_string())
}

fn connect() -> Result<(RustConnection, Window), ScreenTrouble> {
    let (conn, n) = x11rb::connect(None).map_err(failed)?;
    let root = conn.setup().roots[n].root;
    Ok((conn, root))
}

/// The screens there are, the main one first.
fn areas(conn: &RustConnection, root: Window) -> Result<Vec<(ShareChoice, Area)>, ScreenTrouble> {
    let ask = || -> Option<Vec<(ShareChoice, Area)>> {
        conn.randr_query_version(1, 5).ok()?.reply().ok()?;
        let got = conn.randr_get_monitors(root, true).ok()?.reply().ok()?;
        let mut there = vec![];
        for m in got.monitors.iter().filter(|m| m.width > 1 && m.height > 1) {
            let name = conn.get_atom_name(m.name).ok()?.reply().ok()?;
            let name = String::from_utf8_lossy(&name.name).into_owned();
            there.push((name, m.primary, Area { x: m.x, y: m.y, w: m.width, h: m.height }));
        }
        there.sort_by_key(|(_, main, a)| (!main, a.x, a.y));
        // Many setups name none as the main one: then it's the first.
        let out: Vec<_> = there.into_iter().enumerate().map(|(i, (name, main, a))| (ShareChoice::screen(name, a.w.into(), a.h.into(), main || i == 0), a)).collect();
        Some(out).filter(|o| !o.is_empty())
    };
    if let Some(out) = ask() {
        return Ok(out);
    }
    // No RandR: all of it is one screen.
    let g = conn.get_geometry(root).map_err(failed)?.reply().map_err(failed)?;
    Ok(vec![(ShareChoice::screen(guild_core::capture::numbered(1), g.width.into(), g.height.into(), true), Area { x: 0, y: 0, w: g.width, h: g.height })])
}

/// What there is, for the picker.
pub fn list() -> Result<Vec<Shareable>, ScreenTrouble> {
    let (conn, root) = connect()?;
    let screens = areas(&conn, root)?.into_iter().map(|(s, _)| s).collect();
    Ok(super::listed(screens, window::seen(&conn, root)))
}

/// One of them, on the thread that asks for the frames.
pub fn open(what: &Shareable) -> Result<Box<dyn Grab>, ScreenTrouble> {
    Ok(match what.at {
        At::Screen => Box::new(Grabber::open(&what.choice.name)?),
        At::Window { id, owner } => Box::new(window::Grabber::open(id as u32, owner)?),
    })
}

/// Memory the X server draws into and we read, so a frame isn't sent
/// through the socket (a 4K one is 33 MB).
struct Shared {
    seg: u32,
    at: *mut c_void,
    len: usize,
}
// SAFETY: only `Grabber` uses it, on whichever thread it's on.
unsafe impl Send for Shared {}

impl Shared {
    /// None where the server hasn't it, or isn't on this computer.
    fn new(conn: &RustConnection, len: usize) -> Option<Shared> {
        let v = conn.shm_query_version().ok()?.reply().ok()?;
        if (v.major_version, v.minor_version) < (1, 2) {
            return None;
        }
        // SAFETY: a descriptor and a mapping of our own, checked.
        unsafe {
            let fd = libc::memfd_create(c"sigcord-screen".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return None;
            }
            let fd = OwnedFd::from_raw_fd(fd);
            if libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) != 0 {
                return None;
            }
            let at = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd(), 0);
            if at == libc::MAP_FAILED {
                return None;
            }
            let shared = Shared { seg: conn.generate_id().ok()?, at, len };
            conn.shm_attach_fd(shared.seg, fd, false).ok()?.check().ok()?;
            Some(shared)
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: what mmap gave, once.
        unsafe { libc::munmap(self.at, self.len) };
    }
}

/// Whether pictures of this depth come in the four bytes a pixel we read.
fn readable(conn: &RustConnection, depth: u8) -> Result<(), ScreenTrouble> {
    let setup = conn.setup();
    let four_bytes = setup.pixmap_formats.iter().any(|f| f.depth == depth && f.bits_per_pixel == 32);
    if matches!(depth, 24 | 32) && four_bytes && setup.image_byte_order == ImageOrder::LSB_FIRST {
        return Ok(());
    }
    // Not translated: a cause for us.
    Err(ScreenTrouble::Failed(format!("sigcord can't read a {depth}-bit screen.")))
}

/// One screen's frames.
struct Grabber {
    conn: RustConnection,
    root: Window,
    name: String,
    area: Area,
    shared: Option<Shared>,
    pointer: bool,
}

impl Grabber {
    fn open(name: &str) -> Result<Grabber, ScreenTrouble> {
        let (conn, root) = connect()?;
        readable(&conn, conn.setup().roots.iter().find(|r| r.root == root).map_or(0, |r| r.root_depth))?;
        // The pointer isn't in the picture; XFixes says what it looks like.
        let pointer = conn.xfixes_query_version(5, 0).ok().and_then(|c| c.reply().ok()).is_some();
        let area = Self::find(&conn, root, name)?;
        let mut g = Grabber { conn, root, name: name.into(), area, shared: None, pointer };
        g.share_memory();
        Ok(g)
    }

    fn find(conn: &RustConnection, root: Window, name: &str) -> Result<Area, ScreenTrouble> {
        areas(conn, root)?.into_iter().find(|(s, _)| s.name == name).map(|(_, a)| a).ok_or(ScreenTrouble::Ended)
    }

    fn share_memory(&mut self) {
        if let Some(old) = self.shared.take() {
            let _ = self.conn.shm_detach(old.seg);
        }
        self.shared = Shared::new(&self.conn, usize::from(self.area.w) * usize::from(self.area.h) * 4);
    }

    /// The screen now, or an error where it isn't there as it was.
    fn look(&mut self) -> Result<Pixels, String> {
        let Area { x, y, w, h } = self.area;
        let format = ImageFormat::Z_PIXMAP;
        if let Some(s) = &self.shared {
            self.conn.shm_get_image(self.root, x, y, w, h, !0, format.into(), s.seg, 0).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
            // SAFETY: the server has finished writing, and writes again
            // only when asked.
            let px = unsafe { std::slice::from_raw_parts_mut(s.at as *mut u8, s.len) };
            return self.finish(px).ok_or_else(|| "a short picture".into());
        }
        let mut got = self.conn.get_image(format, self.root, x, y, w, h, !0).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        self.finish(&mut got.data).ok_or_else(|| "a short picture".into())
    }

    fn finish(&self, px: &mut [u8]) -> Option<Pixels> {
        let (w, h) = (usize::from(self.area.w), usize::from(self.area.h));
        if px.len() < w * h * 4 {
            return None;
        }
        if self.pointer {
            add_pointer(&self.conn, px, w, h, (self.area.x.into(), self.area.y.into()));
        }
        Some(packed(px, w, h))
    }
}

/// The pointer as it is now, over a picture whose corner is at `corner` of
/// the X server's whole one.
fn add_pointer(conn: &RustConnection, px: &mut [u8], w: usize, h: usize, corner: (i32, i32)) {
    if let Some(c) = conn.xfixes_get_cursor_image().ok().and_then(|c| c.reply().ok()) {
        let at = (i32::from(c.x) - i32::from(c.xhot) - corner.0, i32::from(c.y) - i32::from(c.yhot) - corner.1);
        draw_pointer(px, w, h, at, c.width.into(), &c.cursor_image);
    }
}

/// As it's sent.
fn packed(px: &[u8], w: usize, h: usize) -> Pixels {
    let (w, h, mut px) = pixels::shrink4(px, w, h, w * 4, MAX_W, MAX_H);
    pixels::opaque(&mut px);
    Pixels::Bgra { w: w as u32, h: h as u32, px }
}

/// The pointer (ARGB, its colours already times its alpha), `cw` wide, over
/// the picture with its corner at `at`.
fn draw_pointer(px: &mut [u8], w: usize, h: usize, at: (i32, i32), cw: usize, pointer: &[u32]) {
    if cw == 0 {
        return;
    }
    for (row, line) in pointer.chunks_exact(cw).enumerate() {
        for (col, argb) in line.iter().enumerate() {
            let (x, y) = (at.0 + col as i32, at.1 + row as i32);
            if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                continue;
            }
            let [b, g, r, a] = argb.to_le_bytes();
            let i = (y as usize * w + x as usize) * 4;
            for (p, c) in px[i..i + 3].iter_mut().zip([b, g, r]) {
                *p = (u32::from(c) + u32::from(*p) * (255 - u32::from(a)) / 255).min(255) as u8;
            }
        }
    }
}

impl Grab for Grabber {
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        if let Ok(p) = self.look() {
            return Ok(Some(p));
        }
        // Its size changed, or it's gone: look where it is now.
        self.area = Self::find(&self.conn, self.root, &self.name)?;
        self.share_memory();
        self.look().map(Some).map_err(ScreenTrouble::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webcam::unpack_tests::assert_corners;
    use core::prelude::v1::test;
    use x11rb::protocol::xproto::{ConfigureWindowAux, CreateGCAux, CreateWindowAux, Rectangle, WindowClass};
    use x11rb::wrapper::ConnectionExt as _;

    /// A picture on the X server the tests run under (Xvfb's; a desktop's
    /// own is never read): a window over everything with red, green, blue
    /// and white corners, read back with and without shared memory, and
    /// the pointer over it.
    #[test]
    fn a_known_picture_on_the_screen() {
        if std::env::var_os("DISPLAY").is_none() || super::super::wayland() {
            return;
        }
        let _alone = window::tests::alone();
        let (conn, root) = connect().unwrap();
        let there: Vec<ShareChoice> = areas(&conn, root).unwrap().into_iter().map(|a| a.0).collect();
        assert!(there[0].is_main() && there.iter().filter(|s| s.is_main()).count() == 1, "{there:?}");
        let (w, h) = (there[0].w as u16, there[0].h as u16);
        let win = conn.generate_id().unwrap();
        let over = CreateWindowAux::new().override_redirect(1).background_pixel(0);
        conn.create_window(24, win, root, 0, 0, w, h, 0, WindowClass::INPUT_OUTPUT, 0, &over).unwrap().check().unwrap();
        conn.map_window(win).unwrap().check().unwrap();
        conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(x11rb::protocol::xproto::StackMode::ABOVE)).unwrap();
        // The pointer in the red corner, away from its middle.
        conn.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, 40, 40).unwrap();
        for (i, colour) in [0xff0000u32, 0x00ff00, 0x0000ff, 0xffffff].into_iter().enumerate() {
            let gc = conn.generate_id().unwrap();
            conn.create_gc(gc, win, &CreateGCAux::new().foreground(colour)).unwrap();
            let (x, y) = ((i % 2) as i16 * (w / 2) as i16, (i / 2) as i16 * (h / 2) as i16);
            conn.poly_fill_rectangle(win, gc, &[Rectangle { x, y, width: w - w / 2, height: h - h / 2 }]).unwrap().check().unwrap();
        }
        conn.sync().unwrap();

        let mut g = Grabber::open(&there[0].name).unwrap();
        assert!(g.shared.is_some(), "Xvfb shares memory");
        let p = g.grab().unwrap().unwrap();
        assert_corners(&p, "with shared memory");
        g.shared = None;
        let q = g.grab().unwrap().unwrap();
        assert_corners(&q, "through the socket");

        // The pointer is in it, near where it was put.
        let Pixels::Bgra { w: pw, h: ph, px } = &q else { panic!() };
        let step = usize::from(w).div_ceil(*pw as usize);
        let odd = |x: usize, y: usize| px[(y * *pw as usize + x) * 4..][..3] != [0, 0, 255];
        let near = (0..80 / step).any(|y| (0..80 / step).any(|x| odd(x, y)));
        assert!(near, "no pointer near 40,40 in the red corner of {pw}×{ph}");
        // And it's not something else's: with the pointer left out, it's
        // red there.
        g.pointer = false;
        let bare = g.grab().unwrap().unwrap();
        let Pixels::Bgra { px, .. } = &bare else { panic!() };
        assert!((0..80 / step).all(|y| (0..80 / step).all(|x| px[(y * *pw as usize + x) * 4..][..3] == [0, 0, 255])));

        // A screen that isn't there.
        assert!(matches!(Grabber::open("DP-9"), Err(ScreenTrouble::Ended)));
        conn.destroy_window(win).unwrap().check().unwrap();
    }

    #[test]
    fn the_pointer_is_drawn_through_its_alpha() {
        let mut px = vec![100u8; 3 * 2 * 4];
        // Two pixels: solid red, and half-clear white; the second hangs
        // off the edge, as does a row below.
        draw_pointer(&mut px, 3, 2, (1, 1), 2, &[0xffff0000, 0x80808080, 0xffffffff, 0xffffffff]);
        assert_eq!(&px[(3 + 1) * 4..][..3], [0, 0, 255]);
        assert_eq!(&px[(3 + 2) * 4..][..3], [177, 177, 177]);
        assert_eq!(&px[..12], [100; 12]);
        draw_pointer(&mut px, 3, 2, (-5, -5), 2, &[0xffffffff; 4]);
        draw_pointer(&mut px, 3, 2, (0, 0), 0, &[]);
        assert_eq!(&px[..12], [100; 12]);
    }
}
