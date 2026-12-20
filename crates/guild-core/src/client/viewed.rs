//! Viewed receipts (see `engine/viewed.rs` and DESIGN.md, Viewed
//! receipts): the one call the apps make as someone's voice message starts
//! to play (opening view-once media makes it here in the core).

use super::*;

impl Client {
    /// We viewed or played someone's message here: view-once media opened
    /// (`open_view_once` calls this), or a voice message (any audio)
    /// started playing. The first time (here or on another of our
    /// devices), our other devices are told and, if the account sends
    /// read receipts and it's not a message request, its author gets a
    /// VIEWED receipt. Anything else (ours, a text, a photo, a video, a
    /// GIF, one viewed before) is ignored, as Signal's apps send no
    /// receipt for those, so the apps can call this on every play.
    pub fn viewed(&self, r: &MessageRef) {
        let Some(receipts) = self.inner.engine.lock().unwrap().viewed_here(r) else { return };
        let (b, r) = (self.inner.backend.clone(), r.clone());
        self.inner.rt.spawn(async move {
            match b.mark_viewed(std::slice::from_ref(&r), receipts).await {
                Ok(()) | Err(BackendError::Unsupported(_)) => {}
                Err(e) => tracing::debug!("could not report a message as viewed: {e}"),
            }
        });
    }
}
