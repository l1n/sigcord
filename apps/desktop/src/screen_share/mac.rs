//! Sharing on a Mac. From macOS 14 macOS's own picker asks which screen or
//! window (SCContentSharingPicker), as a portal does on Linux, and nothing
//! of either exists for us before the person has chosen; before 14 our own
//! picker asks which screen. The frames are ScreenCaptureKit's, which also
//! says when macOS's Stop button is pressed or what's shared goes
//! (screen_capture_kit.rs; docs/design/desktop-capture.md).

use super::*;
use std::future::Future;

/// What macOS does for a share; the tests and the shots have their own.
/// Both questions are asked on the main thread, and hear once, on any.
pub trait System: Send + Sync {
    /// Whether macOS has a picker.
    fn asks(&self) -> bool;
    /// Put it up. Kept for as long as the share is; dropping it takes the
    /// picker away.
    fn ask(&self, chosen: Chosen) -> Box<dyn Send>;
    /// The screens there are.
    fn screens(&self, found: Found);
}

pub type Chosen = Box<dyn FnOnce(Result<Arc<dyn Source>, ScreenTrouble>) + Send>;
pub type Found = Box<dyn FnOnce(Result<Vec<Shareable>, ScreenTrouble>) + Send>;

/// A screen or window that may be shared.
pub trait Source: Send + Sync {
    /// Start it. Called on the share's own thread, where it stays.
    fn open(&self) -> Result<Box<dyn Grab>, ScreenTrouble>;
}

/// How this Mac shares its screen.
pub struct Sharing(Arc<dyn System>);

impl Default for Sharing {
    fn default() -> Self {
        // The tests never reach the person's screen, whatever they do.
        #[cfg(all(feature = "presage", not(test)))]
        return Sharing(Arc::new(super::screen_capture_kit::Kit));
        #[cfg(not(all(feature = "presage", not(test))))]
        return Sharing(Arc::new(Nothing));
    }
}

impl Sharing {
    #[cfg(any(test, feature = "screenshot"))]
    pub fn on(system: Arc<dyn System>) -> Self {
        Sharing(system)
    }

    /// How to share here; asked on the main thread.
    pub fn way(&self) -> impl Future<Output = Result<Way, ScreenTrouble>> + Send + 'static {
        let (tx, rx) = oneshot::channel();
        if self.0.asks() {
            let _ = tx.send(Ok(Way::Dialog(Dialog(self.0.clone()))));
        } else {
            self.0.screens(Box::new(move |r| drop(tx.send(r.map(Way::List)))));
        }
        // Not translated: a cause for us.
        async { rx.await.unwrap_or_else(|_| Err(ScreenTrouble::Failed("macOS gave no answer.".into()))) }
    }
}

/// macOS's picker.
pub struct Dialog(Arc<dyn System>);

/// Have macOS ask what to share, and share it. It places its picker itself.
pub fn through_dialog(dialog: Dialog, _parent: String, ear: Ear) -> Share {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let asked = dialog.0.ask(Box::new(move |chosen| match chosen {
        // Dropped while it asked.
        _ if s.load(Ordering::Relaxed) => {}
        Ok(source) => start(move || source.open(), ear, s),
        Err(t) => (ear.said)(Said::Over(t)),
    }));
    Share { stop, _held: Box::new(asked) }
}

/// Share one of [`Way::List`].
pub fn share_listed(what: &Shareable, ear: Ear) -> Share {
    let (stop, source) = (Arc::new(AtomicBool::new(false)), what.source.clone());
    start(move || source.open(), ear, stop.clone());
    Share { stop, _held: Box::new(()) }
}

/// The demo's and the tests': there's no screen.
#[cfg(not(all(feature = "presage", not(test))))]
struct Nothing;

#[cfg(not(all(feature = "presage", not(test))))]
impl System for Nothing {
    fn asks(&self) -> bool {
        false
    }
    fn ask(&self, chosen: Chosen) -> Box<dyn Send> {
        chosen(Err(ScreenTrouble::Cancelled));
        Box::new(())
    }
    fn screens(&self, found: Found) {
        found(Err(ScreenTrouble::Failed(guild_core::capture::NO_SCREEN.text().into())))
    }
}

#[cfg(any(test, feature = "screenshot"))]
#[cfg_attr(not(test), allow(dead_code))]
pub mod stand_in;
#[cfg(test)]
mod tests;
