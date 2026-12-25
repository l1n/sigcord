//! Signal's own backup, made up: the folder is a real one, looked at as any
//! (backup_import.rs), but what's in it is what a test or the demo says.

use super::*;
use crate::backup_import::{snapshots, BackupFile, FileMiss, Folder, OpenBackup, RecoveryKey, Refusal, Stop};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

/// What an account's backup holds.
#[derive(Clone, Default)]
pub struct MadeUpBackup {
    /// The key that opens it.
    pub key: String,
    /// The key from linking opens it too.
    pub key_known: bool,
    pub events: Vec<BackendEvent>,
    /// `None`: missing from the folder.
    pub files: Vec<(BackupFile, Option<Vec<u8>>)>,
    /// Between events, so that there's something to see, or to stop.
    pub pace: Duration,
}

impl MockNetwork {
    pub fn set_signal_backup(&self, of: &MockBackend, b: MadeUpBackup) {
        self.net.lock().unwrap().signal_backups.insert(of.me.clone(), b);
    }
}

pub(super) async fn open(b: &MockBackend, folder: Arc<dyn Folder>, key: Option<RecoveryKey>, stop: Stop) -> Result<Arc<dyn OpenBackup>, Refusal> {
    snapshots(&*folder)?;
    let have = b.net.net.lock().unwrap().signal_backups.get(&b.me).cloned().ok_or(Refusal::OtherAccount)?;
    tokio::time::sleep(have.pace).await;
    if stop.asked() {
        return Err(Refusal::Cancelled);
    }
    match key {
        None if have.key_known => {}
        None => return Err(Refusal::NeedsKey { wrong: false }),
        Some(k) if k.as_str() == have.key => {}
        Some(_) => return Err(Refusal::NeedsKey { wrong: true }),
    }
    Ok(Arc::new(Opened(have)))
}

struct Opened(MadeUpBackup);

#[async_trait]
impl OpenBackup for Opened {
    async fn messages(&self, to: UnboundedSender<BackendEvent>, stop: Stop) -> Result<(), Refusal> {
        let total = self.0.events.len() as u64;
        for (n, ev) in self.0.events.iter().enumerate() {
            if stop.asked() {
                return Err(Refusal::Cancelled);
            }
            let _ = to.send(ev.clone());
            let _ = to.send(BackendEvent::HistoryTransfer { status: TransferStatus::Adding { done: n as u64 + 1, total } });
            tokio::time::sleep(self.0.pace).await;
        }
        Ok(())
    }

    fn files(&self) -> Vec<BackupFile> {
        self.0.files.iter().map(|(f, _)| f.clone()).collect()
    }

    fn read(&self, file: &BackupFile) -> Result<Vec<u8>, FileMiss> {
        let f = self.0.files.iter().find(|(f, _)| f.target == file.target && f.place == file.place);
        f.and_then(|(_, b)| b.clone()).ok_or(FileMiss::Gone)
    }
}
