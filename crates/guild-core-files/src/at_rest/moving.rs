//! Opening an account's files, encrypted or not, and moving a plain
//! account over (docs/design/encryption-at-rest.md, Moving a store over).
//!
//! Every file says by its first bytes what it is, so none has to be moved
//! with another: whatever a kill leaves, each is whole, old or new, and
//! the next start opens what's there. A file `X` is moved so:
//!
//! 1. `X.sealing` is written, synced, opened and compared with `X`. All
//!    files get this far before any goes further, so a full disk changes
//!    nothing.
//! 2. An earlier move's copy of `X` in `before-encryption/`, if any, goes,
//!    and `X.sealing` is renamed `X.checked`. That name alone says it
//!    checked out; an `X.sealing` is only ever deleted.
//! 3. `X` gets a second name in `before-encryption/`.
//! 4. `X.checked` is renamed over `X`.
//!
//! Not translated: its errors are the log's; what people read is at_rest/words.rs's.

use super::{key_name, kind, pages, random, sealed, Key, KeyId, KeyStore, Kind, Trouble, Vault, ENCRYPT_STORES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const JOURNAL: &str = "at-rest.json";
const MESSAGES: &str = "messages.redb";
const LOCK: &str = "at-rest.lock";
/// The plain files, kept until the encrypted ones have proved themselves.
const BEFORE: &str = "before-encryption";
const SEALING: &str = ".sigcord-sealing";
const CHECKED: &str = ".sigcord-checked";
/// Room to leave on the disk, past what a move needs.
const SPARE: u64 = 200 << 20;
/// Runs on the encrypted files, each a minute or more, before the plain
/// ones go.
const GOOD_RUNS: u32 = 2;
/// How many builds that can open encrypted files we remember.
const MAX_PROVEN: usize = 20;
/// Moves begun and not finished before we stop trying at every start: one
/// that fails, or takes the app down with it, mustn't keep an account from
/// opening. From then on it's tried once a day.
const MAX_TRIES: u32 = 3;
/// Times in a row the key couldn't be had before we say there's another way.
const STUCK: u32 = 3;
const AGAIN_MS: u64 = 24 * 3600 * 1000;

/// An account's folder: presage's database, and core's own files (in the
/// same folder, or one inside it).
#[derive(Clone, Debug)]
pub struct Place {
    pub db: PathBuf,
    pub data: PathBuf,
}

/// presage's database, which core can't open: guild-presage does.
pub trait SignalDb: Sync {
    /// Write what's in the plain database `from` into a new SQLCipher one
    /// at `to` under `key` ([`Vault::signal_db_key`]'s form), check that it
    /// opens and holds exactly the same, and close both. Fails if anyone
    /// else has `from` open. `said` hears bytes done, up to twice `from`'s
    /// size.
    fn seal(&self, from: &Path, to: &Path, key: &str, said: &dyn Fn(u64)) -> anyhow::Result<()>;
}

pub struct Start<'a> {
    pub place: &'a Place,
    pub keys: &'a dyn KeyStore,
    pub db: &'a dyn SignalDb,
    /// The build that would come back by itself if this start failed (an
    /// update's first minute); none where nothing would.
    pub back: Option<String>,
    /// Free bytes on the disk, where the system says.
    pub free: Option<u64>,
}

/// How an account's files are kept now, and why if they're plain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Encrypted,
    /// Encrypting is off in this build.
    Off,
    /// Not yet: this build has to have run a minute, then start again.
    Waiting,
    /// The person went on plain, having no key store then.
    Chosen,
    /// The key store can't be used, so they stay as they were.
    Trouble(Trouble),
    /// Not enough room for both copies: this many bytes are needed.
    NoRoom(u64),
    /// Moving them failed; they stay as they were.
    Failed(String),
}

#[derive(Debug)]
pub struct Opened {
    pub vault: Vault,
    pub state: State,
}

/// The files can't be opened now. Nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub trouble: Trouble,
    /// Nothing is kept here yet: the person may choose to go on plain.
    pub fresh: bool,
    /// The last starts and tries all ended here: linking again may be the
    /// only way on.
    pub stuck: bool,
}

