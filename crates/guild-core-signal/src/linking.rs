//! Linking this device, the parts every app shares: how long a code is
//! kept fresh (codes.rs), when going back still stops it, and the words.

pub mod along;
pub mod codes;
pub mod restore;

pub use codes::{Code, Fresh, Waiting};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// On the link screen, over the code.
pub const SCAN: &str = "On your phone open Signal → Settings → Linked devices → Link new device, then scan this code.";
/// The phone said yes: instead of the code, until the app opens.
pub const SETTING_UP: &str = "Linked. Setting up sigcord…";

/// Whether Signal has registered this device. From then on it's on the
/// phone's list of linked devices, and going back doesn't undo that: the
/// link is kept, and used when the account is next opened.
#[derive(Clone, Debug, Default)]
pub struct Registered(Arc<Yes>);

#[derive(Debug, Default)]
struct Yes {
    said: AtomicBool,
    history: AtomicBool,
}

impl Registered {
    pub fn set(&self) {
        self.0.said.store(true, Ordering::SeqCst);
    }

    /// Linking starts over, for another code.
    pub fn clear(&self) {
        self.0.said.store(false, Ordering::SeqCst);
        self.0.history.store(false, Ordering::SeqCst);
    }

    pub fn get(&self) -> bool {
        self.0.said.load(Ordering::SeqCst)
    }

    /// They chose Transfer: the phone is sending its message history.
    pub fn with_history(&self) {
        self.0.history.store(true, Ordering::SeqCst);
    }

    pub fn history(&self) -> bool {
        self.0.history.load(Ordering::SeqCst)
    }
}

/// The account's name, to say hello by: from Signal, so in its own time, or
/// not at all. Nothing waits for it.
pub async fn name(b: &dyn crate::Backend) -> Option<String> {
    let me = b.me();
    match tokio::time::timeout(std::time::Duration::from_secs(20), b.profile(&me)).await {
        Ok(Ok(p)) => return p.given_name.or(p.name).filter(|n| !n.trim().is_empty()),
        Ok(Err(e)) => tracing::info!("no name to say hello by: {e}"),
        Err(_) => tracing::info!("no name to say hello by in time"),
    }
    None
}

/// Why linking stopped, for the app to say what to do about it, in
/// [`crate::entry`]'s words. (Most of what goes wrong, only Signal's own app
/// hears.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// Codes came and went for an hour, or the phone said yes too late.
    RanOut,
    /// Signal couldn't be reached.
    Offline,
    /// The account has as many devices as Signal allows.
    NoRoom,
    /// sigcord couldn't write its files: this device's storage is full.
    Full,
    /// Signal has this device linked, but the account didn't open here.
    NotOpen,
    /// Something else: the debug log has it.
    #[serde(other)]
    Other,
}

impl Trouble {
    /// What `e` comes down to. Its own words are a library's, and mean
    /// nothing to who's linking: they go to the debug log, and only there.
    pub fn of(e: &anyhow::Error) -> Trouble {
        tracing::error!("linking stopped: {e:#}");
        if let Some(t) = e.downcast_ref::<Trouble>() {
            return *t;
        }
        let full = |c: &(dyn std::error::Error + 'static)| {
            c.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull) || c.to_string().contains("disk is full")
        };
        if e.chain().any(full) { Trouble::Full } else { Trouble::Other }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Trouble::RanOut => "the code ran out",
            Trouble::Offline => "can't reach Signal",
            Trouble::NoRoom => "too many devices are linked to this account",
            Trouble::Full => "no room for sigcord's files",
            Trouble::NotOpen => "linked, but the account didn't open",
            Trouble::Other => "something else went wrong",
        })
    }
}

impl std::error::Error for Trouble {}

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
    use anyhow::Context as _;

    #[test]
    fn trouble_is_what_someone_can_do_something_about() {
        let full = || std::io::Error::from(std::io::ErrorKind::StorageFull);
        assert_eq!(Trouble::of(&anyhow::Error::from(Trouble::NoRoom)), Trouble::NoRoom);
        assert_eq!(Trouble::of(&Err::<(), _>(full()).context("the question about a backup").unwrap_err()), Trouble::Full);
        // SQLite's own words for it, however deep in presage's.
        assert_eq!(Trouble::of(&anyhow::anyhow!("linking failed: error returned from database: (code: 13) database or disk is full")), Trouble::Full);
        assert_eq!(Trouble::of(&anyhow::anyhow!("failed to provision device: Websocket error: reqwest error")), Trouble::Other);
    }
}
