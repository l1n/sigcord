//! Sharing the screen in a call. The system's own dialog asks which screen
//! or window, where it has one; else our picker does (its list is core's,
//! `share_list`). A Mac's two ways are in mac.rs. On Windows it's our
//! picker, of the screens and windows windows_screens.rs reads. Linux's:
//!
//! - the desktop's portal (portal.rs): the desktop itself asks which
//!   screen or window, and gives that one's frames through PipeWire
//!   (pipewire.rs). The only way under Wayland, and used under X11 where
//!   there is one;
//! - the X server (x11.rs), where an X11 desktop has no portal: our own
//!   picker asks which screen or window.
//!
//! Nothing of the screen is read before the person has chosen. What's here
//! is every way's alike: how many frames a second, a still screen's sent
//! again, and that it all stops when the share is dropped
//! (docs/design/desktop-capture.md).

#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(target_os = "linux")]
mod pipewire;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(all(target_os = "macos", any(test, feature = "presage")))]
#[cfg_attr(test, allow(dead_code))]
mod screen_capture_kit;
#[cfg(target_os = "linux")]
mod spa;
#[cfg(all(target_os = "linux", any(test, feature = "screenshot")))]
pub mod stand_in;
#[cfg(target_arch = "wasm32")]
mod web_screens;
#[cfg(windows)]
mod windows_screens;
#[cfg(target_os = "linux")]
mod x11;

use crate::pixels::Pixels;
use guild_core::capture::{ScreenTrouble, ShareChoice, SCREEN_FPS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
#[cfg(not(any(windows, target_arch = "wasm32")))]
use tokio::sync::oneshot;
#[cfg(target_os = "linux")]
use tokio::sync::watch;

#[cfg(target_os = "macos")]
pub use mac::{share_listed, through_dialog, Dialog, Sharing};
#[cfg(target_os = "linux")]
pub use portal::Portal as Dialog;

/// A still screen's last frame goes again this often: someone who joins,
/// or missed one, sees it too.
const STILL_AGAIN: Duration = Duration::from_millis(500);

/// A screen or window in our own picker's list.
#[derive(Clone)]
#[cfg_attr(not(target_os = "macos"), derive(Debug, PartialEq))]
pub struct Shareable {
    pub choice: ShareChoice,
    #[cfg(target_os = "macos")]
    pub source: Arc<dyn mac::Source>,
    #[cfg(not(target_os = "macos"))]
    at: At,
}

/// How X11 and Windows find it again.
#[cfg(not(target_os = "macos"))]
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    /// By its name.
    Screen,
    /// `id` is the system's number for it, `owner` its program's: numbers
    /// are used again, and another program's window must never come in its
    /// place.
    Window { id: usize, owner: u32 },
}

/// The list, by core's rule.
#[cfg(not(target_os = "macos"))]
fn listed(screens: Vec<ShareChoice>, windows: Vec<(At, guild_core::capture::SeenWindow)>) -> Vec<Shareable> {
    let screens = screens.into_iter().map(|s| (At::Screen, s)).collect();
    guild_core::capture::share_list(screens, windows).into_iter().map(|(at, choice)| Shareable { choice, at }).collect()
}

/// Where a share's frames come from.
pub trait Grab: 'static {
    /// The screen now; None if it's as it was.
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble>;
}

impl Grab for Box<dyn Grab> {
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        (**self).grab()
    }
}

/// How this desktop shares its screen.
pub enum Way {
    /// It asks which itself.
    Dialog(Dialog),
    /// We ask, of these.
    List(Vec<Shareable>),
}

/// What reads the screens and windows we ask about ourselves.
#[cfg(windows)]
use windows_screens as ours;
#[cfg(target_os = "linux")]
use x11 as ours;
#[cfg(target_arch = "wasm32")]
use web_screens as ours;

/// What happens to a share: `Started` once its frames come, then `Over`
/// if it ends before it's dropped.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Started,
    Over(ScreenTrouble),
}

/// What a share does with its frames and its news.
pub struct Ear {
    pub on_frame: Box<dyn Fn(Pixels) + Send>,
    pub said: Box<dyn Fn(Said) + Send>,
    /// Something moves in our picture though the screen stands still (a
    /// reaction floating up it): every frame is wanted.
    pub lively: Box<dyn Fn() -> bool + Send>,
}

/// A share, or the desktop's question about one; dropping it ends it.
pub struct Share {
    stop: Arc<AtomicBool>,
    /// Dropped with this: what the portal's session waits for, or macOS's
    /// picker.
    _held: Box<dyn Send>,
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Windows has no dialog of its own for us to put up, nor has a browser yet.
#[cfg(any(windows, target_arch = "wasm32"))]
pub enum Dialog {}

#[cfg(any(windows, target_arch = "wasm32"))]
pub fn through_dialog(dialog: Dialog, _: String, _: Ear) -> Share {
    match dialog {}
}

/// How this desktop shares its screen ([`way`]).
#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct Sharing;

#[cfg(not(target_os = "macos"))]
impl Sharing {
    pub fn way(&self) -> impl std::future::Future<Output = Result<Way, ScreenTrouble>> + Send + 'static {
        way()
    }
}

/// Whether this is a Wayland session, where X shows no other program.
#[cfg(target_os = "linux")]
pub fn wayland() -> bool {
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    set("WAYLAND_DISPLAY") || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
}

