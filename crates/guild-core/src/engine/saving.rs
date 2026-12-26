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
}

impl Engine {
    /// The last run saved everything up to here.
    pub(super) fn saved_before(&mut self, up_to: u64) {
        let s = &mut self.saving;
        s.saved = s.saved.max(up_to);
        s.taken = s.taken.max(up_to);
    }

    /// A copy of something the last run did save.
    pub(crate) fn has_saved(&self, id: u64) -> bool {
        id <= self.saving.saved
    }

    pub(crate) fn taken(&mut self, id: u64) {
        self.saving.taken = self.saving.taken.max(id);
    }

    /// Some of it is only in memory.
    pub(crate) fn unsaved(&self) -> bool {
        self.saving.taken > self.saving.saved
    }

    pub(crate) fn saved_up_to(&self) -> u64 {
        self.saving.saved
    }

    /// For the state file: all that a save now covers.
    pub(super) fn taken_so_far(&self) -> u64 {
        if self.saving.failed { self.saving.saved } else { self.saving.taken }
    }

    /// What the save being made covers, if that's more than the last did.
    pub(crate) fn to_save(&self) -> Option<u64> {
        (!self.saving.failed && self.unsaved()).then_some(self.saving.taken)
    }

    /// That save is on disk, or didn't get there.
    pub(crate) fn save_ended(&mut self, up_to: Option<u64>, on_disk: bool) {
        if !on_disk {
            self.saving.failed = true;
        } else if let Some(up_to) = up_to {
            self.saving.saved = self.saving.saved.max(up_to);
        }
    }

    /// From now on nothing notifies: an earlier run may have.
    pub(crate) fn set_quiet(&mut self, on: bool) {
        self.saving.quiet = on;
    }

    pub(crate) fn is_quiet(&self) -> bool {
        self.saving.quiet
    }
}

impl Command {
    /// It does something for someone to see, which an earlier run that got
    /// this may have done. (A followed post it hadn't passed on, our other
    /// devices do.) The rest only brings things up to date, and may be done
    /// twice.
    pub(crate) fn seen_by_someone(&self) -> bool {
        use Command::*;
        match self {
            Interaction(_) | AppInvite(_) | PostAppAnswer { .. } | ShowModal(_) | AutoModAct { .. } | Crosspost { .. } | Send { .. } => true,
            SendControl { .. }
            | SendChanges { .. }
            | SendSnapshot { .. }
            | FetchSnapshot { .. }
            | AnswerHistory { .. }
            | AdmitByCode { .. }
            | CrosspostChange { .. }
            | FetchHistory { .. }
            | React { .. }
            | Reconcile { .. }
            | FinishDeleting { .. }
            | RefreshListings { .. } => false,
        }
    }
}
