//! New Message's list (see `new_message.rs`): our contacts, as every app
//! shows them.

use super::*;
use crate::new_message::{people, NewMessagePerson};

impl Client {
    /// Note to Self, then our contacts A to Z, each named once: the list
    /// both apps' New Message draw ([`crate::new_message::matching`]
    /// searches it).
    pub async fn new_message_people(&self) -> Vec<NewMessagePerson> {
        let contacts = self.contacts().await;
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        people(contacts, &me, |a| e.display_name(a, None))
    }
}
