//! One window's frames on Windows, never with what lies over it:
//!
//! - Windows.Graphics.Capture, as a screen's (windows_screens.rs);
//! - where that's missing, PrintWindow: the window draws itself into a
//!   bitmap of ours (Wine copies what it last drew). Copying the screen
//!   where the window is would show what's over it.
//!
//! While it's minimised or hidden there's no new picture, and the last one
//! goes on.

use super::*;
use guild_core::capture::SeenWindow;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, POINT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetShellWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible,
    WindowFromPoint, GA_ROOT, GWL_EXSTYLE, PW_RENDERFULLCONTENT, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// One of the desktop window manager's facts; None where it has none (Wine).
fn dwm<T: Default>(w: HWND, what: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut out = T::default();
    // SAFETY: a T of our own, as long as said; `what` is one (below).
    unsafe { DwmGetWindowAttribute(w, what, (&raw mut out).cast(), size_of::<T>() as u32) }.ok().map(|()| out)
}

/// Where it is on the desktop, and the part of that which is seen: Windows
/// counts the edge one can grab it by, which is clear.
fn place(w: HWND) -> Option<(RECT, RECT)> {
    let mut all = RECT::default();
    // SAFETY: a RECT of our own.
    unsafe { GetWindowRect(w, &mut all) }.ok()?;
    let seen = dwm::<RECT>(w, DWMWA_EXTENDED_FRAME_BOUNDS).map(|s| RECT { left: s.left.max(all.left), top: s.top.max(all.top), right: s.right.min(all.right), bottom: s.bottom.min(all.bottom) });
    Some((all, seen.filter(|s| s.left < s.right && s.top < s.bottom).unwrap_or(all)))
}

fn owner(w: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: a number of our own. 0 for a window that's gone.
    unsafe { GetWindowThreadProcessId(w, Some(&mut process)) };
    process
}

/// The program's file; "" where Windows won't say.
fn file(process: u32) -> String {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: a handle of our own, closed here; the path is as long as said.
    let got = unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else { return String::new() };
        let got = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        got
    };
    String::from_utf16_lossy(&path[..if got.is_ok() { len as usize } else { 0 }])
}

/// What it's called ("firefox"); "" for Store apps, whose windows are all
/// one program's.
fn program(path: &str) -> String {
    let name = path.rsplit('\\').next().unwrap_or_default();
    let name = name.rsplit_once('.').map_or(name, |(n, _)| n);
    if name.eq_ignore_ascii_case("ApplicationFrameHost") { String::new() } else { name.into() }
}

fn look(w: HWND) -> SeenWindow {
    let process = owner(w);
    if process == std::process::id() {
        // Its title would be asked of our own main thread, which may be
        // busy; and it's left out anyway.
        return SeenWindow { ours: true, ..Default::default() };
    }
    let path = file(process);
    let mut title = [0u16; 512];
    // SAFETY: a buffer of our own; another program's title is Windows' own
    // copy, so a hung one doesn't hold us.
    let (n, style, shell) = unsafe { (GetWindowTextW(w, &mut title), GetWindowLongPtrW(w, GWL_EXSTYLE) as u32, GetShellWindow() == w) };
    let has = |s: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE| style & s.0 != 0;
    let at = place(w).map(|p| p.1).unwrap_or_default();
    SeenWindow {
        title: String::from_utf16_lossy(&title[..n.max(0) as usize]),
        app: program(&path),
        w: (at.right - at.left) as u32,
        h: (at.bottom - at.top) as u32,
        // Another sigcord.
        ours: !path.is_empty() && path == file(std::process::id()),
        // SAFETY: these only ask.
        minimised: unsafe { IsIconic(w) }.as_bool(),
        // Cloaked: a Store app that's asleep, or on another desktop.
        hidden: !unsafe { IsWindowVisible(w) }.as_bool() || dwm::<u32>(w, DWMWA_CLOAKED).unwrap_or_default() != 0,
        // As the taskbar chooses.
        helper: shell || (has(WS_EX_TOOLWINDOW) || has(WS_EX_NOACTIVATE)) && !has(WS_EX_APPWINDOW),
    }
}

