//! sigcord isn't Signal's, said in the apps. The README, the website and
//! the store listings say it too; the apps say it where somebody decides to
//! link an account (the first screen: [`INDEPENDENT`]) and where they look
//! up what sigcord is (About & licences: [`full`]). One text, so no app says
//! more or less than another.

use serde::Serialize;

/// The first screen's line.
pub const INDEPENDENT: &str = "sigcord is an independent project. It isn't made, endorsed or supported by Signal.";

/// Whose name it is, as the store listings have it
/// (docs/release/play-listing/full-description.txt).
pub const TRADEMARK: &str =
    "\"Signal\" is a trademark of Signal Messenger LLC and the Signal Technology Foundation, used here only to say what sigcord works with.";

/// About's: both.
pub fn full() -> String {
    format!("{INDEPENDENT} {TRADEMARK}")
}

/// Both forms, for the phone (`sg_pure`'s `independence`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Independence {
    pub short: &'static str,
    pub full: String,
}

pub fn words() -> Independence {
    Independence { short: INDEPENDENT, full: full() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The listings and the apps name the same owners and end the same way.
    #[test]
    fn as_the_store_listing_says_it() {
        let listing = include_str!("../../../docs/release/play-listing/full-description.txt");
        for said in ["sigcord is an independent project. It isn't", "Signal Messenger LLC", "Signal Technology Foundation", "used here only to say what sigcord works with."] {
            assert!(listing.contains(said), "the listing: {said}");
            assert!(full().contains(said), "the apps: {said}");
        }
    }
}
