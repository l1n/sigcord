//! Our own Signal username (`own_username.rs`), as Signal's account record
//! last had it.

use super::*;

impl Client {
    /// For My Profile and the status menu. `Change::Servers` says when it
    /// may have changed, as for the rest of what's read with it.
    pub fn own_username(&self) -> crate::own_username::OwnUsernameView {
        crate::own_username::view(self.inner.engine.lock().unwrap().chat_organisation().username.as_ref())
    }
}
