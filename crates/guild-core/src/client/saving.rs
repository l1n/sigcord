//! Taking in what the backend keeps until it's on our disk
//! ([`BackendEvent::Kept`]), and telling it so (engine/saving.rs).

use super::*;

impl Client {
    /// One event, with what it calls for added to `changes` and `cmds`.
    /// Whether it was given again, so is best saved at once.
    pub(super) fn take_in(&self, e: &mut Engine, ev: BackendEvent, changes: &mut Vec<Change>, cmds: &mut Vec<Command>) -> bool {
        let BackendEvent::Kept { id, again, told, events } = ev else {
            self.take_one(e, ev, changes, cmds);
            return false;
        };
        // Saved, but the last run ended before the backend heard: the next
        // save tells it.
        if again && e.has_saved(id) {
            self.inner.backend.saved(id);
            return false;
        }
        if !again && id > 0 {
            e.new_one(id);
        }
        let quiet = again && told;
        e.set_quiet(quiet);
        for ev in events {
            // A call that went on without us, or rang already.
            if quiet && matches!(ev, BackendEvent::CallSignal { .. }) {
                continue;
            }
            let mut new = vec![];
            self.take_one(e, ev, changes, &mut new);
            cmds.extend(new.into_iter().filter(|c| !quiet || !c.seen_by_someone()));
        }
        e.set_quiet(false);
        e.taken(id);
        again
    }

    fn take_one(&self, e: &mut Engine, ev: BackendEvent, changes: &mut Vec<Change>, cmds: &mut Vec<Command>) {
        if matches!(ev, BackendEvent::StorageChanged) {
            self.inner.chats_changed.notify_one();
        }
        if matches!(ev, BackendEvent::Connection { connected: true }) {
            self.inner.cdn.retry_now();
            self.unfinished_soon();
            self.repair_soon();
        }
        self.profile_event(e, &ev);
        if let BackendEvent::ChatStyles { styles } = &ev {
            self.signals_wallpapers(styles.photos.clone());
        }
        if let BackendEvent::AppPayload { from, bytes, .. } = &ev {
            if crate::server_folders::is_folders(bytes) {
                changes.extend(self.folders_payload(e, from, bytes));
                return;
            }
            if crate::notify_profiles::is_profiles(bytes) {
                changes.extend(self.profiles_payload(e, from, bytes));
                return;
            }
        }
        if let Some(ev) = self.call_signal(e, ev) {
            let (c, k) = e.handle(ev);
            changes.extend(c);
            cmds.extend(k);
        }
    }

    /// With no data folder nothing is ever saved, so what's taken in is all
    /// there'll be.
    pub(super) fn saved_in_memory(&self, e: &mut Engine) {
        if self.inner.opts.data_dir.is_none() {
            if let Some(up_to) = e.to_save() {
                e.save_ended(Some(up_to), true);
                self.inner.backend.saved(up_to);
            }
        }
    }

    /// Something of what's come since the last save was just read: saved at
    /// once, or it would come again unread if the app ended now.
    pub(super) fn save_what_was_read(&self) {
        if self.inner.engine.lock().unwrap().unsaved() {
            self.inner.save_soon.notify_one();
        }
    }
}
