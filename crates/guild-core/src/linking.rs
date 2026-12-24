//! Linking this device, the parts every app shares: how long a code is
//! kept fresh, when going back still stops it, and the words.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// On the link screen, over the code.
pub const SCAN: &str = "On your phone open Signal → Settings → Linked devices → Link new device, then scan this code.";
/// The phone said yes: instead of the code, until the app opens.
pub const SETTING_UP: &str = "Linked. Setting up sigcord…";

/// Codes shown before giving up: about an hour's worth.
const CODES: u32 = 40;
/// Signal closes a pairing socket after about 90 s with no scan (sooner if
/// the connection drops). Anything quicker than this is a real error.
const EXPIRED: Duration = Duration::from_secs(45);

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
pub async fn with_fresh_codes<T, F: std::future::Future<Output = anyhow::Result<T>>>(registered: &Registered, mut attempt: impl FnMut() -> F) -> anyhow::Result<T> {
    let mut codes = 0;
    loop {
        codes += 1;
        let started = Instant::now();
        match attempt().await {
            Err(e) if codes < CODES && started.elapsed() > EXPIRED && !registered.get() => {
                tracing::info!("link code expired ({e:#}); showing a new one");
            }
            other => return other,
        }
    }
}

/// Another account was linked than the one whose data is in `dir`: its
/// files go to a folder of their own in there, and this one starts empty.
/// Nothing is deleted: it may have been a slip.
pub(crate) fn set_aside(dir: &Path) {
    let aside = dir.join(format!("other-account-{}", crate::now_ms()));
    tracing::warn!("another account was linked; the last one's data is set aside in {}", aside.display());
    // By name: on a computer the backend's own files are in here too.
    let ours = [
        "guild-state.json.z", "guild-state.json", "messages.redb", "friend-map.json.z", "stickers.json", "emoji.json", "reports.json", "apps.json", "gif-search.json",
        "gifs", "sticker_drafts", "outbox", "outgoing", "view-once", "play",
    ];
    if let Err(e) = std::fs::create_dir_all(&aside) {
        tracing::error!("could not set the last account's data aside: {e}");
    }
    for name in ours {
        match std::fs::rename(dir.join(name), aside.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => tracing::error!("could not set the last account's {name} aside: {e}"),
            _ => {}
        }
    }
}
