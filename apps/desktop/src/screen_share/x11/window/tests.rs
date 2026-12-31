//! A window's own picture, on the X server the tests run under (Xvfb's; a
//! desktop's own is never read), of windows made here. They say no process
//! of their own, so they pass for another program's.

use super::super::super::{share_listed, wayland, Ear, Said};
use super::*;
use crate::test_wait::until_blocking as until;
use crate::webcam::unpack_tests::{assert_corners, bgra};
use core::prelude::v1::test;
use std::fs::File;
use std::sync::{Arc, Mutex};
use x11rb::protocol::xproto::{ConfigureWindowAux, CreateGCAux, CreateWindowAux, Gravity, PropMode, StackMode};
use x11rb::wrapper::ConnectionExt as _;

/// One test at a time on the screen: each covers another's windows. A file's
/// lock, held until it's dropped, since nextest gives every test a process
/// of its own, and all of them the one X server.
pub fn alone() -> File {
    // SAFETY: only asks.
    let us = unsafe { libc::getuid() };
    let one = File::create(std::env::temp_dir().join(format!("sigcord-tests-x11-{us}.lock"))).unwrap();
    one.lock().unwrap();
    one
}

/// None on a desktop that's somebody's, or none.
fn screen() -> Option<(File, Program)> {
    if std::env::var_os("DISPLAY").is_none() || wayland() {
        return None;
    }
    let (conn, root) = connect().unwrap();
    let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
    Some((alone(), Program { conn, root, atoms }))
}

const MAGENTA: u32 = 0xff00ff;

/// Another program, with its windows.
struct Program {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl Program {
    /// Each request has been done when this returns.
    fn window(&self, parent: Window, at: (i16, i16, u16, u16), about: &CreateWindowAux) -> Window {
        let w = self.conn.generate_id().unwrap();
        self.conn.create_window(24, w, parent, at.0, at.1, at.2, at.3, 0, WindowClass::INPUT_OUTPUT, 0, about).unwrap().check().unwrap();
        self.conn.map_window(w).unwrap().check().unwrap();
        w
    }
    fn title(&self, w: Window, title: &str) {
        self.conn.change_property8(PropMode::REPLACE, w, self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING, title.as_bytes()).unwrap().check().unwrap();
    }
    fn mark(&self, w: Window, property: u32, kind: AtomEnum, values: &[u32]) {
        self.conn.change_property32(PropMode::REPLACE, w, property, kind, values).unwrap().check().unwrap();
    }
    /// A window with a colour in each corner, which the server itself draws
    /// whenever it has to: each is a window's background.
    fn corners(&self, parent: Window, at: (i16, i16, u16, u16), title: &str) -> (Window, Vec<Window>) {
        let w = self.window(parent, at, &CreateWindowAux::new().background_pixel(0x808080));
        self.title(w, title);
        let part = |(i, colour): (i16, u32)| self.window(w, quarter(i, at.2, at.3), &CreateWindowAux::new().background_pixel(colour));
        let parts = [0xff0000, 0x00ff00, 0x0000ff, 0xffffff].into_iter().enumerate().map(|(i, c)| part((i as i16, c))).collect();
        (w, parts)
    }
    fn size(&self, (w, parts): &(Window, Vec<Window>), wide: u16, high: u16) {
        self.conn.configure_window(*w, &ConfigureWindowAux::new().width(u32::from(wide)).height(u32::from(high))).unwrap().check().unwrap();
        for (i, p) in parts.iter().enumerate() {
            let (x, y, w, h) = quarter(i as i16, wide, high);
            let to = ConfigureWindowAux::new().x(i32::from(x)).y(i32::from(y)).width(u32::from(w)).height(u32::from(h));
            self.conn.configure_window(*p, &to).unwrap().check().unwrap();
        }
    }
    /// Somebody else's window, over everything.
    fn cover(&self) -> Window {
        let g = self.conn.get_geometry(self.root).unwrap().reply().unwrap();
        let over = self.window(self.root, (0, 0, g.width, g.height), &CreateWindowAux::new().override_redirect(1).background_pixel(MAGENTA));
        self.conn.configure_window(over, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)).unwrap().check().unwrap();
        over
    }
    fn fill(&self, w: Window, colour: u32, r: Rectangle) {
        let gc = self.conn.generate_id().unwrap();
        self.conn.create_gc(gc, w, &CreateGCAux::new().foreground(colour)).unwrap();
        self.conn.poly_fill_rectangle(w, gc, &[r]).unwrap().check().unwrap();
        self.conn.free_gc(gc).unwrap();
    }
    fn gone(&self, w: Window) {
        self.conn.destroy_window(w).unwrap().check().unwrap();
    }
}

