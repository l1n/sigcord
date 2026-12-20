//! Video in calls. Others' frames come from the engine's sink; ours from
//! the camera or a screen on real Signal, or, in the demo, are made up here
//! (the demo never opens the camera or captures the screen). The newest
//! frame of each feed is kept, and drawn as a GPUI image at most ~30 times
//! a second.

use super::*;
use crate::pixels::{self, Pixels};
use crate::video_reactions::{self as reactions, Overlay};
use guild_core::calls::{CallControl, PixelFormat, VideoFrame, VideoFrom, VideoSink};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// Redraws while video plays: at most ~30 a second.
const FRAME_GAP: Duration = Duration::from_millis(33);
/// The demo's made-up video: 15 frames a second.
const MADE_UP_GAP: Duration = Duration::from_millis(66);
/// A shared screen: 15 frames a second.
#[cfg(all(feature = "presage", target_os = "macos"))]
const SCREEN_GAP: Duration = Duration::from_millis(66);

/// Where our own video comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Capture {
    /// No calls here (signal-cli): no camera or screen either.
    #[default]
    None,
    /// The demo: made-up pictures; the camera and screen are never touched.
    MadeUp,
    /// Real Signal: the camera and the screen.
    #[cfg_attr(not(all(feature = "presage", target_os = "macos")), allow(dead_code))]
    Real,
}

/// What the app's calls run on.
#[derive(Clone, Default)]
pub struct CallSetup {
    pub engine: Option<Arc<dyn CallControl>>,
    pub capture: Capture,
    /// The soundboard plays out loud (off for the screenshots and tests).
    pub sounds: bool,
}

/// Whose video a picture is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Feed {
    /// Someone else's, from the engine.
    Them(VideoFrom),
    /// Ours, in the call.
    Mine,
    /// The camera check in settings (sent nowhere).
    Test,
}

/// A frame as it arrived: RGBA, or BGRA (ours, from macOS).
#[derive(Clone)]
struct Pic {
    w: u32,
    h: u32,
    px: Arc<Vec<u8>>,
    bgra: bool,
    /// Shown flipped, as a mirror (our own camera).
    mirror: bool,
    seq: u64,
}

/// The newest frame of each feed, written from any thread.
#[derive(Default)]
pub(super) struct VideoStore {
    frames: Mutex<HashMap<Feed, Pic>>,
    seq: AtomicU64,
    wake: tokio::sync::Notify,
    /// Reactions drawn into our own video (`Mine`), before it's sent and
    /// shown: a 1:1 call's (see video_reactions.rs).
    pub reactions: Overlay,
}

impl VideoStore {
    pub fn put(&self, feed: Feed, w: u32, h: u32, px: Arc<Vec<u8>>, bgra: bool, mirror: bool) {
        if w == 0 || h == 0 || px.len() < w as usize * h as usize * 4 {
            return;
        }
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        self.frames.lock().unwrap().insert(feed, Pic { w, h, px, bgra, mirror, seq });
        self.wake.notify_one();
    }

    /// Feeds that have ended: their last picture goes.
    pub fn forget(&self, gone: impl Fn(&Feed) -> bool) {
        let mut frames = self.frames.lock().unwrap();
        let before = frames.len();
        frames.retain(|f, _| !gone(f));
        if frames.len() != before {
            self.wake.notify_one();
        }
    }

    /// Frames newer than `seen` (which it updates), and every feed there is.
    fn fresh(&self, seen: &mut HashMap<Feed, u64>) -> (Vec<(Feed, Pic)>, HashSet<Feed>) {
        let frames = self.frames.lock().unwrap();
        let mut out = vec![];
        for (f, p) in frames.iter() {
            if seen.get(f).is_none_or(|s| *s < p.seq) {
                seen.insert(f.clone(), p.seq);
                out.push((f.clone(), p.clone()));
            }
        }
        seen.retain(|f, _| frames.contains_key(f));
        (out, frames.keys().cloned().collect())
    }
}

