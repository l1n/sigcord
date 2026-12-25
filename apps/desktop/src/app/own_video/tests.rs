//! Our camera and screen as the app runs them: in a call and in
//! Settings, with cameras made up here, in a headless window.

use super::*;
use crate::webcam::made_up::{Does, MadeUp};
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::calls::{CallControl, CallEvent, DemoCalls, PixelFormat, VideoSink};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

/// The demo's calls, noting what's done with our video.
struct Engine {
    demo: DemoCalls,
    log: Mutex<Vec<String>>,
}

impl CallControl for Engine {
    fn events(&self) -> tokio::sync::mpsc::UnboundedReceiver<CallEvent> {
        self.demo.events()
    }
    fn place<'a, 'b, 'c>(&'a self, peer: &'b Aci) -> Pin<Box<dyn Future<Output = Result<u64, String>> + Send + 'c>>
    where
        'a: 'c,
        'b: 'c,
        Self: 'c,
    {
        self.demo.place(peer)
    }
    fn begin(&self, muted: bool) {
        self.demo.begin(muted)
    }
    fn accept(&self, call: u64) {
        self.demo.accept(call)
    }
    fn hangup(&self) {
        self.demo.hangup()
    }
    fn set_muted(&self, muted: bool) {
        self.demo.set_muted(muted)
    }
    fn set_video_sink(&self, sink: Option<VideoSink>) {
        self.demo.set_video_sink(sink)
    }
    fn set_video(&self, on: bool, screen: bool) {
        self.log.lock().unwrap().push(format!("video {on} screen {screen}"));
    }
    fn push_frame(&self, w: u32, h: u32, format: PixelFormat, _: &[u8]) {
        let line = format!("{w}x{h} {format:?}");
        let mut log = self.log.lock().unwrap();
        if log.last() != Some(&line) {
            log.push(line);
        }
    }
}

impl Engine {
    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    engine: Arc<Engine>,
    app: Entity<GuildApp>,
    cams: MadeUp,
}