impl Stopped {
    pub fn new(trouble: Trouble) -> Stopped {
        Stopped { trouble, fresh: false, stuck: false }
    }
}

/// This process, told from an earlier one.
static RUN: LazyLock<String> = LazyLock::new(|| {
    let mut b = [0u8; 8];
    let _ = random(&mut b);
    hex::encode(b)
});

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Journal {
    /// The key's id (its name in the key store), once made.
    key: Option<String>,
    /// [`Key::check`].
    check: String,
    /// The run that made it: the move waits for a later one, which shows
    /// that the key store keeps it.
    made_in: String,
    /// Builds that can open encrypted files and have run a minute.
    proven: Vec<String>,
    /// Minute-long runs on the encrypted files.
    good_runs: u32,
    /// The person went on with plain files, having no key store, until a
    /// key can be made.
    plain: bool,
    /// Why there's no key yet, if the last try to make one failed.
    #[serde(deserialize_with = "if_known")]
    no_key: Option<Trouble>,
    /// Moves begun since one last finished, and when the last was.
    tries: u32,
    tried_at: u64,
    /// Times in a row the key to files that need it couldn't be had.
    stops: u32,
}

/// One a newer build has a new name for is as good as none: it mustn't cost
/// the rest of the journal.
fn if_known<'d, D: serde::Deserializer<'d>>(d: D) -> Result<Option<Trouble>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

fn journal_path(p: &Place) -> PathBuf {
    p.db.with_file_name(JOURNAL)
}

impl Journal {
    fn read(p: &Place) -> Journal {
        std::fs::read(journal_path(p)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save(&self, p: &Place) -> io::Result<()> {
        Vault::plain().write_synced(journal_path(p), &serde_json::to_vec(self).expect("journal to json"))
    }

    fn id(&self) -> Option<KeyId> {
        hex::decode(self.key.as_ref()?).ok()?.try_into().ok()
    }
}

/// Whether an account's database is here, `db` or what [`settle`] makes it
/// from: a move ended between its two renames leaves nothing under `db`
/// itself. The phones ask before they start anything of the account's.
pub fn account_here(db: &Path) -> bool {
    db.exists() || super::beside(db, CHECKED).exists()
}

fn root(p: &Place) -> &Path {
    p.db.parent().unwrap_or(Path::new("."))
}

/// Core's folder, and those inside it with another account's files, set
/// aside when this one was linked ([`super::aside::set_aside`]).
fn homes(p: &Place) -> Vec<PathBuf> {
    let others = std::fs::read_dir(&p.data).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(super::aside::OTHER_ACCOUNT) && e.path().is_dir());
    let mut out: Vec<PathBuf> = others.map(|e| e.path()).collect();
    out.sort();
    out.insert(0, p.data.clone());
    out
}

/// The message stores there may be: this account's, and those set aside.
fn stores(p: &Place) -> Vec<PathBuf> {
    homes(p).into_iter().map(|h| h.join(MESSAGES)).collect()
}

fn suffixed(path: &Path, end: &str) -> bool {
    path.to_string_lossy().ends_with(end)
}

/// Every file under `dir`.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), out),
            Ok(t) if t.is_file() => out.push(e.path()),
            _ => {}
        }
    }
}

/// Core's files that are encrypted whole, and its folders of such files.
pub const WHOLE: [&str; 9] = ["guild-state.json.z", "guild-state.json", "friend-map.json.z", "stickers.json", "emoji.json", "picker.json", "reports.json", "apps.json", "gif-search.json"];
pub const FOLDERS: [&str; 4] = ["gifs", "sticker_drafts", "outbox", "outgoing"];

/// The files we encrypt whole, there now (not the databases).
fn files(p: &Place) -> Vec<PathBuf> {
    let homes = homes(p);
    let mut out: Vec<PathBuf> = homes
        .iter()
        .flat_map(|h| WHOLE.iter().map(|n| h.join(n)))
        .chain(["send-log.jsonl", "spam-tokens.json", "sticker-packs.json"].iter().map(|n| p.db.with_file_name(n)))
        .filter(|f| f.is_file())
        .collect();
    for d in homes.iter().flat_map(|h| FOLDERS.iter().map(|d| h.join(d))) {
        walk(&d, &mut out);
    }
    out.retain(|f| !suffixed(f, SEALING) && !suffixed(f, CHECKED));
    out
}

