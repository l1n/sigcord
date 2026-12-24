//! A window by PrintWindow under Wine, the only way Wine has, on the
//! tests' own Xvfb. Windows made here are this program's, so the list
//! leaves them out: for that there's another program's, Wine's Notepad.

use super::super::super::{share_listed, Ear, Said};
use super::super::tests::ours_to_read;
use super::*;
use crate::test_wait::until_blocking as until;
use crate::webcam::unpack_tests::bgra;
use core::prelude::v1::test;
use std::sync::{Mutex, MutexGuard};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, GetWindowTextLengthW, PostMessageW, PostQuitMessage, RegisterClassW, SetCursorPos,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, ShowWindowAsync, HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, WM_CLOSE,
    WM_DESTROY, WM_PAINT, WM_SIZE, WNDCLASSW, WS_EX_TOPMOST, WS_POPUP,
};

/// One test at a time on the screen.
pub fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// As GDI writes it (0x00BBGGRR), and either way round.
const MAGENTA: u32 = 0xff00ff;

unsafe fn paint(win: HWND, dc: HDC, colours: [u32; 4]) {
    let mut r = RECT::default();
    // SAFETY: a RECT, brushes and a context of the caller's own.
    unsafe {
        let _ = GetClientRect(win, &mut r);
        for (i, c) in colours.into_iter().enumerate() {
            let (x, y) = ((i as i32 % 2) * (r.right / 2), (i as i32 / 2) * (r.bottom / 2));
            let brush = CreateSolidBrush(COLORREF(c));
            FillRect(dc, &RECT { left: x, top: y, right: x + r.right - r.right / 2, bottom: y + r.bottom - r.bottom / 2 }, brush);
            let _ = DeleteObject(brush.into());
        }
    }
}

