//! Our camera, for calls on real Signal and the camera check in Settings.
//! The demo makes its frames up and opens none.
//!
//! A platform lists its cameras and gives one's frames ([`System`]:
//! AVFoundation's in webcam/avfoundation.rs, V4L2's in webcam/v4l2.rs,
//! Media Foundation's in webcam/media_foundation.rs). Everything else is here, once: which
//! camera and which picture (core's `capture`), a thread that runs it,
//! what happens when it's busy, unplugged or gives nothing, and that it
//! closes when nobody looks any more. Nothing is asked of a camera, not
//! even its name, before someone turns theirs on (docs/design/
//! desktop-capture.md).

#[cfg(all(target_os = "macos", any(test, feature = "presage")))]
#[cfg_attr(test, allow(dead_code))]
mod avfoundation;
#[cfg(any(test, all(target_os = "macos", feature = "screenshot")))]
#[cfg_attr(not(test), allow(dead_code))]
pub mod made_up;
#[cfg(windows)]
mod media_foundation;
#[cfg(all(target_os = "linux", any(test, feature = "screenshot")))]
pub mod stand_in;
#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
mod unpack;
#[cfg(all(test, not(target_os = "macos")))]
pub use unpack::tests as unpack_tests;
#[cfg(target_os = "linux")]
mod v4l2;

use crate::pixels::Pixels;
use guild_core::capture::{pick_camera, CameraInfo, CameraTrouble};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

/// How often a camera with nothing to give is asked, and so how soon it
/// closes: one that gives frames is asked at each.
const TICK: Duration = Duration::from_millis(50);
/// Faster cameras' frames are passed over, for about 30 a second.
const FRAME_GAP: Duration = Duration::from_millis(25);
/// On, and nothing to see for this long.
const NO_PICTURE: Duration = Duration::from_secs(6);
/// In use: tried again for this long. Ours may be closing (off and on
/// again), or another app's.
const BUSY_FOR: Duration = Duration::from_millis(1500);

/// Whether we may use the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(all(target_os = "macos", feature = "presage")), allow(dead_code))]
pub enum Access {
    Granted,
    /// Not asked yet: the system asks the person (macOS).
    Ask,
    Denied,
}

/// A platform's cameras.
pub trait System: Send + Sync {
    /// Where the system asks no such question, whoever isn't let in hears
    /// it from `open`.
    fn access(&self) -> Access {
        Access::Granted
    }
    /// Have the system ask. `done` hears on any thread.
    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
        done(true)
    }
    /// Those there are, the system's order.
    fn list(&self) -> Result<Vec<CameraInfo>, CameraTrouble>;
    /// Start `id`. Its frames are asked for on the thread it's opened on.
    fn open(&self, id: &str) -> Result<Box<dyn Frames>, CameraTrouble>;
}

/// A camera that's on; dropping it turns it off.
pub trait Frames {
    /// The next frame, or None if none that can be read came within `wait`.
    fn next(&mut self, wait: Duration) -> Result<Option<Pixels>, CameraTrouble>;
}

/// What happens to a camera, in order: `There`, `Ready` at its first
/// frame, then `Over` if it ends before it's turned off.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// The cameras there are, and the one being opened.
    There { cameras: Vec<CameraInfo>, using: String },
    Ready,
    Over(CameraTrouble),
}

/// This computer's cameras.
pub struct Webcams {
    system: Arc<dyn System>,
    /// The last one opened, for a second look at the same one: most
    /// cameras can be opened only once, and the check in Settings can be
    /// on during a call.
    last: Mutex<Option<(Option<String>, Weak<Shared>)>>,
}

impl Default for Webcams {
    fn default() -> Self {
        #[cfg(target_os = "linux")]
        return Self::on(Arc::new(v4l2::Devices));
        #[cfg(windows)]
        return Self::on(Arc::new(media_foundation::Devices::default()));
        // The tests never reach the person's camera, whatever they do.
        #[cfg(all(target_os = "macos", feature = "presage", not(test)))]
        return Self::on(Arc::new(avfoundation::Devices));
        #[cfg(any(target_arch = "wasm32", all(target_os = "macos", not(all(feature = "presage", not(test))))))]
        return Self::on(Arc::new(NoCameras));
    }
}

impl Webcams {
    pub fn on(system: Arc<dyn System>) -> Self {
        Webcams { system, last: Mutex::new(None) }
    }

    pub fn access(&self) -> Access {
        self.system.access()
    }

    pub fn ask(&self, done: impl FnOnce(bool) + Send + 'static) {
        self.system.ask(Box::new(done))
    }

    /// Open the `chosen` camera, or the first there is. Each frame goes to
    /// `on_frame` and each turn of events to `said`, on the camera's own
    /// thread, until the returned value is dropped; none after.
    pub fn open(&self, chosen: Option<String>, on_frame: impl Fn(Pixels) + Send + 'static, said: impl Fn(Said) + Send + 'static) -> Camera {
        let me = Viewer { id: 0, on_frame: Box::new(on_frame), said: Box::new(said) };
        let mut last = lock(&self.last);
        if let Some(shared) = last.as_ref().filter(|(c, _)| *c == chosen).and_then(|(_, s)| s.upgrade()) {
            match shared.join(me) {
                Ok(id) => return Camera { shared, id },
                Err(me) => return self.start(&mut last, chosen, me),
            }
        }
        self.start(&mut last, chosen, me)
    }

