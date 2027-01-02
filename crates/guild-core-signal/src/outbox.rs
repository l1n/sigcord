//! Messages on their way out (see DESIGN.md, Sending files). A message
//! with files shows at once, marked as sending, while they upload: with a
//! bar where the backend counts bytes, else a spinner, and Cancel until
//! it's past the point of no return. A text shows at once too, faded, and
//! goes after the one before it in its chat. One that fails stays, marked
//! "Couldn't send", to try again or delete. The store keeps a copy of
//! each (with its own copies of the files), so a restart doesn't lose it:
//! one that was still going comes back as failed, as Signal's apps do.

pub use crate::files::remove_files;
use crate::at_rest::Vault;
use crate::backend::{Attachment, BResult, BackendError, OutgoingMessage};
use crate::ids::GroupId;
use crate::lang::Word;
use crate::{tr, word};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Where a message with files is on its way out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendStage {
    /// Reading (and encrypting) its files.
    #[default]
    Preparing,
    /// Uploading them to Signal's CDN.
    Uploading,
    /// Uploaded: the message itself is going to people. Too late to cancel.
    Sending,
    /// It didn't go: try again, or delete it.
    Failed,
}

/// A sending message's state, for its row. In JSON it carries its words
/// too (`percent`, `label`, `bytes_label`) and what can be done about it
/// (`offers`), so the phone shows core's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct SendingView {
    pub stage: SendStage,
    /// Bytes uploaded, of `total` (the files' size).
    #[serde(default)]
    pub done: u64,
    #[serde(default)]
    pub total: u64,
    /// `done` counts bytes as they go. presage only says when a whole file
    /// is up, so a bar would sit at 0: show a spinner instead.
    #[serde(default)]
    pub measured: bool,
    /// Cancel still stops it before anyone gets it.
    #[serde(default)]
    pub can_cancel: bool,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// It failed on Signal's spam check: Verify answers it, and then it
    /// goes again (see DESIGN.md, Spam checks).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub verify: bool,
    /// Its file went before our copy of it was made, or is damaged or of a
    /// kind that isn't sent ([`crate::clean_media`]): it can't go, only be
    /// deleted (see DESIGN.md, Sending files).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub file_gone: bool,
    /// A new forum post whose message went but whose thread couldn't be
    /// made: Retry makes the thread alone, Delete deletes the message for
    /// everyone (see DESIGN.md, New forum posts).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub posted: bool,
    /// The video of a card that has gone ([`crate::card_video`]): its state
    /// is the card's, not a message's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video: bool,
}

impl Serialize for SendingView {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            stage: SendStage,
            done: u64,
            total: u64,
            measured: bool,
            can_cancel: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            error: &'a Option<String>,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            verify: bool,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            file_gone: bool,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            posted: bool,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            video: bool,
            percent: Option<u8>,
            label: String,
            bytes_label: Option<String>,
            offers: Vec<crate::send_offers::Offer>,
        }
        // Every field, so a new one can't be left out of the JSON.
        let SendingView { stage, done, total, measured, can_cancel, error, verify, file_gone, posted, video } = self;
        Wire {
            stage: *stage,
            done: *done,
            total: *total,
            measured: *measured,
            can_cancel: *can_cancel,
            error,
            verify: *verify,
            file_gone: *file_gone,
            posted: *posted,
            video: *video,
            percent: self.percent(),
            label: self.label(),
            bytes_label: self.bytes_label(),
            offers: crate::send_offers::offers(self),
        }
        .serialize(s)
    }
}

impl SendingView {
    /// Whole percent uploaded, when there's a real figure.
    pub fn percent(&self) -> Option<u8> {
        if !self.measured || self.total == 0 || self.stage != SendStage::Uploading {
            return None;
        }
        Some((self.done.min(self.total) * 100 / self.total) as u8)
    }

    /// The bar's fill (0 to 1), when there's a real figure.
    pub fn fraction(&self) -> Option<f32> {
        self.percent().map(|_| self.done.min(self.total) as f32 / self.total as f32)
    }

    /// The line under the message: "Preparing…" (its files being copied
    /// and read), "Sending…", "Sending… 42%", "Couldn't send" ("Couldn't
    /// make the thread" for a post that went without it; "Adding the
    /// video…" for a card's).
    pub fn label(&self) -> String {
        match (self.stage, self.percent()) {
            (SendStage::Failed, _) if self.video => tr!("Couldn't add the video", in "under the card of a link in a message of yours").into(),
            (_, Some(p)) if self.video => tr!("Adding the video… {percent}%", in "under the card of a link in a message of yours", percent = p),
            _ if self.video => tr!("Adding the video…", in "under the card of a link in a message of yours").into(),
            (SendStage::Failed, _) if self.posted => tr!("Couldn't make the thread").into(),
            (SendStage::Failed, _) => tr!("Couldn't send", in "under a message of yours").into(),
            (SendStage::Preparing, _) => tr!("Preparing…", in "under a message of yours, while its files are read").into(),
            (_, Some(p)) => tr!("Sending… {percent}%", percent = p),
            _ => tr!("Sending…").into(),
        }
    }

    /// "1.2 MB of 3.4 MB" while there's a real figure.
    pub fn bytes_label(&self) -> Option<String> {
        self.percent().map(|_| tr!("{done} of {size}", in "how much of a file has gone: 1.2 MB of 3.4 MB", done = size_text(self.done.min(self.total)), size = size_text(self.total)))
    }

    pub fn failed(&self) -> bool {
        self.stage == SendStage::Failed
    }
}

pub use crate::fmt::size_text;

/// What a backend says while it sends a message with files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    /// `done` of `total` bytes are up. `measured`: counted as they go,
    /// not only per whole file.
    Uploading { done: u64, total: u64, measured: bool },
    /// The files are up; the message is going to people.
    Sending,
}

#[derive(Default)]
struct Gate {
    cancelled: bool,
    committed: bool,
}

struct Shared {
    report: Box<dyn Fn(Report) + Send + Sync>,
    gate: Mutex<Gate>,
    wake: tokio::sync::Notify,
}

/// Handed to [`crate::backend::Backend::send_tracked`]: where it reports
/// progress, and how it learns of a cancel. Cancelling is only possible
/// until [`SendProgress::commit`], the point after which people may
/// already have the message.
#[derive(Clone)]
pub struct SendProgress(Arc<Shared>);

impl SendProgress {
    pub fn new(report: impl Fn(Report) + Send + Sync + 'static) -> Self {
        SendProgress(Arc::new(Shared { report: Box::new(report), gate: Mutex::new(Gate::default()), wake: tokio::sync::Notify::new() }))
    }

    /// Reports nowhere; never cancelled.
    pub fn none() -> Self {
        Self::new(|_| {})
    }

    pub fn uploading(&self, done: u64, total: u64, measured: bool) {
        (self.0.report)(Report::Uploading { done, total, measured });
    }

    /// Ask the send to stop. False once it's past the point of no return.
    pub fn cancel(&self) -> bool {
        let mut g = self.0.gate.lock().unwrap();
        if g.committed {
            return false;
        }
        g.cancelled = true;
        drop(g);
        self.0.wake.notify_waiters();
        true
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.gate.lock().unwrap().cancelled
    }

