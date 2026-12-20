//! Waiting in tests. Shared by every crate's tests on the mock network:
//! guild-core's own include it as a module, others by path.
//!
//! Tests wait on the thing itself (a view, a channel, a flag), never for a
//! fixed time, and all with one generous cap. On a loaded machine (builds,
//! other agents' test runs) a test then gets slower instead of failing;
//! only a real hang reaches the cap.
#![allow(dead_code)]

use std::future::Future;
use std::time::{Duration, Instant};

/// The most any test waits for something that should happen.
pub const WAIT: Duration = Duration::from_secs(60);

/// How often a condition is looked at again.
const POLL: Duration = Duration::from_millis(10);

/// Until `f` holds; panics naming `what` after [`WAIT`].
pub async fn until<F: Fn() -> bool>(what: &str, f: F) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "timed out waiting for: {what}");
        tokio::time::sleep(POLL).await;
    }
}

/// [`until`] with an async condition.
pub async fn until_async<F: Fn() -> Fut, Fut: Future<Output = bool>>(what: &str, f: F) {
    let start = Instant::now();
    while !f().await {
        assert!(start.elapsed() < WAIT, "timed out waiting for: {what}");
        tokio::time::sleep(POLL).await;
    }
}

/// [`until`] for tests off the async runtime: blocks the thread.
pub fn until_blocking<F: FnMut() -> bool>(what: &str, mut f: F) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "timed out waiting for: {what}");
        std::thread::sleep(POLL);
    }
}

/// What `fut` gives (a channel's next message, say); panics naming `what`
/// after [`WAIT`].
pub async fn within<T>(what: &str, fut: impl Future<Output = T>) -> T {
    match tokio::time::timeout(WAIT, fut).await {
        Ok(v) => v,
        Err(_) => panic!("timed out waiting for: {what}"),
    }
}
