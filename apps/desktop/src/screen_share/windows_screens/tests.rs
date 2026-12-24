//! Reading the screen under Wine on the tests' own Xvfb (never a real
//! desktop: on a computer that isn't Wine these pass over it), and a
//! picture made up on the graphics card, as Windows.Graphics.Capture
//! gives one, since Wine has no such capture.

use super::super::{run, share_listed, Ear, Said};
use super::*;
use crate::test_wait::until_blocking;
use crate::webcam::unpack_tests::assert_corners;
use core::prelude::v1::test;
use std::sync::Mutex;
use windows::core::w;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Direct3D11::{D3D11_SUBRESOURCE_DATA, D3D11_USAGE_DEFAULT};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, FillRect, GdiFlush};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, LoadCursorW, PeekMessageW, SetCursorPos, SetWindowPos, ShowWindow, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE,
    SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Red, green, blue and white, as GDI writes them (0x00BBGGRR).
const COLOURS: [u32; 4] = [0x0000ff, 0x00ff00, 0xff0000, 0xffffff];

/// The screen is the tests' own only on the build server.
pub fn ours_to_read() -> bool {
    crate::wine_exit::under_wine()
}

/// A window over the main screen, a colour in each corner, painted again
/// each time round its loop until it's dropped.
struct Corners {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Corners {
    fn show(at: RECT) -> Corners {
        let stop = Arc::new(AtomicBool::new(false));
        let (s, (up, ready)) = (stop.clone(), std::sync::mpsc::channel());
        let thread = std::thread::spawn(move || {
            real_pixels();
            let (w, h) = (at.right - at.left, at.bottom - at.top);
            // SAFETY: a window of the system's own class, made, painted
            // and destroyed on this thread.
            unsafe {
                let win: HWND =
                    CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, at.left, at.top, w, h, None, None, None, None).unwrap();
                let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(win, Some(HWND_TOPMOST), at.left, at.top, w, h, SWP_SHOWWINDOW);
                LoadCursorW(None, IDC_ARROW).unwrap();
                let mut rounds = 0;
                while !s.load(Ordering::Relaxed) {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    let dc = GetDC(Some(win));
                    for (i, c) in COLOURS.into_iter().enumerate() {
                        let (x, y) = ((i as i32 % 2) * (w / 2), (i as i32 / 2) * (h / 2));
                        let brush = CreateSolidBrush(COLORREF(c));
                        FillRect(dc, &RECT { left: x, top: y, right: x + w - w / 2, bottom: y + h - h / 2 }, brush);
                        let _ = DeleteObject(brush.into());
                    }
                    let _ = GdiFlush();
                    ReleaseDC(Some(win), dc);
                    rounds += 1;
                    if rounds == 5 {
                        up.send(()).unwrap();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                DestroyWindow(win).unwrap();
            }
        });
        ready.recv_timeout(std::time::Duration::from_secs(30)).expect("the window is up");
        Corners { stop, thread: Some(thread) }
    }
}

impl Drop for Corners {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.thread.take().unwrap().join();
    }
}

fn corners(p: &Pixels) -> bool {
    std::panic::catch_unwind(|| assert_corners(p, "")).is_ok()
}

/// From the picker's list to frames that arrive whole and the right way
/// round, through the same call the app makes; then stopped, and none
/// after. One test: two would cover each other's window.
#[test]
fn the_screen_from_the_list_to_its_frames() {
    let _alone = window::tests::alone();
    let there = list().unwrap();
    assert!(there[0].choice.is_main() && there.iter().filter(|s| s.choice.is_main()).count() == 1, "{there:?}");
    assert!(there.iter().all(|s| s.choice.is_window() || s.choice.name.starts_with("Screen ")), "{there:?}");
    if !ours_to_read() {
        return;
    }
    real_pixels();
    let main = monitors()[0];
    let window = Corners::show(main.at);

    // GDI, the pointer left aside in the middle of the red corner.
    // SAFETY: the tests' own screen.
    let _ = unsafe { SetCursorPos(main.at.left + 8, main.at.top + 8) };
    let mut gdi = Gdi::open(main).unwrap();
    until_blocking("the corners by GDI", || corners(&gdi.look().unwrap()));
    let p = gdi.look().unwrap();
    assert_corners(&p, "by GDI");
    let Pixels::Bgra { w, h, .. } = p else { panic!("not BGRA") };
    assert!(w as usize <= MAX_W && h as usize <= MAX_H);

    // As the app shares it.
    let frames = Arc::new(Mutex::new(Vec::<Pixels>::new()));
    let said = Arc::new(Mutex::new(Vec::<Said>::new()));
    let (f, s) = (frames.clone(), said.clone());
    let ear = Ear { on_frame: Box::new(move |p| f.lock().unwrap().push(p)), said: Box::new(move |x| s.lock().unwrap().push(x)), lively: Box::new(|| false) };
    let share = share_listed(&there[0], ear);
    until_blocking("the share's frames", || frames.lock().unwrap().last().is_some_and(corners));
    assert_eq!(*said.lock().unwrap(), [Said::Started]);
    drop(share);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let n = frames.lock().unwrap().len();
    std::thread::sleep(std::time::Duration::from_millis(800));
    assert_eq!(frames.lock().unwrap().len(), n, "frames after it stopped");
    drop(window);
}

/// A screen that has gone ends the share, in core's words.
#[test]
fn a_screen_that_isnt_there() {
    assert!(matches!(Grabber::open("Screen 99"), Err(ScreenTrouble::Ended)));
    let said = Arc::new(Mutex::new(Vec::<Said>::new()));
    let s = said.clone();
    let ear = Ear { on_frame: Box::new(|_| panic!("a frame of no screen")), said: Box::new(move |x| s.lock().unwrap().push(x)), lively: Box::new(|| false) };
    let _share = share_listed(&Shareable { choice: ShareChoice::screen("Screen 99", 1, 1, false), at: At::Screen }, ear);
    until_blocking("its end", || *said.lock().unwrap() == [Said::Over(ScreenTrouble::Ended)]);
}

/// Windows.Graphics.Capture's pictures are textures on the graphics card,
/// at times bigger than the screen in them (it just got smaller): the
/// screen's part is read, whatever the card pads its rows to.
#[test]
fn a_picture_on_the_graphics_card() {
    let Ok((device, context)) = device() else {
        assert!(ours_to_read(), "Windows always has its software one");
        eprintln!("no Direct3D here");
        return;
    };
    let (tw, th, w, h) = (70usize, 50usize, 62usize, 46usize);
    let mut px = vec![9u8; tw * th * 4];
    for y in 0..h {
        for x in 0..w {
            let [r, g, b, _] = COLOURS[usize::from(y >= h / 2) * 2 + usize::from(x >= w / 2)].to_le_bytes();
            px[(y * tw + x) * 4..][..4].copy_from_slice(&[b, g, r, 0]);
        }
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: tw as u32,
        Height: th as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        ..Default::default()
    };
    let data = D3D11_SUBRESOURCE_DATA { pSysMem: px.as_ptr().cast(), SysMemPitch: tw as u32 * 4, SysMemSlicePitch: 0 };
    let mut texture = None;
    // SAFETY: the texture is filled from `px`, which outlives the call.
    unsafe { device.CreateTexture2D(&desc, Some(&data), Some(&mut texture)).unwrap() };
    let texture = texture.unwrap();
    let p = read_texture(&device, &context, &texture, (w as u32, h as u32)).unwrap().unwrap();
    assert!(matches!(p, Pixels::Bgra { w: 62, h: 46, .. }));
    assert_corners(&p, "the screen's part of it");
    // More than there is, and nothing at all.
    assert!(matches!(read_texture(&device, &context, &texture, (4000, 4000)).unwrap(), Some(Pixels::Bgra { w: 70, h: 50, .. })));
    assert!(read_texture(&device, &context, &texture, (0, 0)).unwrap().is_none());
}

/// No news (a still screen, or Windows asking for a password) sends the
/// last picture again, and isn't the end.
#[test]
fn a_still_picture_goes_again() {
    struct Still(u32);
    impl Grab for Still {
        fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
            self.0 += 1;
            Ok((self.0 == 1).then(|| Pixels::Bgra { w: 2, h: 2, px: vec![7; 16] }))
        }
    }
    let (n, stop) = (Arc::new(Mutex::new(0)), Arc::new(AtomicBool::new(false)));
    let (n2, s2) = (n.clone(), stop.clone());
    let ear = Ear { on_frame: Box::new(move |_| *n2.lock().unwrap() += 1), said: Box::new(|s| assert_eq!(s, Said::Started)), lively: Box::new(|| false) };
    let t = std::thread::spawn(move || run(Still(0), &ear, &s2));
    until_blocking("the still picture again", || *n.lock().unwrap() >= 3);
    stop.store(true, Ordering::Relaxed);
    assert_eq!(t.join().unwrap(), Ok(()));
}

#[test]
fn windows_own_numbers() {
    assert_eq!(number_of("\\\\.\\DISPLAY2\0\0"), Some(2));
    assert_eq!(number_of("\\\\.\\DISPLAY10"), Some(10));
    assert_eq!(number_of("WinDisc"), None);
}