    /// Cancel would still stop it.
    pub fn can_cancel(&self) -> bool {
        let g = self.0.gate.lock().unwrap();
        !g.committed && !g.cancelled
    }

    /// Resolves once cancelled.
    pub async fn cancelled(&self) {
        loop {
            let woken = self.0.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            woken.await;
        }
    }

    /// Run part of the upload, or stop with [`BackendError::Cancelled`] if
    /// a cancel comes first (dropping `f`, which aborts its request).
    pub async fn unless_cancelled<T>(&self, f: impl std::future::Future<Output = BResult<T>>) -> BResult<T> {
        tokio::select! {
            biased;
            _ = self.cancelled() => Err(BackendError::Cancelled),
            r = f => r,
        }
    }

    /// The point of no return: from here the message goes to people, so a
    /// cancel is refused. An error if one came first.
    pub fn commit(&self) -> BResult<()> {
        {
            let mut g = self.0.gate.lock().unwrap();
            if g.cancelled {
                return Err(BackendError::Cancelled);
            }
            g.committed = true;
        }
        (self.0.report)(Report::Sending);
        Ok(())
    }
}

/// The total size of a message's files, as they are on disk.
pub fn files_size(paths: &[String]) -> u64 {
    paths.iter().filter_map(|p| crate::at_rest::file_len(p).ok()).sum()
}

/// A picture's size from its header, so its tile is the right size before
/// (and after) it loads. Signal's own apps send it; presage leaves it out.
pub fn image_size(path: &str) -> Option<(u32, u32)> {
    let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") {
        return None;
    }
    let dims = if crate::at_rest::is_sealed(path) {
        let bytes = crate::at_rest::read(path).ok()?;
        image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions()
    } else {
        image::image_dimensions(path)
    };
    dims.ok().filter(|(w, h)| *w > 0 && *h > 0)
}

/// A type for a local file, from its name (one table for every app:
/// [`crate::file_types`]).
pub fn content_type_of(path: &str) -> &'static str {
    crate::file_types::type_of_name(path)
}

/// What Signal sends view-once: photos and videos, by extension.
const VIEW_ONCE: [&str; 10] = ["png", "jpg", "jpeg", "webp", "heic", "heif", "mp4", "m4v", "mov", "webm"];

/// The extension a file goes view-once with, or None if it can't go
/// view-once (see DESIGN.md, View-once media): its path's, else its
/// name's, else one for its type. A picked file may come as a cache path
/// with no extension, its name and type apart; the send goes by the
/// path's extension, so the phone names the file with this first. Every
/// app's composer asks this, and [`crate::client::Client::send_view_once`]
/// refuses a path it says no to.
pub fn view_once_ext(path: &str, name: &str, mime: &str) -> Option<&'static str> {
    let ext = |s: &str| {
        let e = std::path::Path::new(s).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        VIEW_ONCE.into_iter().find(|v| *v == e)
    };
    let by_type = match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/heic" => Some("heic"),
        "image/heif" => Some("heif"),
        "video/mp4" => Some("mp4"),
        "video/x-m4v" => Some("m4v"),
        "video/quicktime" => Some("mov"),
        "video/webm" => Some("webm"),
        _ => None,
    };
    ext(path).or_else(|| ext(name)).or(by_type)
}

/// The id a sending message's `i`th file goes by until it's uploaded:
/// [`crate::client::Client::attachment`] reads it from disk.
pub fn local_id(sent_at: u64, i: usize) -> String {
    format!("sending:{sent_at}:{i}")
}

/// (sent_at, index) from a [`local_id`].
pub fn parse_local_id(id: &str) -> Option<(u64, usize)> {
    let rest = id.strip_prefix("sending:")?;
    let (at, i) = rest.split_once(':')?;
    Some((at.parse().ok()?, i.parse().ok()?))
}

/// One message on its way out.
pub struct Pending {
    pub group: GroupId,
    pub sent_at: u64,
    pub msg: OutgoingMessage,
    /// When we pressed send.
    pub queued_at: u64,
    /// The chat's newest message then (or at Retry): once it's sent, the
    /// chat is read up to there, and what came in during the upload isn't
    /// (`Client::acted`).
    pub seen: u64,
    /// Files that are ours: made for it (a downloaded GIF), or the app's
    /// copies of what was picked (client/picked.rs). Removed once it's
    /// sent or dropped.
    pub temp: Vec<PathBuf>,
    pub view: SendingView,
    /// The attempt under way.
    pub progress: Option<SendProgress>,
    /// A text's place in its chat's line, until its attempt takes it.
    pub turn: Option<Turn>,
    pub last_emit: Instant,
    /// Its chat by name (see [`Saved::place`]).
    pub place: String,
    /// Its files are still where they were picked: its attempt copies
    /// them into the data folder first (see [`take_files`]).
    pub copying: bool,
    /// The outbox, while its attempt takes its files there.
    pub moving: Option<PathBuf>,
    /// A new forum post: the thread made once it has gone.
    pub post: Option<NewPost>,
    /// It was scheduled (client/scheduled.rs).
    pub scheduled: Option<Was>,
    /// It's the video of a card that has gone (client/card_video.rs).
    pub video: Option<CardVideo>,
}

impl Pending {
    /// What the store keeps of it.
    pub fn saved(&self) -> Saved {
        Saved {
            group: self.group,
            sent_at: self.sent_at,
            msg: self.msg.clone(),
            queued_at: self.queued_at,
            seen: self.seen,
            temp: self.temp.clone(),
            error: self.view.failed().then(|| self.view.error.clone().unwrap_or_default()),
            place: self.place.clone(),
            challenge: None,
            copying: self.copying,
            post: self.post.clone(),
            scheduled: self.scheduled,
            video: self.video.clone(),
        }
    }

    /// One the store kept, back after a restart: failed, to retry or
    /// delete. Never sent again by itself: it may have gone out just
    /// before the app closed, and Retry, under the same timestamp, lets
    /// anyone who got it then drop the second copy.
    /// A file it was to send that's no longer there (gone from where it
    /// was picked before our copy was made) leaves only Delete.
    /// A post whose message went keeps only its thread to make: its files
    /// are up, wherever they are now.
    pub fn restored(s: Saved) -> Pending {
        let posted = s.post.as_ref().is_some_and(|p| p.posted);
        let file_gone = !posted && !s.msg.attachments.iter().all(|p| readable(p));
        let error = match s.error.filter(|e| !e.is_empty()) {
            _ if file_gone => FILE_GONE.text().into(),
            Some(e) => e,
            None if posted => tr!("Posted, but the thread couldn't be made: the app closed first").into(),
            None => INTERRUPTED.text().into(),
        };
        // Held up by the spam check: still Verify (see DESIGN.md, Spam checks).
        let verify = !file_gone && s.challenge.as_ref().is_some_and(|c| c.captcha());
        Pending {
            group: s.group,
            sent_at: s.sent_at,
            view: SendingView { stage: SendStage::Failed, total: files_size(&s.msg.attachments), error: Some(error), verify, file_gone, posted, video: s.video.is_some(), ..Default::default() },
            msg: s.msg,
            queued_at: s.queued_at,
            seen: s.seen,
            temp: s.temp,
            progress: None,
            turn: None,
            last_emit: Instant::now(),
            place: s.place,
            copying: s.copying,
            moving: None,
            post: s.post,
            scheduled: s.scheduled,
            video: s.video,
        }
    }