/// What's still plain, of all we keep.
fn plain_files(p: &Place) -> io::Result<Vec<PathBuf>> {
    let mut out = vec![];
    if kind(&p.db)? == Kind::PlainSqlite {
        out.push(p.db.clone());
    }
    for s in stores(p) {
        if kind(&s)? == Kind::PlainRedb {
            out.push(s);
        }
    }
    out.extend(files(p).into_iter().filter(|f| !sealed::file_is_sealed(f)));
    Ok(out)
}

/// Whether anything is encrypted.
fn any_sealed(p: &Place) -> io::Result<bool> {
    for f in std::iter::once(p.db.clone()).chain(stores(p)) {
        if kind(&f)? == Kind::Other {
            return Ok(true);
        }
    }
    Ok(files(p).iter().any(|f| sealed::file_is_sealed(f)))
}

fn sync_dir(dir: &Path) {
    // Not in this file's own tests, which move an account hundreds of
    // times and couldn't tell.
    if cfg!(all(unix, not(test))) {
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
    }
}

/// Where a file's plain copy waits.
fn kept(p: &Place, f: &Path) -> PathBuf {
    root(p).join(BEFORE).join(f.strip_prefix(root(p)).unwrap_or(f))
}

fn sealing(f: &Path) -> PathBuf {
    super::beside(f, SEALING)
}

/// Steps 2 to 4 for one file whose `X.sealing` checked out.
fn swap(p: &Place, f: &Path) -> io::Result<()> {
    let (keep, new) = (kept(p, f), super::beside(f, CHECKED));
    let (dir, home) = (keep.parent().expect("in a folder"), f.parent().expect("in a folder"));
    std::fs::create_dir_all(dir)?;
    if keep.exists() {
        std::fs::remove_file(&keep)?;
        sync_dir(dir);
    }
    tests_stop("swap")?;
    std::fs::rename(sealing(f), &new)?;
    sync_dir(home);
    tests_stop("checked")?;
    // Where a file can't have two names (Android), it's nowhere under its
    // own for a moment; `settle` finishes that.
    second_name(f, &keep).or_else(|_| std::fs::rename(f, &keep))?;
    sync_dir(dir);
    tests_stop("kept")?;
    std::fs::rename(&new, f)?;
    sync_dir(home);
    tests_stop("swapped")
}

/// Finish what a kill or a failure cut short: a checked file whose `X` had
/// gone to `before-encryption/` takes its place, and every other new file
/// goes, `X` being whole where it was.
fn settle(p: &Place) -> io::Result<()> {
    let mut all = vec![];
    walk(root(p), &mut all);
    if !p.data.starts_with(root(p)) {
        walk(&p.data, &mut all);
    }
    for new in all.iter().filter(|f| suffixed(f, CHECKED)) {
        let name = new.file_name().unwrap_or_default().to_string_lossy();
        let f = new.with_file_name(name.strip_suffix(CHECKED).expect("ends so"));
        let keep = kept(p, &f);
        if f.is_file() {
            if !keep.is_file() || same(&f, &keep)? {
                std::fs::remove_file(new)?;
                continue;
            }
            // Something plain made under its name meanwhile (an older
            // build, started by hand in between) isn't what we checked:
            // set aside.
            std::fs::rename(&f, super::beside(&f, &format!(".other-{}", crate::now_ms())))?;
        }
        std::fs::rename(new, &f)?;
        sync_dir(f.parent().expect("in a folder"));
    }
    for f in all.iter().filter(|f| ["", "-wal", "-shm", "-journal"].iter().any(|e| suffixed(f, &format!("{SEALING}{e}")))) {
        std::fs::remove_file(f)?;
    }
    Ok(())
}

fn same(a: &Path, b: &Path) -> io::Result<bool> {
    Ok(std::fs::metadata(a)?.len() == std::fs::metadata(b)?.len() && same_bytes(std::fs::File::open(a)?, std::fs::File::open(b)?, &|_| {})?)
}

