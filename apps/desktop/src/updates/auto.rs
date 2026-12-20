//! When a verified update installs itself (DESIGN.md, "Mac updates through
//! the same group"): as the app quits, or by restarting into it while
//! nobody needs it. The rules are here, apart from the app, so tests can
//! try them; the app only gathers what they ask about
//! (`app/update_hooks.rs`).

use super::{Build, Ready};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// No input on the Mac for this long, and the person is away (as
/// presence's Idle).
pub const AWAY_AFTER: Duration = Duration::from_secs(10 * 60);

/// How often a ready update looks for its moment.
pub const CHECK_EVERY: Duration = Duration::from_secs(30);

/// What the app is doing, as far as a restart cares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// A call on, ringing, or being placed or switched; a group call
    /// joined, or a group's call ringing us.
    pub call: bool,
    /// The main window is key: in front, taking the keyboard.
    pub window_key: bool,
    /// Since the last keyboard, mouse or trackpad input anywhere on the Mac.
    pub idle: Duration,
    /// Our messages still on their way (an upload, or a text not yet
    /// gone), and attachments being saved.
    pub transfers: usize,
    /// Text typed in a composer and not sent, a message being edited,
    /// files picked for the next message, or a dialog open (a form half
    /// filled in). The desktop keeps no drafts across a restart, so these
    /// would be lost.
    pub unsent: bool,
}

/// Why an update doesn't install itself now (or at all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// "Install updates automatically" is off: it only offers.
    Off,
    /// The app's folder can't be written (or macOS runs a translocated
    /// copy): the card says what to do instead.
    Blocked,
    /// Installing it by itself was tried once for this build already.
    Tried,
    /// Installing, or it failed and the card says so.
    Busy,
    Call,
    InUse,
    Transfer,
    Unsent,
}

impl Hold {
    /// For the log, which is where the integrator sees why it waited.
    pub fn why(self) -> &'static str {
        match self {
            Hold::Off => "Install updates automatically is off",
            Hold::Blocked => "its folder can't be written",
            Hold::Tried => "it was tried automatically once already",
            Hold::Busy => "it's installing, or failed",
            Hold::Call => "a call is on or ringing",
            Hold::InUse => "sigcord is in front and in use",
            Hold::Transfer => "something is uploading or saving",
            Hold::Unsent => "there's unsent text, a staged file or an open dialog",
        }
    }
}

/// Whether `r` may install itself at all, as the app quits or by a
/// restart: the setting is on, its folder can be written, and this build
/// hasn't been tried automatically before (once per build, so a swap that
/// fails, or a build that didn't start, never loops).
pub fn may_install(on: bool, r: &Ready, tried: Option<Build>) -> Result<(), Hold> {
    if !on {
        return Err(Hold::Off);
    }
    if r.blocked.is_some() {
        return Err(Hold::Blocked);
    }
    if tried == Some(r.build) {
        return Err(Hold::Tried);
    }
    Ok(())
}

/// Whether now is the moment to restart into it: no call, nobody at the
/// window (it isn't key, or the Mac has had no input for
/// [`AWAY_AFTER`]), nothing uploading or saving, nothing unsent.
pub fn may_restart_now(a: &Activity) -> Result<(), Hold> {
    if a.call {
        return Err(Hold::Call);
    }
    if a.window_key && a.idle < AWAY_AFTER {
        return Err(Hold::InUse);
    }
    if a.transfers > 0 {
        return Err(Hold::Transfer);
    }
    if a.unsent {
        return Err(Hold::Unsent);
    }
    Ok(())
}

/// The build last tried automatically, kept in the update cache so a
/// restart doesn't forget it.
const TRIED: &str = "auto-tried";

pub fn tried(dir: &Path) -> Option<Build> {
    std::fs::read_to_string(dir.join(TRIED)).ok().and_then(|s| Build::parse(s.trim()))
}

pub fn mark_tried(dir: &Path, b: Build) {
    let r = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join(TRIED), b.to_string()));
    if let Err(e) = r {
        tracing::warn!("updates: couldn't note {b} as tried: {e}");
    }
}

/// Seconds since the last input from the person (keyboard, mouse,
/// trackpad), anywhere on the Mac: what the HID system counts, so events
/// apps make up don't count. Reading it needs no permission.
#[cfg(target_os = "macos")]
pub fn system_idle() -> Option<Duration> {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    // kCGEventSourceStateHIDSystemState, kCGAnyInputEventType.
    // SAFETY: a plain C function taking two integers.
    let s = unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) };
    (s.is_finite() && s >= 0.).then(|| Duration::from_secs_f64(s))
}

#[cfg(not(target_os = "macos"))]
pub fn system_idle() -> Option<Duration> {
    None
}

/// Attachments being saved now (the app holds a [`Saving`] while it
/// writes one).
static SAVING: AtomicUsize = AtomicUsize::new(0);

/// Held while an attachment is fetched and written to disk: an automatic
/// restart waits for it.
pub struct Saving(());

impl Saving {
    pub fn start() -> Saving {
        SAVING.fetch_add(1, Ordering::Relaxed);
        Saving(())
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        SAVING.fetch_sub(1, Ordering::Relaxed);
    }
}

pub fn saving() -> usize {
    SAVING.load(Ordering::Relaxed)
}