fn quarter(i: i16, w: u16, h: u16) -> (i16, i16, u16, u16) {
    ((i % 2) * (w / 2) as i16, (i / 2) * (h / 2) as i16, w - w / 2, h - h / 2)
}

fn count(p: &Pixels, colour: u32) -> usize {
    let [b, g, r, _] = colour.to_le_bytes();
    bgra(p).2.chunks_exact(4).filter(|p| p[..3] == [b, g, r]).count()
}

/// Its next picture. Never one with the window that's over it.
fn next(g: &mut Grabber, what: &str) -> Pixels {
    let mut got = None;
    until(what, || {
        got = g.grab().unwrap();
        got.is_some()
    });
    let p = got.unwrap();
    assert_eq!(count(&p, MAGENTA), 0, "{what}: the window over it shows");
    p
}

#[test]
fn a_covered_windows_own_picture() {
    let Some((_one, them)) = screen() else { return };
    let mine = them.corners(them.root, (30, 40, 200, 160), "Report");
    let over = them.cover();
    let mut g = Grabber::open(mine.0, 0).unwrap();
    let p = next(&mut g, "its picture");
    assert!(matches!(p, Pixels::Bgra { w: 200, h: 160, .. }));
    assert_corners(&p, "with shared memory");
    assert!(g.shared.is_some(), "Xvfb shares memory");

    // Bigger, smaller, back and forth: the picture follows, and nothing of
    // what's over it shows on the way.
    for (w, h) in [(400u16, 300u16), (120, 90), (402, 302), (120, 90), (260, 200)] {
        them.size(&mine, w, h);
        until("the new size", || {
            let p = next(&mut g, "a resized window");
            matches!(p, Pixels::Bgra { w: pw, h: ph, .. } if (pw, ph) == (w.into(), h.into())) && std::panic::catch_unwind(|| assert_corners(&p, "")).is_ok()
        });
    }
    // Moved: the same picture.
    them.conn.configure_window(mine.0, &ConfigureWindowAux::new().x(300).y(200)).unwrap().check().unwrap();
    let turn = g.turn;
    assert_corners(&next(&mut g, "moved"), "moved");
    assert_eq!(g.turn, turn);

    // Minimised: no picture (the last goes again, `run`); then it's back.
    them.conn.unmap_window(mine.0).unwrap().check().unwrap();
    for _ in 0..12 {
        assert!(g.grab().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(60));
    }
    them.conn.map_window(mine.0).unwrap().check().unwrap();
    assert_corners(&next(&mut g, "back again"), "back again");

    // Closed.
    them.gone(mine.0);
    assert!(matches!(g.grab(), Err(ScreenTrouble::Ended)));
    them.gone(over);
}

/// A window manager minimises its frame, and the window in it hears
/// nothing of that.
#[test]
fn a_window_in_a_frame() {
    let Some((_one, them)) = screen() else { return };
    let frame = them.window(them.root, (20, 20, 240, 200), &CreateWindowAux::new().background_pixel(0x123456));
    let mine = them.corners(frame, (5, 25, 200, 160), "Report");
    them.mark(mine.0, them.atoms.WM_STATE, AtomEnum::CARDINAL, &[1, 0]);
    // It's found in the frame, and is what's listed.
    let there = seen(&them.conn, them.root);
    let at = |w: Window| At::Window { id: w as usize, owner: 0 };
    assert!(there.iter().any(|(a, s)| *a == at(mine.0) && s.title == "Report") && !there.iter().any(|(a, _)| *a == at(frame)), "{there:?}");
    let over = them.cover();
    let mut g = Grabber::open(mine.0, 0).unwrap();
    assert_corners(&next(&mut g, "in a frame"), "in a frame");
    let turn = g.turn;
    // So fast that no look falls between.
    them.conn.unmap_window(frame).unwrap().check().unwrap();
    them.conn.map_window(frame).unwrap().check().unwrap();
    assert_corners(&next(&mut g, "back again"), "back again");
    assert_ne!(g.turn, turn);
    // Taken out of its frame, as when the window manager is changed.
    them.conn.reparent_window(mine.0, them.root, 60, 60).unwrap().check().unwrap();
    assert_corners(&next(&mut g, "without its frame"), "without its frame");
    assert_eq!(g.up, [mine.0]);
    for w in [mine.0, frame, over] {
        them.gone(w);
    }
}

