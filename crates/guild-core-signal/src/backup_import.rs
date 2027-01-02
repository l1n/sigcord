//! Signal's own on-device backup, read as a phone's history is
//! (docs/design/signal-backup-import.md): the folder, which snapshot in it
//! to use, the recovery key as people type it, why one is refused, and
//! every word the apps show about it. The backend opens and decrypts it
//! ([`crate::backend::Backend::open_backup`]); client/backup_import.rs runs
//! it.
//!
//! The folder comes from outside, so nothing in it is trusted: names are
//! checked before they're used, sizes are bounded, links aren't followed,
//! and nothing is ever written to it.

use crate::backend::{Attachment, BackendEvent};
use crate::stored::StoredMessage;
use crate::ids::MessageRef;
use crate::special::Special;
use crate::lang::Word;
use crate::{tr, tr_n, word};
use async_trait::async_trait;
use serde::Serialize;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use zeroize::Zeroizing;

/// A file bigger than this isn't an attachment of Signal's (100 MB at
/// most, and some padding).
pub const MAX_FILE: u64 = 128 << 20;
/// `main` bigger than this isn't read.
pub const MAX_MAIN: u64 = 16 << 30;
/// No folder of a backup's that we list has more in it.
const MAX_ENTRIES: usize = 10_000;
/// Only so many snapshots are looked at (Signal keeps two).
const MAX_SNAPSHOTS: usize = 5;
/// An attachment whose file never came with a transfer has an id that
/// starts so. Two of them can share an id, so a backup that has the file
/// gives the attachment its own id too.
pub const NEVER_CAME: &str = "transfer-gone:";

/// One thing in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
}

/// A folder the person chose, to read only: on a disk, or Android's
/// document tree. Paths are names under it, from [`checked`].
pub trait Folder: Send + Sync {
    fn list(&self, dir: &[&str]) -> io::Result<Vec<Entry>>;
    fn open(&self, file: &[&str]) -> io::Result<Box<dyn Read + Send>>;
}

/// A plain name: one that can't lead out of its folder.
// Not translated: an app gets `Refusal::Unreadable` for these, here and below.
fn checked(name: &str) -> io::Result<&str> {
    let bad = name.is_empty() || name.len() > 255 || name == "." || name == ".." || name.contains(['/', '\\', ':', '\0']);
    if bad {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file name"));
    }
    Ok(name)
}

/// One on a disk.
pub struct DiskFolder(PathBuf);

impl DiskFolder {
    pub fn new(root: impl Into<PathBuf>) -> DiskFolder {
        DiskFolder(root.into())
    }

    /// Under the root with no link on the way: one could point anywhere.
    fn at(&self, path: &[&str]) -> io::Result<(PathBuf, std::fs::Metadata)> {
        let mut p = self.0.clone();
        let mut meta = std::fs::metadata(&p)?;
        for name in path {
            p.push(checked(name)?);
            meta = std::fs::symlink_metadata(&p)?;
            if meta.file_type().is_symlink() {
                // Not translated: see `checked`.
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "a link in the backup"));
            }
        }
        Ok((p, meta))
    }
}

impl Folder for DiskFolder {
    fn list(&self, dir: &[&str]) -> io::Result<Vec<Entry>> {
        let (p, _) = self.at(dir)?;
        let mut out = vec![];
        for e in std::fs::read_dir(p)?.take(MAX_ENTRIES) {
            let e = e?;
            let (Ok(name), Ok(meta)) = (e.file_name().into_string(), e.metadata()) else { continue };
            if meta.is_dir() || meta.is_file() {
                out.push(Entry { name, dir: meta.is_dir(), size: meta.len() });
            }
        }
        Ok(out)
    }

    fn open(&self, file: &[&str]) -> io::Result<Box<dyn Read + Send>> {
        let (p, meta) = self.at(file)?;
        // A pipe or device would wait for ever.
        if !meta.is_file() {
            // Not translated: see `checked`.
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a plain file"));
        }
        Ok(Box::new(std::fs::File::open(p)?))
    }
}

/// Set to stop an import; what it has added stays.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn now(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn asked(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The 64-character key Signal shows for its backups: never in a log, and
/// wiped once done with.
#[derive(Clone)]
pub struct RecoveryKey(Zeroizing<String>);

impl std::fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryKey(…)")
    }
}

impl RecoveryKey {
    pub const LEN: usize = 64;

