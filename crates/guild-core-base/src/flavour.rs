//! Which build this is, by who hands it out, and what that changes in the
//! apps (docs/release/google-play.md, Two builds; docs/release/apple.md).
//! A store updates its own builds and allows no other way, so they have no
//! updater and never join the update group; and its reviewers have no
//! Signal account to link, so the demo is offered on the first screen.
//! Everything else is the same app.
//!
//! What the switch can't do, each app's build does: leave the updater's
//! code out (Android's `src/play`, the desktop's `updates/none.rs`) and the
//! update group's link (scripts/store_check.py, which also looks for both in
//! the finished build).

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    /// From us: the update group's APK, IPA and zips, and a build from the
    /// source.
    Direct,
    /// Google Play's.
    Play,
    /// Apple's App Store and TestFlight, iPhone and Mac.
    AppStore,
}

impl Flavour {
    /// The name a build is given: Android's product flavour, or the phone's
    /// SG_FLAVOUR on iOS. None is ours. One we don't know is taken for a
    /// store's: better no updater where there could be one than one where
    /// there mustn't be.
    pub fn parse(name: &str) -> Flavour {
        match name {
            "" | "direct" => Flavour::Direct,
            "play" => Flavour::Play,
            _ => Flavour::AppStore,
        }
    }

    pub const fn is_store(self) -> bool {
        !matches!(self, Flavour::Direct)
    }

    /// `release`: as people get it, not a development build.
    pub const fn shows(self, release: bool) -> Shows {
        Shows {
            updates: !self.is_store(),
            demo: if !release {
                Demo::First
            } else if self.is_store() {
                Demo::Second
            } else {
                Demo::No
            },
            demo_note: DEMO_NOTE,
        }
    }
}

/// Whether the first screen offers the demo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Demo {
    /// Before linking: development builds.
    First,
    /// Under linking, with [`DEMO_NOTE`]: a store's.
    Second,
    No,
}

/// Under the demo's button, for somebody who doesn't know what it is.
pub const DEMO_NOTE: &str = "No Signal account needed: made-up servers and friends, and nothing leaves this device.";

/// What this build's app shows that another's doesn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Shows {
    /// It may update itself, or say there's a newer one: join the update
    /// group, and show the updates' banner, notification and setting.
    pub updates: bool,
    pub demo: Demo,
    pub demo_note: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ours_updates_itself() {
        for release in [false, true] {
            assert!(Flavour::parse("").shows(release).updates);
            assert!(Flavour::parse("direct").shows(release).updates);
            for store in ["play", "app-store", "something new"] {
                assert!(!Flavour::parse(store).shows(release).updates, "{store}");
            }
        }
    }

    #[test]
    fn a_reviewer_gets_into_the_demo() {
        assert_eq!(Flavour::Direct.shows(true).demo, Demo::No, "people link");
        assert_eq!(Flavour::Play.shows(true).demo, Demo::Second);
        assert_eq!(Flavour::AppStore.shows(true).demo, Demo::Second);
        assert_eq!(Flavour::Direct.shows(false).demo, Demo::First);
    }
}
