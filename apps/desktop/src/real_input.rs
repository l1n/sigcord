//! Keys and mouse buttons for the shots' tries (shots.rs, 91 to 94), sent
//! the way the OS sends a person's, not as GPUI actions:
//!
//! - Linux: XTEST through `xdotool`, to the X server, which gives our window
//!   the KeyPress and ButtonPress a keyboard and mouse would; GPUI's X11
//!   client turns them into keystrokes with xkb, as it does for a person.
//! - Windows: `SendInput`, the system's own input queue (as a keyboard
//!   driver's), with each key's scan code; the window's message loop gets
//!   WM_KEYDOWN, WM_SYSKEYDOWN, WM_CHAR and WM_XBUTTONDOWN. Under Wine too.
//! - Mac: an NSEvent with the key's real key code and modifier flags, handed
//!   to GPUI's view as AppKit hands one (`performKeyEquivalent:` for ⌘ and
//!   Ctrl, then `keyDown:`, `keyUp:`, `flagsChanged:`, `mouseDown:`), so
//!   GPUI reads the key from the key code and the keyboard layout, as for a
//!   person. Only the window server is skipped: the window stays behind and
//!   other apps never get our keys (the shots run on someone's Mac).
//!
//! Chords are written as GPUI writes them ("alt-down", "shift-pageup");
//! `mod` is ⌘ on a Mac and Ctrl elsewhere, as the app's shortcuts are.

use gpui_kit::{point, Pixels, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Which way the input goes on this OS, for the log.
pub fn path() -> &'static str {
    if cfg!(target_os = "macos") {
        "NSEvent (real key codes and flags) to GPUI's NSView"
    } else if cfg!(windows) {
        "SendInput (virtual keys and scan codes) to the system's input queue"
    } else {
        "XTEST (xdotool) to the X server"
    }
}

/// The window's own handle: its NSView, HWND or X window.
#[derive(Clone, Copy, Debug)]
pub struct Target(isize);

impl Target {
    pub fn of(window: &Window) -> Option<Target> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::AppKit(h) => Some(Target(h.ns_view.as_ptr() as isize)),
            RawWindowHandle::Win32(h) => Some(Target(h.hwnd.get())),
            RawWindowHandle::Xcb(h) => Some(Target(h.window.get() as isize)),
            RawWindowHandle::Xlib(h) => Some(Target(h.window as isize)),
            _ => None,
        }
    }
}

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    /// The side buttons a browser goes back and forward with.
    Back,
    Forward,
}

/// A chord: its modifiers and its key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    pub key: String,
}

/// "mod-shift-u" → ⌘⇧U on a Mac, Ctrl+Shift+U elsewhere.
pub fn chord(text: &str, mac: bool) -> Chord {
    let mut c = Chord::default();
    let mut parts: Vec<&str> = text.split('-').collect();
    c.key = parts.pop().unwrap_or_default().to_string();
    for m in parts {
        match m {
            "mod" if mac => c.cmd = true,
            "mod" | "ctrl" => c.ctrl = true,
            "alt" => c.alt = true,
            "shift" => c.shift = true,
            "cmd" => c.cmd = true,
            _ => {}
        }
    }
    c
}

/// Press and release `text` (a chord, as [`chord`] reads it) in the window.
/// Not from inside a GPUI update: the Mac's view answers at once, through
/// the app.
pub fn key(t: Target, text: &str) -> anyhow::Result<()> {
    let c = chord(text, cfg!(target_os = "macos"));
    imp::key(t, &c)
}

/// Click `button` at `at`, in the window's own coordinates.
pub fn click(t: Target, at: gpui_kit::Point<Pixels>, scale: f32, button: Button) -> anyhow::Result<()> {
    imp::click(t, point(f32::from(at.x), f32::from(at.y)), scale, button)
}

/// Take nothing from the person's own mouse: where it happens to rest over
/// the window, what's under it is lit up in the pictures. Only our events
/// from now on. Linux's and Windows' shots have a screen of their own.
pub fn no_mouse(window: &mut Window, cx: &mut gpui_kit::App) {
    use gpui_kit::{px, Modifiers, MouseMoveEvent, PlatformInput};
    #[cfg(target_os = "macos")]
    if let Some(t) = Target::of(window) {
        imp::no_mouse(t);
    }
    let away = point(px(-100.), px(-100.));
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: away, pressed_button: None, modifiers: Modifiers::default() }), cx);
}