/// The windows there are, the frontmost first, as Windows gives them.
pub fn seen() -> Vec<(At, SeenWindow)> {
    unsafe extern "system" fn each(w: HWND, out: LPARAM) -> BOOL {
        // SAFETY: the Vec below, which outlives the call.
        unsafe { &mut *(out.0 as *mut Vec<HWND>) }.push(w);
        true.into()
    }
    let mut there: Vec<HWND> = vec![];
    // SAFETY: `each` runs only during this call, with our Vec.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut there as isize)) };
    // SAFETY: it only asks. Most of them aren't seen.
    there.retain(|w| unsafe { IsWindowVisible(*w) }.as_bool());
    there.into_iter().map(|w| (At::Window { id: w.0 as usize, owner: owner(w) }, look(w))).collect()
}

/// One window's frames.
pub struct Grabber {
    window: HWND,
    owner: u32,
    by: By,
}

enum By {
    Capture(Capture),
    Print(Print),
}

impl Grabber {
    /// `owner`'s window `id`, as it was listed.
    pub fn open(id: usize, owner: u32) -> Result<Grabber, ScreenTrouble> {
        let mut g = Grabber { window: HWND(id as *mut _), owner, by: By::Print(Print::default()) };
        g.there()?;
        match Capture::open(Subject::Window(g.window)) {
            Ok(c) => g.by = By::Capture(c),
            Err(e) => {
                g.there()?;
                tracing::info!("the window is asked to draw itself: {}", e.message());
            }
        }
        Ok(g)
    }

    /// Windows uses a closed window's number again.
    fn there(&self) -> Result<(), ScreenTrouble> {
        // SAFETY: it only asks.
        let there = unsafe { IsWindow(Some(self.window)) }.as_bool() && owner(self.window) == self.owner;
        there.then_some(()).ok_or(ScreenTrouble::Ended)
    }
}

impl Grab for Grabber {
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        self.there()?;
        // SAFETY: these only ask.
        if unsafe { IsIconic(self.window).as_bool() || !IsWindowVisible(self.window).as_bool() } {
            return Ok(None);
        }
        let got = match &mut self.by {
            By::Capture(c) if c.closed.load(Ordering::Relaxed) => return Err(ScreenTrouble::Ended),
            By::Capture(c) => c.look(),
            By::Print(p) => p.look(self.window),
        };
        let Err(e) = got else { return got.map_err(failed) };
        // It may have closed as we looked.
        self.there()?;
        match &mut self.by {
            // The graphics card was reset, say: once more from the start.
            By::Capture(c) => {
                tracing::info!("the window's capture starts again: {}", e.message());
                *c = Capture::open(Subject::Window(self.window)).map_err(failed)?;
                Ok(None)
            }
            By::Print(p) if p.drew => Ok(None),
            By::Print(_) => Err(failed(e)),
        }
    }
}

/// The window drawn by itself into a bitmap of our own.
#[derive(Default)]
struct Print {
    into: Option<Bitmap>,
    drew: bool,
}

impl Print {
    fn look(&mut self, w: HWND) -> windows::core::Result<Option<Pixels>> {
        let Some((all, seen)) = place(w) else { return Err(windows::core::Error::from_thread()) };
        let (wide, high) = (all.right - all.left, all.bottom - all.top);
        // SAFETY: it only asks. A hung one would hold us till it's back.
        if wide < 2 || high < 2 || unsafe { IsHungAppWindow(w) }.as_bool() {
            return Ok(None);
        }
        let into = match self.into.take() {
            Some(b) if (b.w, b.h) == (wide, high) => b,
            _ => Bitmap::new(wide, high)?,
        };
        let into = self.into.insert(into);
        // SAFETY: a drawing context of our own, as big as the window was.
        let drew = unsafe { PrintWindow(w, into.dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)) };
        if !drew.as_bool() {
            return Err(windows::core::Error::from_thread());
        }
        self.drew = true;
        if pointer_on(w) {
            draw_pointer(into.dc, (all.left, all.top));
        }
        Ok(Some(into.pixels(RECT { left: seen.left - all.left, top: seen.top - all.top, right: seen.right - all.left, bottom: seen.bottom - all.top })))
    }
}

/// Whether the pointer is on the window, not on another over it.
fn pointer_on(w: HWND) -> bool {
    let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: a structure of our own; the rest only asks.
    unsafe { GetCursorInfo(&mut c).is_ok() && GetAncestor(WindowFromPoint(POINT { x: c.ptScreenPos.x, y: c.ptScreenPos.y }), GA_ROOT) == w }
}

#[cfg(test)]
pub(super) mod tests;
