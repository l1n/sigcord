use libsignal_service::{prelude::Content, protocol::ServiceId};

use crate::store::Journaled;

#[derive(Debug)]
pub enum Received {
    /// when the receive loop is empty, happens when opening the websocket for the first time
    /// once you're done synchronizing all pending messages for this registered client.
    QueueEmpty,

    // Failed to receive a message from the specified service ID.
    // A session reset with the contact may fix this.
    DecryptionError(ServiceId),

    /// Incoming decrypted message with metadata and content
    ///
    /// sigcord: and its place in the journal, if it's in it: until the app
    /// says it's saved (`Journal::saved`), it's handed on again at the next
    /// start.
    Content(Box<Content>, Option<Journaled>),
}
