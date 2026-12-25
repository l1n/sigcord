//! Importing Signal's own on-device backup (docs/design/signal-backup-import.md):
//! its messages first, the way a phone's history comes, then the files
//! they have. Everything it adds is skipped if it's here already, so one
//! cut short is simply done again.

use super::*;
use crate::backup_import::{BackupFile, Folder, FreeSpace, OpenBackup, RecoveryKey, Refusal, Stop, KEEP_FREE};
use crate::backend::TransferStatus;
use crate::history_progress::Stage;

/// Files kept between writes that wait for the disk.
const SYNC_EVERY: u64 = 64 << 20;
/// The chats that got files are drawn again at most this often.
const TELL_EVERY: Duration = Duration::from_millis(500);

/// The import under way; let go of however it ends.
struct Claim(Client, Stop);

impl Drop for Claim {
    fn drop(&mut self) {
        *self.0.inner.importing.lock().unwrap() = None;
    }
}

/// Chats whose messages have their files now.
struct Told<'a> {
    client: &'a Client,
    chats: std::collections::BTreeSet<GroupId>,
    last: u64,
}

impl Told<'_> {
    fn about(&mut self, g: GroupId) {
        self.chats.insert(g);
        if now_ms().saturating_sub(self.last) >= TELL_EVERY.as_millis() as u64 {
            self.now();
        }
    }

    fn now(&mut self) {
        self.last = now_ms();
        self.client.emit(std::mem::take(&mut self.chats).into_iter().map(|group| Change::Messages { group }).collect());
    }
}

/// The rest, however it ended.
impl Drop for Told<'_> {
    fn drop(&mut self) {
        self.now();
    }
}

impl Client {
    /// Import the Signal backup in `folder`. Returns once it's known to be
    /// one we can read, or why not ([`Refusal::needs_key`]: ask for the
    /// key, and call again with it); the rest goes on by itself, told by
    /// the history card. `key`: as typed.
    pub async fn import_backup(&self, folder: Arc<dyn Folder>, key: Option<&str>, free: FreeSpace) -> Result<(), Refusal> {
        let key = key.map(RecoveryKey::parse).transpose()?;
        let stop = Stop::default();
        {
            let mut now = self.inner.importing.lock().unwrap();
            if now.is_some() || self.inner.engine.lock().unwrap().history_busy() {
                return Err(Refusal::Busy);
            }
            *now = Some(stop.clone());
        }
        let claim = Claim(self.clone(), stop.clone());
        let backup = self.inner.backend.open_backup(folder, key, stop.clone()).await?;
        if stop.asked() || self.stopped() {
            return Err(Refusal::Cancelled);
        }
        let ch = {
            let mut e = self.inner.engine.lock().unwrap();
            e.import_began();
            e.import_at(Stage::Importing { done: 0, total: 1 })
        };
        self.emit(ch);
        tokio::spawn(async move { claim.0.clone().run_import(backup, claim, free).await });
        Ok(())
    }

    /// Stop the import under way, or looking at one.
    pub fn stop_import(&self) {
        if let Some(s) = &*self.inner.importing.lock().unwrap() {
            s.now();
        }
    }

    fn import_stage(&self, s: Stage) {
        let ch = self.inner.engine.lock().unwrap().import_at(s);
        self.emit(ch);
    }

    async fn run_import(self, backup: Arc<dyn OpenBackup>, claim: Claim, free: FreeSpace) {
        let end = match self.import_messages(&backup, &claim.1).await {
            Err(why) => Err(why),
            Ok(()) => {
                let (c, stop) = (self.clone(), claim.1.clone());
                tokio::task::spawn_blocking(move || c.import_files(&*backup, &stop, free)).await.unwrap_or(Err(Refusal::Unreadable))
            }
        };
        // Said when next opened (`Engine::import_cut_short`).
        if self.stopped() {
            return;
        }
        let messages = self.inner.engine.lock().unwrap().import_added();
        // Before the card offers another go.
        drop(claim);
        self.import_stage(match end {
            Ok((files, missing)) => {
                tracing::info!(messages, files, missing, "signal backup: imported");
                Stage::Imported { messages, files, missing }
            }
            Err(why) => {
                tracing::warn!(messages, "signal backup: {why}");
                Stage::ImportStopped(why.into())
            }
        });
        let c = self.clone();
        let _ = tokio::task::spawn_blocking(move || c.flush(false)).await;
    }