/// What another app copies, put on the system's clipboard for a real
/// paste (shots 93). Never on a Mac: its pasteboard is the person's own.
#[derive(Clone, Debug)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum Copied {
    /// A browser's Copy Image: the picture as PNG (and, on Windows, as a
    /// DIB beside it, as browsers put both).
    Picture(Vec<u8>),
    /// A screenshot tool's or Paint's: only a DIB (Windows), only a BMP
    /// elsewhere. Its pixels, RGBA, and size.
    Bitmap { rgba: Vec<u8>, width: u32, height: u32 },
    /// A file manager's Copy of these files.
    Files(Vec<std::path::PathBuf>),
    Text(String),
}

/// Keeps what was copied on offer until dropped (X11 needs its owner to
/// stay; Windows keeps it anyway).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub struct Clip(#[allow(dead_code)] Box<dyn std::any::Any>);

#[cfg(not(target_os = "macos"))]
pub fn copy(what: Copied) -> anyhow::Result<Clip> {
    imp::copy(what)
}

/// What the system's clipboard holds, as another program reads it: its
/// text, and those of `marks` (format or target names) it offers, with
/// their data (shots 95: a secret's marks).
#[derive(Debug)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub struct Board {
    pub text: Option<String>,
    pub marks: Vec<(String, Vec<u8>)>,
}

#[cfg(not(target_os = "macos"))]
pub fn clipboard_now(marks: &[&str]) -> anyhow::Result<Board> {
    imp::clipboard_now(marks)
}