/// A frame as GPUI draws it: BGRA.
fn to_image(p: &Pic) -> Option<Arc<RenderImage>> {
    let n = p.w as usize * p.h as usize * 4;
    let mut px = p.px[..n].to_vec();
    if !p.bgra {
        pixels::swap_red_blue(&mut px);
    }
    if p.mirror {
        pixels::mirror4(&mut px, p.w as usize);
    }
    let buf = image::RgbaImage::from_raw(p.w, p.h, px)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

/// Our video on now: the camera, or a screen.
pub(super) struct Local {
    pub screen: bool,
    /// Kept for as long as it runs.
    #[allow(dead_code)]
    pub source: Source,
}

/// What makes our frames; dropping it stops them (so it's only held).
#[allow(dead_code)]
pub(super) enum Source {
    /// Waiting for the camera's permission, or a screen's stream.
    Starting,
    /// The demo's, made up here.
    MadeUp(Stop),
    #[cfg(all(feature = "presage", target_os = "macos"))]
    Camera(crate::capture::Camera),
    #[cfg(all(feature = "presage", target_os = "macos"))]
    Screen(Box<dyn ScreenCaptureStream>),
}

/// Stops a made-up feed when dropped.
pub(super) struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// A screen to share, as the picker lists it.
#[derive(Clone, Debug)]
pub(super) struct ScreenChoice {
    pub label: String,
    pub detail: String,
    pub main: bool,
}

/// Where our frames go: the engine (when given) and the feed we show, our
/// reactions drawn in first (so both have them).
#[cfg_attr(not(all(feature = "presage", target_os = "macos")), allow(dead_code))]
fn our_frames(store: Arc<VideoStore>, engine: Option<Arc<dyn CallControl>>, feed: Feed, mirror: bool) -> impl Fn(Pixels) + Send + Sync + 'static {
    let ours = feed == Feed::Mine;
    move |p| match p {
        Pixels::Bgra { w, h, mut px } => {
            if ours {
                store.reactions.paint(reactions::Frame { w: w as usize, h: h as usize, format: PixelFormat::Bgra, full_range: true, px: &mut px });
            }
            if let Some(e) = &engine {
                e.push_frame(w, h, PixelFormat::Bgra, &px);
            }
            store.put(feed.clone(), w, h, Arc::new(px), true, mirror);
        }
        Pixels::Nv12 { w, h, mut px, full } => {
            if ours {
                store.reactions.paint(reactions::Frame { w: w as usize, h: h as usize, format: PixelFormat::Nv12, full_range: full, px: &mut px });
            }
            if let Some(e) = &engine {
                e.push_frame(w, h, PixelFormat::Nv12, &px);
            }
            // What we show of it needn't be big.
            let step = (w as usize).div_ceil(640).max(1);
            let (w2, h2, show) = pixels::nv12_to_bgra(&px, w as usize, h as usize, step, full);
            store.put(feed.clone(), w2 as u32, h2 as u32, Arc::new(show), true, mirror);
        }
    }
}

/// The demo's own video, 15 frames a second until dropped: a person at a
/// desk, or a screen with a window on it. The first frame is there at once.
fn made_up(store: Arc<VideoStore>, engine: Option<Arc<dyn CallControl>>, feed: Feed, screen: bool) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let ours = feed == Feed::Mine;
    let put = move |tick: u32| {
        let (w, h, mut px) = demo_own_frame(screen, tick);
        if ours {
            store.reactions.paint(reactions::Frame { w: w as usize, h: h as usize, format: PixelFormat::Rgba, full_range: true, px: &mut px });
        }
        if let Some(e) = &engine {
            e.push_frame(w, h, PixelFormat::Rgba, &px);
        }
        store.put(feed.clone(), w, h, Arc::new(px), false, false);
    };
    put(0);
    let s = stop.clone();
    std::thread::spawn(move || {
        let mut tick = 1u32;
        loop {
            std::thread::sleep(MADE_UP_GAP);
            if s.load(Ordering::Relaxed) {
                break;
            }
            put(tick);
            tick = tick.wrapping_add(1);
        }
    });
    Stop(stop)
}