/// A program that's slow to draw, or hangs: its picture holds what was on
/// the screen there, and none of that is sent.
#[test]
fn what_it_hasnt_drawn_is_black() {
    let Some((_one, them)) = screen() else { return };
    // With no background the server leaves it all to the program. What it
    // had stays where it was as it grows, as most toolkits ask.
    let slow = them.window(them.root, (30, 40, 200, 160), &CreateWindowAux::new().bit_gravity(Gravity::NORTH_WEST));
    let over = them.cover();
    let mut g = Grabber::open(slow, 0).unwrap();
    assert!(g.grab().unwrap().is_none(), "it has a moment to draw");
    let p = next(&mut g, "not drawn");
    assert_eq!(count(&p, 0), 200 * 160);
    // The trap is there: by the count alone it isn't sent.
    let missing = std::mem::take(&mut g.missing);
    let trap = g.look().unwrap().unwrap();
    assert!(count(&trap, MAGENTA) > 1000, "the server's picture starts without the screen's: is this test still of use?");
    g.missing = missing;
    // Some of it drawn, then all.
    them.fill(slow, 0x00ff00, Rectangle { x: 50, y: 0, width: 100, height: 160 });
    assert_eq!(count(&next(&mut g, "half drawn"), 0x00ff00), 100 * 160);
    them.fill(slow, 0x00ff00, Rectangle { x: 0, y: 0, width: 200, height: 160 });
    assert_eq!(count(&next(&mut g, "drawn"), 0x00ff00), 200 * 160);
    assert!(g.missing.is_empty());
    // Bigger: what it had is still its own, the rest isn't.
    them.conn.configure_window(slow, &ConfigureWindowAux::new().width(300).height(200)).unwrap().check().unwrap();
    let p = next(&mut g, "bigger, not drawn");
    assert_eq!((count(&p, 0x00ff00), count(&p, 0)), (200 * 160, 300 * 200 - 200 * 160));
    them.gone(slow);
    them.gone(over);
}

#[test]
fn the_pointer_only_where_the_window_is_seen() {
    let Some((_one, them)) = screen() else { return };
    let mine = them.corners(them.root, (100, 100, 200, 160), "Report");
    let g = Grabber::open(mine.0, 0).unwrap();
    them.conn.warp_pointer(x11rb::NONE, them.root, 0, 0, 0, 0, 150, 150).unwrap().check().unwrap();
    assert_eq!(g.pointer_in(), Some((100, 100)));
    let over = them.cover();
    assert_eq!(g.pointer_in(), None, "it's on the window over it");
    them.gone(over);
    them.conn.warp_pointer(x11rb::NONE, them.root, 0, 0, 0, 0, 20, 20).unwrap().check().unwrap();
    assert_eq!(g.pointer_in(), None);
    them.gone(mine.0);
}