    async fn import_messages(&self, backup: &Arc<dyn OpenBackup>, stop: &Stop) -> Result<(), Refusal> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let reading = {
            let (backup, stop) = (backup.clone(), stop.clone());
            tokio::spawn(async move { backup.messages(tx, stop).await })
        };
        while let Some(ev) = rx.recv().await {
            if self.stopped() {
                stop.now();
                return Err(Refusal::Interrupted);
            }
            match ev {
                BackendEvent::HistoryTransfer { status: TransferStatus::Adding { done, total } } => self.import_stage(Stage::Importing { done, total }),
                ev => self.apply_batch(vec![ev]).await,
            }
        }
        reading.await.unwrap_or(Err(Refusal::Damaged))?;
        let c = self.clone();
        // Files are only copied for messages that are safely here.
        if tokio::task::spawn_blocking(move || c.flush(true)).await.unwrap_or(false) { Ok(()) } else { Err(Refusal::NoSpace) }
    }

    /// How many were copied, and how many weren't to be had.
    fn import_files(&self, backup: &dyn OpenBackup, stop: &Stop, free: FreeSpace) -> Result<(u64, u64), Refusal> {
        let Some(store) = self.inner.store.lock().unwrap().clone() else { return Ok((0, 0)) };
        let wanted = |f: &BackupFile| self.inner.engine.lock().unwrap().file_wanted(&f.target, f.place, &f.id);
        let full = |e: crate::store::StoreError| {
            tracing::error!("signal backup: {e}");
            Refusal::NoSpace
        };
        let mut files = backup.files();
        // What people look at first comes first.
        files.sort_by_key(|f| std::cmp::Reverse(f.target.sent_at));
        files.retain(|f| !stop.asked() && !self.stopped() && wanted(f).is_some_and(|id| !store.has_kept(&id)));
        let total: u64 = files.iter().map(|f| f.size).sum();
        let (mut done, mut unsynced) = (0, 0);
        let (mut copied, mut missing) = (0, 0);
        let mut told = Told { client: self, chats: Default::default(), last: now_ms() };
        for f in &files {
            if self.stopped() {
                return Err(Refusal::Interrupted);
            }
            if stop.asked() {
                break;
            }
            self.import_stage(Stage::CopyingFiles { done, total });
            done += f.size;
            // Deleted meanwhile, or another message brought the same file.
            let Some(id) = wanted(f) else { continue };
            let bytes = if store.has_kept(&id) {
                None
            } else {
                let dir = self.inner.opts.data_dir.as_deref();
                if dir.and_then(free).is_some_and(|n| n < f.size.saturating_add(KEEP_FREE)) {
                    store.write(&[], true).map_err(full)?;
                    return Err(Refusal::NoSpace);
                }
                match backup.read(f) {
                    Ok(b) => Some(b),
                    Err(why) => {
                        tracing::debug!("signal backup: a file: {why:?}");
                        missing += 1;
                        continue;
                    }
                }
            };
            store.keep(&id, &f.target, bytes.as_deref()).map_err(full)?;
            {
                let mut e = self.inner.engine.lock().unwrap();
                if e.file_wanted(&f.target, f.place, &f.id).is_none() {
                    drop(e);
                    store.unkeep(&id, &f.target).map_err(full)?;
                    continue;
                }
                e.file_kept(&f.target, f.place, &id);
            }
            copied += 1;
            unsynced += f.size;
            if unsynced >= SYNC_EVERY {
                store.write(&[], true).map_err(full)?;
                unsynced = 0;
            }
            told.about(f.target.group);
        }
        store.write(&[], true).map_err(full)?;
        if stop.asked() { Err(Refusal::Cancelled) } else { Ok((copied, missing)) }
    }

    /// An attachment's file from an imported backup.
    pub(super) fn kept_file(&self, id: &str) -> Option<Vec<u8>> {
        self.inner.store.lock().unwrap().clone()?.kept(id)
    }
}