/// A made-up frame of ours (RGBA): a person against a wall with a lamp's
/// glow drifting, or a desktop with a document open.
pub(super) fn demo_own_frame(screen: bool, tick: u32) -> (u32, u32, Vec<u8>) {
    let (w, h) = if screen { (640u32, 400u32) } else { (320u32, 240u32) };
    let mut px = vec![0u8; (w * h * 4) as usize];
    let (wi, hi) = (w as i32, h as i32);
    for y in 0..hi {
        for x in 0..wi {
            let c: [i32; 3] = if screen {
                let in_win = (48..592).contains(&x) && (36..372).contains(&y);
                if !in_win {
                    // The wallpaper: dusk.
                    [28 + y * 40 / hi, 40 + x * 30 / wi, 92 + y * 50 / hi]
                } else if y < 62 {
                    // Title bar and its three lights.
                    let dot = |cx: i32, col: [i32; 3]| ((x - cx).pow(2) + (y - 49).pow(2) <= 30).then_some(col);
                    dot(68, [255, 95, 87]).or(dot(86, [254, 188, 46])).or(dot(104, [40, 200, 64])).unwrap_or([236, 236, 240])
                } else {
                    // A document: a heading, lines of text, a chart; the cursor blinks.
                    let heading = (82..96).contains(&y) && (80..330).contains(&x);
                    let line = y > 112 && y < 250 && (y - 112) % 16 < 7 && (80..80 + 230 + (((y - 112) / 16) * 53) % 170).contains(&x);
                    let chart = (80..332).contains(&x) && (270..340).contains(&y) && (x - 80) % 36 < 24 && y > 340 - [30, 52, 41, 66, 58, 70, 47][((x - 80) / 36).min(6) as usize];
                    let cursor = tick % 16 < 8 && (420..422).contains(&x) && (112..126).contains(&y);
                    if heading {
                        [40, 44, 52]
                    } else if cursor {
                        [30, 30, 30]
                    } else if chart {
                        [88, 101, 242]
                    } else if line {
                        [150, 156, 166]
                    } else {
                        [252, 252, 253]
                    }
                }
            } else {
                // A wall, warm, with a lamp's glow drifting slowly.
                let glow_x = 70 + ((tick as i32 * 2) % 180);
                let d = (((x - glow_x).pow(2) + (y - 60).pow(2)) as f32).sqrt();
                let glow = (70.0 - d.min(70.0)) as i32;
                let wall = [96 + glow - y / 6, 84 + glow - y / 6, 110 + glow / 2 - y / 6];
                // Head and shoulders.
                let head = (x - 160).pow(2) * 100 / 34i32.pow(2) + (y - 108).pow(2) * 100 / 42i32.pow(2) <= 100;
                let hair = head && y < 96 + ((x - 160).abs() / 3);
                let shoulders = y > 158 && (x - 160).pow(2) * 100 / 92i32.pow(2) + (y - 250).pow(2) * 100 / 92i32.pow(2) <= 100;
                if hair {
                    [58, 40, 32]
                } else if head {
                    [222, 178, 148 - (x - 160).abs() / 3]
                } else if shoulders {
                    [44, 128, 132]
                } else {
                    wall
                }
            };
            let i = ((y * wi + x) * 4) as usize;
            px[i] = c[0].clamp(0, 255) as u8;
            px[i + 1] = c[1].clamp(0, 255) as u8;
            px[i + 2] = c[2].clamp(0, 255) as u8;
            px[i + 3] = 255;
        }
    }
    (w, h, px)
}