    fn start(&self, last: &mut Option<(Option<String>, Weak<Shared>)>, chosen: Option<String>, me: Viewer) -> Camera {
        let shared = Arc::new(Shared::default());
        let id = match shared.join(me) {
            Ok(id) => id,
            Err(_) => unreachable!("a new camera isn't over"),
        };
        *last = Some((chosen.clone(), Arc::downgrade(&shared)));
        let (system, s) = (self.system.clone(), shared.clone());
        let thread = std::thread::Builder::new().name("camera".into()).spawn(move || {
            if let Err(t) = run(&*system, chosen.as_deref(), &s) {
                tracing::info!("the camera is off: {t:?}");
                s.end(t);
            }
        });
        if let Err(e) = thread {
            shared.end(CameraTrouble::Failed(e.to_string()));
        }
        Camera { shared, id }
    }
}

/// The demo's and the tests' on a Mac, and a browser's.
#[cfg(any(target_arch = "wasm32", all(target_os = "macos", not(all(feature = "presage", not(test))))))]
struct NoCameras;

#[cfg(any(target_arch = "wasm32", all(target_os = "macos", not(all(feature = "presage", not(test))))))]
impl System for NoCameras {
    fn list(&self) -> Result<Vec<CameraInfo>, CameraTrouble> {
        Ok(vec![])
    }
    fn open(&self, _: &str) -> Result<Box<dyn Frames>, CameraTrouble> {
        Err(CameraTrouble::None)
    }
}

/// A camera made up as Media Foundation sees one, for the shots, and what
/// to do to it.
#[cfg(all(windows, feature = "screenshot"))]
pub fn stand_in_windows() -> (Webcams, Arc<media_foundation::stand_in::Plan>) {
    use media_foundation::{stand_in::Plan, Devices};
    let jpeg = include_bytes!("webcam/corners.jpg").to_vec();
    let plan = Arc::new(Plan { kinds: vec![(windows::Win32::Media::MediaFoundation::MFVideoFormat_MJPG, 64, 48, 30, jpeg)], ..Default::default() });
    let info = |n: &str| CameraInfo { id: n.into(), name: n.into() };
    // Not translated: for the tests.
    let both = ["Integrated Camera", "USB Camera"].map(|n| (info(n), plan.clone())).to_vec();
    (Webcams::on(Arc::new(Devices { stand_ins: both })), plan)
}

/// Someone looking at a camera; dropping it stops them, and the last one's
/// going turns the camera off.
pub struct Camera {
    shared: Arc<Shared>,
    id: u64,
}

impl Drop for Camera {
    fn drop(&mut self) {
        let mut st = lock(&self.shared.state);
        st.viewers.retain(|v| v.id != self.id);
        if st.viewers.is_empty() {
            st.over = true;
            self.shared.stop.store(true, Ordering::Relaxed);
        }
    }
}

struct Viewer {
    id: u64,
    on_frame: Box<dyn Fn(Pixels) + Send>,
    said: Box<dyn Fn(Said) + Send>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    viewers: Vec<Viewer>,
    next_id: u64,
    /// For whoever joins later.
    said: Vec<Said>,
    /// Ended, or everyone left: a new look starts a new one.
    over: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn join(&self, mut v: Viewer) -> Result<u64, Viewer> {
        let mut st = lock(&self.state);
        if st.over {
            return Err(v);
        }
        st.next_id += 1;
        v.id = st.next_id;
        for s in &st.said {
            (v.said)(s.clone());
        }
        st.viewers.push(v);
        Ok(st.next_id)
    }

    /// Under the lock, so whoever has gone hears nothing more.
    fn say(&self, s: Said) {
        let mut st = lock(&self.state);
        for v in &st.viewers {
            (v.said)(s.clone());
        }
        st.said.push(s);
    }

    fn end(&self, t: CameraTrouble) {
        let mut st = lock(&self.state);
        st.over = true;
        for v in st.viewers.drain(..) {
            (v.said)(Said::Over(t.clone()));
        }
    }

    fn show(&self, p: Pixels) {
        let st = lock(&self.state);
        if let [one] = &st.viewers[..] {
            return (one.on_frame)(p);
        }
        for v in &st.viewers {
            (v.on_frame)(p.clone());
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// The camera's thread, from its first look round to its last frame.
fn run(system: &dyn System, chosen: Option<&str>, shared: &Shared) -> Result<(), CameraTrouble> {
    let cameras = system.list()?;
    let using = pick_camera(&cameras, chosen).ok_or(CameraTrouble::None)?.id.clone();
    shared.say(Said::There { cameras, using: using.clone() });
    let asked = Instant::now();
    loop {
        match watch(system, &using, shared) {
            Err((CameraTrouble::Busy, false)) if asked.elapsed() < BUSY_FOR && !shared.stopped() => std::thread::sleep(TICK),
            Err((t, _)) => return Err(t),
            Ok(()) => return Ok(()),
        }
    }
}

/// Open it and pass its frames on until everyone's gone. An error says
/// whether it had given any.
fn watch(system: &dyn System, id: &str, shared: &Shared) -> Result<(), (CameraTrouble, bool)> {
    if shared.stopped() {
        return Ok(());
    }
    let mut frames = system.open(id).map_err(|t| (t, false))?;
    let (mut ready, mut last) = (false, Instant::now());
    let mut shown = None::<Instant>;
    while !shared.stopped() {
        match frames.next(TICK).map_err(|t| (t, ready))? {
            Some(p) => {
                last = Instant::now();
                if !ready {
                    ready = true;
                    shared.say(Said::Ready);
                }
                if shown.is_none_or(|t| t.elapsed() >= FRAME_GAP) {
                    shown = Some(last);
                    shared.show(p);
                }
            }
            None if last.elapsed() > NO_PICTURE => return Err((CameraTrouble::NoPicture, ready)),
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod tests;
