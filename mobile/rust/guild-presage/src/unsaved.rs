//! What came from Signal, on its way to core: presage's journal keeps it
//! until core says it's on its disk, and gives it again at the next start if
//! the app ended before that. See docs/design/broken-sessions.md, "Until core
//! has saved it"; the journal is third_party/presage's
//! (`presage/src/store/journal.rs`).

use crate::Mgr;
use guild_core::backend::BackendEvent;
use presage::store::{ContentsStore as _, Journal as _, Journaled, Thread};
use tokio::sync::mpsc::UnboundedSender;

/// Give core what a message came to. `copy`: where presage's own copy of it
/// is, which goes. Whether core still takes any.
pub(crate) async fn hand_on(m: &Mgr, ev: &UnboundedSender<BackendEvent>, place: Option<Journaled>, copy: Option<(Thread, u64)>, events: Vec<BackendEvent>) -> bool {
    let Some(Journaled { id, again, told }) = place else {
        if let Some((thread, ts)) = &copy {
            if let Err(e) = m.store().clone().delete_message(thread, *ts).await {
                tracing::debug!("could not drop presage's copy of a message: {e}");
            }
        }
        return events.into_iter().all(|e| ev.send(e).is_ok());
    };
    // Before core has it, as it notifies at once: better a message that's
    // there and wasn't notified of than the same notification twice.
    if copy.is_some() || !events.is_empty() {
        if let Err(e) = m.store().told(id, copy.as_ref().map(|(t, ts)| (t, *ts))).await {
            tracing::warn!("could not note that a message was handed on: {e}");
        }
    }
    ev.send(BackendEvent::Kept { id: id.unsigned_abs(), again, told, events }).is_ok()
}

/// Core has saved everything up to this one.
pub(crate) async fn let_go(m: Mgr, up_to: u64) {
    if let Err(e) = m.store().saved(i64::try_from(up_to).unwrap_or(i64::MAX)).await {
        tracing::warn!("could not let go of messages that are saved: {e}");
    }
}
