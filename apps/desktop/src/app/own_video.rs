//! Our own video on real Signal, as the app runs it: the camera
//! (webcam.rs) in a call and in the check in Settings, and which of
//! several; and the screen (screen_share.rs). video.rs has the demo's,
//! and what the two share.

use super::video::{our_frames, Feed, Local, Source};
use super::*;
use crate::webcam::{Access, Said, Webcams};
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::capture::{CameraInfo, CameraTrouble};
use guild_core::desktop_os::DesktopOs;

/// This computer's cameras, as far as we know them.
#[derive(Default)]
pub struct OwnVideo {
    pub webcams: Webcams,
    /// Counts each opening, so word of an earlier one is told apart.
    opened: u64,
    /// The cameras there were when one was last opened, and which that
    /// was. Nobody looks for them before.
    cameras: Vec<CameraInfo>,
    using: String,
    /// Why the check in Settings shows no picture.
    pub check_trouble: Option<String>,
    pub sharing: crate::screen_share::Sharing,
    /// What's in our picker (X11, Windows, and macOS before 14).
    listed: Vec<crate::screen_share::Shareable>,
    /// A share that's asked for and gives no picture yet: the system's
    /// dialog may be up. The camera goes on meanwhile.
    asking: Option<(Option<crate::screen_share::Share>, u64)>,
}

/// The camera chosen on this computer, kept beside the app's data (as the
/// theme is, appearance.rs). None: the system's first, which on a Mac is
/// macOS's own default.
struct Chosen {
    camera: Option<String>,
    /// None for the screenshots and tests: nothing is saved.
    file: Option<PathBuf>,
}

impl Global for Chosen {}

/// Before the window: the camera chosen last time.
pub fn init(file: Option<PathBuf>, cx: &mut App) {
    let read = |f: &PathBuf| serde_json::from_slice::<serde_json::Value>(&std::fs::read(f).ok()?).ok()?["camera"].as_str().map(String::from);
    cx.set_global(Chosen { camera: file.as_ref().and_then(read), file });
}

fn chosen(cx: &App) -> Option<String> {
    cx.try_global::<Chosen>().and_then(|c| c.camera.clone())
}

fn choose(camera: String, cx: &mut App) {
    let file = cx.try_global::<Chosen>().and_then(|c| c.file.clone());
    if let Some(f) = &file {
        if let Err(e) = std::fs::write(f, serde_json::json!({ "camera": camera }).to_string()) {
            tracing::warn!("couldn't save the camera chosen: {e}");
        }
    }
    cx.set_global(Chosen { camera: Some(camera), file });
}

