//! A server's snapshot or history that came as a file: downloaded off the
//! event loop, and tried again while it fails (see DESIGN.md, Slow
//! networks). On a messaging-only network the message announcing it
//! arrives but its file can't, so it's tried again with growing waits, and
//! at once when the connection comes back or someone taps retry, until it
//! arrives, the file is gone, or (a snapshot) a newer one has come.

use super::*;
use crate::backend::Attachment;

/// The longest wait between tries.
const MAX_WAIT: Duration = Duration::from_secs(600);

impl Client {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fetch_snapshot(&self, group: GroupId, sender: Aci, attachment: Attachment, sha256: String, server: ServerId, version: u64, id: String) {
        let c = self.clone();
        tokio::spawn(async move {
            let wanted = || c.inner.engine.lock().unwrap().snapshot_wanted(&server, version, &id);
            let Some(bytes) = c.download_until("snapshot", &attachment.id, wanted).await else { return };
            if control::sha256_hex(&bytes) != sha256 {
                return tracing::warn!("snapshot attachment from {sender:?} doesn't match its hash; ignored");
            }
            let parsed = tokio::task::spawn_blocking(move || control::inflate_event(&bytes, control::SNAPSHOT_MAX_JSON)).await;
            match parsed {
                Ok(Ok(ControlEvent::Manifest { manifest })) => {
                    let (ch, cmds) = c.inner.engine.lock().unwrap().snapshot_arrived(group, &sender, manifest);
                    c.emit(ch);
                    c.run(cmds).await;
                }
                Ok(Ok(_)) => tracing::warn!("snapshot attachment held something else"),
                Ok(Err(e)) => tracing::warn!("bad snapshot attachment: {e}"),
                Err(e) => tracing::warn!("snapshot task failed: {e}"),
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn fetch_history(&self, groups: Vec<GroupId>, sender: Aci, attachment: Attachment, sha256: String, id: String, key: String, secret: [u8; 32]) {
        let c = self.clone();
        tokio::spawn(async move {
            let Some(bytes) = c.download_until("history", &attachment.id, || true).await else { return };
            if control::sha256_hex(&bytes) != sha256 {
                return tracing::warn!("history attachment doesn't match its hash; ignored");
            }
            let opened = tokio::task::spawn_blocking(move || crate::history::open(&secret, &key, &id, &bytes)).await;
            match opened {
                Ok(Ok(chans)) => {
                    // Not translated: for the log.
                    tracing::info!("the history of {} channels came", chans.len());
                    let mut ch = vec![];
                    {
                        let mut e = c.inner.engine.lock().unwrap();
                        for h in chans.into_iter().filter(|h| groups.contains(&h.group)) {
                            ch.extend(e.history_arrived(h.group, &sender, h.items));
                        }
                    }
                    c.emit(ch);
                }
                Ok(Err(e)) => tracing::warn!("history answer didn't open: {e}"),
                Err(e) => tracing::warn!("history task failed: {e}"),
            }
        });
    }

    /// Download a file until it arrives; None once `wanted` says it's no
    /// longer needed, the file is gone, or the client stops.
    async fn download_until(&self, what: &'static str, id: &str, wanted: impl Fn() -> bool) -> Option<Vec<u8>> {
        let mut wait = self.inner.opts.files_retry;
        loop {
            if self.stopped() || !wanted() {
                return None;
            }
            // Listening before the try, so a reconnect during it counts.
            let again = self.inner.cdn.again.notified();
            let stop = self.inner.shutdown.notified();
            match self.inner.cdn.fetch(what, self.inner.backend.attachment(id)).await {
                Ok(b) => return Some(b),
                Err(e @ (BackendError::NotFound(_) | BackendError::Forbidden(_) | BackendError::Unsupported(_))) => {
                    tracing::warn!("{what} download failed for good: {e}");
                    return None;
                }
                Err(_) => tracing::info!("{what} download: trying again within {} s", wait.as_secs()),
            }
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = again => {}
                _ = stop => return None,
            }
            wait = (wait * 2).min(MAX_WAIT);
        }
    }

    /// Try paused downloads again now (someone tapped retry).
    pub fn retry_files(&self) {
        self.inner.cdn.retry_now();
    }

    /// Whether downloads fail at once for now, Signal's file servers having
    /// failed several times in a row.
    pub fn files_paused(&self) -> bool {
        self.inner.cdn.paused()
    }
}
