//! Signal's "Enter key sends", for the phone (docs/design/composing.md,
//! Enter and new lines): off, the on-screen keyboard's Enter starts a new
//! line. On this device only, as Developer Mode is.

use super::*;

pub use crate::chat_words::{ENTER_SENDS as TITLE, ENTER_SENDS_NOTE as NOTE};

impl Engine {
    pub fn enter_sends(&self) -> bool {
        self.enter_sends
    }

    pub fn set_enter_sends(&mut self, on: bool) {
        if self.enter_sends != on {
            self.enter_sends = on;
            self.state_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_kept() {
        let me = Aci("a0000000-0000-4000-8000-000000000001".into());
        let mut e = Engine::new(me.clone());
        assert!(!e.enter_sends(), "off, as Signal's");
        e.set_enter_sends(true);
        let mut back = Engine::new(me);
        back.restore(e.snapshot());
        assert!(back.enter_sends());
    }
}