impl GuildApp {
    /// The camera, for the call (`Mine`) or the check (`Test`), once we
    /// may use it.
    pub(super) fn open_camera(&mut self, feed: Feed, cx: &mut Context<Self>) {
        match self.call.own.webcams.access() {
            Access::Granted => {}
            Access::Ask => return self.ask_for_camera(feed, cx),
            Access::Denied => return self.camera_refused(&feed, cx),
        }
        let engine = self.call.engine.clone().filter(|_| feed == Feed::Mine);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let own = &mut self.call.own;
        own.opened += 1;
        own.check_trouble = None;
        let n = own.opened;
        let frames = our_frames(self.call.video.clone(), engine, feed.clone(), true);
        let camera = own.webcams.open(chosen(cx), frames, move |s| drop(tx.send(s)));
        let source = Source::Camera(camera, n);
        match feed {
            // The others hear of it with its first frame, so one that
            // can't be opened is no blink of video to them.
            Feed::Mine => self.call.local = Some(Local { screen: false, source }),
            _ => self.call.test = Some(source),
        }
        self.call.video.forget(|f| *f == feed);
        cx.spawn(async move |this, cx| {
            while let Some(s) = rx.recv().await {
                if this.update(cx, |app, cx| app.camera_said(&feed, n, s, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// macOS asks the person, the first time.
    fn ask_for_camera(&mut self, feed: Feed, cx: &mut Context<Self>) {
        let waiting = |app: &GuildApp, feed: &Feed| match feed {
            Feed::Mine => app.call.local.as_ref().is_some_and(|l| !l.screen && matches!(l.source, Source::Starting)),
            _ => matches!(app.call.test, Some(Source::Starting)),
        };
        if waiting(self, &feed) {
            return;
        }
        match feed {
            Feed::Mine => self.call.local = Some(Local { screen: false, source: Source::Starting }),
            _ => self.call.test = Some(Source::Starting),
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.call.own.webcams.ask(move |ok| {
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
                    app.camera_refused(&feed, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// We may not use it. What's on (a share) stays on.
    fn camera_refused(&mut self, feed: &Feed, cx: &mut Context<Self>) {
        let words = CameraTrouble::NotAllowed.words(DesktopOs::current());
        if *feed == Feed::Mine {
            self.show_call_note(words, cx);
        } else {
            self.call.own.check_trouble = Some(words);
        }
        cx.notify();
    }

    fn camera_said(&mut self, feed: &Feed, n: u64, said: Said, cx: &mut Context<Self>) {
        let now = match feed {
            Feed::Mine => self.call.local.as_ref().map(|l| &l.source),
            _ => self.call.test.as_ref(),
        };
        if !matches!(now, Some(Source::Camera(_, m)) if *m == n) {
            return;
        }
        match said {
            Said::There { cameras, using } => {
                self.call.own.cameras = cameras;
                self.call.own.using = using;
            }
            Said::Ready if *feed == Feed::Mine => self.engine_do(|e| e.set_video(true, false)),
            Said::Ready => {}
            Said::Over(why) => self.camera_over(feed, why, cx),
        }
        cx.notify();
    }

    /// It ended by itself: off, and why.
    fn camera_over(&mut self, feed: &Feed, why: CameraTrouble, cx: &mut Context<Self>) {
        let words = why.words(DesktopOs::current());
        if *feed == Feed::Mine {
            self.stop_video(cx);
            self.show_call_note(words, cx);
        } else {
            self.camera_test(false, cx);
            self.call.own.check_trouble = Some(words);
        }
    }

    /// Another camera, from now on; whichever is on changes over.
    fn choose_camera(&mut self, camera: String, cx: &mut Context<Self>) {
        self.call.own.using.clone_from(&camera);
        choose(camera, cx);
        if self.call.test.is_some() {
            self.open_camera(Feed::Test, cx);
        }
        if self.call.local.as_ref().is_some_and(|l| !l.screen) {
            self.open_camera(Feed::Mine, cx);
        }
        cx.notify();
    }

    /// The app is quitting, by the window's closing too: the camera and
    /// the share close first.
    pub(super) fn quit_video(&mut self) {
        self.call.test = None;
        self.call.local = None;
        self.stop_asking();
    }

    /// The real camera though it's the demo (the shots', with stand-in
    /// cameras; the demo itself never opens one).
    #[cfg(feature = "screenshot")]
    pub fn debug_real_capture(&mut self, webcams: Option<Webcams>) {
        self.call.capture = Capture::Real;
        if let Some(w) = webcams {
            self.call.own.webcams = w;
        }
    }

    /// A stand-in's screen in this Mac's place.
    #[cfg(all(feature = "screenshot", target_os = "macos"))]
    pub fn debug_sharing(&mut self, sharing: crate::screen_share::Sharing) {
        self.call.own.sharing = sharing;
    }

    /// Settings, scrolled to the check, with it on.
    #[cfg(feature = "screenshot")]
    pub fn debug_own_check(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let form = super::safety::open_user_settings(cx.entity(), window, cx);
        form.read(cx).scroll.scroll_to_item(super::safety::VIDEO_CHECK);
        self.camera_test(on, cx);
    }

    /// The call's camera button, or its screen's.
    #[cfg(feature = "screenshot")]
    pub fn debug_own_toggle(&mut self, screen: bool, cx: &mut Context<Self>) {
        if screen {
            self.toggle_screen(cx)
        } else {
            self.toggle_camera(cx)
        }
    }

    /// Our picker's list, when it's up; and a choice in it.
    #[cfg(feature = "screenshot")]
    pub fn debug_own_picker(&self) -> Option<Vec<guild_core::capture::ShareChoice>> {
        self.call.picker.clone()
    }
    #[cfg(feature = "screenshot")]
    pub fn debug_own_pick(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.choose_screen(ix, cx)
    }

    /// Whether our camera and the check are on, and what the check says.
    #[cfg(feature = "screenshot")]
    pub fn debug_own_video(&self) -> (bool, bool, Option<String>) {
        (self.call.local.is_some(), self.call.test.is_some(), self.call.own.check_trouble.clone())
    }
}

/// The screen.
impl GuildApp {
    /// Share Screen: the system's own dialog where it has one, else our
    /// picker (where there's only one screen to pick, it's shared at once).
    pub(super) fn list_screens(&mut self, cx: &mut Context<Self>) {
        use crate::screen_share::Way;
        // The dialog's up already.
        if self.call.own.asking.is_some() {
            return;
        }
        let n = self.ask_to_share();
        let look = self.rt.spawn(self.call.own.sharing.way());
        cx.spawn(async move |this, cx| {
            let got = look.await;
            // The dialog goes over our window where X11 names it; Wayland
            // has no name to give without exporting the window, and macOS
            // places its own; Windows has none. With no window manager none
            // is ever the active one.
            #[cfg(target_os = "linux")]
            let parent = {
                let window = this.update(cx, |_, cx| cx.active_window().or_else(|| cx.windows().first().copied())).ok().flatten();
                window.and_then(|w| cx.update_window(w, |_, window, _| x11_name(window)).ok()).unwrap_or_default()
            };
            #[cfg(not(target_os = "linux"))]
            let parent = String::new();
            let _ = this.update(cx, |app, cx| {
                // The call ended, or it was turned off, while we looked.
                if !app.call.own.asking.as_ref().is_some_and(|(_, m)| *m == n) {
                    return;
                }
                match got {
                    Ok(Ok(Way::Dialog(d))) => {
                        let ear = app.screen_ear(n, cx);
                        let _in_rt = app.rt.handle().enter();
                        app.call.own.asking = Some((Some(crate::screen_share::through_dialog(d, parent, ear)), n));
                    }
                    Ok(Ok(Way::List(there))) => {
                        app.call.own.asking = None;
                        app.call.own.listed = there;
                        if app.call.own.listed.len() == 1 {
                            return app.share_listed(0, cx);
                        }
                        app.call.picker = Some(app.call.own.listed.iter().map(|s| s.choice.clone()).collect());
                    }
                    Ok(Err(t)) => app.screen_over(t, cx),
                    Err(e) => app.screen_over(guild_core::capture::ScreenTrouble::Failed(e.to_string()), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_to_share(&mut self) -> u64 {
        let own = &mut self.call.own;
        own.opened += 1;
        own.asking = Some((None, own.opened));
        own.opened
    }

    /// The picker's choice.
    pub(super) fn share_listed(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(s) = std::mem::take(&mut self.call.own.listed).into_iter().nth(ix) else { return };
        let n = self.ask_to_share();
        let ear = self.screen_ear(n, cx);
        self.call.own.asking = Some((Some(crate::screen_share::share_listed(&s, ear)), n));
    }

    /// Where share `n`'s frames and news go.
    fn screen_ear(&mut self, n: u64, cx: &mut Context<Self>) -> crate::screen_share::Ear {
        use crate::screen_share::{Ear, Said};
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        cx.spawn(async move |this, cx| {
            while let Some(s) = rx.recv().await {
                let heard = this.update(cx, |app, cx| match s {
                    Said::Started => app.screen_started(n, cx),
                    Said::Over(t) => {
                        let sharing = app.call.local.as_ref().is_some_and(|l| matches!(l.source, Source::Screen(_, m) if m == n));
                        if sharing {
                            app.stop_video(cx);
                        } else if !app.call.own.asking.as_ref().is_some_and(|(_, m)| *m == n) {
                            return;
                        }
                        app.screen_over(t, cx);
                    }
                });
                if heard.is_err() {
                    break;
                }
            }
        })
        .detach();
        let video = self.call.video.clone();
        Ear {
            on_frame: Box::new(our_frames(video.clone(), self.call.engine.clone(), Feed::Mine, false)),
            said: Box::new(move |s| drop(tx.send(s))),
            lively: Box::new(move || video.reactions.showing()),
        }
    }

    /// Its first picture is there: it takes the camera's place.
    fn screen_started(&mut self, n: u64, cx: &mut Context<Self>) {
        if let Some((Some(share), _)) = self.call.own.asking.take_if(|(_, m)| *m == n) {
            self.set_local(true, Source::Screen(share, n), cx);
            if let Some(hidden) = crate::app_lock::sharing_note(cx) {
                self.show_call_note(hidden, cx);
            }
        }
    }

    fn screen_over(&mut self, why: guild_core::capture::ScreenTrouble, cx: &mut Context<Self>) {
        self.call.own.asking = None;
        if let Some(words) = why.words() {
            self.show_call_note(words, cx);
        }
        cx.notify();
    }

    /// Our question goes, and the desktop's dialog with it.
    pub(super) fn stop_asking(&mut self) {
        self.call.own.asking = None;
        self.call.own.listed.clear();
    }
}

/// Our window as an X11 portal names one, or "".
#[cfg(target_os = "linux")]
fn x11_name(window: &Window) -> String {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xcb(w)) => format!("x11:{:x}", w.window),
        Ok(RawWindowHandle::Xlib(w)) => format!("x11:{:x}", w.window),
        _ => String::new(),
    }
}

/// Under the check in Settings, once a camera's been looked for and there
/// are several: which.
pub(super) fn cameras(app: &Entity<GuildApp>, own: &OwnVideo) -> Option<AnyElement> {
    if own.cameras.len() < 2 {
        return None;
    }
    let mut list = div().flex().flex_wrap().gap_1();
    for (i, c) in own.cameras.iter().enumerate() {
        let (app, id, on) = (app.clone(), c.id.clone(), c.id == own.using);
        list = list.child(
            div().debug_selector(|| format!("camera-{i}")).child(
                Button::new(("camera", i))
                    .small()
                    .label(c.name.clone())
                    .map(|b| if on { b.primary() } else { b.ghost() })
                    .on_click(move |_, _, cx| app.update(cx, |a, cx| a.choose_camera(id.clone(), cx))),
            ),
        );
    }
    Some(list.into_any_element())
}

#[cfg(test)]
mod tests;
