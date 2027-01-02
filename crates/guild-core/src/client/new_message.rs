//! New Message's list (see `new_message.rs`): our contacts, as every app
//! shows them.

use super::*;
use crate::new_message::{lookup_notice, people, FoundPerson, Lookup, NewMessagePerson};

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

    /// New Message's username search for `query` (a username or a
    /// signal.me link, as typed): whom it found, or what to say about it
    /// ([`lookup_notice`]), on both apps.
    pub async fn find_person(&self, query: &str) -> FoundPerson {
        let outcome = if query.len() > 256 {
            // Not translated: what's said about it is `lookup_notice`'s.
            Err(ClientError::Invalid("that isn't a Signal username".into()))
        } else {
            self.find_by_username(query).await
        };
        let lookup = match &outcome {
            Ok(Some(_)) => Lookup::Found,
            Ok(None) => Lookup::NotFound,
            Err(ClientError::Invalid(_)) => Lookup::Invalid,
            Err(e) => Lookup::Failed { error: e.user_text(now_ms()) },
        };
        FoundPerson { aci: outcome.ok().flatten().map(|a| a.0), notice: lookup_notice(query, &lookup) }
    }
}

