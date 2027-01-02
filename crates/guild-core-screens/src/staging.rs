//! Files waiting above a composer to go (see docs/design/sending-files.md,
//! Several files at once): how many may wait, how big each may be, which
//! may go view-once, and what to say of those that can't wait. Whether
//! files may wait there at all is [`crate::paste::upload_refusal`]'s. Both
//! apps stage through here, so they agree: the computer staged several
//! files, the phone one, and each wrote its own size limit and words.
//!
//! They go as Signal sends several files from its apps' composers: each a
//! message of its own, the text with the first as its caption, and the
//! reply on that one ([`crate::client::Client::start_attachments`]).

use crate::paste::Composer;
use crate::{lang, tr, tr_n};
use serde::{Deserialize, Serialize};

pub use crate::files::MAX_FILE_BYTES;

/// How many files may wait above a composer at once: Discord's ten to a
/// message, and as many as a share from another app brings.
pub const MAX_WAITING: usize = 10;

/// A file waiting above a composer, or offered to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub path: String,
    /// Its name as shown; the path's last part if empty.
    #[serde(default)]
    pub name: String,
    /// Bytes; 0 when not known (then it isn't refused for its size here:
    /// sending reads it, and refuses it there).
    #[serde(default)]
    pub size: u64,
    /// Its type, if the app knows one (a picked photo's).
    #[serde(default)]
    pub mime: String,
}

impl File {
    fn shown_name(&self) -> &str {
        if self.name.is_empty() {
            self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path)
        } else {
            &self.name
        }
    }
}

/// Whether the choice of a photo's size ([`crate::photo_quality::applies`])
/// is for this file, whose path may say nothing: its name and type too.
pub fn applies_to(f: &File) -> bool {
    use crate::photo_quality::applies;
    applies(&f.path) || applies(&f.name) || matches!(f.mime.trim().to_ascii_lowercase().as_str(), "image/jpeg" | "image/jpg" | "image/png" | "image/webp")
}

/// What becomes of files offered to wait above a composer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    /// The offered files that wait now, by their places among those
    /// offered, in order: after the ones already waiting.
    pub take: Vec<usize>,
    /// Why some didn't, in a sentence or two; none when all did (a file
    /// already waiting, offered again, is left out without a word).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// How many more may wait after these: what a picker may offer to
    /// choose next (the phone's photo pickers take a limit).
    pub room: usize,
}

/// Which of `adding` may wait after `waiting`: not one already there (by
/// path), not one over Signal's limit for a file, and no more than
/// [`MAX_WAITING`] in all.
pub fn stage(waiting: &[File], adding: &[File]) -> Staged {
    let mut seen: Vec<&str> = waiting.iter().map(|f| f.path.as_str()).collect();
    let mut take = vec![];
    let mut too_big: Vec<&str> = vec![];
    let mut over = 0;
    for (i, f) in adding.iter().enumerate() {
        if seen.contains(&f.path.as_str()) {
            continue;
        }
        if f.size > MAX_FILE_BYTES {
            too_big.push(f.shown_name());
            continue;
        }
        if seen.len() >= MAX_WAITING {
            over += 1;
            continue;
        }
        seen.push(&f.path);
        take.push(i);
    }
    let mut words = vec![];
    match too_big.as_slice() {
        [] => {}
        [one] => words.push(tr!("{name} is over Signal's 100 MB limit for a file.", name = one)),
        many => words.push(tr_n!(n = many.len(), "1 file is over Signal's 100 MB limit for a file.", "{n} files are over Signal's 100 MB limit for a file.")),
    }
    match over {
        0 => {}
        n => words.push(tr_n!(n, "Up to {most} files can wait to send: 1 more wasn't added.", "Up to {most} files can wait to send: {n} more weren't added.", most = MAX_WAITING)),
    }
    Staged { notice: (!words.is_empty()).then(|| lang::sentences(words)), room: MAX_WAITING - seen.len(), take }
}

/// Whether what waits may go view-once (Signal's ①): one photo or video
/// alone, above a chat's composer (a thread's sends no view-once media).
/// With more than one, the switch goes: view-once media goes alone and
/// without a caption.
pub fn view_once_ok(waiting: &[File], at: Composer) -> bool {
    match (waiting, at) {
        ([f], Composer::Chat) => crate::outbox::view_once_ext(&f.path, &f.name, &f.mime).is_some(),
        _ => false,
    }
}