    /// Where its file `i` is: where the message says, or already in the
    /// outbox, where its attempt moves those that are ours before the
    /// message says so.
    pub fn places(&self, i: usize) -> Vec<String> {
        let Some(p) = self.msg.attachments.get(i) else { return vec![] };
        let moved = self.moving.as_deref().map(|dir| place_in(dir, self.sent_at, i, Path::new(p)).to_string_lossy().into_owned());
        std::iter::once(p.clone()).chain(moved).collect()
    }

    /// Its files as tiles show them before they're uploaded.
    pub fn attachments(&self) -> Vec<Attachment> {
        // Not fetched yet: it shows all the same.
        if let Some(v) = self.video.as_ref().filter(|_| self.msg.attachments.is_empty()) {
            return vec![Attachment { id: local_id(self.sent_at, 0), content_type: "video/mp4".into(), file_name: Some(v.name.clone()), gif: self.msg.gif, ..Default::default() }];
        }
        self.msg
            .attachments
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let at = self.places(i);
                let (width, height) = at.iter().find_map(|p| image_size(p)).unwrap_or((0, 0));
                Attachment {
                    id: local_id(self.sent_at, i),
                    content_type: content_type_of(p).into(),
                    file_name: std::path::Path::new(p).file_name().map(|f| f.to_string_lossy().into_owned()),
                    size: at.iter().find_map(|p| crate::at_rest::file_len(p).ok()).unwrap_or(0),
                    width,
                    height,
                    voice: self.msg.voice,
                    gif: self.msg.gif,
                }
            })
            .collect()
    }
}

/// Why one that was still going when the app closed shows as failed.
pub const INTERRUPTED: Word = word!("Not sent before the app closed");

/// Why one can't go: a file it was to send went before our copy of it was
/// made (a picker's temporary file, cleared).
pub const FILE_GONE: Word = word!("The file is no longer available");

/// Why a new post that went is still here: its thread wasn't made (the
/// reason follows).
pub fn no_thread(why: &str) -> String {
    tr!("Posted, but the thread couldn't be made: {why}")
}

pub fn no_thread_nor_deleted(why: &str) -> String {
    tr!("Posted, but the thread couldn't be made, and deleting it failed: {why}")
}

/// A new forum post's thread, made once its message has gone: the thread
/// names that message, and nobody should see a thread whose message never
/// came. Until then only we have it, under this id, so the app can open
/// it at once and it's the same thread after (see DESIGN.md, Sending
/// files).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPost {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Its message has gone; only the thread is left to make, so Retry
    /// never sends the message again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub posted: bool,
}

/// What the store keeps of a message on its way out (`Store::put_send`),
/// so a restart brings it back (see DESIGN.md, Sending files).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub group: GroupId,
    pub sent_at: u64,
    /// Its text, quote, mentions and formatting, timer and flags, and its
    /// files: our own copies, in the data folder's `outbox`.
    pub msg: OutgoingMessage,
    pub queued_at: u64,
    #[serde(default)]
    pub seen: u64,
    /// Files that are ours, removed once it's sent or deleted.
    #[serde(default)]
    pub temp: Vec<PathBuf>,
    /// Why it failed; None while it was still going.
    #[serde(default)]
    pub error: Option<String>,
    /// Its chat by name ("Night Owls/general"). Only the demo reads it:
    /// its world is made anew at each start, under new ids, and this
    /// finds the same chat there (`demo::carry_sends`).
    #[serde(default)]
    pub place: String,
    /// The spam check it failed on, so it still offers Verify after a
    /// restart, as Signal's apps keep theirs (see DESIGN.md, Spam checks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub challenge: Option<crate::challenge::Challenge>,
    /// Its files were still being copied into the data folder: `msg`
    /// names where they were picked (see [`settle`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copying: bool,
    /// A new forum post, whose thread comes once it has gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<NewPost>,
    /// It was scheduled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<Was>,
    /// It's the video of a card that has gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<CardVideo>,
}

/// The video of a link's card, still to fetch or send.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardVideo {
    /// The card's link.
    pub link: String,
    /// Its name as a file ([`crate::card_video::file_name`]).
    pub name: String,
    /// Where it is, the best first.
    pub files: Vec<String>,
    /// They pressed Retry: it's asked for now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
    /// Its card was deleted while this hung: it's taken back, or dropped,
    /// whichever way it ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// What's left to know of a message that was scheduled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Was {
    /// Its files are in the outbox under this, not its own timestamp.
    pub id: u64,
    /// It went by itself at its time: if it fails, nobody may be looking,
    /// so that's told in a notification.
    pub alone: bool,
}

/// Why [`take_files`] stopped short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// Cancelled: what it made is removed again.
    Cancelled,
    /// The client stopped (the app closing, another account): left as it
    /// is, as if the app had died there, for the next start (`settle`).
    Stopped,
    /// A file to send is no longer there ([`FILE_GONE`]).
    Gone,
}

/// Where [`take_files`] puts a message's file `i`, picked at `src`.
pub fn place_in(dir: &Path, sent_at: u64, i: usize, src: &Path) -> PathBuf {
    let name = src.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| "file".into());
    dir.join(format!("{sent_at}-{i}")).join(name)
}

/// Copy a message's files into `dir` (the data folder's `outbox`), each in
/// a folder of its own under its own name (which is what recipients see),
/// so a picked file's temporary path can go away while it waits; move
/// those in `ours` (made for it: a fetched GIF, a debug log; or the app's
/// copy of a picked file) instead.
/// Its attempt runs this off the caller's thread, the row already showing:
/// where the file system can't clone (Android), a big video takes a while.
/// `halt` is asked between steps. A copy is written beside its place and
/// renamed into it once whole, so one found under its name after a crash
/// is complete. Returns the paths to send, and the files that are now
/// ours. A file that can't be copied (a full disk) is sent from where it
/// is; one that's gone stops it.
pub fn take_files(dir: &Path, sent_at: u64, paths: &[String], ours: &[PathBuf], halt: &dyn Fn() -> Option<Halt>, vault: &Vault) -> Result<(Vec<String>, Vec<PathBuf>), Halt> {
    let mut sent = vec![];
    let mut owned: Vec<PathBuf> = vec![];
    // What this call made, removed again if it's cancelled.
    let mut made: Vec<PathBuf> = vec![];
    let mut go = || -> Result<(), Halt> {
        for (i, p) in paths.iter().enumerate() {
            if let Some(h) = halt() {
                return Err(h);
            }
            let src = Path::new(p);
            // Copied before a restart (`settle`): ours already.
            if src.starts_with(dir) {
                sent.push(p.clone());
                owned.push(src.to_path_buf());
                continue;
            }
            let to = place_in(dir, sent_at, i, src);
            let mine = ours.iter().any(|o| o == src);
            match copy_one(src, &to, mine, halt, vault) {
                Ok(()) => {
                    if mine {
                        // Copied, not moved, if it had to be encrypted.
                        remove_files(&[src.to_path_buf()]);
                    }
                    sent.push(to.to_string_lossy().into_owned());
                    made.push(to.clone());
                    owned.push(to);
                }
                Err(Some(h)) => return Err(h),
                Err(None) => {
                    tracing::warn!("couldn't keep a copy of a file to send; sending it from where it is");
                    let _ = std::fs::remove_dir(to.parent().unwrap_or(dir));
                    sent.push(p.clone());
                }
            }
        }
        // Cancelled as the last file was done: nothing goes.
        halt().map_or(Ok(()), Err)
    };
    match go() {
        Ok(()) => {
            // Ours that weren't among its files (or couldn't be moved) stay ours.
            let left: Vec<PathBuf> = ours.iter().filter(|o| !owned.contains(o) && crate::files::exists(o)).cloned().collect();
            owned.extend(left);
            Ok((sent, owned))
        }
        Err(Halt::Stopped) => Err(Halt::Stopped),
        Err(h) => {
            remove_files(&made);
            Err(h)
        }
    }
}

