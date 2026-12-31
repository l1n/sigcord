//! Mute and Deafen, as Discord's buttons have them, in one place for every
//! app: deafening silences the call for us and turns our microphone off
//! too; undeafening gives the microphone back as it was before (still
//! muted if we'd muted first). Pressing Mute while deafened undeafens us as
//! well, as Discord does.

/// Our microphone and hearing in the call we're in. Each call starts with
/// both on (a stage's audience: muted).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MuteState {
    /// Our own mute: what the microphone goes back to on undeafening.
    muted: bool,
    deafened: bool,
}

impl MuteState {
    pub fn new(muted: bool) -> MuteState {
        MuteState { muted, deafened: false }
    }

    /// The microphone is off: muted, or deafened.
    pub fn mic_off(&self) -> bool {
        self.muted || self.deafened
    }

    /// Our own mute, under any deafen (what undeafening goes back to).
    pub fn muted(&self) -> bool {
        self.muted
    }

    /// We hear nothing of the call.
    pub fn deafened(&self) -> bool {
        self.deafened
    }

    /// Mute or unmute. Unmuting while deafened undeafens too; muting while
    /// deafened (a moderator asked us to) holds for after.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if !muted {
            self.deafened = false;
        }
    }

    /// The Mute button: the microphone off if it's on, else on again (and
    /// hearing, if we were deafened).
    pub fn toggle_mute(&mut self) {
        self.set_muted(!self.mic_off());
    }

    pub fn set_deafened(&mut self, deafened: bool) {
        self.deafened = deafened;
    }

    /// The Deafen button.
    pub fn toggle_deafen(&mut self) {
        self.deafened = !self.deafened;
    }

    /// What a call engine needs telling, going from `self` to `next`: the
    /// microphone (`set_muted`) and hearing (`set_deafened`), each only if
    /// it changed.
    pub fn changes(&self, next: &MuteState) -> (Option<bool>, Option<bool>) {
        let mic = (self.mic_off() != next.mic_off()).then_some(next.mic_off());
        let ears = (self.deafened != next.deafened).then_some(next.deafened);
        (mic, ears)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deafening_mutes_and_undeafening_gives_the_microphone_back() {
        let mut s = MuteState::default();
        assert!(!s.mic_off() && !s.deafened());
        s.toggle_deafen();
        assert!(s.deafened() && s.mic_off(), "deafened is muted too");
        assert!(!s.muted(), "but our own mute is as it was");
        s.toggle_deafen();
        assert!(!s.deafened() && !s.mic_off(), "talking again");
    }

    #[test]
    fn muted_before_deafening_stays_muted_after() {
        let mut s = MuteState::default();
        s.toggle_mute();
        s.toggle_deafen();
        assert!(s.mic_off() && s.deafened());
        s.toggle_deafen();
        assert!(!s.deafened());
        assert!(s.mic_off(), "still muted, as before deafening");
    }

    #[test]
    fn unmuting_while_deafened_undeafens_too() {
        for muted_first in [false, true] {
            let mut s = MuteState::new(muted_first);
            s.toggle_deafen();
            s.toggle_mute();
            assert!(!s.deafened() && !s.mic_off(), "muted first: {muted_first}");
        }
    }

    #[test]
    fn muted_by_someone_while_deafened_holds_after() {
        let mut s = MuteState::default();
        s.set_deafened(true);
        s.set_muted(true);
        assert!(s.deafened(), "a mute doesn't undeafen");
        s.set_deafened(false);
        assert!(s.mic_off(), "the mute they asked for holds");
    }

    #[test]
    fn a_stage_audience_starts_muted() {
        let s = MuteState::new(true);
        assert!(s.mic_off() && s.muted() && !s.deafened());
    }

    #[test]
    fn the_engine_hears_only_what_changed() {
        let quiet = MuteState::default();
        let mut deaf = quiet;
        deaf.toggle_deafen();
        assert_eq!(quiet.changes(&deaf), (Some(true), Some(true)));
        assert_eq!(deaf.changes(&quiet), (Some(false), Some(false)));
        // Muted first: deafening leaves the microphone alone.
        let muted = MuteState::new(true);
        let mut both = muted;
        both.toggle_deafen();
        assert_eq!(muted.changes(&both), (None, Some(true)));
        assert_eq!(both.changes(&muted), (None, Some(false)));
        assert_eq!(quiet.changes(&quiet), (None, None));
    }
}
