//! What making an encrypted backup says, and putting one back right after
//! linking, on the phones and on a computer (see DESIGN.md, Shared logic).
//! Each app had its own: "Skip" here was "Start fresh instead" there, and
//! only the phone said that the key isn't shown again, and that a backup
//! goes back into the same account. The file, and why one won't open, are
//! backup.rs's.

use crate::admin_view::Confirm;
use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

/// Everything that depends on nothing.
#[derive(Serialize)]
pub struct Words {
    // Making one.
    pub create: Word,
    pub about: Word,
    pub make: Word,
    pub making: Word,
    /// Over the key, shown this once.
    pub your_key: Word,
    pub key_warning: Word,
    pub copy_key: Word,
    pub key_copied: Word,
    pub key_saved: Word,
    // A phone's: a backup's ways off it, and those still there.
    pub save_copy: Word,
    pub saving: Word,
    pub saved: Word,
    pub not_saved: Word,
    pub share: Word,
    pub not_shared: Word,
    pub kept: Word,
    pub delete: Word,
    // Putting one back.
    pub restore_title: Word,
    pub linked: Word,
    pub about_restoring: Word,
    pub pick: Word,
    pub a_file: Word,
    pub key: Word,
    pub which_key: Word,
    pub restore: Word,
    pub fresh: Word,
}

pub const WORDS: Words = Words {
    create: word!("Create backup"),
    about: word!("A backup holds your servers, settings and message history, encrypted with a new recovery key. Signal’s own keys aren’t in it: to restore, link this app to the same Signal account again and pick the backup."),
    make: word!("Create", in "a button: makes a backup"),
    making: word!("Encrypting your backup…"),
    your_key: word!("Your recovery key", in "over the key that opens the backup just made"),
    key_warning: word!("This key is the only way to open the backup. It isn’t kept anywhere and won’t be shown again: save it in a password manager or write it down."),
    copy_key: word!("Copy Key", in "a button: copies a backup's recovery key"),
    key_copied: word!("Recovery key copied."),
    key_saved: word!("I’ve saved the key", in "a button: closes what shows a backup's recovery key, which isn't shown again"),
    save_copy: word!("Save a copy", in "a button: puts the backup in a folder you choose"),
    saving: word!("Saving…", in "on a button, while the backup is copied"),
    saved: word!("Saved a copy.", in "after a button: the backup is in the folder chosen"),
    not_saved: word!("Couldn’t save a copy there. Is there room for it?"),
    share: word!("Share", in "a button: gives the backup to another app"),
    not_shared: word!("Couldn’t share it.", in "under a backup"),
    kept: word!("Still in this app’s storage. Each opens only with its own recovery key.", in "over the backups made before"),
    delete: crate::asks::DELETE,
    restore_title: word!("Restore a backup?", in "a page's title, just after linking"),
    linked: word!("Linked!", in "just after sigcord was linked to your Signal account"),
    about_restoring: word!("If you made a backup in sigcord before, restore it now to get your servers, settings and message history back. It has to be from this same Signal account. You can only do this now, before the app starts."),
    pick: word!("Pick the backup file"),
    a_file: word!("A .sgbackup file", in "under: Pick the backup file"),
    key: word!("Recovery key", in "over the box it's typed in, and over the key of a backup just made"),
    which_key: word!("The key shown when the backup was made", in "in the empty box for a recovery key"),
    restore: word!("Restore and continue", in "a button: puts the backup back, and sigcord starts"),
    fresh: word!("Start fresh instead", in "a button: sigcord starts without a backup"),
};

/// Under the key: where the backup is now ("sigcord-2026-12-14.sgbackup",
/// among the app's own files).
pub fn in_storage(file: &str) -> String {
    tr!("Your backup is {file}, in this app’s storage, which goes if the app or the phone does. Put a copy somewhere else.")
}

/// Asked before one that's still on the phone is deleted.
pub fn delete_confirm(file: &str) -> Confirm {
    Confirm {
        title: tr!("Delete this backup?").into(),
        body: tr!("{file} goes from this phone. Copies you’ve put somewhere else stay."),
        action: WORDS.delete.text().into(),
        danger: true,
        reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use serde_json::json;

    #[test]
    fn in_english() {
        assert!(WORDS.key_warning.text().contains("won’t be shown again"));
        assert_eq!(WORDS.delete.text(), "Delete");
        assert!(in_storage("a.sgbackup").starts_with("Your backup is a.sgbackup, in this app’s storage"));
        assert_eq!(delete_confirm("a.sgbackup").body, "a.sgbackup goes from this phone. Copies you’ve put somewhere else stay.");
        assert!(delete_confirm("a.sgbackup").danger, "it can't be undone");
    }

    #[test]
    fn made_up() {
        assert_eq!(all_whole(|| json!(WORDS)), 26);
        assert_eq!(all_whole(|| json!([in_storage("a.sgbackup"), delete_confirm("a.sgbackup")])), 4);
    }
}