/// Where a copy is written: a file, or an encrypted one, which has an end.
trait Out: std::io::Write {
    fn end(self: Box<Self>) -> std::io::Result<()>;
}

impl Out for std::fs::File {
    fn end(self: Box<Self>) -> std::io::Result<()> {
        Ok(())
    }
}

impl Out for crate::at_rest::Writer<std::io::BufWriter<std::fs::File>> {
    fn end(self: Box<Self>) -> std::io::Result<()> {
        self.finish().map(|_| ())
    }
}

/// One file of [`take_files`]: moved if it's `mine`, else copied in steps.
/// `Err(None)`: it couldn't be copied, `Err(Some(_))`: stopped.
fn copy_one(src: &Path, to: &Path, mine: bool, halt: &dyn Fn() -> Option<Halt>, vault: &Vault) -> Result<(), Option<Halt>> {
    use std::io::{Read, Write};
    let folder = to.parent().ok_or(None)?;
    // Ours, and written as the rest is already: only moved.
    let as_it_is = !vault.encrypts() || crate::at_rest::is_sealed(src);
    if mine && as_it_is && std::fs::create_dir_all(folder).is_ok() && std::fs::rename(src, to).is_ok() {
        return Ok(());
    }
    let mut from = match std::fs::File::open(src) {
        Ok(f) => f,
        Err(e) => {
            let _ = std::fs::remove_dir(folder);
            let gone = matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied);
            return Err(gone.then_some(Halt::Gone));
        }
    };
    std::fs::create_dir_all(folder).map_err(|_| None)?;
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let part = folder.join(format!(".{name}.part"));
    let copied = (|| -> Result<(), Option<Halt>> {
        // Apple's file systems clone a file in no time and no space.
        #[cfg(target_vendor = "apple")]
        if as_it_is && from.metadata().is_ok_and(|m| m.is_file()) {
            return std::fs::copy(src, &part).map(|_| ()).map_err(|_| None);
        }
        let mut out: Box<dyn Out> = if as_it_is { Box::new(std::fs::File::create(&part).map_err(|_| None)?) } else { Box::new(vault.writer(&part).map_err(|_| None)?) };
        let mut buf = vec![0u8; 1 << 20];
        loop {
            if let Some(h) = halt() {
                return Err(Some(h));
            }
            let n = from.read(&mut buf).map_err(|_| None)?;
            if n == 0 {
                return out.end().map_err(|_| None);
            }
            out.write_all(&buf[..n]).map_err(|_| None)?;
        }
    })();
    match copied.and_then(|()| std::fs::rename(&part, to).map_err(|_| None)) {
        Ok(()) => Ok(()),
        // As if the app had died here: the next start tidies it.
        Err(Some(Halt::Stopped)) => Err(Some(Halt::Stopped)),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_dir(folder);
            Err(e)
        }
    }
}

/// After a restart, a message whose files are in our outbox under the path
/// the data folder had before: an iPhone may give the app's data another
/// when the app is updated. They're in `dir` now, named as they were and
/// for this message ([`place_in`]). Any other file stays where it's said to
/// be: an `outbox` elsewhere may be the user's own.
pub fn follow_the_folder(dir: &Path, s: &mut Saved) {
    let Some(data) = dir.parent() else { return };
    for (i, p) in s.msg.attachments.iter_mut().enumerate() {
        let was = PathBuf::from(p.as_str());
        let named = s.scheduled.map_or(s.sent_at, |w| w.id);
        let now = match s.scheduled {
            // One of several files scheduled together: which, its folder says.
            Some(_) => match scheduled_index(&was, named) {
                Some(i) => place_in(dir, named, i, &was),
                None => continue,
            },
            None => place_in(dir, named, i, &was),
        };
        let ours = now.strip_prefix(data).is_ok_and(|tail| was.ends_with(tail));
        if was.starts_with(dir) || !ours || !crate::files::is_file(&now) {
            continue;
        }
        for t in s.temp.iter_mut().filter(|t| **t == was) {
            *t = now.clone();
        }
        *p = now.to_string_lossy().into_owned();
    }
}

/// Which file of the message scheduled as `id` this is, by its folder.
fn scheduled_index(p: &Path, id: u64) -> Option<usize> {
    p.parent()?.file_name()?.to_str()?.strip_prefix(&format!("{id}-"))?.parse().ok()
}

/// A scheduled message's files, after a restart: where they are now
/// ([`follow_the_folder`]).
pub fn scheduled_follow(dir: &Path, id: u64, files: &mut [String]) {
    for f in files.iter_mut() {
        let was = PathBuf::from(f.as_str());
        let Some(i) = scheduled_index(&was, id) else { continue };
        let now = place_in(dir, id, i, &was);
        if !was.starts_with(dir) && crate::files::is_file(&now) {
            *f = now.to_string_lossy().into_owned();
        }
    }
}

/// Our own copy of a file to be sent later, in the outbox under `id`:
/// cleaned of where and with what it was taken right away (crate::
/// clean_media), while the person who picked it is there to hear that it
/// can't be. The file it's made from stays: the caller's to remove, once
/// the message is kept.
pub fn keep_for_later(dir: &Path, id: u64, i: usize, src: &str, vault: &Vault) -> Result<String, crate::clean_media::Trouble> {
    use crate::clean_media::Trouble;
    let src = Path::new(src);
    let to = place_in(dir, id, i, src);
    let folder = to.parent().unwrap_or(dir).to_path_buf();
    let made = match crate::clean_media::ready(src, false, &|| folder.clone(), vault, &|| false)? {
        Some(copy) => copy,
        None => {
            copy_one(src, &to, false, &|| None, vault).map_err(|h| {
                Trouble::Io(match h {
                    Some(_) => std::io::ErrorKind::NotFound.into(),
                    None => std::io::Error::other(tr!("no room to keep a copy of it", in "why a file couldn't be kept to send later")),
                })
            })?;
            to
        }
    };
    Ok(made.to_string_lossy().into_owned())
}

