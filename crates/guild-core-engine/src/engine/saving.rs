//! How far what the backend gave us is on our disk, so it can let go of its
//! copies ([`BackendEvent::Kept`], [`crate::backend::Backend::saved`]; see
//! docs/design/broken-sessions.md, "Until core has saved it").
//!
//! The mark is on our disk too, as the app can end between our save and the
//! backend letting go: what comes again then has all been taken in, whatever
//! has happened to it since. It goes with what it speaks for. Messages go to
//! the store in one transaction, and the mark with them. When the state file
//! is written as well, after that, the mark is only there: if the app ends
//! between the two, everything comes again, and the store knows its
//! messages.

use super::*;

#[derive(Default)]
pub(super) struct Saving {
    /// The last one taken in.
    taken: u64,
    /// The last one the backend was told of, or that the last run saved.
    saved: u64,
    /// A save failed: something up to `taken` may be nowhere but in the
    /// backend, so it's told no more, and gives it all again next time.
    failed: bool,
    /// An earlier run may have notified of what's being taken in now.
    quiet: bool,
    /// The store's mark is another install's still.
    anothers: bool,
}

impl Engine {
    /// The last run saved everything up to here.
    pub(super) fn saved_before(&mut self, up_to: u64) {
        let s = &mut self.saving;
        s.saved = s.saved.max(up_to);
        s.taken = s.taken.max(up_to);
    }

    /// A copy of something the last run did save.
    pub fn has_saved(&self, id: u64) -> bool {
        id <= self.saving.saved
    }

    /// A new one, never given before. The backend counts up and gives no
    /// number twice, so a mark past it is another install's (a backup's, from
    /// before those left it out): with it, a copy that came again would be
    /// taken for saved, and lost.
    pub fn new_one(&mut self, id: u64) {
        let s = &mut self.saving;
        if id <= s.saved {
            tracing::warn!(id, saved = s.saved, "the mark of what's saved is another install's: starting over");
            (s.saved, s.taken, s.anothers) = (id - 1, id - 1, true);
            // And in the state file, whose mark counts if it's the higher.
            self.state_dirty = true;
        }
    }

    /// The mark to put in the store in place of another install's, though
    /// the state file is written too.
    pub(super) fn our_mark(&mut self) -> Option<StoreOp> {
        std::mem::take(&mut self.saving.anothers).then_some(StoreOp::Saved { up_to: self.saving.saved })
    }

    pub fn taken(&mut self, id: u64) {
        self.saving.taken = self.saving.taken.max(id);
    }

    /// Some of it is only in memory.
    pub fn unsaved(&self) -> bool {
        self.saving.taken > self.saving.saved
    }

    pub fn saved_up_to(&self) -> u64 {
        self.saving.saved
    }

    /// For the state file: all that a save now covers.
    pub(super) fn taken_so_far(&self) -> u64 {
        if self.saving.failed { self.saving.saved } else { self.saving.taken }
    }

    /// What the save being made covers, if that's more than the last did.
    pub fn to_save(&self) -> Option<u64> {
        (!self.saving.failed && self.unsaved()).then_some(self.saving.taken)
    }

    /// That save is on disk, or didn't get there.
    pub fn save_ended(&mut self, up_to: Option<u64>, on_disk: bool) {
        if !on_disk {
            self.saving.failed = true;
        } else if let Some(up_to) = up_to {
            self.saving.saved = self.saving.saved.max(up_to);
        }
    }

    /// From now on nothing notifies: an earlier run may have.
    pub fn set_quiet(&mut self, on: bool) {
        self.saving.quiet = on;
    }

    pub fn is_quiet(&self) -> bool {
        self.saving.quiet
    }
}

impl Command {
    /// It does something for someone to see, which an earlier run that got
    /// this may have done. (A followed post it hadn't passed on, our other
    /// devices do.) The rest only brings things up to date, and may be done
    /// twice.
    pub fn seen_by_someone(&self) -> bool {
        use Command::*;
        match self {
            Interaction(_) | AppInvite(_) | PostAppAnswer { .. } | ShowModal(_) | AutoModAct { .. } | Crosspost { .. } | Send { .. } => true,
            SendControl { .. }
            | SendChanges { .. }
            | SendSnapshot { .. }
            | FetchSnapshot { .. }
            | AnswerHistory { .. }
            | AdmitByCode { .. }
            | AnswerFiles { .. }
            | TakeFiles { .. }
            | TakePhoneFiles { .. }
            | CrosspostChange { .. }
            | FetchHistory { .. }
            | React { .. }
            | Reconcile { .. }
            | FinishDeleting { .. }
            | RefreshListings { .. } => false,
        }
    }
}
