//! Sharing the screen against a stand-in desktop (stand_in.rs): the
//! portal's own messages over a real dbus-daemon, and its frames through a
//! real PipeWire, both this test's own. This computer's screen isn't read.

use super::stand_in::{portal, stop_from_the_desktop, Answer, Desktop};
use super::*;
use crate::private_bus::Bus;
use crate::test_wait::{until, WAIT};
use crate::webcam::unpack_tests::{assert_corners, bgra};
use core::prelude::v1::test;
use std::sync::{mpsc, Mutex};

/// A picture of one colour.
fn plain(v: u8) -> Pixels {
    Pixels::Bgra { w: 2, h: 2, px: vec![v; 16] }
}

/// What a share gives and says.
#[derive(Clone, Default)]
struct Heard {
    frames: Arc<Mutex<Vec<Pixels>>>,
    said: Arc<Mutex<Vec<Said>>>,
    lively: Arc<AtomicBool>,
}

impl Heard {
    fn ear(&self) -> Ear {
        let (f, s, l) = (self.frames.clone(), self.said.clone(), self.lively.clone());
        Ear { on_frame: Box::new(move |p| f.lock().unwrap().push(p)), said: Box::new(move |x| s.lock().unwrap().push(x)), lively: Box::new(move || l.load(Ordering::Relaxed)) }
    }
    fn frames(&self) -> usize {
        self.frames.lock().unwrap().len()
    }
    fn last(&self) -> Pixels {
        self.frames.lock().unwrap().last().cloned().expect("a frame")
    }
    fn said(&self) -> Vec<Said> {
        self.said.lock().unwrap().clone()
    }
}

/// A made-up screen: what each look at it gives.
struct Looks(mpsc::Receiver<Result<Option<Pixels>, ScreenTrouble>>);

impl Grab for Looks {
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        self.0.try_recv().unwrap_or(Ok(None))
    }
}

#[test]
fn a_still_screen_is_sent_again_now_and_then() {
    let (tx, rx) = mpsc::channel();
    let (h, stop) = (Heard::default(), Arc::new(AtomicBool::new(false)));
    let (ear, s) = (h.ear(), stop.clone());
    let start = Instant::now();
    let t = std::thread::spawn(move || run(Looks(rx), &ear, &s));
    // Nothing to see yet: nothing sent, and not started.
    std::thread::sleep(Duration::from_millis(200));
    assert!(h.frames() == 0 && h.said().is_empty());
    tx.send(Ok(Some(plain(1)))).unwrap();
    crate::test_wait::until_blocking("the first and twice again", || h.frames() >= 3);
    assert_eq!(h.said(), [Said::Started]);
    // Twice in a second, not fifteen times.
    assert!(h.frames() as f64 <= start.elapsed().as_secs_f64() * 2. + 2., "{} in {:?}", h.frames(), start.elapsed());
    // The same picture is no news; another goes at once, and is what's
    // then sent again.
    tx.send(Ok(Some(plain(1)))).unwrap();
    tx.send(Ok(Some(plain(2)))).unwrap();
    crate::test_wait::until_blocking("the new one", || h.last() == plain(2));
    // A reaction floating over it: every frame.
    h.lively.store(true, Ordering::Relaxed);
    let (n, start) = (h.frames(), Instant::now());
    crate::test_wait::until_blocking("ten more", || h.frames() >= n + 10);
    assert!(start.elapsed() >= Duration::from_millis(500), "no more than {SCREEN_FPS} a second");
    // It ends by itself.
    tx.send(Err(ScreenTrouble::Ended)).unwrap();
    assert_eq!(t.join().unwrap(), Err(ScreenTrouble::Ended));
    // Or is stopped.
    stop.store(true, Ordering::Relaxed);
    assert_eq!(run(Looks(mpsc::channel().1), &h.ear(), &stop), Ok(()));
}

fn names(w: Result<Way, ScreenTrouble>) -> Result<&'static str, ScreenTrouble> {
    w.map(|w| match w {
        Way::Dialog(_) => "portal",
        Way::List(_) => "our list",
    })
}