/// After a restart, a message whose files were still being copied when the
/// app closed: the copies that were done are its now (a copy has its name
/// only once whole), half-made ones go, and the rest are copied again if
/// it's retried.
pub fn settle(dir: &Path, s: &mut Saved) {
    if !s.copying {
        return;
    }
    let mut all = true;
    for (i, p) in s.msg.attachments.iter_mut().enumerate() {
        let src = PathBuf::from(p.as_str());
        if src.starts_with(dir) {
            continue;
        }
        let to = place_in(dir, s.sent_at, i, &src);
        let (folder, name) = (to.parent().unwrap_or(dir).to_path_buf(), to.file_name().unwrap_or_default());
        let _ = std::fs::remove_file(folder.join(format!(".{}.part", name.to_string_lossy())));
        if crate::files::is_file(&to) {
            // Ours, moved or copied: the copy is it now.
            if s.temp.contains(&src) {
                remove_files(std::slice::from_ref(&src));
                s.temp.retain(|t| t != &src);
            }
            s.temp.push(to.clone());
            *p = to.to_string_lossy().into_owned();
        } else {
            let _ = std::fs::remove_dir(&folder);
            all = false;
        }
    }
    s.copying = !all;
}

/// A file to send is still there to read. A pipe or a device counts if
/// it's there: opening one could wait for its other end.
pub fn readable(p: &str) -> bool {
    match std::fs::metadata(p) {
        Ok(m) if m.is_file() => std::fs::File::open(p).is_ok(),
        Ok(m) => !m.is_dir(),
        Err(_) => false,
    }
}

/// A text's place in its chat's line: it goes once the one before it is
/// done (sent, or failed), so quick messages arrive in the order they were
/// typed, as Signal's apps send them. Files have no place in it: like
/// Signal's media queue, a text doesn't wait behind an upload.
pub struct Turn {
    /// Done when the one before is.
    after: Option<tokio::sync::oneshot::Receiver<()>>,
    /// Dropped when this one is done.
    done: tokio::sync::oneshot::Sender<()>,
}

impl Turn {
    /// Wait for the one before; then hold this, and drop it once done.
    /// Cancelled meanwhile, it gives up its place without letting the next
    /// one past the one before.
    pub async fn wait(self, progress: &SendProgress) -> BResult<tokio::sync::oneshot::Sender<()>> {
        let Turn { after, done } = self;
        let Some(mut after) = after else { return Ok(done) };
        tokio::select! {
            biased;
            _ = &mut after => Ok(done),
            _ = progress.cancelled() => {
                tokio::spawn(async move {
                    let _ = after.await;
                    drop(done);
                });
                Err(BackendError::Cancelled)
            }
        }
    }
}

/// Messages on their way out, oldest first.
#[derive(Default)]
pub struct Outbox {
    pub items: Vec<Pending>,
    /// The last timestamp handed out, so two never share one.
    pub last_ts: u64,
    /// Each chat's last text in line: its timestamp, and done when it is.
    lines: HashMap<GroupId, (u64, tokio::sync::oneshot::Receiver<()>)>,
    /// Held while the store's copy is brought up to date, so two updates
    /// to one message reach it in the order they were made.
    pub saving: Arc<Mutex<()>>,
    /// The spam check Signal last asked for, until it's answered
    /// (client/challenge.rs).
    pub challenge: Option<crate::challenge::Challenge>,
}

impl Outbox {
    pub fn get(&self, group: &GroupId, sent_at: u64) -> Option<&Pending> {
        self.items.iter().find(|p| &p.group == group && p.sent_at == sent_at)
    }

    pub fn get_mut(&mut self, group: &GroupId, sent_at: u64) -> Option<&mut Pending> {
        self.items.iter_mut().find(|p| &p.group == group && p.sent_at == sent_at)
    }

    pub fn remove(&mut self, group: &GroupId, sent_at: u64) -> Option<Pending> {
        let i = self.items.iter().position(|p| &p.group == group && p.sent_at == sent_at)?;
        Some(self.items.remove(i))
    }

    /// A timestamp for a new message: now, but after `floor` (our newest
    /// message there) and after the last one we handed out. Never right
    /// after: that's where the video of a card in it goes
    /// ([`crate::card_video::video_at`]).
    pub fn fresh_ts(&mut self, now: u64, floor: u64) -> u64 {
        // A linked device with its clock far ahead mustn't drag ours along.
        let floor = if floor > now + 10 * 60_000 { 0 } else { floor };
        let ts = now.max(floor + 2).max(self.last_ts + 2);
        self.last_ts = ts;
        ts
    }

    /// A place at the end of `group`'s line for the text stamped `sent_at`.
    pub fn take_turn(&mut self, group: GroupId, sent_at: u64) -> Turn {
        let (done, rx) = tokio::sync::oneshot::channel();
        let after = self.lines.insert(group, (sent_at, rx)).map(|(_, r)| r);
        Turn { after, done }
    }

    /// The text stamped `sent_at` is done: if it was the last in line, the
    /// line is empty.
    pub fn end_turn(&mut self, group: &GroupId, sent_at: u64) {
        if self.lines.get(group).is_some_and(|(at, _)| *at == sent_at) {
            self.lines.remove(group);
        }
    }

    /// The last of ours still going here (not failed): slowmode counts it
    /// as posted.
    pub fn newest_going(&self, group: &GroupId) -> Option<u64> {
        self.items.iter().filter(|p| &p.group == group && !p.view.failed()).map(|p| p.sent_at).max()
    }

    /// Each chat's newest of ours still going (not failed), for slowmode.
    pub fn newest_going_by_group(&self) -> HashMap<GroupId, u64> {
        let mut out: HashMap<GroupId, u64> = HashMap::new();
        for p in self.items.iter().filter(|p| !p.view.failed()) {
            let at = out.entry(p.group).or_default();
            *at = (*at).max(p.sent_at);
        }
        out
    }

    /// Ones kept from before a restart, as failed, in time order. The
    /// spam check the newest held-up one met is the one to answer again.
    pub fn restore(&mut self, saved: Vec<Saved>) {
        let mut asked: Option<(u64, crate::challenge::Challenge)> = None;
        for s in saved {
            if self.get(&s.group, s.sent_at).is_some() {
                continue;
            }
            self.last_ts = self.last_ts.max(s.sent_at);
            if let Some(c) = &s.challenge {
                if asked.as_ref().is_none_or(|(at, _)| s.sent_at > *at) {
                    asked = Some((s.sent_at, c.clone()));
                }
            }
            self.items.push(Pending::restored(s));
        }
        self.items.sort_by_key(|p| p.sent_at);
        if self.challenge.is_none() {
            self.challenge = asked.map(|(_, c)| c);
        }
    }

    /// What the store keeps of one: with the spam check it's held up by.
    pub fn saved(&self, group: &GroupId, sent_at: u64) -> Option<Saved> {
        let p = self.get(group, sent_at)?;
        let mut s = p.saved();
        if p.view.failed() && p.view.verify {
            s.challenge = self.challenge.clone();
        }
        Some(s)
    }

    /// A new post on its way, by its thread's id.
    pub fn post(&self, id: &str) -> Option<&Pending> {
        self.items.iter().find(|p| p.post.as_ref().is_some_and(|n| n.id == id))
    }

    /// Where the local file behind a [`local_id`] is ([`Pending::places`]).
    pub fn local_places(&self, id: &str) -> Option<Vec<String>> {
        let (at, i) = parse_local_id(id)?;
        Some(self.items.iter().find(|p| p.sent_at == at)?.places(i))
    }

