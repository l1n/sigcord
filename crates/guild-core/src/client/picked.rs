//! The app's own copies of what's picked, pasted or shared to be sent (see
//! docs/design/sending-files.md, Our own copy of the files). A picker's
//! file may go away at any time, so the app keeps a copy, in a folder of
//! its own, while it waits above the composer. It was left there once its
//! message had gone, for good, with where the photo was taken still in it.
//!
//! Told of that folder ([`Client::picked_in`]), we take a file in it with
//! the message it goes with, as one made for the message (a fetched GIF):
//! the outbox moves it in, and it's gone once it's sent or deleted. Until
//! then it's the app's: a refusal queues nothing and leaves it where it
//! is, to wait again. What went with no message (a profile's photo, one
//! taken off the composer, all that earlier versions left) is cleared at
//! the next start.

use super::*;
use std::path::Path;
use std::sync::OnceLock;
use std::time::SystemTime;

/// What was written this shortly before the app opened stays: a share from
/// another app may be coming in as we open, and wait for its chat to be
/// chosen.
const RECENT: Duration = Duration::from_secs(3600);

/// When the app first said where its picked files are. A client started
/// later (linked again) clears nothing newer: it may wait above a composer.
static OPENED: OnceLock<SystemTime> = OnceLock::new();

impl Client {
    /// The app copies picked files into `dir`, which holds nothing else:
    /// call it as the client starts. What an earlier run left there is
    /// cleared, on a thread of its own, but for what a message kept from
    /// then still needs. So are the pictures earlier versions pasted into
    /// `pasted_before`, a folder with other things in it.
    pub fn picked_in(&self, dir: PathBuf, pasted_before: Option<PathBuf>) {
        *self.inner.picked.lock().unwrap() = Some(dir.clone());
        self.clear_left(move |kept, before| {
            let pasted = pasted_before.map_or(0, |d| clear(&d, "pasted-", kept, before));
            clear(&dir, "", kept, before) + pasted
        });
    }

    /// An iPhone's Files picker puts a copy of what's chosen in `dir`, for
    /// the app to take, and leaves it there. The app takes it away with it;
    /// what earlier versions left, and one that ended in between, goes here.
    /// On Android it's where a picked backup waits to be restored.
    pub fn picker_left_in(&self, dir: PathBuf) {
        self.clear_left(move |kept, before| clear_pickers(&dir, kept, before));
    }

    /// `clear` what an earlier run left, on a thread of its own: it's given
    /// what a kept message still needs, and since when things stay.
    fn clear_left(&self, clear: impl FnOnce(&[PathBuf], SystemTime) -> usize + Send + 'static) {
        let kept = self.inner.outbox.lock().unwrap().files();
        let Some(before) = OPENED.get_or_init(SystemTime::now).checked_sub(RECENT) else { return };
        self.inner.rt.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || {
                let gone = clear(&kept, before);
                if gone > 0 {
                    tracing::info!("cleared {gone} picked file(s) left from before");
                }
            })
            .await;
        });
    }

    /// Where the app's picked files are ([`Client::picked_in`]).
    pub fn picked_dir(&self) -> Option<PathBuf> {
        self.inner.picked.lock().unwrap().clone()
    }

    /// Those of `paths` that are the app's copies: ours to move and remove
    /// once they go with something. Anyone else's file is never touched.
    pub(super) fn handed_over(&self, paths: &[String]) -> Vec<PathBuf> {
        let Some(dir) = self.picked_dir() else { return vec![] };
        let up = std::path::Component::ParentDir;
        paths.iter().map(PathBuf::from).filter(|p| p.starts_with(&dir) && !p.components().any(|c| c == up)).collect()
    }
}