/// Which are listed, by core's rule from what X says of them, and one of
/// them shared as the app does, until it closes.
#[test]
fn from_the_list_to_its_end() {
    let Some((_one, them)) = screen() else { return };
    let plain = CreateWindowAux::new().background_pixel(0);
    let at = (10, 10, 64, 48);
    let back = them.corners(them.root, (30, 40, 200, 160), "Behind");
    them.conn.change_property8(PropMode::REPLACE, back.0, AtomEnum::WM_CLASS, AtomEnum::STRING, b"writer\0Writer\0").unwrap();
    let _untitled = them.window(them.root, at, &plain);
    let ours = them.window(them.root, at, &plain);
    them.title(ours, "sigcord");
    them.mark(ours, them.atoms._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()]);
    let small = them.window(them.root, at, &plain);
    them.title(small, "Minimised");
    them.mark(small, them.atoms._NET_WM_STATE, AtomEnum::ATOM, &[them.atoms._NET_WM_STATE_HIDDEN]);
    let away = them.window(them.root, at, &plain);
    them.title(away, "Elsewhere");
    them.conn.unmap_window(away).unwrap().check().unwrap();
    let dock = them.window(them.root, at, &plain);
    them.title(dock, "Dock");
    // Any kind but a plain window or a dialog.
    them.mark(dock, them.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[them.atoms._NET_WM_STATE]);
    let menu = them.window(them.root, at, &CreateWindowAux::new().override_redirect(1));
    them.title(menu, "Menu");
    // An older program's title, in Latin-1.
    let front = them.window(them.root, at, &plain);
    them.conn.change_property8(PropMode::REPLACE, front, AtomEnum::WM_NAME, AtomEnum::STRING, b"Caf\xe9").unwrap().check().unwrap();

    let windows = || list().unwrap().into_iter().filter(|s| s.choice.is_window()).collect::<Vec<_>>();
    let there = list().unwrap();
    assert!(there[0].choice.is_main(), "{there:?}");
    let got = windows();
    assert_eq!(got.iter().map(|s| (s.choice.name.clone(), s.choice.detail())).collect::<Vec<_>>(), [("Café".into(), "64 × 48".into()), ("Behind".to_string(), "Writer · 200 × 160".to_string())]);
    // A window manager's own list goes first, and has its order.
    them.mark(them.root, them.atoms._NET_CLIENT_LIST_STACKING, AtomEnum::WINDOW, &[front, back.0, ours, 0x7fffff]);
    assert_eq!(windows().iter().map(|s| s.choice.name.clone()).collect::<Vec<_>>(), ["Behind", "Café"]);
    them.conn.delete_property(them.root, them.atoms._NET_CLIENT_LIST_STACKING).unwrap().check().unwrap();

    // The number is another program's window by now.
    assert!(matches!(Grabber::open(back.0, 4321), Err(ScreenTrouble::Ended)));

    let over = them.cover();
    let heard = Arc::new(Mutex::new((Vec::<Pixels>::new(), Vec::<Said>::new())));
    let (f, s) = (heard.clone(), heard.clone());
    let ear = Ear { on_frame: Box::new(move |p| f.lock().unwrap().0.push(p)), said: Box::new(move |x| s.lock().unwrap().1.push(x)), lively: Box::new(|| false) };
    let share = share_listed(&got[1], ear);
    until("its picture, twice", || heard.lock().unwrap().0.len() >= 2);
    assert_eq!(heard.lock().unwrap().1, [Said::Started]);
    // Minimised, the last picture goes on, for whoever joins.
    them.conn.unmap_window(back.0).unwrap().check().unwrap();
    let n = heard.lock().unwrap().0.len();
    until("still sent while it's minimised", || heard.lock().unwrap().0.len() >= n + 3);
    them.gone(back.0);
    until("its end", || heard.lock().unwrap().1.len() == 2);
    assert_eq!(heard.lock().unwrap().1, [Said::Started, Said::Over(ScreenTrouble::Ended)]);
    for p in &heard.lock().unwrap().0 {
        assert_corners(p, "as it's shared");
    }
    drop(share);
    them.gone(over);
}

/// Not a test: a second sigcord, for the next one, until its input ends.
#[test]
#[ignore = "another_sigcord_is_ours_too runs it"]
fn a_second_sigcord() {
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
}

#[test]
fn another_sigcord_is_ours_too() {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    // Each waits for its input's end, so it's there while it's looked at.
    let me = std::env::current_exe().unwrap();
    let mut second = Command::new(me).args(["--ignored", "--exact", "screen_share::x11::window::tests::a_second_sigcord"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut cat = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    // `spawn` can be back just before the new program takes the place of ours
    // in /proc. What cat says back, it says as cat.
    cat.stdin.as_mut().unwrap().write_all(b"?").unwrap();
    cat.stdout.as_mut().unwrap().read_exact(&mut [0]).unwrap();
    let got = [ours(std::process::id()), ours(second.id()), ours(cat.id()), ours(0)];
    for p in [&mut second, &mut cat] {
        drop(p.stdin.take());
        p.wait().unwrap();
    }
    assert_eq!(got, [true, true, false, false]);
}

#[test]
fn what_is_still_missing() {
    let all = Part(0, 0, 100, 80);
    let area = |m: &[Part]| m.iter().map(|p| (p.2 - p.0) * (p.3 - p.1)).sum::<i32>();
    let mut m = vec![all];
    cover(&mut m, Part(200, 0, 300, 80));
    assert_eq!(m, [all], "beside it");
    cover(&mut m, Part(10, 10, 20, 20));
    assert_eq!((m.len(), area(&m)), (4, 8000 - 100));
    cover(&mut m, Part(10, 10, 20, 20));
    assert_eq!(area(&m), 8000 - 100, "twice is once");
    cover(&mut m, Part(-5, -5, 50, 200));
    assert_eq!(area(&m), 50 * 80);
    assert!(m.iter().all(|p| p.0 >= 50), "{m:?}");
    cover(&mut m, all);
    assert!(m.is_empty());
    // Drawn dot by dot it stays small, and never forgets what's missing.
    let mut m = vec![Part(0, 0, 400, 400)];
    for i in 0..10_000 {
        let (x, y) = (i % 100 * 4, i / 100 * 4);
        cover(&mut m, Part(x, y, x + 1, y + 1));
        assert!(m.len() <= 2000);
    }
    assert!(area(&m) >= 160_000 - 10_000);
}