    /// Every file a message here still needs.
    pub fn files(&self) -> Vec<PathBuf> {
        self.items.iter().flat_map(|p| p.msg.attachments.iter().map(PathBuf::from).chain(p.temp.iter().cloned())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn view_once_is_photos_and_videos() {
        for ok in ["a.PNG", "b.jpeg", "c.heic", "d.mov", "e.webm"] {
            assert!(view_once_ext(ok, "", "").is_some(), "{ok}");
        }
        for no in ["a.gif", "b.pdf", "c", "d.m4a"] {
            assert_eq!(view_once_ext(no, "", ""), None, "{no}");
        }
        // A picked file with no extension: its name's, else its type's.
        assert_eq!(view_once_ext("/cache/image_picker123", "IMG_1.HEIC", "image/heic"), Some("heic"));
        assert_eq!(view_once_ext("/cache/image_picker123", "", "image/jpeg"), Some("jpg"));
        assert_eq!(view_once_ext("/cache/x.bin", "clip", "video/quicktime"), Some("mov"));
        assert_eq!(view_once_ext("/cache/x", "x", "image/gif"), None, "a GIF isn't sent view-once");
    }

    #[test]
    fn labels() {
        let mut v = SendingView { stage: SendStage::Uploading, done: 1_200_000, total: 3_400_000, measured: true, ..Default::default() };
        assert_eq!(v.percent(), Some(35));
        assert_eq!(v.label(), "Sending… 35%");
        assert_eq!(v.bytes_label().as_deref(), Some("1.2 MB of 3.4 MB"));
        v.measured = false;
        assert_eq!(v.percent(), None);
        assert_eq!(v.label(), "Sending…");
        assert_eq!(v.bytes_label(), None);
        v.stage = SendStage::Sending;
        v.measured = true;
        assert_eq!(v.label(), "Sending…", "no figure once it's past uploading");
        v.stage = SendStage::Failed;
        assert_eq!(v.label(), "Couldn't send");
        let empty = SendingView { stage: SendStage::Uploading, measured: true, ..Default::default() };
        assert_eq!(empty.percent(), None, "nothing to divide by");
    }

    /// The phone reads the strip's words from the JSON, so they're core's;
    /// and the JSON still reads back.
    /// A card's video: the words have gone, so it's the video that's said
    /// to be on its way, in the app and after a restart.
    #[test]
    fn a_cards_video_says_what_it_is() {
        let of = CardVideo { link: "https://fixupx.com/owls/status/21".into(), name: "x-owls-1a2b3c4d.mp4".into(), files: vec!["https://video.twimg.com/a.mp4".into()], again: true, gone: false };
        let msg = OutgoingMessage { gif: true, ..Default::default() };
        let saved = Saved { group: GroupId([1; 32]), sent_at: 5001, msg, queued_at: 1, seen: 0, temp: vec![], error: None, place: String::new(), challenge: None, copying: false, post: None, scheduled: None, video: Some(of) };
        let back: Saved = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(back, saved);
        let p = Pending::restored(back);
        assert_eq!((p.view.label().as_str(), p.view.file_gone), ("Couldn't add the video", false), "it's fetched when it's tried again");
        let shown = p.attachments();
        assert_eq!((shown.len(), shown[0].file_name.as_deref(), shown[0].gif), (1, Some("x-owls-1a2b3c4d.mp4"), true));
        let going = |done| SendingView { stage: SendStage::Uploading, done, total: 200, measured: true, video: true, ..Default::default() };
        assert_eq!(SendingView { video: true, ..Default::default() }.label(), "Adding the video…");
        assert_eq!(going(84).label(), "Adding the video… 42%");
        assert_eq!(serde_json::to_value(going(84)).unwrap()["video"], true);
    }

    #[test]
    fn json_carries_the_words() {
        let v = SendingView { stage: SendStage::Uploading, done: 500, total: 800, measured: true, can_cancel: true, ..Default::default() };
        let j = serde_json::to_value(&v).unwrap();
        assert_eq!((j["percent"].clone(), j["label"].clone(), j["bytes_label"].clone()), (serde_json::json!(62), serde_json::json!("Sending… 62%"), serde_json::json!("500 B of 800 B")));
        assert_eq!((j["stage"].as_str(), j["can_cancel"].as_bool(), j.get("error")), (Some("uploading"), Some(true), None));
        assert_eq!(serde_json::from_value::<SendingView>(j).unwrap(), v);
        let failed = SendingView { stage: SendStage::Failed, error: Some("no".into()), posted: true, ..Default::default() };
        let j = serde_json::to_value(&failed).unwrap();
        assert_eq!((j["label"].as_str(), j["percent"].is_null(), j["posted"].as_bool()), (Some("Couldn't make the thread"), true, Some(true)));
        assert_eq!(serde_json::from_value::<SendingView>(j).unwrap(), failed);
    }

    #[test]
    fn local_ids_round_trip() {
        assert_eq!(parse_local_id(&local_id(1_700_000_000_123, 2)), Some((1_700_000_000_123, 2)));
        assert_eq!(parse_local_id("a1b2c3"), None);
        assert_eq!(parse_local_id("sending:x:1"), None);
    }

    #[test]
    fn fresh_timestamps_never_repeat() {
        let mut o = Outbox::default();
        let a = o.fresh_ts(1000, 0);
        let b = o.fresh_ts(1000, 0);
        assert!(b > a);
        assert_eq!(o.fresh_ts(1000, 5000), 5002, "after our newest message there");
        assert_eq!(o.fresh_ts(2_000_000, 0), 2_000_000);
        assert_eq!(o.fresh_ts(2_000_000, 2_000_000 + 3_600_000), 2_000_002, "a clock an hour ahead is ignored");
    }

    #[tokio::test]
    async fn texts_take_turns_per_chat() {
        let (g, h) = (GroupId([1; 32]), GroupId([2; 32]));
        let mut o = Outbox::default();
        let (a, b, c, other) = (o.take_turn(g, 1), o.take_turn(g, 2), o.take_turn(g, 3), o.take_turn(h, 4));
        let (pa, pb, pc) = (SendProgress::none(), SendProgress::none(), SendProgress::none());
        // Another chat's line doesn't wait for this one's.
        let other = tokio::time::timeout(Duration::from_millis(50), other.wait(&pa)).await.expect("its own line").unwrap();
        let a = a.wait(&pa).await.unwrap();
        let b = tokio::spawn(async move { b.wait(&pb).await });
        let c = tokio::spawn(async move { c.wait(&pc).await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!b.is_finished(), "the second waits for the first");
        // The second gives up its place (cancelled while waiting)...
        drop(b);
        drop(a);
        // ...and the third goes once the first is done.
        tokio::time::timeout(Duration::from_millis(500), c).await.expect("the third goes").unwrap().unwrap();
        drop(other);
        o.end_turn(&h, 4);
        assert!(!o.lines.contains_key(&h));
        o.end_turn(&g, 1);
        assert!(o.lines.contains_key(&g), "only the last in line clears it");
    }

    #[tokio::test]
    async fn a_cancel_while_waiting_keeps_the_next_behind_the_one_before() {
        let g = GroupId([1; 32]);
        let mut o = Outbox::default();
        let (a, b, c) = (o.take_turn(g, 1), o.take_turn(g, 2), o.take_turn(g, 3));
        let a = a.wait(&SendProgress::none()).await.unwrap();
        let pb = SendProgress::none();
        let b = {
            let pb = pb.clone();
            tokio::spawn(async move { b.wait(&pb).await })
        };
        let c = tokio::spawn(async move { c.wait(&SendProgress::none()).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(pb.cancel());
        assert!(matches!(b.await.unwrap(), Err(BackendError::Cancelled)));
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!c.is_finished(), "still behind the first");
        drop(a);
        tokio::time::timeout(Duration::from_millis(500), c).await.expect("then it goes").unwrap().unwrap();
    }

    /// What's kept comes back failed: "Not sent before the app closed" if
    /// it was still going, else its reason; never under way, never in a
    /// line; and no later timestamp repeats one of them.
    #[test]
    fn kept_ones_come_back_failed() {
        let g = GroupId([3; 32]);
        let going = Saved {
            group: g,
            sent_at: 5000,
            msg: OutgoingMessage { body: "hi".into(), sent_at: Some(5000), ..Default::default() },
            queued_at: 4990,
            seen: 4000,
            temp: vec![],
            error: None,
            place: "Friends".into(),
            challenge: None,
            copying: false,
            post: None,
            scheduled: None,
            video: None,
        };
        let lost = Saved { sent_at: 4000, error: Some("connection lost".into()), ..going.clone() };
        let mut o = Outbox::default();
        o.restore(vec![going.clone(), lost.clone()]);
        assert_eq!(o.items.iter().map(|p| p.sent_at).collect::<Vec<_>>(), [4000, 5000], "in time order");
        let p = o.get(&g, 5000).unwrap();
        assert!(p.view.failed() && p.progress.is_none() && p.turn.is_none());
        assert_eq!(p.view.error.as_deref(), Some(INTERRUPTED.text()));
        assert_eq!(o.get(&g, 4000).unwrap().view.error.as_deref(), Some("connection lost"));
        assert_eq!(o.newest_going(&g), None, "failed ones don't hold slowmode");
        // Saved again as it is now: failed, with its reason.
        assert_eq!(p.saved(), Saved { error: Some(INTERRUPTED.text().into()), ..going.clone() });
        o.restore(vec![going]);
        assert_eq!(o.items.len(), 2, "not twice");
        assert_eq!(o.fresh_ts(1000, 0), 5002);
    }

    /// Picked files are copied under their own names, and files made for
    /// the message moved; removing them takes their folders too.
    #[test]
    fn files_are_copied_or_moved_into_the_outbox() {
        let root = std::env::temp_dir().join(format!("sg-outbox-files-{}-{}", std::process::id(), crate::now_ms()));
        let (picked, made, outbox) = (root.join("picked"), root.join("made"), root.join("data").join("outbox"));
        std::fs::create_dir_all(&picked).unwrap();
        std::fs::create_dir_all(&made).unwrap();
        let photo = picked.join("sky.png");
        let gif = made.join("giphy-owl.gif");
        std::fs::write(&photo, b"png").unwrap();
        std::fs::write(&gif, b"gif").unwrap();
        let paths = vec![photo.to_string_lossy().into_owned(), gif.to_string_lossy().into_owned()];
        let (sent, ours) = take_files(&outbox, 77, &paths, std::slice::from_ref(&gif), &|| None, &Vault::plain()).unwrap();
        assert_eq!(sent, [outbox.join("77-0").join("sky.png"), outbox.join("77-1").join("giphy-owl.gif")].map(|p| p.to_string_lossy().into_owned()));
        assert_eq!(ours.len(), 2);
        assert!(photo.exists(), "the user's own file stays");
        assert!(!gif.exists(), "ours moved");
        assert_eq!(std::fs::read(&sent[1]).unwrap(), b"gif");
        remove_files(&ours);
        assert_eq!(std::fs::read_dir(&outbox).unwrap().count(), 0, "folders and all");

        // One that can't be copied is sent from where it is.
        let missing = picked.join("gone.txt").to_string_lossy().into_owned();
        assert_eq!(take_files(&outbox, 78, std::slice::from_ref(&missing), &[], &|| None, &Vault::plain()), Err(Halt::Gone), "one that's gone stops it");
        assert_eq!(std::fs::read_dir(&outbox).unwrap().count(), 0, "no empty folder left");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// While its attempt moves its files in, the row's picture is found
    /// where it was or where it has got to: the message says where only
    /// once all of them are in.
    #[test]
    fn a_file_on_its_way_in_is_still_found() {
        for vault in [Vault::plain(), Vault::made_up()] {
            let root = std::env::temp_dir().join(format!("sg-outbox-way-{}", uuid::Uuid::new_v4().simple()));
            let outbox = root.join("outbox");
            std::fs::create_dir_all(&root).unwrap();
            let owl = root.join("owl.png");
            std::fs::write(&owl, crate::png::draw_emoji(64, 0x8E6E53, crate::png::Face::Eyes)).unwrap();
            let paths = vec![owl.to_string_lossy().into_owned()];
            let mut p = Pending::restored(Saved {
                group: GroupId([3; 32]),
                sent_at: 77,
                msg: OutgoingMessage { attachments: paths.clone(), sent_at: Some(77), ..Default::default() },
                queued_at: 0,
                seen: 0,
                temp: vec![owl.clone()],
                error: None,
                place: String::new(),
                challenge: None,
                copying: true,
                post: None,
                scheduled: None,
                video: None,
            });
            let before = p.attachments();
            assert!(before[0].size > 0 && before[0].width == 64, "{before:?}");
            p.moving = Some(outbox.clone());
            assert_eq!(p.attachments(), before, "not there yet");
            let (sent, _) = take_files(&outbox, 77, &paths, &p.temp, &|| None, &vault).unwrap();
            assert!(!owl.exists());
            assert_eq!(p.attachments(), before, "moved, though the message doesn't say so yet");
            let mut o = Outbox::default();
            o.items.push(p);
            assert_eq!(o.local_places(&local_id(77, 0)), Some(vec![paths[0].clone(), sent[0].clone()]));
            assert_eq!(o.files(), [owl.clone(), owl]);
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    /// Cancelled, what was made goes (ours moved in too); stopped (the app
    /// closing), it's left as it is; a file gone stops it and takes the
    /// others' copies with it.
    #[test]
    fn a_copy_stops_when_asked() {
        let root = std::env::temp_dir().join(format!("sg-outbox-halt-{}-{}", std::process::id(), crate::now_ms()));
        let outbox = root.join("outbox");
        std::fs::create_dir_all(&root).unwrap();
        let (a, b) = (root.join("a.txt"), root.join("b.txt"));
        std::fs::write(&a, b"aaa").unwrap();
        std::fs::write(&b, b"bbb").unwrap();
        let paths = [&a, &b].map(|p| p.to_string_lossy().into_owned());
        // Cancelled once the first is done.
        let halt = || outbox.join("5-0").join("a.txt").exists().then_some(Halt::Cancelled);
        assert_eq!(take_files(&outbox, 5, &paths, &[], &halt, &Vault::plain()), Err(Halt::Cancelled));
        assert_eq!(std::fs::read_dir(&outbox).unwrap().count(), 0, "the first's copy went again");
        assert!(a.exists() && b.exists(), "the user's own files stay");

        // Stopped: the copies made so far stay, under their names.
        let stop = || outbox.join("6-0").join("a.txt").exists().then_some(Halt::Stopped);
        assert_eq!(take_files(&outbox, 6, &paths, &[], &stop, &Vault::plain()), Err(Halt::Stopped));
        assert!(outbox.join("6-0").join("a.txt").is_file());
        let _ = std::fs::remove_dir_all(&outbox);

        // The second is gone: the first's copy goes too.
        std::fs::remove_file(&b).unwrap();
        assert_eq!(take_files(&outbox, 7, &paths, &[], &|| None, &Vault::plain()), Err(Halt::Gone));
        assert_eq!(std::fs::read_dir(&outbox).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Only what was in our outbox for this very message, and still is, is
    /// looked for in the folder the app has now.
    #[test]
    fn only_our_own_files_follow_the_folder() {
        let root = std::env::temp_dir().join(format!("sg-outbox-follow-{}-{}", std::process::id(), crate::now_ms()));
        let (was, now) = (root.join("was").join("outbox"), root.join("now").join("outbox"));
        for f in ["9-0/a.jpg", "9-1/b.jpg", "7-2/c.jpg", "9-4/e.jpg"] {
            std::fs::create_dir_all(now.join(f).parent().unwrap()).unwrap();
            std::fs::write(now.join(f), b"x").unwrap();
        }
        let says = |p: PathBuf| p.to_string_lossy().into_owned();
        // Ours; another file's place; another message's; not there; the
        // user's own, of the same name.
        let named = [was.join("9-0/a.jpg"), was.join("9-0/b.jpg"), was.join("7-2/c.jpg"), was.join("9-3/d.jpg"), root.join("mine/e.jpg")];
        let mut s = Saved {
            group: GroupId([4; 32]),
            sent_at: 9,
            msg: OutgoingMessage { attachments: named.iter().cloned().map(says).collect(), sent_at: Some(9), ..Default::default() },
            queued_at: 9,
            seen: 0,
            temp: named[..4].to_vec(),
            error: None,
            place: String::new(),
            challenge: None,
            copying: false,
            post: None,
            scheduled: None,
            video: None,
        };
        follow_the_folder(&now, &mut s);
        let mut want = named.clone();
        want[0] = now.join("9-0/a.jpg");
        assert_eq!(s.msg.attachments.iter().map(PathBuf::from).collect::<Vec<_>>(), want);
        assert_eq!(s.temp, want[..4]);

        // One that was scheduled as 7: its file is there under that name,
        // the third of those it was scheduled with.
        let named = [was.join("7-2/c.jpg"), was.join("9-1/b.jpg")];
        let mut s = Saved {
            msg: OutgoingMessage { attachments: named.iter().cloned().map(says).collect(), ..s.msg.clone() },
            temp: named.to_vec(),
            scheduled: Some(Was { id: 7, alone: true }),
            ..s
        };
        follow_the_folder(&now, &mut s);
        let want = [now.join("7-2/c.jpg"), was.join("9-1/b.jpg")];
        assert_eq!(s.msg.attachments.iter().map(PathBuf::from).collect::<Vec<_>>(), want);
        assert_eq!(s.temp, want);
        // And while it's still scheduled.
        let mut files = named.clone().map(says);
        scheduled_follow(&now, 7, &mut files);
        assert_eq!(files, want.map(says));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// After a crash mid-copy: whole copies are taken, half-made ones go,
    /// and it's still copying if any file wasn't done.
    #[test]
    fn settling_after_a_crash_mid_copy() {
        let root = std::env::temp_dir().join(format!("sg-outbox-settle-{}-{}", std::process::id(), crate::now_ms()));
        let outbox = root.join("outbox");
        let (done, half, gif) = (root.join("done.png"), root.join("half.mp4"), root.join("made.gif"));
        std::fs::create_dir_all(outbox.join("9-0")).unwrap();
        std::fs::create_dir_all(outbox.join("9-1")).unwrap();
        std::fs::create_dir_all(outbox.join("9-2")).unwrap();
        std::fs::write(&done, b"png").unwrap();
        std::fs::write(&half, b"mp4").unwrap();
        std::fs::write(outbox.join("9-0").join("done.png"), b"png").unwrap();
        std::fs::write(outbox.join("9-1").join(".half.mp4.part"), b"mp").unwrap();
        // Ours, moved in before the crash.
        std::fs::write(outbox.join("9-2").join("made.gif"), b"gif").unwrap();
        let attachments = [&done, &half, &gif].map(|p| p.to_string_lossy().into_owned()).to_vec();
        let mut s = Saved {
            group: GroupId([4; 32]),
            sent_at: 9,
            msg: OutgoingMessage { attachments, sent_at: Some(9), ..Default::default() },
            queued_at: 9,
            seen: 0,
            temp: vec![gif.clone()],
            error: None,
            place: String::new(),
            challenge: None,
            copying: true,
            post: None,
            scheduled: None,
            video: None,
        };
        settle(&outbox, &mut s);
        let copy = |i: usize, n: &str| outbox.join(format!("9-{i}")).join(n).to_string_lossy().into_owned();
        assert_eq!(s.msg.attachments, [copy(0, "done.png"), half.to_string_lossy().into_owned(), copy(2, "made.gif")]);
        assert!(s.copying, "the half-made one is copied again on Retry");
        assert!(!outbox.join("9-1").exists(), "half-made copy gone");
        assert_eq!(s.temp, [PathBuf::from(copy(0, "done.png")), PathBuf::from(copy(2, "made.gif"))]);
        let p = Pending::restored(s.clone());
        assert!(!p.view.file_gone && p.view.error.as_deref() == Some(INTERRUPTED.text()), "{:?}", p.view);

        // The picked file went meanwhile: Delete only.
        std::fs::remove_file(&half).unwrap();
        let p = Pending::restored(s);
        assert!(p.view.file_gone && p.view.failed());
        assert_eq!(p.view.error.as_deref(), Some(FILE_GONE.text()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn cancel_is_refused_once_committed() {
        let seen = Arc::new(Mutex::new(vec![]));
        let s = seen.clone();
        let p = SendProgress::new(move |r| s.lock().unwrap().push(r));
        p.uploading(1, 2, true);
        assert!(p.can_cancel());
        p.commit().unwrap();
        assert!(!p.cancel(), "too late");
        assert!(!p.is_cancelled());
        assert_eq!(*seen.lock().unwrap(), vec![Report::Uploading { done: 1, total: 2, measured: true }, Report::Sending]);

        let q = SendProgress::none();
        let waiting = {
            let q = q.clone();
            tokio::spawn(async move { q.unless_cancelled(std::future::pending::<BResult<()>>()).await })
        };
        tokio::task::yield_now().await;
        assert!(q.cancel());
        assert!(matches!(waiting.await.unwrap(), Err(BackendError::Cancelled)));
        assert!(matches!(q.commit(), Err(BackendError::Cancelled)), "nothing goes out after a cancel");
    }
}
