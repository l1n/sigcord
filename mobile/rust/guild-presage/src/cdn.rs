//! Time limits on Signal's file servers (see DESIGN.md, Slow networks).
//! libsignal-service gives up on a connection after 10 s, but once one is
//! open it waits 65 s for each read, however long the file: a messaging-only
//! network that lets the connection open and then stalls it would hold a
//! download for minutes. So each download or upload gets an overall limit,
//! scaled to its size, and past it fails as `BackendError::Unreachable`,
//! which guild-core counts toward pausing downloads.

use guild_core::backend::{BResult, BackendError};
use std::future::Future;
use std::time::Duration;

/// Time for the connection and the first bytes.
const BASE: Duration = Duration::from_secs(15);
/// The slowest transfer we wait for (a poor in-flight link).
const MIN_RATE: u64 = 32 * 1024;
/// With no size known (a profile photo, a pack's list).
const UNKNOWN: Duration = Duration::from_secs(30);
/// However big the file.
const MAX: Duration = Duration::from_secs(30 * 60);

/// The most a text waits for its link preview (the page, then its image's
/// upload), before going without one.
pub(crate) const PREVIEW: Duration = Duration::from_secs(8);

/// How long a transfer of `size` bytes may take.
pub(crate) fn limit(size: Option<u64>) -> Duration {
    match size {
        Some(n) => (BASE + Duration::from_secs(n / MIN_RATE)).min(MAX),
        None => UNKNOWN,
    }
}

/// Run `f`, failing as unreachable after `limit`.
pub(crate) async fn within<T>(limit: Duration, f: impl Future<Output = BResult<T>>) -> BResult<T> {
    tokio::time::timeout(limit, f).await.unwrap_or(Err(BackendError::Unreachable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_scale_with_size() {
        assert_eq!(limit(Some(0)), BASE);
        assert_eq!(limit(Some(300 * 1024)), BASE + Duration::from_secs(9), "a sticker");
        assert_eq!(limit(Some(10 << 20)), BASE + Duration::from_secs(320), "a 10 MB photo");
        assert_eq!(limit(Some(4 << 30)), MAX);
        assert_eq!(limit(None), UNKNOWN);
    }

    #[tokio::test]
    async fn a_stalled_transfer_fails_as_unreachable() {
        let r: BResult<()> = within(Duration::from_millis(50), std::future::pending()).await;
        assert!(matches!(r, Err(BackendError::Unreachable)));
        assert_eq!(within(Duration::from_secs(1), async { Ok(7) }).await.unwrap(), 7);
    }
}
