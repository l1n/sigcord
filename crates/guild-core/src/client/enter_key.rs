//! "Enter key sends" (`engine/enter_key.rs`).

use super::*;

impl Client {
    pub fn enter_sends(&self) -> bool {
        self.inner.engine.lock().unwrap().enter_sends()
    }

    pub fn set_enter_sends(&self, on: bool) {
        self.inner.engine.lock().unwrap().set_enter_sends(on);
    }
}