/// What to say of files a share from another app couldn't bring in
/// (unreadable, over the limit, or past the first [`MAX_WAITING`]); none
/// for none. The phone's words, which were its own.
pub fn unread_notice(failed: usize) -> Option<String> {
    match failed {
        0 => None,
        1 => Some(tr!("One file couldn't be read (files over 100 MB can't be sent).").into()),
        // For translators: {most} is how many go at once: the files after the first 10 didn't come along.
        n => Some(tr_n!(n, "{n} files couldn't be read or were past the first {most}.", most = MAX_WAITING)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str, size: u64) -> File {
        File { path: path.into(), size, ..Default::default() }
    }

    #[test]
    fn whose_size_may_be_chosen() {
        let f = |path: &str, name: &str, mime: &str| File { path: path.into(), name: name.into(), size: 1, mime: mime.into() };
        assert!(applies_to(&f("/cache/123", "IMG.jpg", "")) && applies_to(&f("/cache/123", "", "image/png")));
        assert!(!applies_to(&f("/cache/123", "a.mov", "video/quicktime")));
    }

    #[test]
    fn several_wait_in_order() {
        let s = stage(&[f("/a.png", 10)], &[f("/b.jpg", 10), f("/c.pdf", 0)]);
        assert_eq!(s, Staged { take: vec![0, 1], notice: None, room: 7 });
        assert_eq!(stage(&[], &[]).room, MAX_WAITING, "what a picker may offer");
    }

    /// The same file again is left out, said nothing of, as the computer did.
    #[test]
    fn one_already_waiting_isnt_added_twice() {
        let s = stage(&[f("/a.png", 10)], &[f("/a.png", 10), f("/b.png", 10), f("/b.png", 10)]);
        assert_eq!(s, Staged { take: vec![1], notice: None, room: 8 });
    }

    #[test]
    fn too_big_says_which() {
        let big = File { name: "trip.mov".into(), ..f("/tmp/x/trip.mov", MAX_FILE_BYTES + 1) };
        let s = stage(&[], &[big.clone(), f("/ok.png", MAX_FILE_BYTES)]);
        assert_eq!(s.take, [1], "exactly the limit is fine");
        assert_eq!(s.notice.as_deref(), Some("trip.mov is over Signal's 100 MB limit for a file."));
        // Without a name, the path's.
        assert_eq!(stage(&[], &[f("/tmp/x/huge.zip", u64::MAX)]).notice.as_deref(), Some("huge.zip is over Signal's 100 MB limit for a file."));
        let two = stage(&[], &[big.clone(), big]);
        assert_eq!(two.notice.as_deref(), Some("2 files are over Signal's 100 MB limit for a file."));
    }

    #[test]
    fn ten_at_most() {
        let nine: Vec<File> = (0..9).map(|i| f(&format!("/{i}"), 1)).collect();
        let s = stage(&nine, &[f("/x", 1), f("/y", 1), f("/z", 1)]);
        assert_eq!(s.take, [0]);
        assert_eq!(s.notice.as_deref(), Some("Up to 10 files can wait to send: 2 more weren't added."));
        let ten: Vec<File> = (0..10).map(|i| f(&format!("/{i}"), 1)).collect();
        let full = stage(&ten, &[f("/x", 1), f("/big.mov", u64::MAX)]);
        assert_eq!((full.take, full.room), (vec![], 0));
        assert_eq!(
            full.notice.as_deref(),
            Some("big.mov is over Signal's 100 MB limit for a file. Up to 10 files can wait to send: 1 more wasn't added."),
            "both reasons, the size first"
        );
    }

    #[test]
    fn view_once_is_one_photo_or_video_in_a_chat() {
        let photo = File { name: "IMG_1.jpg".into(), mime: "image/jpeg".into(), ..f("/p", 10) };
        assert!(view_once_ok(&[photo.clone()], Composer::Chat));
        assert!(!view_once_ok(&[photo.clone(), photo.clone()], Composer::Chat), "several: no view-once");
        assert!(!view_once_ok(&[photo.clone()], Composer::Thread(None)));
        assert!(!view_once_ok(&[f("/notes.txt", 10)], Composer::Chat));
        assert!(!view_once_ok(&[], Composer::Chat));
    }

    #[test]
    fn unread_files_are_counted() {
        assert_eq!(unread_notice(0), None);
        assert_eq!(unread_notice(1).as_deref(), Some("One file couldn't be read (files over 100 MB can't be sent)."));
        assert_eq!(unread_notice(3).as_deref(), Some("3 files couldn't be read or were past the first 10."));
    }

    #[test]
    fn the_phones_json() {
        let v: File = serde_json::from_value(serde_json::json!({"path": "/a.png", "name": "a.png", "size": 3, "mime": "image/png"})).unwrap();
        assert_eq!(v.size, 3);
        let bare: File = serde_json::from_value(serde_json::json!({"path": "/a"})).unwrap();
        assert_eq!(bare, f("/a", 0));
        assert_eq!(serde_json::to_value(Staged { take: vec![0], notice: None, room: 9 }).unwrap(), serde_json::json!({"take": [0], "room": 9}));
    }
}