/// A BMP file of `rgba` (32-bit, bottom-up), or its DIB: the same without
/// the 14-byte file header.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn bmp(rgba: &[u8], width: u32, height: u32, file_header: bool) -> Vec<u8> {
    let pixels = (width * height * 4) as usize;
    let mut out = Vec::with_capacity(54 + pixels);
    if file_header {
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(54 + pixels as u32).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
    }
    // BITMAPINFOHEADER: 40 bytes, one plane, 32 bits, no compression.
    for v in [40u32, width, height] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    for v in [0u32, pixels as u32, 2835, 2835, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for row in (0..height as usize).rev() {
        for px in rgba[row * width as usize * 4..(row + 1) * width as usize * 4].chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    out
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Button, Chord, Target};
    use anyhow::Context as _;
    use std::time::{Duration, Instant};

    /// xdotool's name for a key.
    fn keysym(key: &str) -> String {
        match key {
            "[" => "bracketleft",
            "]" => "bracketright",
            "/" => "slash",
            "up" => "Up",
            "down" => "Down",
            "left" => "Left",
            "right" => "Right",
            "escape" => "Escape",
            "tab" => "Tab",
            "enter" => "Return",
            "pageup" => "Prior",
            "pagedown" => "Next",
            "space" => "space",
            "backspace" => "BackSpace",
            "home" => "Home",
            "end" => "End",
            k => k,
        }
        .to_string()
    }

    /// Run xdotool, giving up after a few seconds (it waits for the X
    /// server's answers).
    fn xdotool(args: &[String]) -> anyhow::Result<()> {
        let mut child = std::process::Command::new("xdotool").args(args).spawn().context("xdotool (pacman -S xdotool)")?;
        let t = Instant::now();
        loop {
            if let Some(st) = child.try_wait()? {
                anyhow::ensure!(st.success(), "xdotool {args:?}: {st}");
                return Ok(());
            }
            if t.elapsed() > Duration::from_secs(8) {
                let _ = child.kill();
                anyhow::bail!("xdotool {args:?} hung");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The window gets the keyboard, as a click on it would give it.
    fn focus(t: Target) -> anyhow::Result<()> {
        xdotool(&["windowfocus".into(), "--sync".into(), t.0.to_string()])
    }

    pub fn key(t: Target, c: &Chord) -> anyhow::Result<()> {
        focus(t)?;
        let mut sym = String::new();
        for (on, m) in [(c.ctrl, "ctrl+"), (c.alt, "alt+"), (c.shift, "shift+"), (c.cmd, "super+")] {
            if on {
                sym.push_str(m);
            }
        }
        sym.push_str(&keysym(&c.key));
        xdotool(&["key".into(), "--clearmodifiers".into(), sym])
    }

    pub fn click(t: Target, at: gpui_kit::Point<f32>, scale: f32, button: Button) -> anyhow::Result<()> {
        let (x, y) = ((at.x * scale).round() as i32, (at.y * scale).round() as i32);
        // X's buttons: 1 the left, 8 and 9 the side buttons (back, forward).
        let n = match button {
            Button::Left => "1",
            Button::Back => "8",
            Button::Forward => "9",
        };
        // One command: the X server takes the move, then the click, in
        // order. (`mousemove --sync` waits for the pointer to move, so it
        // hangs when it's there already.)
        let (w, x, y) = (t.0.to_string(), x.to_string(), y.to_string());
        xdotool(&["mousemove".into(), "--window".into(), w, x, y, "click".into(), n.into()])
    }

    /// Own the CLIPBOARD selection from a connection of our own, as another
    /// program does, and answer each paste's requests from it: what a
    /// browser (image/png, text/html) or a file manager (text/uri-list,
    /// x-special/gnome-copied-files and the paths as text, as GNOME Files
    /// and Thunar offer them) would.
    pub fn copy(what: super::Copied) -> anyhow::Result<super::Clip> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::*;
        use x11rb::protocol::Event;
        use x11rb::wrapper::ConnectionExt as _;
        let offers: Vec<(&'static str, Vec<u8>)> = match what {
            super::Copied::Picture(png) => vec![("image/png", png), ("text/html", b"<img src=\"https://example.org/hills.png\">".to_vec())],
            super::Copied::Bitmap { rgba, width, height } => vec![("image/bmp", super::bmp(&rgba, width, height, true))],
            super::Copied::Files(paths) => {
                let uris: Vec<String> = paths.iter().map(|p| format!("file://{}", p.display().to_string().replace(' ', "%20"))).collect();
                let plain: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
                vec![
                    ("text/uri-list", format!("{}\r\n", uris.join("\r\n")).into_bytes()),
                    ("x-special/gnome-copied-files", format!("copy\n{}", uris.join("\n")).into_bytes()),
                    ("UTF8_STRING", plain.join("\n").into_bytes()),
                    ("text/plain;charset=utf-8", plain.join("\n").into_bytes()),
                ]
            }
            super::Copied::Text(t) => vec![("UTF8_STRING", t.clone().into_bytes()), ("text/plain;charset=utf-8", t.into_bytes())],
        };
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atom = |name: &str| -> anyhow::Result<Atom> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
        let (clipboard, targets) = (atom("CLIPBOARD")?, atom("TARGETS")?);
        let offered: Vec<(Atom, Vec<u8>)> = offers.into_iter().map(|(n, d)| Ok((atom(n)?, d))).collect::<anyhow::Result<_>>()?;
        let win = conn.generate_id()?;
        conn.create_window(0, win, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?;
        conn.set_selection_owner(win, clipboard, x11rb::CURRENT_TIME)?;
        conn.sync()?;
        anyhow::ensure!(conn.get_selection_owner(clipboard)?.reply()?.owner == win, "couldn't own the clipboard");
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                let Ok(ev) = conn.poll_for_event() else { break };
                let Some(Event::SelectionRequest(req)) = ev else {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                };
                let property = if req.property == x11rb::NONE { req.target } else { req.property };
                let answered = if req.target == targets {
                    let mut list = vec![targets];
                    list.extend(offered.iter().map(|(a, _)| *a));
                    conn.change_property32(PropMode::REPLACE, req.requestor, property, AtomEnum::ATOM, &list).is_ok()
                } else if let Some((a, data)) = offered.iter().find(|(a, _)| *a == req.target) {
                    conn.change_property8(PropMode::REPLACE, req.requestor, property, *a, data).is_ok()
                } else {
                    false
                };
                let note = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: req.time,
                    requestor: req.requestor,
                    selection: req.selection,
                    target: req.target,
                    property: if answered { property } else { x11rb::NONE },
                };
                let _ = conn.send_event(false, req.requestor, EventMask::NO_EVENT, note);
                let _ = conn.flush();
            }
            let _ = conn.destroy_window(win);
            let _ = conn.flush();
        });
        struct Stop(Arc<AtomicBool>);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        Ok(super::Clip(Box::new(Stop(stop))))
    }

    /// The CLIPBOARD selection read from a connection of our own, as
    /// another program reads it: its TARGETS, then its UTF8_STRING and each
    /// of `marks` it lists.
    pub fn clipboard_now(marks: &[&str]) -> anyhow::Result<super::Board> {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::*;
        use x11rb::protocol::Event;
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atom = |name: &str| -> anyhow::Result<Atom> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
        let (clipboard, targets, utf8, into) = (atom("CLIPBOARD")?, atom("TARGETS")?, atom("UTF8_STRING")?, atom("SG_CLIPBOARD_READ")?);
        let win = conn.generate_id()?;
        conn.create_window(0, win, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?;
        // One conversion: the owner's answer, or None if it has no such target.
        let get = |target: Atom| -> anyhow::Result<Option<GetPropertyReply>> {
            conn.convert_selection(win, clipboard, target, into, x11rb::CURRENT_TIME)?;
            conn.flush()?;
            let t = Instant::now();
            loop {
                if let Some(Event::SelectionNotify(n)) = conn.poll_for_event()? {
                    if n.property == x11rb::NONE {
                        return Ok(None);
                    }
                    return Ok(Some(conn.get_property(true, win, into, AtomEnum::ANY, 0, 1 << 20)?.reply()?));
                }
                anyhow::ensure!(t.elapsed() < Duration::from_secs(4), "the clipboard's owner didn't answer");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let offered: Vec<Atom> = get(targets)?.and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default();
        let text = if offered.contains(&utf8) { get(utf8)?.map(|r| String::from_utf8_lossy(&r.value).into_owned()) } else { None };
        let mut found = Vec::new();
        for m in marks {
            let a = atom(m)?;
            if offered.contains(&a) {
                found.push((m.to_string(), get(a)?.map(|r| r.value).unwrap_or_default()));
            }
        }
        let _ = conn.destroy_window(win);
        let _ = conn.flush();
        Ok(super::Board { text, marks: found })
    }
}

#[cfg(windows)]
mod imp {
    use super::{Button, Chord, Target};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeybdInput {
        vk: u16,
        scan: u16,
        flags: u32,
        time: u32,
        extra: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        data: u32,
        flags: u32,
        time: u32,
        extra: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    union Either {
        ki: KeybdInput,
        mi: MouseInput,
    }

    /// INPUT (winuser.h).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Input {
        kind: u32,
        u: Either,
    }

    #[link(name = "user32")]
    extern "system" {
        fn SendInput(n: u32, inputs: *const Input, size: i32) -> u32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn GetForegroundWindow() -> isize;
        fn MapVirtualKeyW(code: u32, map: u32) -> u32;
        fn ClientToScreen(hwnd: isize, p: *mut [i32; 2]) -> i32;
        fn SetCursorPos(x: i32, y: i32) -> i32;
    }

    const INPUT_MOUSE: u32 = 0;
    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_EXTENDEDKEY: u32 = 1;
    const KEYEVENTF_KEYUP: u32 = 2;
    const MOUSEEVENTF_LEFTDOWN: u32 = 2;
    const MOUSEEVENTF_LEFTUP: u32 = 4;
    const MOUSEEVENTF_XDOWN: u32 = 0x80;
    const MOUSEEVENTF_XUP: u32 = 0x100;
    const MAPVK_VK_TO_VSC: u32 = 0;

    /// The key's virtual key, and whether it's on the extended part of the
    /// keyboard (the arrows and the page keys beside them).
    fn vk(key: &str) -> anyhow::Result<(u16, bool)> {
        Ok(match key {
            "up" => (0x26, true),
            "down" => (0x28, true),
            "left" => (0x25, true),
            "right" => (0x27, true),
            "pageup" => (0x21, true),
            "pagedown" => (0x22, true),
            "home" => (0x24, true),
            "end" => (0x23, true),
            "escape" => (0x1B, false),
            "tab" => (0x09, false),
            "enter" => (0x0D, false),
            "space" => (0x20, false),
            "backspace" => (0x08, false),
            "[" => (0xDB, false),
            "]" => (0xDD, false),
            "/" => (0xBF, false),
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => (k.as_bytes()[0].to_ascii_uppercase() as u16, false),
            k => anyhow::bail!("no virtual key for {k}"),
        })
    }

    fn key_input(vk: u16, extended: bool, up: bool) -> Input {
        // SAFETY: MapVirtualKeyW only reads its arguments.
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
        let flags = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 } | if up { KEYEVENTF_KEYUP } else { 0 };
        Input { kind: INPUT_KEYBOARD, u: Either { ki: KeybdInput { vk, scan, flags, time: 0, extra: 0 } } }
    }

    fn send(inputs: &[Input]) -> anyhow::Result<()> {
        // SAFETY: a slice of INPUTs and its element size, as SendInput takes.
        let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<Input>() as i32) };
        anyhow::ensure!(sent as usize == inputs.len(), "SendInput sent {sent} of {}: {}", inputs.len(), std::io::Error::last_os_error());
        Ok(())
    }

    /// The window in front, as a click on it would put it: the keyboard's
    /// input goes to the window in front.
    fn front(t: Target) -> anyhow::Result<()> {
        // SAFETY: our own window's handle.
        unsafe {
            if GetForegroundWindow() != t.0 {
                SetForegroundWindow(t.0);
            }
            anyhow::ensure!(GetForegroundWindow() == t.0, "the window isn't in front, so the keyboard's input would go elsewhere");
        }
        Ok(())
    }

    pub fn key(t: Target, c: &Chord) -> anyhow::Result<()> {
        front(t)?;
        // The left Ctrl, Alt and Shift, pressed in that order and let go in
        // the other, as fingers do. (No ⌘ on Windows: `mod` is Ctrl.)
        let mods: Vec<u16> = [(c.ctrl, 0xA2u16), (c.alt, 0xA4), (c.shift, 0xA0)].into_iter().filter(|(on, _)| *on).map(|(_, vk)| vk).collect();
        let (k, ext) = vk(&c.key)?;
        let mut all: Vec<Input> = mods.iter().map(|m| key_input(*m, false, false)).collect();
        all.push(key_input(k, ext, false));
        all.push(key_input(k, ext, true));
        all.extend(mods.iter().rev().map(|m| key_input(*m, false, true)));
        send(&all)
    }

    pub fn click(t: Target, at: gpui_kit::Point<f32>, scale: f32, button: Button) -> anyhow::Result<()> {
        front(t)?;
        let mut p = [(at.x * scale).round() as i32, (at.y * scale).round() as i32];
        // SAFETY: our own window, and a POINT (two LONGs) to fill.
        unsafe {
            anyhow::ensure!(ClientToScreen(t.0, &mut p) != 0, "ClientToScreen: {}", std::io::Error::last_os_error());
            anyhow::ensure!(SetCursorPos(p[0], p[1]) != 0, "SetCursorPos: {}", std::io::Error::last_os_error());
        }
        let (down, up, data) = match button {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
            // XBUTTON1 is back, XBUTTON2 forward.
            Button::Back => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
            Button::Forward => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
        };
        let m = |flags| Input { kind: INPUT_MOUSE, u: Either { mi: MouseInput { dx: 0, dy: 0, data, flags, time: 0, extra: 0 } } };
        send(&[m(down), m(up)])
    }

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(owner: isize) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, data: isize) -> isize;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> isize;
        fn GlobalLock(mem: isize) -> *mut u8;
        fn GlobalUnlock(mem: isize) -> i32;
    }
    const CF_UNICODETEXT: u32 = 13;
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;
    const GMEM_MOVEABLE: u32 = 2;

    /// `bytes` as a clipboard format, the system owning the memory after.
    fn put(format: u32, bytes: &[u8]) -> anyhow::Result<()> {
        // SAFETY: a fresh movable block of the right size, locked while
        // it's filled; SetClipboardData takes it over when it succeeds.
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            anyhow::ensure!(mem != 0, "GlobalAlloc");
            let p = GlobalLock(mem);
            anyhow::ensure!(!p.is_null(), "GlobalLock");
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            GlobalUnlock(mem);
            anyhow::ensure!(SetClipboardData(format, mem) != 0, "SetClipboardData({format}): {}", std::io::Error::last_os_error());
        }
        Ok(())
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn as_bytes(w: &[u16]) -> Vec<u8> {
        w.iter().flat_map(|c| c.to_le_bytes()).collect()
    }

    /// The system clipboard, as other Windows programs fill it: a browser's
    /// Copy Image ("PNG" and CF_DIB), Paint's (CF_DIB only), Explorer's Copy
    /// (CF_HDROP: DROPFILES, then the wide paths, a NUL after each and one
    /// more at the end), a text editor's (CF_UNICODETEXT).
    pub fn copy(what: super::Copied) -> anyhow::Result<super::Clip> {
        // SAFETY: opened with no owner window and closed below whatever
        // happens in between.
        unsafe {
            anyhow::ensure!(OpenClipboard(0) != 0, "OpenClipboard: {}", std::io::Error::last_os_error());
        }
        let filled = (|| -> anyhow::Result<()> {
            // SAFETY: the clipboard is open.
            anyhow::ensure!(unsafe { EmptyClipboard() } != 0, "EmptyClipboard");
            match what {
                super::Copied::Picture(png) => {
                    // SAFETY: a NUL-terminated wide name.
                    let png_format = unsafe { RegisterClipboardFormatW(wide("PNG").as_ptr()) };
                    put(png_format, &png)?;
                    let img = image::load_from_memory(&png)?.to_rgba8();
                    put(CF_DIB, &super::bmp(img.as_raw(), img.width(), img.height(), false))
                }
                super::Copied::Bitmap { rgba, width, height } => put(CF_DIB, &super::bmp(&rgba, width, height, false)),
                super::Copied::Files(paths) => {
                    let mut drop = Vec::new();
                    // DROPFILES: where the names start (20), a point, not
                    // in the non-client area, wide names.
                    for v in [20u32, 0, 0, 0, 1] {
                        drop.extend_from_slice(&v.to_le_bytes());
                    }
                    for p in &paths {
                        drop.extend(as_bytes(&wide(&p.display().to_string())));
                    }
                    drop.extend_from_slice(&[0, 0]);
                    put(CF_HDROP, &drop)
                }
                super::Copied::Text(t) => put(CF_UNICODETEXT, &as_bytes(&wide(&t))),
            }
        })();
        // SAFETY: opened above.
        unsafe {
            CloseClipboard();
        }
        filled.map(|()| super::Clip(Box::new(())))
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumClipboardFormats(format: u32) -> u32;
        fn GetClipboardData(format: u32) -> isize;
        fn GetClipboardFormatNameW(format: u32, name: *mut u16, len: i32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalSize(mem: isize) -> usize;
    }

    /// A format's bytes, while the clipboard is open.
    fn data(format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open; the handle is the system's,
        // locked only while its bytes are copied out.
        unsafe {
            let mem = GetClipboardData(format);
            if mem == 0 {
                return None;
            }
            let p = GlobalLock(mem);
            if p.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(p, GlobalSize(mem)).to_vec();
            GlobalUnlock(mem);
            Some(bytes)
        }
    }

    /// The system clipboard as another program reads it: every format it
    /// holds, CF_UNICODETEXT as the text and those of `marks` by name.
    pub fn clipboard_now(marks: &[&str]) -> anyhow::Result<super::Board> {
        // SAFETY: opened with no owner window and closed below.
        unsafe {
            anyhow::ensure!(OpenClipboard(0) != 0, "OpenClipboard: {}", std::io::Error::last_os_error());
        }
        let (mut text, mut found, mut format) = (None, Vec::new(), 0);
        loop {
            // SAFETY: the clipboard is open.
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                break;
            }
            if format == CF_UNICODETEXT {
                text = data(format).map(|b| {
                    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
                    String::from_utf16_lossy(&w)
                });
                continue;
            }
            let mut name = [0u16; 256];
            // SAFETY: a buffer of that many wide characters.
            let n = unsafe { GetClipboardFormatNameW(format, name.as_mut_ptr(), name.len() as i32) };
            if n > 0 {
                let name = String::from_utf16_lossy(&name[..n as usize]);
                if marks.contains(&name.as_str()) {
                    found.push((name, data(format).unwrap_or_default()));
                }
            }
        }
        // SAFETY: opened above.
        unsafe {
            CloseClipboard();
        }
        Ok(super::Board { text, marks: found })
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Button, Chord, Target};
    use objc2::runtime::{AnyObject, Bool, Sel};
    use objc2::{class, msg_send, sel};
    use objc2_foundation::{NSPoint, NSRect, NSString};
    use std::ffi::c_void;

    const KEY_DOWN: usize = 10;
    const KEY_UP: usize = 11;
    const FLAGS_CHANGED: usize = 12;
    const LEFT_DOWN: usize = 1;
    const LEFT_UP: usize = 2;
    const SHIFT: usize = 1 << 17;
    const CONTROL: usize = 1 << 18;
    const OPTION: usize = 1 << 19;
    const COMMAND: usize = 1 << 20;
    const NUMERIC_PAD: usize = 1 << 21;
    const FUNCTION: usize = 1 << 23;

    const OTHER_DOWN: usize = 25;
    const OTHER_UP: usize = 26;
    // CGEventField (CGEventTypes.h).
    const CG_BUTTON_NUMBER: u32 = 3;

    /// Quartz's event, opaque; objc2 checks the type `eventWithCGEvent:`
    /// declares.
    #[repr(C)]
    struct CGEvent {
        _private: [u8; 0],
    }
    // SAFETY: what CGEventRef is (CGEventTypes.h).
    unsafe impl objc2::encode::RefEncode for CGEvent {
        const ENCODING_REF: objc2::encode::Encoding = objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("__CGEvent", &[]));
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreateCopy(event: *mut CGEvent) -> *mut CGEvent;
        fn CGEventSetIntegerValueField(event: *mut CGEvent, field: u32, value: i64);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    /// The key's code on an ANSI keyboard, what it types as
    /// `charactersIgnoringModifiers`, and the flags its key itself adds
    /// (the arrows are on the "numeric pad" and are function keys).
    fn code(key: &str) -> anyhow::Result<(u16, String, usize)> {
        let ch = |c: u32| char::from_u32(c).map(String::from).unwrap_or_default();
        let letters = "asdfhgzxcv\u{0}bqweryt123465=97-80]ou[ip\u{0}lj'k;\\,/nm.";
        Ok(match key {
            "up" => (0x7E, ch(0xF700), FUNCTION | NUMERIC_PAD),
            "down" => (0x7D, ch(0xF701), FUNCTION | NUMERIC_PAD),
            "left" => (0x7B, ch(0xF702), FUNCTION | NUMERIC_PAD),
            "right" => (0x7C, ch(0xF703), FUNCTION | NUMERIC_PAD),
            "pageup" => (0x74, ch(0xF72C), FUNCTION),
            "pagedown" => (0x79, ch(0xF72D), FUNCTION),
            "home" => (0x73, ch(0xF729), FUNCTION),
            "end" => (0x77, ch(0xF72B), FUNCTION),
            "escape" => (0x35, ch(0x1B), 0),
            "tab" => (0x30, "\t".into(), 0),
            "enter" => (0x24, "\r".into(), 0),
            "space" => (0x31, " ".into(), 0),
            "backspace" => (0x33, ch(0x7F), 0),
            k if k.chars().count() == 1 => {
                let c = k.chars().next().unwrap_or_default();
                let at = letters.chars().position(|l| l == c).ok_or_else(|| anyhow::anyhow!("no key code for {k}"))?;
                (at as u16, k.to_string(), 0)
            }
            k => anyhow::bail!("no key code for {k}"),
        })
    }

    /// An NSEvent for a key, as the window server would give it.
    unsafe fn key_event(kind: usize, flags: usize, window: isize, chars: &str, plain: &str, code: u16) -> *mut AnyObject {
        let (chars, plain) = (NSString::from_str(chars), NSString::from_str(plain));
        let none: *mut AnyObject = std::ptr::null_mut();
        msg_send![class!(NSEvent), keyEventWithType: kind, location: NSPoint::new(0., 0.), modifierFlags: flags, timestamp: 0.0f64, windowNumber: window, context: none, characters: &*chars, charactersIgnoringModifiers: &*plain, isARepeat: Bool::NO, keyCode: code]
    }

    pub fn key(t: Target, c: &Chord) -> anyhow::Result<()> {
        let view = t.0 as *mut AnyObject;
        let (code, plain, key_flags) = code(&c.key)?;
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: GPUI's own view, on the main thread (the shots run
            // there), outside any GPUI update; each event is made here.
            unsafe {
                let window: *mut AnyObject = msg_send![view, window];
                anyhow::ensure!(!window.is_null(), "the view has no window");
                let number: isize = msg_send![window, windowNumber];
                let plain = if c.shift { plain.to_uppercase() } else { plain };
                // What it types: Ctrl makes a letter a control character.
                let typed = match plain.chars().next() {
                    Some(l) if c.ctrl && l.is_ascii_alphabetic() => char::from(l.to_ascii_lowercase() as u8 & 0x1F).to_string(),
                    Some('[') if c.ctrl => "\u{1b}".into(),
                    _ => plain.clone(),
                };
                // The modifiers go down one by one, as fingers press them.
                let mut flags = 0;
                let mods = [(c.ctrl, CONTROL, 0x3Bu16), (c.alt, OPTION, 0x3A), (c.shift, SHIFT, 0x38), (c.cmd, COMMAND, 0x37)];
                for (on, flag, code) in mods {
                    if on {
                        flags |= flag;
                        let ev = key_event(FLAGS_CHANGED, flags, number, "", "", code);
                        let _: () = msg_send![view, flagsChanged: ev];
                    }
                }
                let down = key_event(KEY_DOWN, flags | key_flags, number, &typed, &plain, code);
                // AppKit offers ⌘ and Ctrl keys as key equivalents first.
                let taken: Bool = if c.cmd || c.ctrl { msg_send![view, performKeyEquivalent: down] } else { Bool::NO };
                if !taken.as_bool() {
                    let _: () = msg_send![view, keyDown: down];
                }
                let up = key_event(KEY_UP, flags | key_flags, number, &typed, &plain, code);
                let _: () = msg_send![view, keyUp: up];
                for (on, flag, code) in mods.into_iter().rev() {
                    if on {
                        flags &= !flag;
                        let ev = key_event(FLAGS_CHANGED, flags, number, "", "", code);
                        let _: () = msg_send![view, flagsChanged: ev];
                    }
                }
                Ok(())
            }
        })
    }

    pub fn no_mouse(t: Target) {
        let view = t.0 as *mut AnyObject;
        // SAFETY: GPUI's own view and the window it's in, on the main thread.
        unsafe {
            let window: *mut AnyObject = msg_send![view, window];
            let _: () = msg_send![window, setIgnoresMouseEvents: Bool::YES];
            // GPUI also asks where the mouse is, at every change of the
            // window's size. Its class of windows says: beside it. (Added
            // once; the second time it's there already.)
            extern "C" fn beside(_: *mut AnyObject, _: Sel) -> NSPoint {
                NSPoint::new(-100., -100.)
            }
            let class = objc2::ffi::object_getClass(window);
            let imp: objc2::runtime::Imp = std::mem::transmute(beside as extern "C" fn(*mut AnyObject, Sel) -> NSPoint);
            objc2::ffi::class_addMethod(class.cast_mut(), sel!(mouseLocationOutsideOfEventStream), imp, c"{CGPoint=dd}@:".as_ptr());
        }
    }

    pub fn click(t: Target, at: gpui_kit::Point<f32>, _scale: f32, button: Button) -> anyhow::Result<()> {
        let view = t.0 as *mut AnyObject;
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: as for `key`.
            unsafe {
                let window: *mut AnyObject = msg_send![view, window];
                anyhow::ensure!(!window.is_null(), "the view has no window");
                let number: isize = msg_send![window, windowNumber];
                let frame: NSRect = msg_send![view, frame];
                // AppKit counts up from the bottom.
                let local = NSPoint::new(at.x as f64, frame.size.height - at.y as f64);
                let none: *mut AnyObject = std::ptr::null_mut();
                let mouse = |kind: usize| -> *mut AnyObject {
                    msg_send![class!(NSEvent), mouseEventWithType: kind, location: local, modifierFlags: 0usize, timestamp: 0.0f64, windowNumber: number, context: none, eventNumber: 0isize, clickCount: 1isize, pressure: 1.0f32]
                };
                match button {
                    Button::Left => {
                        let _: () = msg_send![view, mouseDown: mouse(LEFT_DOWN)];
                        let _: () = msg_send![view, mouseUp: mouse(LEFT_UP)];
                    }
                    Button::Back | Button::Forward => {
                        // NSEvent makes "other" buttons only as number 2:
                        // its Quartz event, copied, with the button the
                        // mouse's driver would give (3 back, 4 forward),
                        // made an NSEvent again, in the same window, there.
                        let n: i64 = if button == Button::Back { 3 } else { 4 };
                        for (kind, sel_down) in [(OTHER_DOWN, true), (OTHER_UP, false)] {
                            let plain: *mut AnyObject = msg_send![class!(NSEvent), mouseEventWithType: kind, location: local, modifierFlags: 0usize, timestamp: 0.0f64, windowNumber: number, context: none, eventNumber: 0isize, clickCount: 1isize, pressure: 1.0f32];
                            anyhow::ensure!(!plain.is_null(), "no NSEvent");
                            let cg: *mut CGEvent = msg_send![plain, CGEvent];
                            anyhow::ensure!(!cg.is_null(), "no CGEvent");
                            let cg = CGEventCreateCopy(cg);
                            CGEventSetIntegerValueField(cg, CG_BUTTON_NUMBER, n);
                            let ev: *mut AnyObject = msg_send![class!(NSEvent), eventWithCGEvent: cg];
                            CFRelease(cg as *const c_void);
                            anyhow::ensure!(!ev.is_null(), "no NSEvent from the CGEvent");
                            let got: isize = msg_send![ev, buttonNumber];
                            let loc: NSPoint = msg_send![ev, locationInWindow];
                            tracing::info!("SGINPUT side button {n}: NSEvent button {got}, in the window at ({:.0}, {:.0}), wanted ({:.0}, {:.0})", loc.x, loc.y, local.x, local.y);
                            if sel_down {
                                let _: () = msg_send![view, otherMouseDown: ev];
                            } else {
                                let _: () = msg_send![view, otherMouseUp: ev];
                            }
                        }
                    }
                }
                Ok(())
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_is_command_on_a_mac_and_ctrl_elsewhere() {
        let mac = chord("mod-shift-u", true);
        assert!(mac.cmd && mac.shift && !mac.ctrl);
        assert_eq!(mac.key, "u");
        let pc = chord("mod-alt-shift-down", false);
        assert!(pc.ctrl && pc.alt && pc.shift && !pc.cmd);
        assert_eq!(pc.key, "down");
        assert_eq!(chord("[", false), Chord { key: "[".into(), ..Default::default() });
    }
}
