//! "Restore a backup?", asked between linking and the first start. Until
//! it's answered nothing is received (the backend only does once a client
//! takes what comes), and what Signal has for this device waits there. So
//! the question is on disk: an app that ends before the answer, or halfway
//! through a restore, asks again at its next start, whoever starts it, and
//! doesn't open on an empty history.

use std::io;
use std::path::{Path, PathBuf};

/// What an account that has started leaves here, any of these. Moving.kt
/// (`Moving.DATA`) goes by the same.
pub const DATA: [&str; 3] = ["guild-state.json.z", "guild-state.json", "messages.redb"];

/// Beside them, from before linking until the answer.
const ASKING: &str = "restore-question";
/// A restore's folder, until its files are in place...
const PART: &str = crate::at_rest::aside::RESTORING;
/// ...and in it, once the backup was read whole and checked.
const READY: &str = "ready";

/// Whether there's data of ours in `dir`: a backup can't go in.
pub fn has_data(dir: &Path) -> bool {
    DATA.iter().any(|n| crate::files::exists(dir.join(n)))
}

/// Linking begins, with `dir` empty: the question will come. If it can't be
/// noted, better not to link than to forget to ask.
pub fn will_ask(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let f = std::fs::File::create(dir.join(ASKING))?;
    f.sync_all()
}

/// An account is linked, about to start on `dir`: whether the question is
/// still to be answered. A restore cut short is finished or undone first.
pub fn still_asked(dir: &Path) -> io::Result<bool> {
    finish(dir)?;
    if !crate::files::exists(dir.join(ASKING)) {
        return Ok(false);
    }
    if has_data(dir) {
        // Restored, and ended before the answer was noted.
        answered(dir)?;
        return Ok(false);
    }
    Ok(true)
}

/// Answered: a client may start on `dir`.
pub fn answered(dir: &Path) -> io::Result<()> {
    match std::fs::remove_file(dir.join(ASKING)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A folder in `dir` to put a backup's files in first.
pub fn begin(dir: &Path) -> io::Result<PathBuf> {
    let part = dir.join(format!("{PART}{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&part)?;
    Ok(part)
}

/// All of the backup is in `part`, and checked: from here on it's finished,
/// not undone.
pub fn ready(part: &Path) -> io::Result<()> {
    let f = std::fs::File::create(part.join(READY))?;
    f.sync_all()
}

/// Put in place what a restore got ready, and clear away what it didn't.
pub fn finish(dir: &Path) -> io::Result<()> {
    let parts = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        d => d?.collect::<io::Result<Vec<_>>>()?,
    };
    for p in parts.into_iter().filter(|p| p.file_name().to_string_lossy().starts_with(PART)).map(|p| p.path()) {
        if crate::files::exists(p.join(READY)) {
            super::along::put(&p, dir)?;
            for name in DATA.iter().filter(|n| crate::files::exists(p.join(n))) {
                std::fs::rename(p.join(name), dir.join(name))?;
            }
        }
        std::fs::remove_dir_all(&p)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            Dir(std::env::temp_dir().join(format!("sg-restore-{}", uuid::Uuid::new_v4().simple())))
        }
        fn names(&self) -> Vec<String> {
            let mut n: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
            n.sort();
            n
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn asked_until_its_answered() {
        let d = Dir::new();
        assert!(!still_asked(&d.0).unwrap(), "an account from before this, or none");
        will_ask(&d.0).unwrap();
        assert!(!has_data(&d.0));
        for _ in 0..2 {
            assert!(still_asked(&d.0).unwrap());
        }
        answered(&d.0).unwrap();
        answered(&d.0).unwrap();
        assert!(!still_asked(&d.0).unwrap());
        assert!(d.names().is_empty());
    }

    /// The app ends at each step of a restore.
    #[test]
    fn a_restore_cut_short_is_undone_or_finished() {
        let d = Dir::new();
        will_ask(&d.0).unwrap();
        // While the backup was being read: as if it never began.
        let part = begin(&d.0).unwrap();
        std::fs::write(part.join("messages.redb"), "half").unwrap();
        assert!(still_asked(&d.0).unwrap());
        assert_eq!(d.names(), [ASKING]);
        // With one of its files in place and the other not yet.
        let part = begin(&d.0).unwrap();
        std::fs::write(part.join("messages.redb"), "whole").unwrap();
        std::fs::write(part.join("about.json"), "whose").unwrap();
        std::fs::create_dir_all(part.join("along/gifs")).unwrap();
        std::fs::write(part.join("along/gifs/b.gif"), "second").unwrap();
        std::fs::create_dir_all(d.0.join("gifs")).unwrap();
        std::fs::write(d.0.join("gifs/a.gif"), "first").unwrap();
        ready(&part).unwrap();
        std::fs::write(d.0.join("guild-state.json.z"), "whole").unwrap();
        assert!(!still_asked(&d.0).unwrap(), "restored: that was the answer");
        assert_eq!(d.names(), ["gifs", "guild-state.json.z", "messages.redb"]);
        assert_eq!(super::super::along::names(&d.0).unwrap(), ["gifs/a.gif", "gifs/b.gif"]);
    }
}
