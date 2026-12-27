//! Our servers' order and folders (see DESIGN.md, Server folders): what
//! the apps' rails draw and do, and telling our other devices of it.

use super::*;
use crate::server_folders::{Item, MenuRow, Op, RailItem, Settings, Side};

/// Save-loop ticks before trying again when our other devices couldn't be
/// told, doubling each time up to the second.
const AGAIN: (u32, u32) = (20, 2400);

#[derive(Default)]
pub(super) struct Telling {
    /// Changed since the last tick: more may be on its way.
    fresh: bool,
    busy: bool,
    misses: u32,
    /// Ticks to wait.
    wait: u32,
}

impl Client {
    /// What's below Home on the rail, top to bottom.
    /// [`Client::servers`] goes in the same order.
    pub fn rail(&self) -> Vec<RailItem> {
        self.inner.engine.lock().unwrap().rail()
    }

    /// The rows that arrange `item`, for its menu: all that dragging does.
    pub fn rail_menu(&self, item: &Item) -> Vec<MenuRow> {
        self.inner.engine.lock().unwrap().rail_menu(item)
    }

    /// What dropping `item` on `target` does, `y` of the way down it
    /// (0 to 1): None, it can't go there.
    pub fn drop_side(&self, item: &Item, target: &Item, y: f32) -> Option<Side> {
        self.inner.engine.lock().unwrap().drop_side(item, target, y)
    }

    /// Arrange the servers. The folder that made, if it did.
    pub fn arrange(&self, op: &Op) -> CResult<Option<String>> {
        let (made, moved) = self.inner.engine.lock().unwrap().arrange(op).map_err(|e| ClientError::Invalid(e.into()))?;
        if moved {
            self.inner.folders.lock().unwrap().fresh = true;
            self.emit(vec![Change::Servers]);
        }
        Ok(made)
    }

    pub fn folder_settings(&self, id: &str) -> Option<Settings> {
        self.inner.engine.lock().unwrap().folder_settings(id)
    }

    /// Open or close a folder, on this device.
    pub fn open_folder(&self, id: &str, open: bool) {
        if self.inner.engine.lock().unwrap().open_folder(id, open) {
            self.emit(vec![Change::Servers]);
        }
    }

    /// Mark Folder As Read: each of its servers, as their own menu does.
    pub fn mark_folder_read(&self, id: &str) -> usize {
        let servers = self.inner.engine.lock().unwrap().folder_servers(id);
        servers.iter().map(|s| self.mark_server_read(s)).sum()
    }

    /// Tell our other devices what changed, once a tick has gone by with
    /// nothing more, so a lot of moving about goes as one message. The save
    /// loop calls this every tick; what isn't told is kept, for after a
    /// restart too.
    pub(super) fn tell_folders(&self) {
        let told = {
            let e = self.inner.engine.lock().unwrap();
            e.folders_to_tell().filter(|_| e.is_connected())
        };
        let Some(told) = told else { return };
        {
            let mut t = self.inner.folders.lock().unwrap();
            t.wait = t.wait.saturating_sub(1);
            if std::mem::take(&mut t.fresh) || t.busy || t.wait > 0 {
                return;
            }
            t.busy = true;
        }
        let c = self.clone();
        self.inner.rt.spawn(async move {
            let done = c.inner.backend.send_app_payload_as(&c.me(), crate::server_folders::encode(&told), crate::backend::Carry::Quiet).await;
            let tell_again = match done {
                Ok(()) => false,
                // Nothing to tell them with: it's this device's alone.
                Err(BackendError::Unsupported(_)) => false,
                Err(e) => {
                    tracing::info!("server folders: our other devices weren't told yet: {e}");
                    true
                }
            };
            if !tell_again {
                c.inner.engine.lock().unwrap().folders_told(&told);
            }
            let mut t = c.inner.folders.lock().unwrap();
            t.busy = false;
            t.misses = if tell_again { t.misses + 1 } else { 0 };
            t.wait = if tell_again { (AGAIN.0 << (t.misses - 1).min(16)).min(AGAIN.1) } else { 0 };
        });
    }

    /// Another of our devices tells us what it knows.
    pub(super) fn folders_payload(&self, e: &mut Engine, from: &Aci, bytes: &[u8]) -> Vec<Change> {
        if from != e.me() {
            return vec![];
        }
        match crate::server_folders::decode(bytes) {
            Some(theirs) => e.folders_heard(&theirs),
            None => {
                tracing::info!("server folders: couldn't read what another of our devices sent");
                vec![]
            }
        }
    }
}