/// Red, green, blue and white corners; or one colour, for a window that's
/// always on top.
unsafe extern "system" fn proc(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: called by Windows for a window of ours, on its thread.
    unsafe {
        let over = GetWindowLongPtrW(win, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        let colours = if over { [MAGENTA; 4] } else { [0x0000ff, 0x00ff00, 0xff0000, 0xffffff] };
        match msg {
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(win, &mut p);
                paint(win, dc, colours);
                let _ = EndPaint(win, &p);
            }
            WM_SIZE => {
                let _ = InvalidateRect(Some(win), None, false);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(win, msg, wp, lp),
        }
        LRESULT(0)
    }
}

/// A window on a thread of its own, until it's closed.
struct Shown {
    win: usize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Shown {
    fn new(at: RECT, over: bool) -> Shown {
        let (up, ready) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            real_pixels();
            // SAFETY: a class and a window of our own, on this thread.
            unsafe {
                let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("SigcordShareTest"), ..Default::default() };
                RegisterClassW(&class); // once; again is an error that's nothing
                let style = if over { WS_EX_TOPMOST } else { Default::default() };
                let win = CreateWindowExW(style, class.lpszClassName, w!("Report"), WS_POPUP, at.left, at.top, at.right - at.left, at.bottom - at.top, None, None, None, None).unwrap();
                let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
                if over {
                    let _ = SetWindowPos(win, Some(HWND_TOPMOST), at.left, at.top, at.right - at.left, at.bottom - at.top, SWP_NOACTIVATE);
                }
                up.send(win.0 as usize).unwrap();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    DispatchMessageW(&msg);
                }
            }
        });
        Shown { win: ready.recv_timeout(std::time::Duration::from_secs(30)).expect("the window is up"), thread: Some(thread) }
    }
    fn hwnd(&self) -> HWND {
        HWND(self.win as *mut _)
    }
    fn close(&mut self) {
        if let Some(t) = self.thread.take() {
            // SAFETY: our own window.
            let _ = unsafe { PostMessageW(Some(self.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            t.join().unwrap();
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.close();
    }
}

/// A look at its picture fails at once if the window over it shows.
fn no_leak(p: &Pixels, what: &str) {
    assert!(!bgra(p).2.chunks_exact(4).any(|p| p[..3] == [255, 0, 255]), "{what}: the window over it shows");
}

/// Whether it's this size with a colour in each corner.
fn is_drawn(p: &Pixels, size: (i32, i32)) -> bool {
    let (w, h, px) = bgra(p);
    let at = |i: usize| px[((h / 4 + i / 2 * (h / 2)) * w + w / 4 + i % 2 * (w / 2)) * 4..][..3].to_vec();
    (w as i32, h as i32) == size && (0..4).map(at).eq([vec![0, 0, 255], vec![0, 255, 0], vec![255, 0, 0], vec![255; 3]])
}

/// Look until it has drawn itself at this size. Until it has, Wine gives
/// what it drew before: its own, so only that is waited for.
fn drawn(mut look: impl FnMut() -> Option<Pixels>, what: &str, size: (i32, i32)) {
    until(what, || {
        let Some(p) = look() else { return false };
        no_leak(&p, what);
        is_drawn(&p, size)
    });
}

#[test]
fn a_covered_windows_own_picture() {
    if !ours_to_read() {
        return;
    }
    let _one = alone();
    real_pixels();
    let mut mine = Shown::new(RECT { left: 40, top: 50, right: 240, bottom: 210 }, false);
    let _over = Shown::new(RECT { left: 0, top: 0, right: 700, bottom: 600 }, true);
    let mut g = Grabber::open(mine.win, std::process::id()).unwrap();
    assert!(matches!(g.by, By::Print(_)), "Wine has Windows.Graphics.Capture now: try that too");
    // The pointer's on the one over it, so it isn't in the picture.
    // SAFETY: the tests' own screen.
    let _ = unsafe { SetCursorPos(90, 90) };
    until("the other is over it", || !pointer_on(mine.hwnd()));
    drawn(|| g.grab().unwrap(), "its picture", (200, 160));
    for (w, h) in [(400, 300), (120, 90), (402, 302), (200, 160)].into_iter().cycle().take(8) {
        // SAFETY: our own window.
        unsafe { SetWindowPos(mine.hwnd(), None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap() };
        drawn(|| g.grab().unwrap(), "resized", (w, h));
    }
    // Minimised: no picture (the last goes again, `run`); then it's back.
    // SAFETY: our own window.
    let _ = unsafe { ShowWindowAsync(mine.hwnd(), SW_MINIMIZE) };
    until("it's minimised", || unsafe { IsIconic(mine.hwnd()) }.as_bool());
    for _ in 0..5 {
        assert!(g.grab().unwrap().is_none());
    }
    // SAFETY: our own window.
    let _ = unsafe { ShowWindowAsync(mine.hwnd(), SW_RESTORE) };
    drawn(|| g.grab().unwrap(), "back again", (200, 160));
    // Another program's by now, and closed.
    assert!(matches!(Grabber::open(mine.win, 1), Err(ScreenTrouble::Ended)));
    mine.close();
    assert!(matches!(g.grab(), Err(ScreenTrouble::Ended)));
}

/// The tests above are of use: a copy of the screen where the window is,
/// which has the one over it, fails at the first look.
#[test]
fn a_leak_isnt_waited_out() {
    if !ours_to_read() {
        return;
    }
    let _one = alone();
    real_pixels();
    let at = RECT { left: 40, top: 50, right: 240, bottom: 210 };
    let _mine = Shown::new(at, false);
    let _over = Shown::new(RECT { left: 0, top: 0, right: 700, bottom: 600 }, true);
    let mut screen = Gdi::open(monitors()[0]).unwrap();
    let mut copy = || {
        screen.look().unwrap();
        screen.into.pixels(at)
    };
    until("the other is over it", || bgra(&copy()).2[..3] == [255, 0, 255]);
    let mut looks = 0;
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        drawn(
            || {
                looks += 1;
                Some(copy())
            },
            "a leak",
            (200, 160),
        )
    }));
    assert!(failed.is_err() && looks == 1, "{looks} looks");
}

struct Notepad(std::process::Child);

impl Drop for Notepad {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn from_the_list_to_its_end() {
    if !ours_to_read() {
        return;
    }
    let _one = alone();
    let _mine = Shown::new(RECT { left: 40, top: 50, right: 240, bottom: 210 }, false);
    let them = Notepad(std::process::Command::new("notepad.exe").spawn().unwrap());
    let windows = || list().unwrap().into_iter().filter(|s| s.choice.is_window()).collect::<Vec<_>>();
    let mut there = vec![];
    until("Notepad's window", || {
        there = windows();
        !there.is_empty()
    });
    // Ours isn't among them, nor any of Wine's own.
    assert_eq!(there.len(), 1, "{there:?}");
    assert!(there[0].choice.name.contains("Notepad") && there[0].choice.detail().starts_with("notepad · "), "{there:?}");
    let At::Window { id, .. } = there[0].at else { panic!("{there:?}") };
    let win = HWND(id as *mut _);
    // SAFETY: it only asks.
    assert!(unsafe { GetWindowTextLengthW(win) } > 0);

    let heard = Arc::new(Mutex::new((0, Vec::<Said>::new())));
    // The last picture's white, in hundredths: its empty page.
    let white = Arc::new(Mutex::new(0));
    let (f, s, w2) = (heard.clone(), heard.clone(), white.clone());
    let ear = Ear { on_frame: Box::new(move |p| {
            let px = bgra(&p).2;
            *w2.lock().unwrap() = px.chunks_exact(4).filter(|p| p[..3] == [255; 3]).count() * 400 / px.len();
            f.lock().unwrap().0 += 1
        }), said: Box::new(move |x| s.lock().unwrap().1.push(x)), lively: Box::new(|| false) };
    let _share = share_listed(&there[0], ear);
    until("it's shared, and drawn", || *white.lock().unwrap() > 50);

    // SAFETY: Notepad is the test's own.
    unsafe {
        let _ = ShowWindowAsync(win, SW_MINIMIZE);
        until("minimised, it's not listed", || windows().is_empty());
        let n = heard.lock().unwrap().0;
        until("the last picture goes on", || heard.lock().unwrap().0 > n + 2);
        let _ = ShowWindowAsync(win, SW_RESTORE);
        until("it's back", || windows().len() == 1);
        let style = GetWindowLongPtrW(win, GWL_EXSTYLE);
        SetWindowLongPtrW(win, GWL_EXSTYLE, style | WS_EX_TOOLWINDOW.0 as isize);
        assert!(windows().is_empty(), "a tool window");
    }
    assert_eq!(heard.lock().unwrap().1, [Said::Started]);
    drop(them);
    until("its end", || heard.lock().unwrap().1.len() == 2);
    assert_eq!(heard.lock().unwrap().1, [Said::Started, Said::Over(ScreenTrouble::Ended)]);
}

/// A window with the clear edge Windows 10 counts to it: only what's seen
/// is sent.
#[test]
fn a_part_of_a_bitmap() {
    let b = Bitmap::new(6, 5).unwrap();
    // SAFETY: our own bitmap's 6×5 pixels.
    let px = unsafe { std::slice::from_raw_parts_mut(b.bits, 6 * 5 * 4) };
    for (i, p) in px.chunks_exact_mut(4).enumerate() {
        p.copy_from_slice(&[i as u8, 0, 0, 0]);
    }
    let Pixels::Bgra { w, h, px } = b.pixels(RECT { left: 1, top: 1, right: 5, bottom: 5 }) else { panic!() };
    assert_eq!((w, h), (4, 4));
    let first: Vec<u8> = px.chunks_exact(4).map(|p| p[0]).collect();
    assert_eq!(first, [7, 8, 9, 10, 13, 14, 15, 16, 19, 20, 21, 22, 25, 26, 27, 28]);
    assert!(px.chunks_exact(4).all(|p| p[3] == 255));
}
