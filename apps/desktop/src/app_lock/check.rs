//! The system's check that it's the owner: Touch ID or the Mac's password
//! (`mac`), Windows Hello (`windows`). Linux has none to rely on: polkit
//! needs a policy file installed by root and an agent the desktop may not
//! have, and a portal for it doesn't exist; so App lock isn't offered there.

use guild_core::app_lock::{Able, Answer};
use tokio::sync::oneshot;

pub trait Check {
    /// Whether it can be asked at all. Asks nothing of anybody.
    fn able(&self) -> Able;
    /// Raise it, with why. Dropped, it's as cancelled.
    fn ask(&self, reason: &'static str) -> oneshot::Receiver<Answer>;
    /// Take it down: the answer isn't wanted any more.
    fn take_down(&self) {}
}

/// This system's own: real accounts' alone.
pub fn system() -> Box<dyn Check> {
    #[cfg(target_os = "macos")]
    return Box::new(super::mac::LocalAuthentication::default());
    #[cfg(windows)]
    return Box::new(super::windows::Hello::default());
    #[cfg(not(any(target_os = "macos", windows)))]
    Box::new(Without)
}

/// No check: a system without one.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default)]
pub struct Without;

impl Check for Without {
    fn able(&self) -> Able {
        Able::Never
    }

    fn ask(&self, _: &'static str) -> oneshot::Receiver<Answer> {
        oneshot::channel().1
    }
}

/// The demo's and the screenshots': it's always the owner, a moment after
/// it's asked. Nothing of the system's is raised.
#[derive(Clone, Copy, Debug, Default)]
pub struct MadeUp;

impl Check for MadeUp {
    fn able(&self) -> Able {
        // As this computer has it, so the demo offers what's there.
        if cfg!(any(target_os = "macos", windows)) {
            Able::Yes
        } else {
            Able::Never
        }
    }

    fn ask(&self, reason: &'static str) -> oneshot::Receiver<Answer> {
        let (tx, rx) = oneshot::channel();
        tracing::info!("demo: the system would check it's you ({reason})");
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(700));
            let _ = tx.send(Answer::Yes);
        });
        rx
    }
}
