//! When a verified update installs itself (DESIGN.md, "Mac updates through
//! the same group"): as the app quits, or by restarting into it while
//! nobody needs it. The rule is core's (guild_core::updates::desktop), the
//! same on the Mac, Linux and Windows; here, what it's asked with: the
//! once-per-build mark, the idle time and saves under way. The app gathers
//! the rest (`app/update_hooks.rs`).

use super::{Build, Ready};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

// The rule itself is core's, the same for every desktop build.
pub use guild_core::updates::desktop::{may_restart_now, Activity, Hold, CHECK_EVERY};

/// Whether `r` may install itself at all (guild_core::updates::desktop).
pub fn may_install(on: bool, r: &Ready, tried: Option<Build>) -> Result<(), Hold> {
    guild_core::updates::desktop::may_install(on, r.blocked.is_some(), r.build, tried)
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

/// Since the person's last input anywhere on the computer (`idle.rs`);
/// None where the system won't say.
pub fn system_idle() -> Option<Duration> {
    super::idle::system_idle()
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
