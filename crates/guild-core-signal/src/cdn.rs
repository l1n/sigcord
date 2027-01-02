//! Signal's file servers (its CDN), as this device reaches them (see
//! DESIGN.md, Slow networks). A messaging-only network, such as an
//! airplane's, lets Signal's messages through but blocks or stalls its file
//! servers, so every picture, sticker and photo would wait out a timeout of
//! its own. After a few failures in a row, downloads fail at once for a
//! while; then the next one tries again. A reconnect, or someone tapping
//! retry, tries again at once.

use crate::backend::{BResult, BackendError};
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Failures in a row before downloads pause.
pub const TRIP_AFTER: u32 = 3;

pub struct Breaker {
    pause: Duration,
    state: Mutex<State>,
    /// Woken when it's worth trying again at once (a reconnect, a retry).
    pub again: tokio::sync::Notify,
}

#[derive(Default)]
pub struct State {
    failures: u32,
    paused_until: Option<Instant>,
}

impl Breaker {
    pub fn new(pause: Duration) -> Self {
        Breaker { pause, state: Mutex::new(State::default()), again: tokio::sync::Notify::new() }
    }

    /// Whether downloads fail at once for now.
    pub fn paused(&self) -> bool {
        self.state.lock().unwrap().paused_until.is_some_and(|t| Instant::now() < t)
    }

    /// Run a download (`what` names its kind, for the log) unless paused,
    /// and count how it went.
    pub async fn fetch<T>(&self, what: &'static str, download: impl Future<Output = BResult<T>>) -> BResult<T> {
        if self.paused() {
            return Err(BackendError::Unreachable);
        }
        let r = download.await;
        self.record(what, &r);
        r
    }

    /// Count a download's outcome. Only the network's failures count: a
    /// file that's gone, or refused, means the servers answered.
    pub fn record<T>(&self, what: &'static str, r: &BResult<T>) {
        let mut s = self.state.lock().unwrap();
        let e = match r {
            Ok(_) => {
                if s.failures >= TRIP_AFTER {
                    tracing::info!("file downloads work again");
                }
                *s = State::default();
                return;
            }
            Err(e) => e,
        };
        // One line each, without ids or names (debug logs are shared).
        tracing::info!("{what} download failed: {}", kind(e));
        if !matches!(e, BackendError::Unreachable | BackendError::Other(_)) {
            return;
        }
        s.failures += 1;
        if s.failures >= TRIP_AFTER {
            s.paused_until = Some(Instant::now() + self.pause);
            tracing::info!("file downloads paused for {} s after {} failures in a row", self.pause.as_secs(), s.failures);
        }
    }

    /// An upload's outcome: only a timeout counts (a send can fail for
    /// reasons of its own), and one that went resets the count.
    pub fn record_upload<T>(&self, r: &BResult<T>) {
        match r {
            Ok(_) | Err(BackendError::Unreachable) => self.record("upload", r),
            Err(_) => {}
        }
    }

    /// Try again at once: the connection came back, or someone asked.
    pub fn retry_now(&self) {
        *self.state.lock().unwrap() = State::default();
        self.again.notify_waiters();
    }
}

// Not translated: for the log.
pub fn kind(e: &BackendError) -> &'static str {
    match e {
        BackendError::Unreachable => "timed out",
        BackendError::Other(_) => "network error",
        BackendError::NotFound(_) => "not found",
        BackendError::Forbidden(_) => "refused",
        BackendError::Unsupported(_) => "not supported",
        BackendError::Cancelled => "cancelled",
        BackendError::Challenge(_) => "spam check",
        BackendError::RateLimited { .. } => "rate limited",
        BackendError::Conflict => "conflict",
        BackendError::WrongFile => "another file",
        BackendError::Full => "storage full",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fail() -> BResult<()> {
        Err(BackendError::Unreachable)
    }

    #[tokio::test]
    async fn pauses_after_failures_in_a_row_then_tries_again() {
        let b = Breaker::new(Duration::from_millis(200));
        for _ in 0..TRIP_AFTER - 1 {
            assert!(b.fetch("attachment", async { fail() }).await.is_err());
        }
        assert!(!b.paused(), "not yet");
        assert!(b.fetch("attachment", async { fail() }).await.is_err());
        assert!(b.paused());
        let mut ran = false;
        let r = b.fetch("sticker", async {
            ran = true;
            Ok(())
        })
        .await;
        assert!(matches!(r, Err(BackendError::Unreachable)) && !ran, "fails at once while paused");
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert!(!b.paused());
        // The next try goes; a failure pauses again at once.
        assert!(b.fetch("attachment", async { fail() }).await.is_err());
        assert!(b.paused());
        b.retry_now();
        assert!(!b.paused());
        assert!(b.fetch("attachment", async { Ok(()) }).await.is_ok());
    }

    #[tokio::test]
    async fn only_network_failures_count() {
        let b = Breaker::new(Duration::from_secs(60));
        for _ in 0..5 {
            let _ = b.fetch("attachment", async { BResult::<()>::Err(BackendError::NotFound("gone".into())) }).await;
        }
        assert!(!b.paused(), "the servers answered");
        b.record_upload(&BResult::<()>::Err(BackendError::Other("websocket closed".into())));
        b.record_upload(&BResult::<()>::Err(BackendError::Other("websocket closed".into())));
        b.record_upload(&BResult::<()>::Err(BackendError::Other("websocket closed".into())));
        assert!(!b.paused(), "a send's own failure isn't the file servers'");
        for _ in 0..TRIP_AFTER {
            b.record_upload(&BResult::<()>::Err(BackendError::Unreachable));
        }
        assert!(b.paused());
    }

    #[tokio::test]
    async fn a_success_resets_the_count() {
        let b = Breaker::new(Duration::from_secs(60));
        for _ in 0..TRIP_AFTER - 1 {
            let _ = b.fetch("avatar", async { fail() }).await;
        }
        b.fetch("avatar", async { Ok(()) }).await.unwrap();
        for _ in 0..TRIP_AFTER - 1 {
            let _ = b.fetch("avatar", async { fail() }).await;
        }
        assert!(!b.paused());
    }
}