impl GuildApp {
    /// Frames to pictures: others' from the engine's sink, ours from
    /// capture; redrawn at most every 33 ms while they come.
    pub(super) fn watch_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.call.video.clone();
        let s = store.clone();
        let sink: VideoSink = Arc::new(move |from, f: VideoFrame| s.put(Feed::Them(from), f.width, f.height, f.rgba, false, false));
        self.engine_do(|e| e.set_video_sink(Some(sink)));
        cx.spawn_in(window, async move |this, cx| {
            let mut seen = HashMap::new();
            loop {
                store.wake.notified().await;
                let (fresh, present) = store.fresh(&mut seen);
                let made = cx.background_executor().spawn(async move { fresh.into_iter().filter_map(|(f, p)| Some((f, to_image(&p)?))).collect::<Vec<_>>() }).await;
                if this.update_in(cx, |app, window, cx| app.show_frames(made, &present, window, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(FRAME_GAP).await;
            }
        })
        .detach();
    }

    /// Whether a feed belongs to a call we're in (an engine may send a
    /// frame or two after a call ends). Not whether its video is on: a
    /// first frame can beat the event that says so.
    fn wanted(&self, f: &Feed) -> bool {
        match f {
            Feed::Mine => self.call.local.is_some(),
            Feed::Test => self.call.test.is_some(),
            Feed::Them(VideoFrom::Peer(p)) => self.call.state.direct.live.as_ref().is_some_and(|l| &l.peer == p),
            Feed::Them(VideoFrom::Device(_)) => self.call.state.live.is_some(),
        }
    }

    fn show_frames(&mut self, made: Vec<(Feed, Arc<RenderImage>)>, present: &HashSet<Feed>, window: &mut Window, cx: &mut Context<Self>) {
        // The pictures they replace leave the GPU's atlas.
        for (f, img) in made {
            if !self.wanted(&f) {
                let _ = window.drop_image(img);
                continue;
            }
            if let Some(old) = self.call.frames.insert(f, img) {
                let _ = window.drop_image(old);
            }
        }
        let gone: Vec<Feed> = self.call.frames.keys().filter(|f| !present.contains(*f)).cloned().collect();
        for f in gone {
            if let Some(old) = self.call.frames.remove(&f) {
                let _ = window.drop_image(old);
            }
        }
        cx.notify();
    }

    /// The newest picture of a feed.
    pub(super) fn picture(&self, feed: &Feed) -> Option<Arc<RenderImage>> {
        self.call.frames.get(feed).cloned()
    }

    /// Our camera, on or off, in the call we're in.
    pub(super) fn toggle_camera(&mut self, cx: &mut Context<Self>) {
        if self.call.local.as_ref().is_some_and(|l| !l.screen) {
            return self.stop_video(cx);
        }
        if !self.in_any_call() {
            return;
        }
        // A stage's audience sends no video (core says).
        if let Some(no) = self.call.state.video_refusal(false) {
            return self.show_call_note(no, cx);
        }
        match self.call.capture {
            Capture::None => {}
            Capture::MadeUp => {
                let stop = made_up(self.call.video.clone(), self.call.engine.clone(), Feed::Mine, false);
                self.set_local(false, Source::MadeUp(stop), cx);
            }
            Capture::Real => {
                #[cfg(all(feature = "presage", target_os = "macos"))]
                self.open_camera(Feed::Mine, cx);
            }
        }
    }

    /// Share a screen, or stop: one screen goes straight out; more, and a
    /// picker asks which.
    pub(super) fn toggle_screen(&mut self, cx: &mut Context<Self>) {
        if self.call.local.as_ref().is_some_and(|l| l.screen) {
            return self.stop_video(cx);
        }
        if !self.in_any_call() {
            return;
        }
        if let Some(no) = self.call.state.video_refusal(true) {
            return self.show_call_note(no, cx);
        }
        match self.call.capture {
            Capture::None => {}
            // Two made-up screens, to pick from as on a Mac with two.
            Capture::MadeUp => {
                self.call.picker = Some(vec![
                    ScreenChoice { label: "Built-in Retina Display".into(), detail: "3024 × 1964".into(), main: true },
                    ScreenChoice { label: "Studio Display".into(), detail: "5120 × 2880".into(), main: false },
                ]);
                cx.notify();
            }
            Capture::Real => {
                #[cfg(all(feature = "presage", target_os = "macos"))]
                self.list_screens(cx);
            }
        }
    }

    /// The picker's choice.
    pub(super) fn choose_screen(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.call.picker = None;
        if !self.in_any_call() || !self.call.state.can_send_video() {
            cx.notify();
            return;
        }
        match self.call.capture {
            Capture::None => {}
            Capture::MadeUp => {
                let stop = made_up(self.call.video.clone(), self.call.engine.clone(), Feed::Mine, true);
                self.set_local(true, Source::MadeUp(stop), cx);
            }
            Capture::Real => {
                #[cfg(all(feature = "presage", target_os = "macos"))]
                {
                    let screens = std::mem::take(&mut self.call.screens);
                    if let Some(src) = screens.get(ix).cloned() {
                        self.stream_screen(src, cx);
                    }
                }
            }
        }
        let _ = ix;
        cx.notify();
    }

    pub(super) fn close_screen_picker(&mut self, cx: &mut Context<Self>) {
        self.call.picker = None;
        #[cfg(all(feature = "presage", target_os = "macos"))]
        self.call.screens.clear();
        cx.notify();
    }

    /// One video at a time: a screen takes the camera's place and back.
    fn set_local(&mut self, screen: bool, source: Source, cx: &mut Context<Self>) {
        self.call.local = Some(Local { screen, source });
        self.engine_do(|e| e.set_video(true, screen));
        cx.notify();
    }

    /// Our video off (camera or screen).
    pub(super) fn stop_video(&mut self, cx: &mut Context<Self>) {
        if self.call.local.take().is_some() {
            self.engine_do(|e| e.set_video(false, false));
        }
        self.call.picker = None;
        self.call.video.forget(|f| *f == Feed::Mine);
        self.call.video.reactions.clear();
        cx.notify();
    }

    /// A reaction in a 1:1 call: drawn into our own video (RingRTC's
    /// reactions are group calls'), so whoever we call sees it in any app.
    /// Not without our video: the button says to turn it on.
    pub(super) fn react_in_video(&mut self, value: &str, cx: &mut Context<Self>) {
        self.call.tray = None;
        if self.call.local.is_some() && !self.call.video.reactions.add(value) {
            self.notify_error("That reaction couldn't be shown.", cx);
        }
        cx.notify();
    }

    /// The camera check in settings, on or off: its own picture, sent to
    /// nobody.
    pub(super) fn camera_test(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on {
            if self.call.test.take().is_some() {
                self.call.video.forget(|f| *f == Feed::Test);
                cx.notify();
            }
            return;
        }
        if self.call.test.is_some() {
            return;
        }
        match self.call.capture {
            Capture::None => {}
            Capture::MadeUp => {
                self.call.test = Some(Source::MadeUp(made_up(self.call.video.clone(), None, Feed::Test, false)));
                cx.notify();
            }
            Capture::Real => {
                #[cfg(all(feature = "presage", target_os = "macos"))]
                self.open_camera(Feed::Test, cx);
            }
        }
    }

    /// The camera, for the call (`Mine`) or the check (`Test`), asking
    /// macOS first if it hasn't been.
    #[cfg(all(feature = "presage", target_os = "macos"))]
    fn open_camera(&mut self, feed: Feed, cx: &mut Context<Self>) {
        use crate::capture::{self, Access};
        const OFF: &str = "Camera access is off. Turn it on in System Settings → Privacy & Security → Camera.";
        let waiting = |app: &GuildApp, feed: &Feed| match feed {
            Feed::Mine => app.call.local.as_ref().is_some_and(|l| !l.screen && matches!(l.source, Source::Starting)),
            _ => matches!(app.call.test, Some(Source::Starting)),
        };
        match capture::camera_access() {
            Access::Granted => {}
            Access::Denied => {
                self.notify_error(OFF, cx);
                return;
            }
            Access::Ask => {
                if waiting(self, &feed) {
                    return;
                }
                match feed {
                    Feed::Mine => self.call.local = Some(Local { screen: false, source: Source::Starting }),
                    _ => self.call.test = Some(Source::Starting),
                }
                let (tx, rx) = tokio::sync::oneshot::channel();
                capture::ask_camera(move |ok| {
                    let _ = tx.send(ok);
                });
                cx.spawn(async move |this, cx| {
                    let ok = rx.await.unwrap_or(false);
                    let _ = this.update(cx, |app, cx| {
                        // Turned off while macOS asked: leave it off.
                        if !waiting(app, &feed) {
                            return;
                        }
                        match feed {
                            Feed::Mine => app.call.local = None,
                            _ => app.call.test = None,
                        }
                        if ok {
                            app.open_camera(feed, cx);
                        } else {
                            app.notify_error(OFF, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
                return;
            }
        }
        let engine = if feed == Feed::Mine { self.call.engine.clone() } else { None };
        match capture::Camera::open(our_frames(self.call.video.clone(), engine, feed.clone(), true)) {
            Ok(cam) => match feed {
                Feed::Mine => self.set_local(false, Source::Camera(cam), cx),
                _ => {
                    self.call.test = Some(Source::Camera(cam));
                    cx.notify();
                }
            },
            Err(e) => self.notify_error(format!("Couldn't open the camera: {e}"), cx),
        }
    }

    /// The screens there are (macOS asks for Screen Recording the first
    /// time): one is shared at once, more go to the picker.
    #[cfg(all(feature = "presage", target_os = "macos"))]
    fn list_screens(&mut self, cx: &mut Context<Self>) {
        let rx = cx.screen_capture_sources();
        cx.spawn(async move |this, cx| {
            let r = rx.await;
            let _ = this.update(cx, |app, cx| match r {
                Ok(Ok(sources)) if !sources.is_empty() => {
                    if sources.len() == 1 {
                        return app.stream_screen(sources[0].clone(), cx);
                    }
                    let choices = sources
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            let m = s.metadata().ok();
                            ScreenChoice {
                                label: m.as_ref().and_then(|m| m.label.clone()).map(|l| l.to_string()).unwrap_or_else(|| format!("Screen {}", i + 1)),
                                detail: m.as_ref().map(|m| format!("{} × {}", m.resolution.width.0, m.resolution.height.0)).unwrap_or_default(),
                                main: m.and_then(|m| m.is_main).unwrap_or(false),
                            }
                        })
                        .collect();
                    app.call.screens = sources;
                    app.call.picker = Some(choices);
                    cx.notify();
                }
                Ok(Ok(_)) => app.notify_error("There's no screen to share.", cx),
                Ok(Err(e)) => app.notify_error(format!("Couldn't share your screen: {e}"), cx),
                Err(_) => {}
            });
        })
        .detach();
    }

    /// Share `source`: its frames, 15 a second at most and no bigger than
    /// 1920×1080, go to the call and our preview.
    #[cfg(all(feature = "presage", target_os = "macos"))]
    fn stream_screen(&mut self, source: std::rc::Rc<dyn ScreenCaptureSource>, cx: &mut Context<Self>) {
        let out = our_frames(self.call.video.clone(), self.call.engine.clone(), Feed::Mine, false);
        let last = Mutex::new(None::<Instant>);
        let rx = source.stream(
            cx.foreground_executor(),
            Box::new(move |frame: ScreenCaptureFrame| {
                {
                    let mut l = last.lock().unwrap();
                    if l.is_some_and(|t| t.elapsed() < SCREEN_GAP) {
                        return;
                    }
                    *l = Some(Instant::now());
                }
                if let Some(p) = crate::capture::copy_buffer(&frame.0) {
                    out(p)
                }
            }),
        );
        self.set_local(true, Source::Starting, cx);
        cx.spawn(async move |this, cx| {
            let r = rx.await;
            let _ = this.update(cx, |app, cx| {
                let waiting = app.call.local.as_ref().is_some_and(|l| l.screen && matches!(l.source, Source::Starting));
                match r {
                    // Stopped while it started: dropping it ends it.
                    Ok(Ok(stream)) => {
                        if let Some(l) = app.call.local.as_mut().filter(|_| waiting) {
                            l.source = Source::Screen(stream);
                        }
                    }
                    Ok(Err(e)) => {
                        if waiting {
                            app.stop_video(cx);
                        }
                        app.notify_error(format!("Couldn't share your screen: {e}"), cx);
                    }
                    Err(_) => {
                        if waiting {
                            app.stop_video(cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    /// Our camera on (the shots do; the demo makes the picture up).
    #[allow(dead_code)]
    pub fn debug_camera(&mut self, cx: &mut Context<Self>) {
        if self.call.capture == Capture::MadeUp {
            self.toggle_camera(cx);
        }
    }
    /// Share Screen, picker and all (the demo's made-up screens).
    #[allow(dead_code)]
    pub fn debug_share_screen(&mut self, pick: Option<usize>, cx: &mut Context<Self>) {
        if self.call.capture != Capture::MadeUp {
            return;
        }
        match pick {
            None => self.toggle_screen(cx),
            Some(i) => self.choose_screen(i, cx),
        }
    }
    #[allow(dead_code)]
    pub fn debug_stop_video(&mut self, cx: &mut Context<Self>) {
        self.stop_video(cx);
    }
    /// Settings, with the camera check on (the demo's picture is made up).
    #[allow(dead_code)]
    pub fn debug_camera_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.call.capture != Capture::MadeUp {
            return;
        }
        super::safety::open_user_settings(cx.entity(), window, cx);
        self.camera_test(true, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn newest_frame_per_feed() {
        let store = VideoStore::default();
        let px = |v: u8| Arc::new(vec![v; 2 * 2 * 4]);
        let mut seen = HashMap::new();
        store.put(Feed::Mine, 2, 2, px(1), false, false);
        store.put(Feed::Mine, 2, 2, px(2), false, false);
        store.put(Feed::Them(VideoFrom::Device(7)), 2, 2, px(3), false, false);
        // Too few pixels for its size: dropped.
        store.put(Feed::Test, 4, 4, px(4), false, false);
        let (fresh, present) = store.fresh(&mut seen);
        assert_eq!(fresh.len(), 2);
        assert_eq!(present.len(), 2);
        let mine = fresh.iter().find(|(f, _)| *f == Feed::Mine).unwrap();
        assert_eq!(mine.1.px[0], 2);
        // Nothing new: nothing to redraw.
        assert!(store.fresh(&mut seen).0.is_empty());
        store.forget(|f| *f == Feed::Mine);
        let (fresh, present) = store.fresh(&mut seen);
        assert!(fresh.is_empty());
        assert_eq!(present.into_iter().collect::<Vec<_>>(), vec![Feed::Them(VideoFrom::Device(7))]);
    }

    #[test]
    fn pictures_are_bgra() {
        let p = Pic { w: 1, h: 1, px: Arc::new(vec![10, 20, 30, 255]), bgra: false, mirror: false, seq: 1 };
        let img = to_image(&p).unwrap();
        assert_eq!(img.as_bytes(0).unwrap(), &[30, 20, 10, 255]);
        let p = Pic { bgra: true, ..p };
        assert_eq!(to_image(&p).unwrap().as_bytes(0).unwrap(), &[10, 20, 30, 255]);
    }

    #[test]
    fn made_up_frames() {
        for screen in [false, true] {
            let (w, h, px) = demo_own_frame(screen, 3);
            assert_eq!(px.len(), (w * h * 4) as usize);
            assert!(px.chunks_exact(4).all(|p| p[3] == 255));
        }
    }
}
