//! What's said of a new version: the card on a computer, the bar over the
//! chat on a phone (docs/design/updates.md). One title for both: the card
//! had "sigcord 1.2 is available", the bar "Update available: 1.2", and
//! putting it off was "Later" and "Not now". What an update's checks found
//! wrong, and why one waits, are for the log, in English.

use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

pub const LATER: Word = word!("Later", in "a button: puts an update, or moving to the new sigcord, off");
pub const TRY_AGAIN: Word = word!("Try again", in "a button");
pub const INSTALL_BY_ITSELF: Word = word!("Install updates automatically");

/// "Update available: 1.2".
pub fn available(version: &str) -> String {
    tr!("Update available: {version}")
}

/// The bar over a phone's chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Bar {
    pub line: String,
    /// Its button; None while there's only waiting.
    pub action: Option<Word>,
}

/// How far `version` is, by the phone's word for it (updates.dart's phase).
/// `site`: an iPhone gets it from a page there. `why`: what went wrong.
pub fn bar(phase: &str, version: &str, site: Option<&str>, why: Option<&str>) -> Bar {
    const INSTALL: Word = word!("Install", in "a button: an update");
    const NOW: Word = word!("Install now", in "a button: an update that would install by itself later");
    const SHOW_ME: Word = word!("Show me", in "a button: how to move to the new sigcord");
    let (line, action) = match phase {
        "downloading" => (tr!("Downloading {version}…", in "an update"), None),
        "checking" => (tr!("Checking {version}…", in "an update, once it's downloaded"), None),
        "installing" => (tr!("Installing {version}…", in "an update"), None),
        "permission" => (ALLOW.text().into(), Some(INSTALL)),
        "confirming" => (tr!("Confirm on Android’s screen to update to {version}."), Some(INSTALL)),
        "ready" => (tr!("sigcord {version} installs by itself when you’re not using the app."), Some(NOW)),
        "move" => (tr!("sigcord {version} is a new app. Move to it, with your servers and history."), Some(SHOW_ME)),
        "failed" => (why.map_or_else(|| tr!("The update didn’t install.").into(), str::to_string), Some(TRY_AGAIN)),
        _ => match site {
            Some(site) => (tr!("sigcord {version} is available: install it from {site}"), Some(INSTALL)),
            None => (available(version), Some(INSTALL)),
        },
    };
    Bar { line, action }
}

// For translators: “Install unknown apps” as Android's settings call it in
// your language.
pub const ALLOW: Word = word!("Allow “Install unknown apps” for sigcord, then come back here.");

/// What went wrong with one, by what was tried: "install" (Android's
/// reason, if it gave one), "download", "open" (its page), "allow"
/// (installing isn't allowed yet) or "none" (this device has no updater).
pub fn failed(what: &str, name: &str, why: Option<&str>) -> String {
    let why = why.map(str::trim).filter(|w| !w.is_empty());
    match (what, why) {
        ("download", why) => tr!("Couldn’t download {version}: {why}", in "an update", version = name, why = why.unwrap_or_default()),
        ("open", _) => tr!("Couldn’t open {link}", in "the page an update is installed from", link = name),
        // For translators: “Install unknown apps” as Android's settings
        // call it in your language.
        ("allow", _) => tr!("Allow “Install unknown apps” for sigcord in Android’s settings, then try again.").into(),
        ("none", _) => tr!("This device can’t install updates.").into(),
        (_, Some(why)) => lang::ended(&tr!("Android didn’t install it: {why}", in "an update, and what Android says")),
        (_, None) => tr!("Android didn’t install it.", in "an update").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use serde_json::json;

    const PHASES: [&str; 9] = ["downloading", "checking", "installing", "permission", "confirming", "ready", "move", "failed", "idle"];

    #[test]
    fn in_english() {
        let said = |phase, site, why| bar(phase, "1.2", site, why);
        assert_eq!(said("idle", None, None).line, "Update available: 1.2");
        assert_eq!(said("idle", Some("example.org"), None).line, "sigcord 1.2 is available: install it from example.org");
        assert_eq!(said("ready", None, None).action.unwrap().text(), "Install now");
        assert_eq!((said("failed", None, None).line.as_str(), said("failed", None, Some("No room.")).line.as_str()), ("The update didn’t install.", "No room."));
        assert_eq!(said("installing", None, None).action, None, "nothing to press while it goes in");
        assert_eq!(failed("install", "1.2", Some("no space left")), "Android didn’t install it: no space left.");
        assert_eq!(failed("install", "1.2", Some(" ")), "Android didn’t install it.");
        assert_eq!(failed("download", "1.2", Some("offline")), "Couldn’t download 1.2: offline");
        assert_eq!(failed("open", "https://example.org/i", None), "Couldn’t open https://example.org/i");
    }

    #[test]
    fn made_up() {
        assert_eq!(all_whole(|| json!(PHASES.map(|p| bar(p, "1.2", None, None)))), 15);
        assert_eq!(all_whole(|| json!(["download", "open", "allow", "none", "install"].map(|w| failed(w, "1.2", None)))), 5);
        assert_eq!(all_whole(|| json!([LATER, INSTALL_BY_ITSELF, bar("idle", "1.2", Some("example.org"), None).line])), 3);
    }
}
