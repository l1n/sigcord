//! One live backend per presage database, and that database's session lock
//! (see DESIGN.md, Broken sessions and retry receipts).
//!
//! session_lock.rs serialises every encrypt and decrypt with one lock per
//! account. It was a thread-local, the presage thread's: two backends on
//! one database in one process (a start while the last one is still
//! stopping, or a second start) would each have had a lock of their own,
//! and the race that broke sessions would be back. They would also each
//! keep a websocket for the same device (the server drops one for the
//! other, and a message the dropped one had taken goes to a client that may
//! be stopping) and a send log of their own (send_log.rs).
//!
//! So a presage thread claims its database before it opens it and keeps
//! the claim until it has stopped, and the session lock is the claim's:
//! it belongs to the database, not to a thread (a tokio mutex guarding
//! nothing, so presage's `!Send` types never cross threads). A second open
//! of a claimed database waits a while for the first to finish stopping,
//! then is refused.

use guild_core::lang::Reason;
use guild_core::word;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How long an open waits for the database's last backend to stop (`stop`
/// then `start` in one process drops the old one on a thread of its own).
pub(crate) const WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// The databases claimed now, by [`key`].
static CLAIMED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

/// A database to ourselves, until dropped.
pub(crate) struct Claim {
    key: PathBuf,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl Claim {
    /// The database's session lock (session_lock.rs).
    pub(crate) fn lock(&self) -> Arc<tokio::sync::Mutex<()>> {
        self.lock.clone()
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        CLAIMED.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.key);
    }
}

/// The same database however it's named: its folder resolved (links,
/// `..`), then its file name. The folder is made first, as opening it would.
fn key(db: &Path) -> PathBuf {
    let dir = db.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let _ = std::fs::create_dir_all(dir);
    match (dir.canonicalize(), db.file_name()) {
        (Ok(dir), Some(name)) => dir.join(name),
        _ => std::path::absolute(db).unwrap_or_else(|_| db.to_owned()),
    }
}

/// The database at `db`, if no one has it.
pub(crate) fn try_claim(db: &Path) -> Option<Claim> {
    let key = key(db);
    let mut claimed = CLAIMED.lock().unwrap_or_else(|p| p.into_inner());
    if !claimed.insert(key.clone()) {
        return None;
    }
    Some(Claim { key, lock: Arc::new(tokio::sync::Mutex::new(())) })
}

/// The database at `db`, waiting up to `wait` for whoever has it to stop.
pub(crate) async fn claim(db: &Path, wait: Duration) -> anyhow::Result<Claim> {
    let started = Instant::now();
    loop {
        if let Some(c) = try_claim(db) {
            return Ok(c);
        }
        if started.elapsed() >= wait {
            anyhow::bail!(Reason(word!("this Signal account is already open in this app").into()));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sg-claim-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn one_claim_per_database_however_it_is_named() {
        let dir = temp_dir();
        let db = dir.join("presage.db");
        let first = try_claim(&db).expect("free");
        assert!(try_claim(&db).is_none(), "claimed twice");
        // The same file by another path.
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(try_claim(&dir.join("sub/../presage.db")).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&dir, dir.with_extension("link")).unwrap();
            assert!(try_claim(&dir.with_extension("link").join("presage.db")).is_none());
            std::fs::remove_file(dir.with_extension("link")).unwrap();
        }
        // Another database is another account.
        let other = try_claim(&dir.join("other.db")).expect("another database");
        assert!(!Arc::ptr_eq(&first.lock(), &other.lock()));
        drop(first);
        assert!(try_claim(&db).is_some(), "free again once dropped");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_second_open_waits_for_the_first_to_stop_then_gives_up() {
        let dir = temp_dir();
        let db = dir.join("presage.db");
        // Stopping: let go a moment later, from another thread.
        let first = try_claim(&db).unwrap();
        let stopping = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        assert!(claim(&db, WAIT).await.is_ok());
        stopping.join().unwrap();
        // Still running: refused.
        let _live = try_claim(&db).unwrap();
        let started = Instant::now();
        let refused = claim(&db, Duration::from_millis(300)).await.err().expect("refused");
        assert!(started.elapsed() >= Duration::from_millis(300));
        assert!(refused.to_string().contains("already open"), "{refused}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Through `PresageBackend::open`, on an empty store (nothing linked,
    /// nothing sent): refused while the database is someone else's, fine
    /// once it's let go, and an open that has finished lets go by itself.
    #[tokio::test]
    async fn open_refuses_a_database_in_use() {
        let dir = temp_dir();
        let db = dir.join("presage.db");
        let other = try_claim(&db).unwrap();
        let refused = crate::PresageBackend::open(&db).await.err().expect("refused");
        assert!(refused.to_string().contains("already open"), "{refused}");
        assert!(!db.exists(), "opened anyway");
        drop(other);
        assert!(crate::PresageBackend::open(&db).await.unwrap().is_none(), "not linked");
        assert!(db.exists());
        // The last one's thread is stopping, or has: this one waits, then opens.
        assert!(crate::PresageBackend::open(&db).await.unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
