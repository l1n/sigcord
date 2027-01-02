//! A 1:1 call's line in its chat, written once the call is over.

use crate::backend::{BackendEvent, CallUpdate};
use crate::client::Client;
use crate::ids::{self, Aci};

/// The call's line in the chat, once it's over: the engine's own record
/// (another of our devices answering logs it there instead).
pub async fn log_call(client: &Client, peer: &Aci, call: u64, at: u64, outgoing: bool, accepted: bool, reason: &str) {
    if matches!(reason, "RemoteHangupAccepted" | "RemoteHangupDeclined" | "RemoteHangupBusy") {
        return;
    }
    let Some(group) = ids::dm_group(peer) else { return };
    let update = CallUpdate::Logged { video: false, outgoing, accepted };
    client.apply(BackendEvent::Call { group, peer: peer.clone(), at, id: call, update }).await;
}

/// A 1:1 call we turned away busy (another call has us): its line says
/// missed now, whichever engine turned it away, rather than when its
/// ringing line runs out a minute later (the caller sends us no hang-up:
/// see docs/design/calls.md, One call at a time). `at`: when, for a line
/// that isn't there yet.
pub async fn log_busy(client: &Client, peer: &Aci, call: u64, at: u64) {
    // Not translated: for the log.
    log_call(client, peer, call, at, false, false, "Busy").await;
}
