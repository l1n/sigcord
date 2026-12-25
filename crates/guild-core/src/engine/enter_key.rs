//! Signal's "Enter key sends", for the phone (docs/design/composing.md,
//! Enter and new lines): off, the on-screen keyboard's Enter starts a new
//! line. On this device only, as Developer Mode is.

use super::*;

pub const TITLE: &str = "Enter key sends";
pub const NOTE: &str = "Pressing the keyboard's Enter key sends the message. Off, it starts a new line. Only on this phone.";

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
