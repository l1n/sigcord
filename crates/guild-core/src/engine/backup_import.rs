//! What importing Signal's own backup asks of the engine
//! (docs/design/signal-backup-import.md). Its messages go the way a phone's
//! history does (engine/late_history.rs); here is how far it is, and which
//! of its files belong to messages we have.

use super::*;
use crate::backup_import::{file_at, Refusal, NEVER_CAME};
use crate::history_progress::Stage;

impl Engine {
    /// Another history is on its way in.
    pub(crate) fn history_busy(&self) -> bool {
        self.late.running
    }

    pub(crate) fn import_began(&mut self) {
        self.late.importing = true;
        self.late.added = 0;
        self.state_dirty = true;
    }

    /// Messages added since it began.
    pub(crate) fn import_added(&self) -> u64 {
        self.late.added
    }

    pub(crate) fn import_at(&mut self, stage: Stage) -> Vec<Change> {
        if stage.ended() {
            self.late.importing = false;
            self.state_dirty = true;
        }
        self.progress.stage = Some(stage);
        self.progress_news().into_iter().collect()
    }

    /// The app closed during one: say so until it's dismissed or done again.
    pub(super) fn import_cut_short(&mut self) {
        if std::mem::take(&mut self.late.importing) {
            self.progress.stage = Some(Stage::ImportStopped(Refusal::Interrupted.into()));
            self.state_dirty = true;
        }
    }

    /// A 1:1 chat's timer from before; one deleted here stays deleted.
    pub(super) fn timer_before(&mut self, peer: &Aci, timer: Option<u32>) -> Vec<Change> {
        let Some(g) = dm_group(peer) else { return vec![] };
        if !self.groups.contains_key(&g) && self.was_cleared(&g) {
            return vec![];
        }
        self.ensure_dm(&g);
        if let Some(i) = self.groups.get_mut(&g) {
            i.disappearing_timer = timer.filter(|t| *t > 0);
        }
        self.state_dirty = true;
        vec![Change::Channels { server: HOME.into() }]
    }

    /// The id to keep a backup's file under, if the message is here and has
    /// it: the attachment's own, or the backup's if ours names no file.
    pub(crate) fn file_wanted(&self, target: &MessageRef, place: usize, id: &str) -> Option<String> {
        let m = self.lookup(target).filter(|m| !m.deleted && !m.view_once)?;
        let ours = &file_at(&m, place)?.id;
        Some(if ours.starts_with(NEVER_CAME) { id.into() } else { ours.clone() })
    }

    /// It's on our disk under that id, which the attachment now has.
    pub(crate) fn file_kept(&mut self, target: &MessageRef, place: usize, id: &str) {
        let m = self.lookup(target);
        if m.and_then(|m| Some(file_at(&m, place)?.id != id)).unwrap_or(false) {
            self.patch_message(target, Patch::FileId { place, id: id.into() });
        }
    }
}