/// Whether two readers give the same bytes to the end.
fn same_bytes(mut a: impl Read, mut b: impl Read, said: &dyn Fn(u64)) -> io::Result<bool> {
    let (mut x, mut y, mut at) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20], 0);
    loop {
        let (n, m) = (super::read_up_to(&mut a, &mut x)?, super::read_up_to(&mut b, &mut y)?);
        if n != m || x[..n] != y[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
        at += n as u64;
        said(at);
    }
}

/// The secret under `name`. A key store that failed for no reason it can
/// name, or finds nothing (Android's does either, now and then, with the
/// key there), is asked again, twice.
fn ask(keys: &dyn KeyStore, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
    for wait in [200, 800] {
        match keys.load(name) {
            Ok(None) | Err(Trouble::Failed(_) | Trouble::Missing) => tracing::warn!("the key store has no key for us; asking again"),
            answer => return answer,
        }
        std::thread::sleep(std::time::Duration::from_millis(if cfg!(test) { 0 } else { wait }));
    }
    keys.load(name)
}

fn load_key(keys: &dyn KeyStore, id: &KeyId, check: &str) -> Result<Key, Trouble> {
    let secret = zeroize::Zeroizing::new(ask(keys, &key_name(id))?.ok_or(Trouble::Missing)?);
    let key = Key::new(*id, &secret).ok_or(Trouble::WrongKey)?;
    if !check.is_empty() && key.check() != check {
        return Err(Trouble::WrongKey);
    }
    Ok(key)
}

/// A new key, in the key store and read back from it, and in the journal.
fn make_key(p: &Place, j: &mut Journal, keys: &dyn KeyStore) -> Result<Key, Trouble> {
    let key = Key::random()?;
    keys.store(&key.name(), key.secret())?;
    let back = load_key(keys, &key.id, &key.check())?;
    (j.key, j.check, j.made_in, j.no_key, j.plain) = (Some(hex::encode(key.id)), key.check(), RUN.clone(), None, false);
    j.save(p)?;
    Ok(back)
}

/// Held while files are looked at and moved: one start at a time, of any
/// process. Gone with the process, however it ends.
pub struct Lock(pub std::fs::File);