/// Which way, by what the desktop has.
#[tokio::test(flavor = "multi_thread")]
async fn the_way_there_is() {
    let bus = Bus::start();
    let here = Some(bus.address.as_str());
    let x11 = std::env::var_os("DISPLAY").is_some() && !wayland();
    assert_eq!(names(way_on(here, true, true).await), Err(ScreenTrouble::NoPortal));
    if x11 {
        assert_eq!(names(way_on(here, false, true).await), Ok("our list"));
    }
    let dir = Folder::new();
    let desk = Desktop::start(&dir.0, 320, 200).unwrap();
    let conn = bus.connect().await;
    portal(&conn, desk.world.clone()).await.unwrap();
    assert_eq!(names(way_on(here, true, true).await), Ok("portal"));
    assert_eq!(names(way_on(here, false, true).await), Ok("portal"));
    // Without PipeWire its answer is no use.
    assert_eq!(names(way_on(here, true, false).await), Err(ScreenTrouble::NoPipeWire));
    if x11 {
        assert_eq!(names(way_on(here, false, false).await), Ok("our list"));
    }
    assert!(desk.world.log().is_empty(), "nobody is asked anything yet");
}

struct Folder(std::path::PathBuf);

impl Folder {
    fn new() -> Folder {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("sg-desk-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&d).unwrap();
        Folder(d)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A desktop with its portal, and our side of it.
struct Desk {
    bus: Bus,
    conn: zbus::Connection,
    desktop: Desktop,
    _dir: Folder,
}

impl Desk {
    async fn new() -> Desk {
        let (bus, dir) = (Bus::start(), Folder::new());
        let desktop = Desktop::start(&dir.0, 640, 400).expect("pipewire, and its headers for the stand-in desktop");
        let conn = bus.connect().await;
        portal(&conn, desktop.world.clone()).await.unwrap();
        Desk { bus, conn, desktop, _dir: dir }
    }
    async fn share(&self, h: &Heard) -> Share {
        let p = Dialog::find(Some(&self.bus.address)).await.expect("the portal");
        through_dialog(p, "x11:2a".into(), h.ear())
    }
    fn log(&self) -> Vec<String> {
        self.desktop.world.log()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_through_the_desktop() {
    let mut d = Desk::new().await;
    let world = d.desktop.world.clone();
    world.answers(Answer::Thinking);
    let h = Heard::default();
    let share = d.share(&h).await;
    until("its dialog is up", || world.seen("Start over")).await;
    let log = d.log();
    assert_eq!((log[0].as_str(), log[2].as_str(), log[3].as_str()), ("CreateSession", "SelectSources cursor_mode=2 multiple=false persist_mode=0 types=3", "Start over \"x11:2a\""));
    let session = log[1].strip_prefix("session ").unwrap().to_string();
    // While they think there's no way to its picture, let alone a frame.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(h.frames() == 0 && h.said().is_empty() && d.log().is_empty());

    world.answers(Answer::Yes);
    until("its picture", || h.frames() > 0).await;
    assert_eq!(h.said(), [Said::Started]);
    let p = h.last();
    assert_corners(&p, "through PipeWire");
    assert_eq!((bgra(&p).0, bgra(&p).1), (640, 400));
    assert_eq!(d.log(), ["OpenPipeWireRemote"]);

    // A window: its part of the buffer, and it's smaller.
    d.desktop.say("crop 100 60 300 200");
    until("the window's part", || matches!(h.last(), Pixels::Bgra { w: 300, h: 200, .. })).await;
    assert_corners(&h.last(), "cropped");
    d.desktop.say("crop 0 0 0 0");
    // The screen's size changes.
    d.desktop.say("size 800 600");
    until("the new size", || matches!(h.last(), Pixels::Bgra { w: 800, h: 600, .. })).await;
    assert_corners(&h.last(), "resized");
    // Nothing moves on it: the last picture goes on being sent.
    d.desktop.say("still");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let n = h.frames();
    until("sent again", || h.frames() >= n + 2).await;
    // One change, and still again: that one arrives, with none after it.
    d.desktop.say("crop 0 0 200 100");
    d.desktop.say("frame");
    until("the last change", || matches!(h.last(), Pixels::Bgra { w: 200, h: 100, .. })).await;

    // The desktop's own Stop button.
    stop_from_the_desktop(&d.conn, &session).await.unwrap();
    until("it's over", || h.said().len() == 2).await;
    assert_eq!(h.said()[1], Said::Over(ScreenTrouble::Ended));
    let n = h.frames();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(h.frames(), n, "and nothing more of it is sent");
    drop(share);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopped_here() {
    let d = Desk::new().await;
    let h = Heard::default();
    let share = d.share(&h).await;
    until("its picture", || h.frames() > 0).await;
    d.log();
    drop(share);
    until("its session is closed", || d.desktop.world.seen("Session.Close")).await;
    let n = h.frames();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(h.frames(), n);
    assert_eq!(h.said(), [Said::Started], "our own stop is no news");
    // The next one is asked afresh.
    let h = Heard::default();
    let _again = d.share(&h).await;
    until("its picture", || h.frames() > 0).await;
    assert!(d.log().iter().any(|l| l.starts_with("Start over")));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_and_never_mind() {
    let d = Desk::new().await;
    for (code, said) in [(1, ScreenTrouble::Cancelled), (2, ScreenTrouble::Failed("your desktop refused.".into()))] {
        d.desktop.world.answers(Answer::No(code));
        let h = Heard::default();
        let _share = d.share(&h).await;
        until("an answer", || !h.said().is_empty()).await;
        assert_eq!(h.said(), [Said::Over(said)]);
        assert!(!d.log().iter().any(|l| l == "OpenPipeWireRemote"));
    }
    // The call ends while the dialog is up: the dialog goes.
    d.desktop.world.answers(Answer::Thinking);
    let h = Heard::default();
    let share = d.share(&h).await;
    until("its dialog", || d.desktop.world.seen("Start over")).await;
    drop(share);
    until("it's taken away", || d.desktop.world.seen("Request.Close") && d.desktop.world.seen("Session.Close")).await;
    // A yes said too late shares nothing.
    d.desktop.world.answers(Answer::Yes);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(h.frames() == 0 && h.said().is_empty() && !d.desktop.world.seen("OpenPipeWireRemote"));
}

/// What a crash on the desktop's side looks like here.
#[tokio::test(flavor = "multi_thread")]
async fn the_desktop_goes_away() {
    let over = |h: &Heard| h.said().last() == Some(&Said::Over(ScreenTrouble::Ended));
    // PipeWire ends.
    let mut d = Desk::new().await;
    let h = Heard::default();
    let _share = d.share(&h).await;
    until("its picture", || h.frames() > 0).await;
    d.desktop.end_pipewire();
    until("over", || over(&h)).await;
    // The portal does, and its Stop button with it.
    let d = Desk::new().await;
    let h = Heard::default();
    let _share = d.share(&h).await;
    until("its picture", || h.frames() > 0).await;
    d.conn.release_name("org.freedesktop.portal.Desktop").await.unwrap();
    until("over", || over(&h)).await;
    let _ = WAIT;
}

/// Whatever desktop this runs on: its own portal, asked for real. Only by
/// hand, on one showing the corners (docs/design/desktop-capture.md).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "shares the desktop it runs on"]
async fn a_real_desktop() {
    let Ok(Way::Dialog(p)) = way().await else { panic!("no portal here") };
    let h = Heard::default();
    let share = through_dialog(p, String::new(), h.ear());
    until("its picture", || h.frames() > 0 || h.said().iter().any(|s| *s != Said::Started)).await;
    assert_eq!(h.said(), [Said::Started]);
    let p = h.last();
    println!("{}×{}", bgra(&p).0, bgra(&p).1);
    assert_corners(&p, "a real desktop");
    let n = h.frames();
    until("more", || h.frames() > n + 2).await;
    drop(share);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(h.said(), [Said::Started]);
}

/// Our own picker's way, under the tests' Xvfb: a screen by its name, and
/// one that isn't there.
#[test]
fn an_x_servers_screen() {
    if std::env::var_os("DISPLAY").is_none() || wayland() {
        return;
    }
    let there = x11::list().unwrap();
    let h = Heard::default();
    let share = share_listed(&there[0], h.ear());
    crate::test_wait::until_blocking("its picture", || h.frames() > 0);
    assert_eq!(h.said(), [Said::Started]);
    drop(share);
    let h = Heard::default();
    let _none = share_listed(&Shareable { choice: ShareChoice::screen("DP-9", 1, 1, false), at: At::Screen }, h.ear());
    crate::test_wait::until_blocking("no such screen", || h.said() == [Said::Over(ScreenTrouble::Ended)]);
}