/// How to share here. Asks what the desktop has, and reads nothing of the
/// screen.
#[cfg(target_os = "linux")]
pub async fn way() -> Result<Way, ScreenTrouble> {
    way_on(None, wayland(), pipewire::installed()).await
}

/// Windows: our picker.
#[cfg(any(windows, target_arch = "wasm32"))]
pub async fn way() -> Result<Way, ScreenTrouble> {
    our_list().await
}

#[cfg(not(target_os = "macos"))]
async fn our_list() -> Result<Way, ScreenTrouble> {
    let there = tokio::task::spawn_blocking(ours::list).await.unwrap_or_else(|e| Err(ScreenTrouble::Failed(e.to_string())))?;
    Ok(Way::List(there))
}

/// How many windows our picker would have (the shots wait for one).
#[cfg(all(windows, feature = "screenshot"))]
pub fn debug_windows() -> usize {
    ours::list().map_or(0, |l| l.iter().filter(|s| s.choice.is_window()).count())
}

/// [`way`], on the session bus at `address` (the tests' own).
#[cfg(target_os = "linux")]
async fn way_on(address: Option<&str>, wayland: bool, pipewire: bool) -> Result<Way, ScreenTrouble> {
    let portal = Dialog::find(address).await;
    match portal {
        Some(p) if pipewire => Ok(Way::Dialog(p)),
        _ if !wayland => our_list().await,
        Some(_) => Err(ScreenTrouble::NoPipeWire),
        None => Err(ScreenTrouble::NoPortal),
    }
}

/// Have the desktop ask what to share, over the window `parent` (its
/// portal's name for one, or ""), and share it. On the tokio runtime this
/// is called in.
#[cfg(target_os = "linux")]
pub fn through_dialog(portal: Dialog, parent: String, ear: Ear) -> Share {
    let (gone, mut going) = watch::channel(());
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    tokio::spawn(async move {
        let session = match portal.choose(&parent, &mut going).await {
            Ok(Some(s)) => s,
            // Dropped while it asked.
            Ok(None) => return,
            Err(t) => return (ear.said)(Said::Over(t)),
        };
        let portal::Session { mut handle, remote, node } = session;
        let (over, mut ended) = oneshot::channel();
        let s2 = s.clone();
        let ran = std::thread::Builder::new().name("screen-share".into()).spawn(move || {
            let r = pipewire::Stream::open(remote, node).and_then(|g| run(g, &ear, &s2));
            let _ = over.send((r, ear));
        });
        if let Err(e) = ran {
            tracing::warn!("no thread for the screen share: {e}");
        }
        // The desktop's own Stop button, ours, or the stream's end.
        let by_desktop = tokio::select! {
            _ = handle.closed() => true,
            _ = going.changed() => false,
            r = &mut ended => {
                handle.close().await;
                if let Ok((Err(t), ear)) = r {
                    (ear.said)(Said::Over(t));
                }
                return;
            }
        };
        s.store(true, Ordering::Relaxed);
        // The stream goes before its session, and before anyone hears.
        let ear = ended.await.ok().map(|(_, ear)| ear);
        handle.close().await;
        if let (true, Some(ear)) = (by_desktop, ear) {
            (ear.said)(Said::Over(ScreenTrouble::Ended));
        }
    });
    Share { stop, _held: Box::new(gone) }
}

/// Share one of those [`Way::List`] listed.
#[cfg(not(target_os = "macos"))]
pub fn share_listed(what: &Shareable, ear: Ear) -> Share {
    let (stop, what) = (Arc::new(AtomicBool::new(false)), what.clone());
    start(move || ours::open(&what), ear, stop.clone());
    Share { stop, _held: Box::new(()) }
}

/// Open it and pass its frames on, on a thread of its own, until `stop`.
fn start<G: Grab>(open: impl FnOnce() -> Result<G, ScreenTrouble> + Send + 'static, ear: Ear, stop: Arc<AtomicBool>) {
    let ran = std::thread::Builder::new().name("screen-share".into()).spawn(move || {
        if let Err(t) = open().and_then(|g| run(g, &ear, &stop)) {
            (ear.said)(Said::Over(t));
        }
    });
    if let Err(e) = ran {
        tracing::warn!("no thread for the screen share: {e}");
    }
}

/// Pass its frames on, [`SCREEN_FPS`] a second at most, until it's stopped
/// (Ok) or ends.
fn run(mut from: impl Grab, ear: &Ear, stop: &AtomicBool) -> Result<(), ScreenTrouble> {
    let gap = Duration::from_secs(1) / SCREEN_FPS;
    let (mut last, mut sent) = (None::<Pixels>, None::<Instant>);
    tracing::info!("the screen share is on");
    let done = loop {
        let start = Instant::now();
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        let new = match from.grab() {
            Ok(p) => p.filter(|p| last.as_ref() != Some(p)),
            Err(t) => break Err(t),
        };
        let again = sent.is_none_or(|t| t.elapsed() >= STILL_AGAIN) || (ear.lively)();
        if new.is_some() || (again && last.is_some()) {
            last = new.or(last);
            if let Some(p) = &last {
                if sent.is_none() {
                    (ear.said)(Said::Started);
                }
                sent = Some(start);
                (ear.on_frame)(p.clone());
            }
        }
        std::thread::sleep(gap.saturating_sub(start.elapsed()));
    };
    tracing::info!("the screen share is off");
    done
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
