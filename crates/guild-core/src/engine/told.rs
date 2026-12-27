//! Whether our other devices know what we do of something they share with
//! us: our servers' folders (`engine/server_folders.rs`), notification
//! profiles (`engine/notify_profiles.rs`).

use super::*;

/// How long till a device with something to share asks the others again,
/// though it has had no reason to: a message one of them never got (Signal
/// drops them after a month and a half) is made up for within a week.
const ASK_AGAIN_MS: u64 = 7 * 24 * 3600 * 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    /// Our other devices haven't been told what we know.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) untold: bool,
    /// The install that last told them, and when. Another (a restored
    /// backup), or none (just linked): it asks, by telling them what it has.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    told_by: String,
    #[serde(default)]
    told_at: u64,
}

impl Told {
    /// Whether to tell them now. `nothing`: we've nothing of it.
    pub(super) fn due(&self, device: Option<&str>, nothing: bool, now: u64) -> bool {
        self.untold || self.told_by != device.unwrap_or_default() || (!nothing && now.saturating_sub(self.told_at) > ASK_AGAIN_MS)
    }

    /// They've been told, or can't be. `all`: nothing changed meanwhile.
    pub(super) fn told(&mut self, all: bool, device: Option<&str>, now: u64) {
        self.untold &= !all;
        (self.told_by, self.told_at) = (device.unwrap_or_default().into(), now);
    }

    /// Linked again: what they said meanwhile never came.
    pub(super) fn ask(&mut self) {
        self.told_by.clear();
    }
}
