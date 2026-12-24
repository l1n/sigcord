//! A notification's Mark As Read, and the read after its Reply, on a phone
//! (see docs/design/android-notifications.md, Presses after a restart, and
//! chats open in the background).
//! iOS starts the app in the background for the press and suspends it as
//! soon as the app says the press is done, and may end it there unwoken.
//! `mark_read` returns with the read in memory only, saved at the next save
//! tick and told to our other devices and the senders by a task still on its
//! way: suspended first, the chat came back unread at the next start, and
//! Signal's apps never heard it was read.

use super::*;

impl Client {
    /// As `mark_read`, but returns only once the read is on disk and our
    /// other devices and the senders have been told (or telling them
    /// failed), so the app can hold the press's background time until then.
    pub async fn mark_read_reported(&self, group: &GroupId) {
        let (newly, receipts) = self.read_here(group);
        let c = self.clone();
        // Off the async threads: a flush is disk I/O.
        let _ = tokio::task::spawn_blocking(move || c.flush(false)).await;
        if newly.is_empty() {
            return;
        }
        if let Err(e) = self.inner.backend.mark_read(group, &newly, receipts).await {
            tracing::debug!("could not report messages as read: {e}");
        }
    }
}
