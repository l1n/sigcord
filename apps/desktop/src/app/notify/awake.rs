//! While core holds a notification back (`Folded::wake_at`), the Mac
//! mustn't put us in App Nap: it slows a hidden app's timers down, and the
//! notification with them. An activity that still lets the Mac sleep; it
//! ends when this is dropped. Other systems have nothing like it.

#[cfg(target_os = "macos")]
pub(super) struct Awake(objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2::runtime::NSObjectProtocol>>);

#[cfg(target_os = "macos")]
impl Awake {
    // Not translated: for the Mac's own list of what keeps it from napping.
    pub fn new() -> Self {
        use objc2_foundation::{ns_string, NSActivityOptions, NSProcessInfo};
        Awake(NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, ns_string!("A notification is waiting")))
    }
}

#[cfg(target_os = "macos")]
impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: the activity `new` began, ended once.
        unsafe { objc2_foundation::NSProcessInfo::processInfo().endActivity(&self.0) }
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) struct Awake;

#[cfg(not(target_os = "macos"))]
impl Awake {
    pub fn new() -> Self {
        Awake
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    /// macOS takes and gives back each, two at once too.
    #[test]
    fn it_begins_and_ends() {
        let one = super::Awake::new();
        let two = super::Awake::new();
        drop(one);
        drop(two);
    }
}