/// The demo as a real account's app: its camera real, but for `cams`.
fn open<'a>(cx: &'a mut TestAppContext, cams: &MadeUp) -> (World, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    cx.update(|cx| init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let engine = {
        let _in_rt = runtime.enter();
        Arc::new(Engine { demo: DemoCalls::new(demo.you.clone()), log: Mutex::default() })
    };
    let (client, rt, e) = (demo.you.clone(), crate::bridge::Rt::new(runtime.handle().clone()), engine.clone());
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(1000.)), |window, cx| {
        let setup = CallSetup { engine: Some(e), capture: Capture::Real, ..Default::default() };
        let view = cx.new(|cx| GuildApp::new(client, rt, setup, window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.update(|window, _| window.activate_window());
    let app = app.unwrap();
    let webcams = Webcams::on(Arc::new(cams.clone()));
    cx.update(|_, cx| app.update(cx, |a, _| a.call.own.webcams = webcams));
    (World { runtime, demo, engine, app, cams: cams.clone() }, cx)
}

fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        if f(cx) {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

impl World {
    fn with<T>(&self, cx: &mut VisualTestContext, f: impl FnOnce(&mut GuildApp, &mut Window, &mut Context<GuildApp>) -> T) -> T {
        let app = self.app.clone();
        cx.update(|window, cx| app.update(cx, |a, cx| f(a, window, cx)))
    }
    fn shown(&self, cx: &mut VisualTestContext, feed: Feed) -> bool {
        self.with(cx, |a, _, _| a.picture(&feed).is_some())
    }
    /// Settings, scrolled to the camera check.
    fn settings(&self, cx: &mut VisualTestContext) {
        let app = self.app.clone();
        let form = cx.update(|window, cx| super::super::safety::open_user_settings(app, window, cx));
        until(cx, "settings", |cx| cx.debug_bounds("camera-check").is_some());
        let y = cx.debug_bounds("camera-check").unwrap().center().y;
        cx.update(|_, cx| form.read(cx).scroll.set_offset(point(px(0.), px(500.) - y)));
    }
    fn check(&self, cx: &mut VisualTestContext, on: bool) {
        self.with(cx, |a, _, cx| a.camera_test(on, cx));
    }
    /// A 1:1 call with Ada, answered.
    fn call(&self, cx: &mut VisualTestContext) {
        let ada = self.demo.bots[0].me();
        self.engine.demo.ring(&ada);
        until(cx, "it rings", |cx| self.with(cx, |a, _, _| a.call.state.direct.live.is_some()));
        self.with(cx, |a, _, cx| a.group_input(guild_core::calls::CallInput::Accept, cx));
        until(cx, "connected", |cx| self.with(cx, |a, _, _| a.call.state.direct.live.as_ref().is_some_and(|l| l.connected_at.is_some())));
        let _ = &self.runtime;
    }
}

#[gpui_kit::test]
fn the_check_in_settings(cx: &mut TestAppContext) {
    let cams = MadeUp::new(&["Front", "Side"]);
    let (w, cx) = open(cx, &cams);
    w.settings(cx);
    assert!(cams.log().is_empty() && cx.debug_bounds("camera-1").is_none(), "looking at Settings looks for no camera");
    w.check(cx, true);
    until(cx, "a picture", |cx| w.shown(cx, Feed::Test));
    assert!(w.engine.log().is_empty(), "sent to nobody");
    until(cx, "which camera, in view", |cx| cx.debug_bounds("camera-1").is_some_and(|b| b.center().y < px(700.)));
    // Several: the other, by a click.
    let b = cx.debug_bounds("camera-1").expect("which camera");
    cx.simulate_click(b.center(), Modifiers::default());
    until(cx, "the other one", |cx| w.shown(cx, Feed::Test) && cams.on() == 1 && w.with(cx, |a, _, _| a.call.own.using == "side"));
    assert!(cams.log().contains(&"open side".to_string()));
    // Off, and on again: still the one chosen.
    w.check(cx, false);
    until(cx, "closed", |_| cams.on() == 0);
    assert!(!w.shown(cx, Feed::Test));
    cams.log();
    w.check(cx, true);
    until(cx, "a picture", |cx| w.shown(cx, Feed::Test));
    assert_eq!(cams.log(), ["list", "open side"]);
    // Unplugged: off, and it says so where the picture was.
    cams.does(Does::Fails(CameraTrouble::Unplugged));
    until(cx, "it says so", |cx| w.with(cx, |a, _, _| a.call.own.check_trouble.is_some() && a.call.test.is_none()));
    until(cx, "in the box", |cx| cx.debug_bounds("camera-trouble").is_some());
    assert_eq!(cams.on(), 0);
    // Closing Settings closes the camera.
    cams.does(Does::Frame);
    w.check(cx, true);
    until(cx, "a picture", |cx| w.shown(cx, Feed::Test));
    cx.update(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_all_dialogs(cx)
    });
    until(cx, "closed with Settings", |_| cams.on() == 0);
}

#[gpui_kit::test]
fn the_camera_in_a_call(cx: &mut TestAppContext) {
    let cams = MadeUp::new(&["Front"]);
    let (w, cx) = open(cx, &cams);
    // Not outside one.
    w.with(cx, |a, _, cx| a.toggle_camera(cx));
    assert!(cams.log().is_empty() && !w.with(cx, |a, _, _| a.call.local.is_some()));
    w.call(cx);
    w.with(cx, |a, _, cx| a.toggle_camera(cx));
    until(cx, "our picture", |cx| w.shown(cx, Feed::Mine));
    let sent = w.engine.log();
    assert!(sent.contains(&"video true screen false".into()) && sent.contains(&"2x2 Bgra".into()), "{sent:?}");
    // Off and on again, mid-call.
    w.with(cx, |a, _, cx| a.toggle_camera(cx));
    until(cx, "closed", |_| cams.on() == 0);
    assert_eq!(w.engine.log().last().unwrap(), "video false screen false");
    w.with(cx, |a, _, cx| a.toggle_camera(cx));
    until(cx, "our picture", |cx| w.shown(cx, Feed::Mine));
    // The check in Settings meanwhile: the one camera, seen twice.
    w.check(cx, true);
    until(cx, "the check's", |cx| w.shown(cx, Feed::Test));
    assert_eq!(cams.on(), 1);
    w.check(cx, false);
    assert_eq!(cams.on(), 1, "the call still has it");
    // Unplugged: our video is off, and a note says why.
    cams.does(Does::Fails(CameraTrouble::Unplugged));
    until(cx, "off", |cx| w.with(cx, |a, _, _| a.call.local.is_none()));
    assert_eq!(w.with(cx, |a, _, _| a.call.note.as_ref().map(|n| n.0.clone())), Some(CameraTrouble::Unplugged.words(DesktopOs::current())));
    assert_eq!(w.engine.log().last().unwrap(), "video false screen false");
    // One in use is never said to be on.
    cams.does(Does::Frame);
    cams.refuses(CameraTrouble::Busy, u32::MAX);
    w.with(cx, |a, _, cx| a.toggle_camera(cx));
    until(cx, "in use", |cx| w.with(cx, |a, _, _| a.call.local.is_none()));
    assert!(!w.engine.log().contains(&"video true screen false".into()));
    // The call's end closes it.
    cams.refuses(CameraTrouble::Busy, 0);
    w.with(cx, |a, _, cx| a.toggle_camera(cx));
    until(cx, "our picture", |cx| w.shown(cx, Feed::Mine));
    w.engine.demo.hangup();
    until(cx, "closed with the call", |_| cams.on() == 0);
}

/// Closing the window quits on Linux and Windows, and the camera closes,
/// though the window's view is gone by then.
#[gpui_kit::test]
fn quitting_by_the_window_closes_the_camera(cx: &mut TestAppContext) {
    let cams = MadeUp::new(&["Front"]);
    let (w, cx) = open(cx, &cams);
    w.call(cx);
    w.with(cx, |a, _, cx| {
        a.toggle_camera(cx);
        a.camera_test(true, cx);
    });
    until(cx, "both on", |cx| w.shown(cx, Feed::Mine) && w.shown(cx, Feed::Test));
    drop((w.app, w.engine));
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    cx.app.borrow_mut().shutdown();
    crate::test_wait::until_blocking("it closes", || cams.on() == 0);
    assert_eq!(cams.log().last().unwrap(), "closed");
    let _ = &w.cams;
}

/// The camera chosen is kept for next time.
#[gpui_kit::test]
fn the_choice_is_kept(cx: &mut TestAppContext) {
    let file = std::env::temp_dir().join(format!("sg-camera-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    cx.update(|cx| {
        init(Some(file.clone()), cx);
        assert_eq!(chosen(cx), None);
        choose("usb-1 Side".into(), cx);
        init(Some(file.clone()), cx);
        assert_eq!(chosen(cx).as_deref(), Some("usb-1 Side"));
    });
    std::fs::write(&file, "not json").unwrap();
    cx.update(|cx| {
        init(Some(file.clone()), cx);
        assert_eq!(chosen(cx), None);
    });
    let _ = std::fs::remove_file(&file);
}

/// macOS asks about the camera the first time; no means no camera, said
/// where the picture would have been or in the call.
#[gpui_kit::test]
fn the_systems_question_about_the_camera(cx: &mut TestAppContext) {
    let cams = MadeUp::new(&["Front"]);
    let (w, cx) = open(cx, &cams);
    let refused = CameraTrouble::NotAllowed.words(DesktopOs::current());
    cams.access(Access::Ask);
    w.check(cx, true);
    assert!(cams.log().is_empty() && w.with(cx, |a, _, _| a.call.test.is_some()), "nothing is asked of a camera meanwhile");
    // Turned off while it asks: a late yes opens nothing.
    w.check(cx, false);
    assert!(cams.answers(true));
    cx.run_until_parked();
    assert!(cams.log().is_empty() && !w.with(cx, |a, _, _| a.call.test.is_some()));
    // Yes.
    cams.access(Access::Ask);
    w.check(cx, true);
    assert!(cams.answers(true));
    until(cx, "a picture", |cx| w.shown(cx, Feed::Test));
    w.check(cx, false);
    // No, in the check and in a call.
    cams.access(Access::Ask);
    w.check(cx, true);
    assert!(cams.answers(false));
    until(cx, "it says why", |cx| w.with(cx, |a, _, _| a.call.test.is_none() && a.call.own.check_trouble.as_ref() == Some(&refused)));
    w.call(cx);
    w.with(cx, |a, _, cx| a.toggle_camera(cx));
    assert!(w.with(cx, |a, _, _| a.call.local.is_none() && a.call.note.as_ref().is_some_and(|n| n.0 == refused)));
}

#[cfg(target_os = "macos")]
mod screen {
    use super::*;
    use crate::screen_share::mac::stand_in::{Answer, Mac};
    use crate::screen_share::Sharing;
    use guild_core::capture::ScreenTrouble;

    fn on(w: &World, cx: &mut VisualTestContext, mac: &Mac) {
        let sharing = Sharing::on(Arc::new(mac.clone()));
        w.with(cx, |a, _, _| a.call.own.sharing = sharing);
    }
    fn press(w: &World, cx: &mut VisualTestContext) {
        w.with(cx, |a, _, cx| a.toggle_screen(cx));
    }
    fn sharing(w: &World, cx: &mut VisualTestContext) -> bool {
        w.with(cx, |a, _, _| a.call.local.as_ref().is_some_and(|l| l.screen))
    }
    fn note(w: &World, cx: &mut VisualTestContext) -> Option<String> {
        w.with(cx, |a, _, _| a.call.note.take().map(|n| n.0))
    }

    #[gpui_kit::test]
    fn picked_in_macos_own_picker(cx: &mut TestAppContext) {
        let (cams, mac) = (MadeUp::new(&["Front"]), Mac::new());
        let (w, cx) = open(cx, &cams);
        on(&w, cx, &mac);
        w.call(cx);
        w.with(cx, |a, _, cx| a.toggle_camera(cx));
        until(cx, "our picture", |cx| w.shown(cx, Feed::Mine));
        press(&w, cx);
        until(cx, "macOS asks", |_| mac.asking());
        // Pressed again: one picker.
        press(&w, cx);
        assert!(cams.on() == 1 && !sharing(&w, cx), "the camera goes on meanwhile");
        // Cancel says nothing, and the camera's still on.
        mac.answers(Answer::Cancels);
        until(cx, "the picker's gone", |_| mac.log().contains(&"picker away".into()));
        assert!(cams.on() == 1 && note(&w, cx).is_none());
        // A window is picked: it takes the camera's place.
        press(&w, cx);
        until(cx, "macOS asks", |_| mac.asking());
        w.engine.log();
        mac.answers(Answer::Picks(64, 48));
        until(cx, "it's shared", |cx| sharing(&w, cx) && cams.on() == 0);
        until(cx, "and sent", |_| w.engine.log().contains(&"64x48 Bgra".into()));
        // macOS's Stop button, or the window's closing.
        mac.ends(ScreenTrouble::Ended);
        until(cx, "it's off", |cx| !sharing(&w, cx));
        assert_eq!(note(&w, cx), ScreenTrouble::Ended.words());
        assert_eq!(w.engine.log().last().unwrap(), "video false screen false");
        // The call ends while it asks: the picker goes with it.
        mac.log();
        press(&w, cx);
        until(cx, "macOS asks", |_| mac.asking());
        w.engine.demo.hangup();
        until(cx, "the picker's gone", |_| !mac.asking());
    }

    #[gpui_kit::test]
    fn picked_in_ours_before_macos_14(cx: &mut TestAppContext) {
        let (cams, mac) = (MadeUp::new(&["Front"]), Mac::old(&[("Built-in", 64, 48), ("Side", 32, 24)]));
        let (w, cx) = open(cx, &cams);
        on(&w, cx, &mac);
        w.call(cx);
        press(&w, cx);
        until(cx, "our picker", |cx| w.with(cx, |a, _, _| a.call.picker.as_ref().is_some_and(|p| p.len() == 2)));
        w.with(cx, |a, _, cx| a.choose_screen(1, cx));
        until(cx, "it's shared", |cx| sharing(&w, cx));
        assert!(mac.log().contains(&"opens Side".into()));
        // Our button.
        press(&w, cx);
        until(cx, "closed", |_| mac.log().contains(&"closed".into()));
        assert!(note(&w, cx).is_none());
        // One screen: at once.
        let one = Mac::old(&[("Built-in", 64, 48)]);
        on(&w, cx, &one);
        press(&w, cx);
        until(cx, "it's shared", |cx| sharing(&w, cx));
        assert!(w.with(cx, |a, _, _| a.call.picker.is_none()));
    }

    #[gpui_kit::test]
    fn quitting_closes_the_share(cx: &mut TestAppContext) {
        let (cams, mac) = (MadeUp::new(&["Front"]), Mac::new());
        let (w, cx) = open(cx, &cams);
        on(&w, cx, &mac);
        w.call(cx);
        press(&w, cx);
        until(cx, "macOS asks", |_| mac.asking());
        mac.answers(Answer::Picks(64, 48));
        until(cx, "it's shared", |cx| sharing(&w, cx));
        mac.log();
        drop((w.app, w.engine));
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        cx.app.borrow_mut().shutdown();
        let mut log = vec![];
        crate::test_wait::until_blocking("it closes", || {
            log.extend(mac.log());
            log.contains(&"closed".to_string())
        });
        assert!(log.contains(&"picker away".to_string()), "{log:?}");
    }
}
