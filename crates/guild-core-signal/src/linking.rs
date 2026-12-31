//! Linking this device, the parts every app shares: how long a code is
//! kept fresh, when going back still stops it, and the words.

pub mod along;
pub mod restore;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// On the link screen, over the code.
pub const SCAN: &str = "On your phone open Signal → Settings → Linked devices → Link new device, then scan this code.";
/// The phone said yes: instead of the code, until the app opens.
pub const SETTING_UP: &str = "Linked. Setting up sigcord…";

/// Codes shown before giving up: about an hour's worth.
const CODES: u32 = 40;
/// Signal closes a pairing socket after about 90 s with no scan (sooner if
/// the connection drops). Anything quicker than this is a real error.
const EXPIRED: Duration = Duration::from_secs(45);
/// How long an app shows a code it hears nothing about: a little less than
/// Signal takes it.
const SHOWN: Duration = Duration::from_secs(85);

/// When a code that has just come stops working (Unix ms). An app that
/// slept (a phone's, while Signal was in front) goes by this when it's
/// back: a connection that died meanwhile may not say so for a while.
pub fn until() -> i64 {
    crate::now_ms() as i64 + SHOWN.as_millis() as i64
}

/// Whether Signal has registered this device. From then on it's on the
/// phone's list of linked devices, and going back doesn't undo that: the
/// link is kept, and used when the account is next opened.
#[derive(Clone, Debug, Default)]
pub struct Registered(Arc<AtomicBool>);

impl Registered {
    pub fn set(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn get(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Link with `attempt` (which shows a code and waits for the phone),
/// showing a fresh code when one runs out, as Signal Desktop does, rather
/// than a dead one.
pub async fn with_fresh_codes<T, F: std::future::Future<Output = anyhow::Result<T>>>(registered: &Registered, attempt: impl FnMut() -> F) -> anyhow::Result<T> {
    fresh_codes(registered, || crate::now_ms() as i64, attempt).await
}

/// By the time of day `now` says, not an `Instant`: that one stands still
/// while an iPhone or a Mac sleeps, so a code that ran out meanwhile looked
/// new, and its closed connection a real error.
async fn fresh_codes<T, F: std::future::Future<Output = anyhow::Result<T>>>(registered: &Registered, now: impl Fn() -> i64, mut attempt: impl FnMut() -> F) -> anyhow::Result<T> {
    let mut codes = 0;
    loop {
        codes += 1;
        let started = now();
        match attempt().await {
            Err(e) if codes < CODES && now() - started > EXPIRED.as_millis() as i64 && !registered.get() => {
                tracing::info!("link code expired ({e:#}); showing a new one");
            }
            other => return other,
        }
    }
}

/// What of ours an account keeps in its folder, by name: on a computer the
/// backend's own files are in there too.
pub const KEPT: [&str; 15] = [
    "guild-state.json.z", "guild-state.json", "messages.redb", "friend-map.json.z", "stickers.json", "emoji.json", "reports.json", "apps.json", "gif-search.json", "gifs",
    "sticker_drafts", "outbox", "outgoing", "view-once", "play",
];

/// Another account was linked than the one whose data is in `dir`: its
/// files go to a folder of their own in there, and this one starts empty.
/// Nothing is deleted: it may have been a slip.
pub fn set_aside(dir: &Path) {
    let aside = dir.join(format!("other-account-{}", crate::now_ms()));
    tracing::warn!("another account was linked; the last one's data is set aside in {}", aside.display());
    if let Err(e) = std::fs::create_dir_all(&aside) {
        tracing::error!("could not set the last account's data aside: {e}");
    }
    for name in KEPT {
        match std::fs::rename(dir.join(name), aside.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => tracing::error!("could not set the last account's {name} aside: {e}"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// How many codes there were when each one's connection ends `after` ms.
    async fn codes(after: i64) -> u32 {
        let (clock, n) = (Cell::new(1_000), Cell::new(0));
        let r: anyhow::Result<()> = fresh_codes(&Registered::default(), || clock.get(), || async {
            n.set(n.get() + 1);
            // No time passes for an Instant, as while the phone sleeps.
            clock.set(clock.get() + if n.get() == 1 { after } else { 0 });
            anyhow::bail!("the connection closed")
        })
        .await;
        assert!(r.is_err());
        n.get()
    }

    #[tokio::test]
    async fn a_code_that_ran_out_asleep_is_replaced() {
        assert_eq!(codes(600_000).await, 2);
        assert_eq!(codes(3_000).await, 1, "an error, not a code that ran out");
    }
}