    /// As typed or pasted: in groups and capitals as Signal shows it, where
    /// `#` stands for the letter O and `=` for zero.
    pub fn parse(typed: &str) -> Result<RecoveryKey, Refusal> {
        let mut key = Zeroizing::new(String::with_capacity(Self::LEN));
        let mut len = 0;
        for c in typed.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let c = match c {
                '#' => 'o',
                '=' => '0',
                c => c.to_ascii_lowercase(),
            };
            if !c.is_ascii_alphanumeric() {
                return Err(Refusal::BadKey { len: None });
            }
            len += 1;
            if len <= Self::LEN {
                key.push(c);
            }
        }
        if len == Self::LEN { Ok(RecoveryKey(key)) } else { Err(Refusal::BadKey { len: Some(len) }) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a backup isn't imported, or stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The key from linking doesn't open it, or (`wrong`) the typed one.
    NeedsKey { wrong: bool },
    /// Not a recovery key at all: this many characters, or one it can't have.
    BadKey { len: Option<usize> },
    NotABackup,
    /// A single snapshot, whose files are beside it.
    OneSnapshot,
    OtherAccount,
    /// Signal hasn't finished writing it.
    Unfinished,
    /// Made by a Signal newer than we know.
    Newer,
    Damaged,
    /// The folder, or something in it, couldn't be read.
    Unreadable,
    /// A history or a backup is coming in already.
    Busy,
    NoSpace,
    Cancelled,
    /// The app closed during it.
    Interrupted,
    /// This app can't (a bot's backend).
    Unsupported,
}

impl Refusal {
    /// A key can put it right: show the field.
    pub fn needs_key(&self) -> bool {
        matches!(self, Refusal::NeedsKey { .. } | Refusal::BadKey { .. })
    }

    pub fn title(&self) -> &'static str {
        match self {
            Refusal::NeedsKey { wrong: false } => tr!("This backup needs its recovery key"),
            Refusal::NeedsKey { wrong: true } => tr!("That key doesn’t open this backup"),
            Refusal::BadKey { .. } => tr!("That isn’t a whole recovery key"),
            Refusal::NotABackup => tr!("There’s no Signal backup in that folder"),
            Refusal::OneSnapshot => tr!("Choose the whole backup folder"),
            Refusal::OtherAccount => tr!("That backup is another Signal account’s"),
            Refusal::Unfinished => tr!("That backup isn’t finished"),
            Refusal::Newer => tr!("That backup is newer than sigcord can read"),
            Refusal::Damaged => tr!("That backup is damaged"),
            Refusal::Unreadable => tr!("Couldn’t read that folder"),
            Refusal::Busy => tr!("Older messages are already coming in"),
            Refusal::NoSpace => tr!("There isn’t enough free space"),
            Refusal::Cancelled => tr!("The import was stopped"),
            Refusal::Interrupted => tr!("The import was cut short"),
            Refusal::Unsupported => tr!("Backups can’t be imported here"),
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Refusal::NeedsKey { wrong: false } => tr!("It’s the 64 letters and digits Signal gave you when you turned on-device backups on. In Signal, look for “View recovery key” in the backup settings. sigcord uses it for this import and doesn’t keep it.").into(),
            Refusal::NeedsKey { wrong: true } => tr!("Check it against the one in Signal’s backup settings. If you’ve made a new recovery key since this backup, it needs the old one.").into(),
            Refusal::BadKey { len: Some(n) } => tr_n!(n = *n, "It has 64 letters and digits; this has {n}.", in "a recovery key"),
            Refusal::BadKey { len: None } => tr!("It has 64 characters: letters, digits, # and =.", in "a recovery key").into(),
            Refusal::NotABackup => tr!("Choose the folder named SignalBackups, or the one it’s in. Older Android backups (one file ending in .backup) can’t be imported.").into(),
            Refusal::OneSnapshot => tr!("That’s one part of it. Choose the folder named SignalBackups, which it’s in.").into(),
            Refusal::OtherAccount => tr!("Only a backup of the account sigcord is linked to can be imported.").into(),
            Refusal::Unfinished => tr!("Signal may still be saving it. Wait until it’s done, or make a new backup, and copy the whole folder.").into(),
            Refusal::Newer => tr!("Update sigcord, then try again.").into(),
            Refusal::Damaged => tr!("Some of it is missing or has changed. Copy the folder again, or make a new backup in Signal.").into(),
            Refusal::Unreadable => tr!("Check that it’s still there and that sigcord may open it. If it’s in cloud storage, download it first.").into(),
            Refusal::Busy => tr!("Wait until that’s done, then try again.", in "older messages are still coming in").into(),
            Refusal::NoSpace => tr!("Free some up, then import the backup again. What was added so far stays.", in "space on this device").into(),
            Refusal::Cancelled => tr!("What was added so far stays. Import the backup again for the rest.").into(),
            Refusal::Interrupted => tr!("sigcord closed before it was done. What was added so far stays; import the backup again for the rest.").into(),
            Refusal::Unsupported => String::new(),
        }
    }