impl Drop for Lock {
    /// Said, not left to closing the file: a program we're just starting (a
    /// sound's player) has a copy of it until it runs, and closing ours
    /// would leave the lock held till then.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub fn lock(p: &Place) -> io::Result<Option<Lock>> {
    std::fs::create_dir_all(root(p))?;
    let f = std::fs::File::options().create(true).truncate(false).write(true).open(root(p).join(LOCK))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(Lock(f))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Room for a file as big as the smallest a database makes beside itself to
/// be opened at all. Tried, not reckoned: a Mac makes room as it's asked for.
pub(super) fn room(dir: &Path) -> io::Result<()> {
    let f = dir.join(".sigcord-room");
    let tried = a_file(&f);
    let _ = std::fs::remove_file(&f);
    match tried {
        Err(e) if matches!(Trouble::from(io::Error::from(e.kind())), Trouble::Full) => Err(e),
        // Whatever else is wrong there, opening the files says.
        _ => Ok(()),
    }
}

fn a_file(f: &Path) -> io::Result<()> {
    #[cfg(test)]
    super::tests::room_left()?;
    std::fs::write(f, [1; 32 << 10])
}

/// Before anything of an account's is opened: how its files are kept, and
/// what to open them with. Moves a plain account over when it may, which
/// can take minutes (`said`: bytes done, of how many), so never on a UI
/// thread. Fails only where the files can't be opened without a key we
/// can't have; nothing is changed then.
pub fn open(s: &Start, said: &dyn Fn(u64, u64)) -> Result<Opened, Stopped> {
    open_with(ENCRYPT_STORES, s, said)
}

/// [`open`], with encrypting on or off (tests).
#[doc(hidden)]
pub fn open_with(on: bool, s: &Start, said: &dyn Fn(u64, u64)) -> Result<Opened, Stopped> {
    open_as(on, s, &RUN, said)
}

/// [`open_with`], as a run named `run` would (tests, and the phones'
/// self-test: the move waits for a later run than the one that made the key).
#[doc(hidden)]
pub fn open_as(on: bool, s: &Start, run: &str, said: &dyn Fn(u64, u64)) -> Result<Opened, Stopped> {
    let p = s.place;
    let stop = Stopped::new;
    let io_stop = |e: io::Error| {
        // An iPhone's files, before it's first unlocked.
        let locked = cfg!(target_os = "ios") && e.kind() == io::ErrorKind::PermissionDenied;
        stop(if locked { Trouble::Locked } else { e.into() })
    };
    let plain = |state| Ok(Opened { vault: Vault::plain(), state });
    // Off, and nothing encrypted was ever here: as if this weren't.
    if !on && !journal_path(p).exists() && !root(p).join(BEFORE).exists() && !any_sealed(p).map_err(io_stop)? {
        return plain(State::Off);
    }
    let Some(_one) = lock(p).map_err(io_stop)? else { return Err(stop(Trouble::Busy)) };
    // Or SQLite, which writes to read, would only say "disk I/O error".
    room(root(p)).map_err(|e| Stopped { fresh: !p.db.exists() && !stores(p).iter().any(|s| s.exists()), ..io_stop(e) })?;
    settle(p).map_err(io_stop)?;
    let mut j = Journal::read(p);
    let may = |j: &Journal| match &s.back {
        // The build that would come back has to be able to open them.
        Some(b) => j.proven.contains(b),
        None => true,
    };

    if any_sealed(p).map_err(io_stop)? {
        // The files say which key, should the journal be lost.
        let named = || stores(p).into_iter().chain(files(p)).find_map(|f| sealed::key_of(&f));
        let Some(id) = j.id().or_else(named) else {
            // Only a database that's neither plain nor ever ours: damaged.
            // Opening it says so.
            return plain(State::Off);
        };
        let key = match load_key(s.keys, &id, &j.check) {
            Ok(k) => k,
            Err(trouble) => {
                j.stops = j.stops.saturating_add(1);
                let _ = j.save(p);
                return Err(Stopped { stuck: j.stops >= STUCK, ..stop(trouble) });
            }
        };
        if j.key.is_none() || j.stops > 0 {
            (j.key, j.check, j.stops) = (Some(hex::encode(id)), key.check(), 0);
            // A full disk doesn't keep them shut.
            if let Err(e) = j.save(p) {
                tracing::warn!("noting that our files opened: {e}");
            }
        }
        // One left plain, by a move that was cut short or an older build.
        let rest = plain_files(p).map_err(io_stop)?;
        if on && !rest.is_empty() && may(&j) && !resting(&j) {
            if let Err(e) = move_over(s, &mut j, &key, &rest, said) {
                tracing::warn!("encrypting the rest of our files: {e:?}");
            }
        }
        return Ok(Opened { vault: Vault::with(key), state: State::Encrypted });
    }

    if !on {
        return plain(State::Off);
    }
    let all = plain_files(p).map_err(io_stop)?;
    if j.plain {
        return plain(State::Chosen);
    }
    if !may(&j) {
        return plain(State::Waiting);
    }
    if all.is_empty() {
        // Nothing here yet: encrypted from the first byte.
        let key = match j.id().map(|id| load_key(s.keys, &id, &j.check)) {
            // One the key store has lost, that nothing was encrypted with.
            None | Some(Err(Trouble::Missing | Trouble::WrongKey)) => make_key(p, &mut j, s.keys),
            Some(key) => key,
        };
        return match key {
            Ok(key) => Ok(Opened { vault: Vault::with(key), state: State::Encrypted }),
            Err(trouble) => Err(Stopped { fresh: true, ..stop(trouble) }),
        };
    }
    // An account in plain files: after a minute's run made the key, a later
    // start moves it over.
    let Some(id) = j.id().filter(|_| !j.proven.is_empty() && j.made_in != run) else {
        return plain(match j.no_key {
            Some(t) if j.key.is_none() => State::Trouble(t),
            _ => State::Waiting,
        });
    };
    if resting(&j) {
        return plain(State::Failed("it didn't finish at the last starts; not tried again for a day".into()));
    }
    let key = match load_key(s.keys, &id, &j.check) {
        Ok(k) => k,
        Err(t) => {
            // Nothing needs it yet. One the store has lost is made anew.
            if matches!(t, Trouble::Missing | Trouble::WrongKey) {
                j.key = None;
                let _ = j.save(p);
            }
            return plain(State::Trouble(t));
        }
    };
    match move_over(s, &mut j, &key, &all, said) {
        Ok(()) => Ok(Opened { vault: Vault::with(key), state: State::Encrypted }),
        Err(e) => {
            tracing::warn!("encrypting our files: {e:?}; they stay as they were");
            // Failed among the swaps: some are encrypted, and open so.
            if any_sealed(p).map_err(io_stop)? {
                return Ok(Opened { vault: Vault::with(key), state: State::Encrypted });
            }
            plain(e)
        }
    }
}

/// Moving failed, or never finished, too often to try it at this start.
fn resting(j: &Journal) -> bool {
    // A clock put back doesn't stretch it.
    j.tries >= MAX_TRIES && (j.tried_at..j.tried_at.saturating_add(AGAIN_MS)).contains(&crate::now_ms())
}

/// Move these plain files over, all checked before the first is swapped.
fn move_over(s: &Start, j: &mut Journal, key: &Key, all: &[PathBuf], said: &dyn Fn(u64, u64)) -> Result<(), State> {
    let p = s.place;
    let failed = |e: anyhow::Error| State::Failed(format!("{e:#}"));
    let size = |f: &Path| std::fs::metadata(f).map_or(0, |m| m.len());
    // SQLite may still hold some in its journal.
    let of = |f: &PathBuf| size(f) + if *f == p.db { size(&super::beside(f, "-wal")) } else { 0 };
    let bytes: u64 = all.iter().map(of).sum();
    let need = bytes + bytes / 50 + SPARE;
    if s.free.is_some_and(|f| f < need) {
        return Err(State::NoRoom(need));
    }
    // Before it begins, for one that ends the app.
    (j.tries, j.tried_at) = (j.tries.saturating_add(1), crate::now_ms());
    j.save(p).map_err(|e| failed(e.into()))?;
    let made = (|| -> anyhow::Result<()> {
        let mut before = 0;
        for f in all {
            let mine = of(f) * 2;
            let tell = |n: u64| said((before + n.min(mine)).min(bytes * 2), bytes * 2);
            tell(0);
            seal_one(s, key, f, &tell)?;
            tests_stop("sealed")?;
            before += mine;
        }
        Ok(())
    })();
    if let Err(e) = made {
        let _ = settle(p);
        return Err(failed(e));
    }
    // From here each file is one or the other; a start after a kill goes on.
    // The plain copies made now have their own good runs to wait for.
    j.good_runs = 0;
    if let Err(e) = j.save(p).and_then(|()| all.iter().try_for_each(|f| swap(p, f))) {
        let _ = settle(p);
        return Err(failed(e.into()));
    }
    sweep_temps(p);
    j.tries = 0;
    if let Err(e) = j.save(p) {
        tracing::warn!("noting that our files are encrypted: {e}");
    }
    said(bytes * 2, bytes * 2);
    tracing::info!(files = all.len(), bytes, "our files are encrypted now");
    Ok(())
}

/// Plain leftovers of a save or a backup that a crash cut short.
fn sweep_temps(p: &Place) {
    for e in std::fs::read_dir(&p.data).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let half = |start: &str| name.strip_prefix(start).is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        if half("backup-") || half("restore-") {
            let _ = std::fs::remove_dir_all(e.path());
        } else if [".json.tmp", ".json.z.tmp", ".jsonl.new", ".json.new"].iter().any(|t| name.ends_with(t)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Step 1: `f`'s encrypted copy, on the disk and checked against it.
fn seal_one(s: &Start, key: &Key, f: &Path, said: &dyn Fn(u64)) -> anyhow::Result<()> {
    let new = sealing(f);
    if f == s.place.db {
        s.db.seal(f, &new, &super::sqlcipher_key(key), said)?;
        for more in ["-wal", "-shm", "-journal"] {
            anyhow::ensure!(!super::beside(f, more).exists() && !super::beside(&new, more).exists(), "the Signal database is still open");
        }
        super::on_disk(&std::fs::File::options().write(true).open(&new)?)?;
        return Ok(());
    }
    if f.file_name() == Some(MESSAGES.as_ref()) && f.parent().is_some_and(|d| homes(s.place).iter().any(|h| h == d)) {
        // Mended and closed as redb would, so its bytes stand still.
        drop(pages::plain_db(f, Some(pages::PASSING))?);
        let len = std::fs::metadata(f)?.len();
        pages::copy_in(std::fs::File::open(f)?, len, &new, key, said)?;
        let back = pages::PlainBytes::open(&new, key)?;
        anyhow::ensure!(back.len == len && same_bytes(std::fs::File::open(f)?, back, &|n| said(len + n))?, "the encrypted messages aren't the same");
        drop(pages::open_db(&new, key, Some(pages::PASSING))?);
        return Ok(());
    }
    if suffixed(f, ".jsonl") {
        let lines = sealed::log_read(f, None)?;
        sealed::log_add(&new, Some(key), &lines[..lines.len() / 2], true)?;
        tests_stop("half")?;
        sealed::log_add(&new, Some(key), &lines[lines.len() / 2..], false)?;
        anyhow::ensure!(sealed::log_read(&new, Some(key))? == lines, "the encrypted log isn't the same");
    } else {
        let mut w = sealed::Writer::new(io::BufWriter::new(super::create_private(&new)?), key)?;
        io::copy(&mut std::fs::File::open(f)?, &mut w)?;
        tests_stop("half")?;
        drop(w.finish()?);
        let back = sealed::Reader::new(io::BufReader::new(std::fs::File::open(&new)?), key)?;
        anyhow::ensure!(same_bytes(std::fs::File::open(f)?, back, &|_| {})?, "an encrypted file isn't the same");
    }
    super::on_disk(&std::fs::File::options().write(true).open(&new)?)?;
    Ok(())
}

/// How long the app has run since it opened its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ran {
    Minute,
    /// A day, in one run.
    Day,
}

/// The app has run a minute (and again, a day) since it opened its files:
/// this build works. Plain ones get their key made, for a later start to
/// move them; encrypted ones, once good for long enough, lose the plain
/// copy. Blocks on the key store.
pub fn after(ran: Ran, p: &Place, keys: &dyn KeyStore, build: &str) {
    after_with(ENCRYPT_STORES, ran, p, keys, build)
}

/// Whether [`after`] has anything to do for these files, now or later in
/// this run: a build to note, a key to make, a plain copy to delete. The
/// apps' timers end when it doesn't.
pub fn more_after(p: &Place, build: &str) -> bool {
    more_after_with(ENCRYPT_STORES, p, build)
}

#[doc(hidden)]
pub fn more_after_with(on: bool, p: &Place, build: &str) -> bool {
    if !on && !journal_path(p).exists() {
        return false;
    }
    let j = Journal::read(p);
    !j.proven.iter().any(|b| b == build) || root(p).join(BEFORE).exists() || (on && j.key.is_none())
}

#[doc(hidden)]
pub fn after_with(on: bool, ran: Ran, p: &Place, keys: &dyn KeyStore, build: &str) {
    if !on && !journal_path(p).exists() {
        return;
    }
    let done = (|| -> anyhow::Result<()> {
        let Some(_one) = lock(p)? else { anyhow::bail!("another start has them") };
        let mut j = Journal::read(p);
        if !j.proven.iter().any(|b| b == build) {
            j.proven.push(build.into());
            let extra = j.proven.len().saturating_sub(MAX_PROVEN);
            j.proven.drain(..extra);
            j.save(p)?;
        }
        if any_sealed(p)? {
            j.good_runs = if ran == Ran::Day { GOOD_RUNS } else { j.good_runs + 1 };
            j.save(p)?;
            let old = root(p).join(BEFORE);
            if j.good_runs >= GOOD_RUNS && old.exists() && plain_files(p)?.is_empty() {
                // Only while the key can still be had.
                let id = j.id().ok_or_else(|| anyhow::anyhow!("no key named"))?;
                load_key(keys, &id, &j.check).map_err(|t| anyhow::anyhow!("the key: {t:?}"))?;
                std::fs::remove_dir_all(&old)?;
                tracing::info!("the plain copy of our files is deleted");
            }
        } else if on && j.key.is_none() {
            if let Err(t) = make_key(p, &mut j, keys) {
                // For Privacy & Safety. Tried again in a later run.
                j.no_key = Some(t.clone());
                j.save(p)?;
                anyhow::bail!("making the key: {t:?}");
            }
        }
        Ok(())
    })();
    if let Err(e) = done {
        tracing::warn!("encryption at rest: {e:#}");
    }
}

/// The person goes on without encryption, having no key store: only where
/// nothing is kept yet.
pub fn stay_plain(p: &Place) -> io::Result<()> {
    std::fs::create_dir_all(root(p))?;
    let mut j = Journal::read(p);
    (j.plain, j.key) = (true, None);
    j.save(p)
}

/// The key is gone: set the files that need it aside (in `locked-<now>/`,
/// with the journal that names the key: deleted, never), and start again.
/// Core's plain copies from before the move come back if they're still
/// here. presage's never does: Signal's sessions have moved on since, and
/// messages sent with old ones would be lost without a word, so the app
/// links again.
pub fn start_over(p: &Place) -> io::Result<PathBuf> {
    let _one = lock(p)?.ok_or_else(|| io::Error::new(io::ErrorKind::ResourceBusy, "another start has them"))?;
    settle(p)?;
    let aside = root(p).join(format!("locked-{}", crate::now_ms()));
    let mut j = Journal::read(p);
    let to = |f: &Path| aside.join(f.strip_prefix(root(p)).unwrap_or(f));
    let mut out: Vec<PathBuf> = files(p).into_iter().filter(|f| sealed::file_is_sealed(f)).collect();
    out.extend(std::iter::once(p.db.clone()).chain(stores(p)).filter(|f| kind(f).is_ok_and(|k| k == Kind::Other)));
    let beside_db: BTreeSet<PathBuf> = ["-wal", "-shm"].iter().map(|m| super::beside(&p.db, m)).filter(|f| f.exists() && out.contains(&p.db)).collect();
    // The journal's copy first, so the files are never aside without it.
    std::fs::create_dir_all(&aside)?;
    if journal_path(p).exists() {
        std::fs::copy(journal_path(p), aside.join(JOURNAL))?;
    }
    for f in out.iter().chain(&beside_db) {
        let t = to(f);
        std::fs::create_dir_all(t.parent().expect("in a folder"))?;
        std::fs::rename(f, t)?;
    }
    // A restore cut short would be finished once this is linked again, with
    // files under the lost key.
    for e in std::fs::read_dir(&p.data).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(super::aside::RESTORING)) {
        let t = to(&e.path());
        std::fs::create_dir_all(t.parent().expect("in a folder"))?;
        std::fs::rename(e.path(), t)?;
    }
    let (base, mut keeps) = (root(p).join(BEFORE), vec![]);
    walk(&base, &mut keeps);
    for keep in keeps {
        let f = root(p).join(keep.strip_prefix(&base).expect("inside it"));
        // Not presage's, nor what went with its sessions.
        if f.parent() == Some(root(p)) && (f == p.db || f == p.db.with_file_name("send-log.jsonl")) {
            continue;
        }
        if !f.exists() {
            std::fs::create_dir_all(f.parent().expect("in a folder"))?;
            std::fs::rename(&keep, &f)?;
        }
    }
    if base.exists() {
        std::fs::rename(&base, aside.join(BEFORE))?;
    }
    (j.key, j.check, j.made_in, j.good_runs, j.tries, j.stops) = (None, String::new(), String::new(), 0, 0, 0);
    j.save(p)?;
    Ok(aside)
}

#[cfg(not(test))]
use std::fs::hard_link as second_name;
#[cfg(test)]
fn second_name(f: &Path, to: &Path) -> io::Result<()> {
    if super::tests::no_links() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    std::fs::hard_link(f, to)
}

/// Tests stop a move here: as a kill would (no clean-up runs after it), or
/// as this step failing.
#[cfg(not(test))]
pub(super) fn tests_stop(_: &str) -> io::Result<()> {
    Ok(())
}
#[cfg(test)]
pub(super) fn tests_stop(at: &str) -> io::Result<()> {
    super::tests::kill_point(at)
}