/// Remove what's in `dir` under a name that begins with `starts`, unless
/// it's in `kept` or any of it was written since `before`. How many went.
/// Nothing goes if `dir` is itself a link: on Linux it's in a folder that
/// everyone on the computer can write in, and a link may lead anywhere.
fn clear(dir: &Path, starts: &str, kept: &[PathBuf], before: SystemTime) -> usize {
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut gone = 0;
    for e in rd.flatten() {
        let path = e.path();
        if !e.file_name().to_string_lossy().starts_with(starts) || kept.iter().any(|k| k.starts_with(&path)) {
            continue;
        }
        if newest(&path).is_none_or(|t| t >= before) {
            continue;
        }
        // A link goes itself, never what it leads to.
        let folder = e.file_type().is_ok_and(|t| t.is_dir());
        let r = if folder { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        gone += usize::from(r.is_ok());
    }
    gone
}

/// [`clear`] the Files picker's folder. Its copies keep the date the file
/// had, however old, so the folder's own says when one last came: nothing
/// goes if that was since `before`.
fn clear_pickers(dir: &Path, kept: &[PathBuf], before: SystemTime) -> usize {
    let last = std::fs::symlink_metadata(dir).and_then(|m| m.modified());
    if last.is_ok_and(|t| t < before) {
        clear(dir, "", kept, before)
    } else {
        0
    }
}

/// When `path`, or anything in it, was last written. None if that can't
/// be told.
fn newest(path: &Path) -> Option<SystemTime> {
    let m = std::fs::symlink_metadata(path).ok()?;
    let mut t = m.modified().ok()?;
    if m.is_dir() {
        for e in std::fs::read_dir(path).ok()?.flatten() {
            t = t.max(newest(&e.path())?);
        }
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Old ones go, folders and all; a recent one (even in an old folder),
    /// one a message needs, and names that aren't ours to clear all stay.
    #[test]
    fn only_old_ones_nobody_needs_are_cleared() {
        let root = std::env::temp_dir().join(format!("sg-picked-{}", uuid::Uuid::new_v4().simple()));
        let old = SystemTime::now() - Duration::from_secs(7200);
        let put = |name: &str, t: SystemTime| {
            let p = root.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
            p
        };
        let left = put("a/left.jpg", old);
        let needed = put("b/needed.mp4", old);
        let coming = put("c/coming.mp4", SystemTime::now());
        let loose = put("pasted-1.png", old);
        let other = put("owl.wav", old);
        // The folders themselves were made just now, as the files were.
        #[cfg(unix)]
        for d in ["a", "b", "c"] {
            std::fs::File::open(root.join(d)).unwrap().set_modified(old).unwrap();
        }
        let before = SystemTime::now() - RECENT;
        assert_eq!(clear(&root, "pasted-", &[], before), 1);
        assert!(!loose.exists() && other.exists() && left.exists(), "only the names asked for");
        clear(&root, "", std::slice::from_ref(&needed), before);
        assert!(needed.exists(), "a message still needs it");
        assert!(coming.exists(), "just written");
        assert!(!other.exists());
        #[cfg(unix)]
        assert!(!left.exists() && !root.join("a").exists(), "its folder too");
        assert_eq!(clear(&root.join("none"), "", &[], before), 0, "no folder, nothing to do");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The Files picker's copies are as old as the files they're of: one it
    /// has just put there stays, and all go once none came for a while.
    #[cfg(unix)]
    #[test]
    fn the_pickers_copies_go_by_when_they_came() {
        let dir = std::env::temp_dir().join(format!("sg-picker-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = SystemTime::now() - Duration::from_secs(7200);
        let photo = dir.join("last year.heic");
        std::fs::write(&photo, b"x").unwrap();
        std::fs::File::options().write(true).open(&photo).unwrap().set_modified(old).unwrap();
        let before = SystemTime::now() - RECENT;
        assert_eq!(clear_pickers(&dir, &[], before), 0);
        assert!(photo.exists(), "just put there");
        std::fs::File::open(&dir).unwrap().set_modified(old).unwrap();
        assert_eq!(clear_pickers(&dir, &[], before), 1);
        assert!(!photo.exists());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(clear_pickers(&dir, &[], before), 0, "no folder, nothing to do");
    }

    /// A link where our folder should be, or in it: what it leads to stays.
    #[cfg(unix)]
    #[test]
    fn nothing_is_cleared_through_a_link() {
        let root = std::env::temp_dir().join(format!("sg-picked-link-{}", uuid::Uuid::new_v4().simple()));
        let theirs = root.join("theirs");
        std::fs::create_dir_all(&theirs).unwrap();
        let photo = theirs.join("photo.jpg");
        std::fs::write(&photo, b"x").unwrap();
        let old = SystemTime::now() - Duration::from_secs(7200);
        std::fs::File::options().write(true).open(&photo).unwrap().set_modified(old).unwrap();
        let ours = root.join("ours");
        std::os::unix::fs::symlink(&theirs, &ours).unwrap();
        assert_eq!(clear(&ours, "", &[], SystemTime::now() - RECENT), 0);
        assert!(photo.exists() && ours.exists());

        // In our folder, the link goes and what it leads to stays.
        std::fs::remove_file(&ours).unwrap();
        std::fs::create_dir(&ours).unwrap();
        std::os::unix::fs::symlink(&theirs, ours.join("a")).unwrap();
        // Later than the link's own date, which can't be set back.
        assert_eq!(clear(&ours, "", &[], SystemTime::now() + RECENT), 1);
        assert!(photo.exists() && !ours.join("a").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