    /// For the phone apps.
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({ "title": self.title(), "detail": self.detail(), "needs_key": self.needs_key() })
    }
}

/// For the log: people read [`Refusal::title`] and the rest.
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Refusal {}

/// What the apps' import screen says.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Words {
    /// Its line in settings, and its own title.
    pub title: Word,
    pub about: Word,
    /// On the screen itself.
    pub how: Word,
    pub choose: Word,
    pub choose_again: Word,
    pub key_label: Word,
    pub import: Word,
    pub cancel: Word,
    /// While it's looked at.
    pub checking: Word,
}

pub const WORDS: Words = Words {
    title: word!("Import a Signal backup"),
    about: word!("Add older messages from the backup Signal keeps in a folder."),
    how: word!("In Signal, turn on on-device backups and make one. Then choose its folder, SignalBackups. If the backup was made on another device, copy the whole folder here first.\n\nYour older messages are added to the ones here. Nothing here is changed or removed, and the backup is only read."),
    choose: word!("Choose Folder", in "a button: the folder with a Signal backup"),
    choose_again: word!("Choose Another Folder", in "a button: the folder with a Signal backup"),
    key_label: word!("Recovery key", in "over a box to type it in: Signal calls it that"),
    import: word!("Import", in "a button: brings messages over from a Signal backup"),
    cancel: word!("Cancel", in "a button"),
    checking: word!("Checking the backup", in "while sigcord looks at a Signal backup"),
};

/// One whole backup in the folder: its messages, with the files they name
/// in a folder all snapshots share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// "SignalBackups", if that's under the chosen folder.
    base: Option<&'static str>,
    name: String,
    /// `main`'s size.
    pub main: u64,
}

const PARENT: &str = "SignalBackups";
const PREFIX: &str = "signal-backup-";

/// `signal-backup-2026-12-24-23-59-58`, so that names sort by time. One
/// still being written on Android ends in `-tmp`.
fn is_snapshot(name: &str) -> bool {
    name.strip_prefix(PREFIX).is_some_and(|t| {
        t.len() == 19 && t.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7 | 10 | 13 | 16) { b == b'-' } else { b.is_ascii_digit() })
    })
}

impl Snapshot {
    pub fn open_main(&self, f: &dyn Folder) -> io::Result<Box<dyn Read + Send>> {
        self.open(f, "main")
    }

    /// Small, so read whole: at most `max` bytes.
    pub fn metadata(&self, f: &dyn Folder, max: u64) -> io::Result<Vec<u8>> {
        let mut out = vec![];
        self.open(f, "metadata")?.take(max + 1).read_to_end(&mut out)?;
        if out.len() as u64 > max {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(out)
    }

    fn open(&self, f: &dyn Folder, what: &str) -> io::Result<Box<dyn Read + Send>> {
        let path: Vec<&str> = self.base.into_iter().chain([self.name.as_str(), what]).collect();
        f.open(&path)
    }

    /// An attachment's file, by its name: 64 hex digits, in the folder
    /// named by the first two.
    pub fn open_file(&self, f: &dyn Folder, name: &str) -> io::Result<Box<dyn Read + Send>> {
        if name.len() != 64 || !name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            // Not translated: see `checked`.
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not an attachment's name"));
        }
        let path: Vec<&str> = self.base.into_iter().chain(["files", &name[..2], name]).collect();
        f.open(&path)
    }
}

