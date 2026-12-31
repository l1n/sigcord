//! What an account keeps, by name, and another account's set aside.

use std::path::Path;

/// What [`set_aside`]'s folders are called, before the time. `moving`
/// encrypts what's in them too.
pub(crate) const OTHER_ACCOUNT: &str = "other-account-";

/// What a restore's folders are called, before their id, until their files
/// are in place (guild-core-signal's linking/restore.rs).
pub const RESTORING: &str = "restore-part-";

/// What of ours an account keeps in its folder, by name: on a computer the
/// backend's own files are in there too. The last two hold copies for a
/// player, gone at the next start.
pub fn kept() -> Vec<&'static str> {
    super::WHOLE.into_iter().chain(super::FOLDERS).chain(["messages.redb", "view-once", "play"]).collect()
}

/// Another account was linked than the one whose data is in `dir`: its
/// files go to a folder of their own in there, and this one starts empty.
/// Nothing is deleted: it may have been a slip.
pub fn set_aside(dir: &Path) {
    let aside = dir.join(format!("{OTHER_ACCOUNT}{}", crate::now_ms()));
    tracing::warn!("another account was linked; the last one's data is set aside in {}", aside.display());
    if let Err(e) = std::fs::create_dir_all(&aside) {
        tracing::error!("could not set the last account's data aside: {e}");
    }
    for name in kept() {
        match std::fs::rename(dir.join(name), aside.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => tracing::error!("could not set the last account's {name} aside: {e}"),
            _ => {}
        }
    }
}