/// The whole snapshots in a chosen folder, newest first. It may be
/// SignalBackups (perhaps renamed when copied) or the folder it's in.
pub fn snapshots(f: &dyn Folder) -> Result<Vec<Snapshot>, Refusal> {
    let unreadable = |e: io::Error| {
        tracing::info!("signal backup: couldn't list the folder: {:?}", e.kind());
        Refusal::Unreadable
    };
    let top = f.list(&[]).map_err(unreadable)?;
    let has = |l: &[Entry], name: &str, dir: bool| l.iter().any(|e| e.dir == dir && e.name == name);
    let (base, list) = if has(&top, PARENT, true) {
        (Some(PARENT), f.list(&[PARENT]).map_err(unreadable)?)
    } else if has(&top, "main", false) && has(&top, "metadata", false) {
        return Err(Refusal::OneSnapshot);
    } else {
        (None, top)
    };
    let mut names: Vec<&str> = list.iter().filter(|e| e.dir && is_snapshot(&e.name)).map(|e| e.name.as_str()).collect();
    names.sort_unstable_by(|a, b| b.cmp(a));
    let mut unfinished = list.iter().any(|e| e.dir && e.name.strip_suffix("-tmp").is_some_and(is_snapshot));
    let mut out = vec![];
    for name in names.into_iter().take(MAX_SNAPSHOTS) {
        let dir: Vec<&str> = base.into_iter().chain([name]).collect();
        let inside = f.list(&dir).map_err(unreadable)?;
        match inside.iter().find(|e| !e.dir && e.name == "main") {
            // Desktop and iPhone write `metadata` after `main`.
            Some(main) if main.size > 0 && has(&inside, "metadata", false) => out.push(Snapshot { base, name: name.into(), main: main.size }),
            _ => unfinished = true,
        }
    }
    match (out.is_empty(), unfinished) {
        (false, _) => Ok(out),
        (true, true) => Err(Refusal::Unfinished),
        (true, false) => Err(Refusal::NotABackup),
    }
}

/// A file a message in the backup has.
#[derive(Clone, Debug)]
pub struct BackupFile {
    /// Its number in [`OpenBackup::files`].
    pub n: usize,
    pub target: MessageRef,
    /// Which of the message's files ([`files_of`]).
    pub place: usize,
    /// The attachment's id as the backup's copy of the message has it.
    pub id: String,
    pub size: u64,
}

/// A message's files, in an order both sides count them by.
pub fn files_of<'a>(attachments: &'a [Attachment], previews: &'a [crate::backend::LinkPreview], special: Option<&'a Special>) -> impl Iterator<Item = &'a Attachment> {
    let cards = match special {
        Some(Special::Contact { cards }) => cards.as_slice(),
        _ => &[],
    };
    attachments.iter().chain(previews.iter().filter_map(|p| p.image.as_ref())).chain(cards.iter().filter_map(|c| c.avatar.as_ref()))
}

pub fn file_at(m: &StoredMessage, place: usize) -> Option<&Attachment> {
    files_of(&m.attachments, &m.previews, m.special.as_ref()).nth(place)
}

pub fn file_at_mut(m: &mut StoredMessage, place: usize) -> Option<&mut Attachment> {
    let cards = match &mut m.special {
        Some(Special::Contact { cards }) => cards.as_mut_slice(),
        _ => &mut [],
    };
    m.attachments.iter_mut().chain(m.previews.iter_mut().filter_map(|p| p.image.as_mut())).chain(cards.iter_mut().filter_map(|c| c.avatar.as_mut())).nth(place)
}

/// Why one file wasn't had; the rest go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileMiss {
    /// Not in the folder.
    Gone,
    /// It didn't match its key or its message, or couldn't be read.
    Bad,
}

/// A backup whose key fits and whose messages are whole.
#[async_trait]
pub trait OpenBackup: Send + Sync {
    /// Its messages, as a transfer's come: `History`, `AcceptedBefore`,
    /// `TimerBefore`, `Contact`, and `HistoryTransfer`'s `Adding` for how
    /// far it is. Done when it returns.
    async fn messages(&self, to: tokio::sync::mpsc::UnboundedSender<BackendEvent>, stop: Stop) -> Result<(), Refusal>;
    /// The files those messages have, known once they're read.
    fn files(&self) -> Vec<BackupFile>;
    /// One, decrypted and checked. On a thread that may wait.
    fn read(&self, file: &BackupFile) -> Result<Vec<u8>, FileMiss>;
}

/// Room kept free on the disk.
pub const KEEP_FREE: u64 = 500 << 20;

/// Free bytes on the disk a path is on (`guild_keystore::free_space`).
pub type FreeSpace = fn(&Path) -> Option<u64>;

#[cfg(test)]
#[path = "backup_import/tests.rs"]
mod tests;
