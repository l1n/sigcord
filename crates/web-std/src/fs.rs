//! Files in memory, with std::fs's names: they last as long as the page.
//!
//! One tree for the whole module instance, so a path core hands the app (a
//! download, a voice message) opens there too, and one the app writes (a
//! picked file) opens in core. An open file is its bytes, not its name, as
//! on Unix: it goes on after a rename or a delete.
//!
//! Lasting storage would load this tree at the start and write each change
//! out behind it (docs/design/web.md, Lasting storage).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use web_time::SystemTime;

pub use std::fs::TryLockError;

struct Node {
    bytes: Vec<u8>,
    modified: SystemTime,
    locked: bool,
}

type Held = Arc<Mutex<Node>>;

#[derive(Default)]
struct Tree {
    files: BTreeMap<PathBuf, Held>,
    dirs: BTreeSet<PathBuf>,
}

static TREE: LazyLock<Mutex<Tree>> = LazyLock::new(|| Mutex::new(Tree { files: BTreeMap::new(), dirs: ["/", "/tmp"].map(PathBuf::from).into() }));

fn tree() -> MutexGuard<'static, Tree> {
    TREE.lock().unwrap_or_else(|e| e.into_inner())
}

fn held(n: &Held) -> MutexGuard<'_, Node> {
    n.lock().unwrap_or_else(|e| e.into_inner())
}

/// The one spelling of a path. There's no current folder: relative is from
/// the root.
fn plain(p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in p.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::ParentDir => {
                out.pop();
            }
            _ => {}
        }
    }
    out
}

fn no(kind: io::ErrorKind) -> io::Error {
    kind.into()
}

impl Tree {
    /// A file can go at `p`: its folder is there, and it isn't one itself.
    fn room(&self, p: &Path) -> io::Result<()> {
        if self.dirs.contains(p) {
            return Err(no(io::ErrorKind::IsADirectory));
        }
        match p.parent() {
            Some(d) if self.dirs.contains(d) => Ok(()),
            Some(d) if self.files.contains_key(d) => Err(no(io::ErrorKind::NotADirectory)),
            _ => Err(no(io::ErrorKind::NotFound)),
        }
    }

    /// Whether folder `p` holds nothing.
    fn bare(&self, p: &Path) -> bool {
        !self.files.keys().chain(&self.dirs).any(|k| k != p && k.starts_with(p))
    }

    fn meta(&self, p: &Path) -> io::Result<Metadata> {
        if let Some(n) = self.files.get(p) {
            return Ok(Metadata::of(&held(n)));
        }
        if self.dirs.contains(p) {
            return Ok(Metadata { len: 0, dir: true, modified: web_time::UNIX_EPOCH });
        }
        Err(no(io::ErrorKind::NotFound))
    }
}

pub fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let f = File::open(p)?;
    let n = held(&f.node);
    Ok(n.bytes.clone())
}

pub fn read_to_string(p: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(p)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    File::create(p)?.write_all(bytes.as_ref())
}

pub fn exists(p: impl AsRef<Path>) -> io::Result<bool> {
    Ok(metadata(p).is_ok())
}

pub fn metadata(p: impl AsRef<Path>) -> io::Result<Metadata> {
    tree().meta(&plain(p.as_ref()))
}

/// There are no links here.
pub fn symlink_metadata(p: impl AsRef<Path>) -> io::Result<Metadata> {
    metadata(p)
}

pub fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> {
    metadata(&p)?;
    Ok(plain(p.as_ref()))
}

pub fn create_dir(p: impl AsRef<Path>) -> io::Result<()> {
    let p = plain(p.as_ref());
    let mut t = tree();
    if t.meta(&p).is_ok() {
        return Err(no(io::ErrorKind::AlreadyExists));
    }
    t.room(&p)?;
    t.dirs.insert(p);
    Ok(())
}

pub fn create_dir_all(p: impl AsRef<Path>) -> io::Result<()> {
    let p = plain(p.as_ref());
    let mut t = tree();
    if p.ancestors().any(|a| t.files.contains_key(a)) {
        return Err(no(io::ErrorKind::NotADirectory));
    }
    t.dirs.extend(p.ancestors().map(Path::to_path_buf));
    Ok(())
}

pub fn remove_file(p: impl AsRef<Path>) -> io::Result<()> {
    let p = plain(p.as_ref());
    let mut t = tree();
    if t.dirs.contains(&p) {
        return Err(no(io::ErrorKind::IsADirectory));
    }
    t.files.remove(&p).map(drop).ok_or_else(|| no(io::ErrorKind::NotFound))
}

/// `p`, a folder to remove (never the root).
fn a_folder(t: &Tree, p: &Path) -> io::Result<()> {
    if t.files.contains_key(p) {
        return Err(no(io::ErrorKind::NotADirectory));
    }
    if !t.dirs.contains(p) {
        return Err(no(io::ErrorKind::NotFound));
    }
    if p == Path::new("/") {
        return Err(no(io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

pub fn remove_dir(p: impl AsRef<Path>) -> io::Result<()> {
    let p = plain(p.as_ref());
    let mut t = tree();
    a_folder(&t, &p)?;
    if !t.bare(&p) {
        return Err(no(io::ErrorKind::DirectoryNotEmpty));
    }
    t.dirs.remove(&p);
    Ok(())
}

pub fn remove_dir_all(p: impl AsRef<Path>) -> io::Result<()> {
    let p = plain(p.as_ref());
    let mut t = tree();
    a_folder(&t, &p)?;
    t.files.retain(|k, _| !k.starts_with(&p));
    t.dirs.retain(|k| !k.starts_with(&p));
    Ok(())
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (plain(from.as_ref()), plain(to.as_ref()));
    let mut t = tree();
    if t.files.contains_key(&from) {
        t.room(&to)?;
        if let Some(n) = t.files.remove(&from) {
            t.files.insert(to, n);
        }
        return Ok(());
    }
    a_folder(&t, &from)?;
    if from == to {
        return Ok(());
    }
    if to.starts_with(&from) {
        return Err(no(io::ErrorKind::InvalidInput));
    }
    // Over an empty folder, as on Unix.
    if t.dirs.contains(&to) {
        if !t.bare(&to) {
            return Err(no(io::ErrorKind::DirectoryNotEmpty));
        }
    } else if t.files.contains_key(&to) {
        return Err(no(io::ErrorKind::NotADirectory));
    } else {
        t.room(&to)?;
    }
    let moved = |k: &Path| to.join(k.strip_prefix(&from).expect("under it"));
    let files: Vec<PathBuf> = t.files.keys().filter(|k| k.starts_with(&from)).cloned().collect();
    for k in files {
        if let Some(n) = t.files.remove(&k) {
            t.files.insert(moved(&k), n);
        }
    }
    let dirs: Vec<PathBuf> = t.dirs.iter().filter(|k| k.starts_with(&from)).cloned().collect();
    for k in dirs {
        t.dirs.remove(&k);
        // Joining nothing would end it with a slash.
        t.dirs.insert(if k == from { to.clone() } else { moved(&k) });
    }
    Ok(())
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let bytes = read(from)?;
    write(to, &bytes)?;
    Ok(bytes.len() as u64)
}

/// The same bytes under a second name.
pub fn hard_link(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (plain(from.as_ref()), plain(to.as_ref()));
    let mut t = tree();
    let n = t.files.get(&from).cloned().ok_or_else(|| no(io::ErrorKind::NotFound))?;
    if t.meta(&to).is_ok() {
        return Err(no(io::ErrorKind::AlreadyExists));
    }
    t.room(&to)?;
    t.files.insert(to, n);
    Ok(())
}

/// Nobody else is here to keep a file from.
pub fn set_permissions(p: impl AsRef<Path>, _: Permissions) -> io::Result<()> {
    metadata(p).map(drop)
}

pub fn read_dir(p: impl AsRef<Path>) -> io::Result<ReadDir> {
    let p = plain(p.as_ref());
    let t = tree();
    if t.files.contains_key(&p) {
        return Err(no(io::ErrorKind::NotADirectory));
    }
    if !t.dirs.contains(&p) {
        return Err(no(io::ErrorKind::NotFound));
    }
    let under = |k: &&PathBuf| k.parent() == Some(&p);
    let mut out: Vec<DirEntry> = t.dirs.iter().filter(under).map(|k| DirEntry { path: k.clone(), dir: true }).collect();
    out.extend(t.files.keys().filter(under).map(|k| DirEntry { path: k.clone(), dir: false }));
    Ok(ReadDir(out.into_iter()))
}

pub struct ReadDir(std::vec::IntoIter<DirEntry>);

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(Ok)
    }
}

#[derive(Debug)]
pub struct DirEntry {
    path: PathBuf,
    dir: bool,
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.path.file_name().unwrap_or_default().to_owned()
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        metadata(&self.path)
    }
    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(FileType(self.dir))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileType(bool);

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.0
    }
    pub fn is_file(&self) -> bool {
        !self.0
    }
    pub fn is_symlink(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permissions;

#[derive(Clone, Debug)]
pub struct Metadata {
    len: u64,
    dir: bool,
    modified: SystemTime,
}

#[allow(clippy::len_without_is_empty)]
impl Metadata {
    fn of(n: &Node) -> Metadata {
        Metadata { len: n.bytes.len() as u64, dir: false, modified: n.modified }
    }
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
    pub fn file_type(&self) -> FileType {
        FileType(self.dir)
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(self.modified)
    }
    pub fn permissions(&self) -> Permissions {
        Permissions
    }
}

#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}

macro_rules! option {
    ($($n:ident)*) => {$(pub fn $n(&mut self, on: bool) -> &mut Self { self.$n = on; self })*};
}

impl OpenOptions {
    pub fn new() -> Self {
        Self::default()
    }

    option!(read write append truncate create create_new);

    pub fn open(&self, p: impl AsRef<Path>) -> io::Result<File> {
        let p = plain(p.as_ref());
        let writes = self.write || self.append;
        if !(self.read || writes) || (!writes && (self.truncate || self.create || self.create_new)) {
            return Err(no(io::ErrorKind::InvalidInput));
        }
        let mut t = tree();
        let node = match t.files.get(&p) {
            Some(_) if self.create_new => return Err(no(io::ErrorKind::AlreadyExists)),
            Some(n) => n.clone(),
            None => {
                t.room(&p)?;
                if !(self.create || self.create_new) {
                    return Err(no(io::ErrorKind::NotFound));
                }
                let n = Arc::new(Mutex::new(Node { bytes: vec![], modified: SystemTime::now(), locked: false }));
                t.files.insert(p, n.clone());
                n
            }
        };
        if self.truncate {
            let mut n = held(&node);
            n.bytes.clear();
            n.modified = SystemTime::now();
        }
        Ok(File { node, at: Mutex::new(0), read: self.read, write: writes, append: self.append, locks: false.into() })
    }
}

pub struct File {
    node: Held,
    at: Mutex<u64>,
    read: bool,
    write: bool,
    append: bool,
    locks: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("File").finish_non_exhaustive()
    }
}

impl File {
    pub fn open(p: impl AsRef<Path>) -> io::Result<File> {
        OpenOptions::new().read(true).open(p)
    }
    pub fn create(p: impl AsRef<Path>) -> io::Result<File> {
        OpenOptions::new().write(true).create(true).truncate(true).open(p)
    }
    pub fn create_new(p: impl AsRef<Path>) -> io::Result<File> {
        OpenOptions::new().read(true).write(true).create_new(true).open(p)
    }
    pub fn options() -> OpenOptions {
        OpenOptions::new()
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        Ok(Metadata::of(&held(&self.node)))
    }
    pub fn sync_all(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn sync_data(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn set_len(&self, len: u64) -> io::Result<()> {
        self.may(self.write)?;
        held(&self.node).bytes.resize(len as usize, 0);
        Ok(())
    }
    pub fn set_permissions(&self, _: Permissions) -> io::Result<()> {
        Ok(())
    }
    pub fn set_modified(&self, at: SystemTime) -> io::Result<()> {
        held(&self.node).modified = at;
        Ok(())
    }
    pub fn try_lock(&self) -> Result<(), TryLockError> {
        use std::sync::atomic::Ordering::Relaxed;
        let mut n = held(&self.node);
        if n.locked && !self.locks.load(Relaxed) {
            return Err(TryLockError::WouldBlock);
        }
        n.locked = true;
        self.locks.store(true, Relaxed);
        Ok(())
    }
    pub fn unlock(&self) -> io::Result<()> {
        if self.locks.swap(false, std::sync::atomic::Ordering::Relaxed) {
            held(&self.node).locked = false;
        }
        Ok(())
    }

    /// Bytes at a place, without moving where reads go on from.
    pub fn read_exact_at(&self, out: &mut [u8], at: u64) -> io::Result<()> {
        self.may(self.read)?;
        let n = held(&self.node);
        let from = n.bytes.get(at as usize..).and_then(|b| b.get(..out.len())).ok_or_else(|| no(io::ErrorKind::UnexpectedEof))?;
        out.copy_from_slice(from);
        Ok(())
    }

    pub fn write_all_at(&self, bytes: &[u8], at: u64) -> io::Result<()> {
        self.may(self.write)?;
        let mut n = held(&self.node);
        let (at, end) = (at as usize, at as usize + bytes.len());
        if n.bytes.len() < end {
            n.bytes.resize(end, 0);
        }
        n.bytes[at..end].copy_from_slice(bytes);
        n.modified = SystemTime::now();
        Ok(())
    }

    fn may(&self, yes: bool) -> io::Result<()> {
        if yes { Ok(()) } else { Err(no(io::ErrorKind::PermissionDenied)) }
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = self.unlock();
    }
}

impl Read for &File {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.may(self.read)?;
        let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
        let node = held(&self.node);
        let got = (&node.bytes[(*at as usize).min(node.bytes.len())..]).read(out)?;
        *at += got as u64;
        Ok(got)
    }
}

impl Write for &File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
        if self.append {
            *at = held(&self.node).bytes.len() as u64;
        }
        self.write_all_at(bytes, *at)?;
        *at += bytes.len() as u64;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for &File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
        let len = held(&self.node).bytes.len() as u64;
        let new = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => len.checked_add_signed(n),
            SeekFrom::Current(n) => at.checked_add_signed(n),
        };
        *at = new.ok_or_else(|| no(io::ErrorKind::InvalidInput))?;
        Ok(*at)
    }
}

impl Read for File {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        (&*self).read(out)
    }
}

impl Write for File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self).write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        (&*self).seek(to)
    }
}

#[cfg(test)]
mod tests {
    //! The same steps on these files and on std's: each answers alike.

    use super::*;

    /// What a run of steps answered, error kinds and bytes.
    macro_rules! steps {
        ($fs:path, $root:expr) => {{
            use $fs as fs;
            let r: PathBuf = $root;
            let mut said: Vec<String> = vec![];
            macro_rules! say { ($e:expr) => { said.push(match $e { Ok(v) => format!("{v:?}"), Err(e) => format!("{:?}", e.kind()) }) } }
            say!(fs::create_dir(r.join("no/deep")));
            say!(fs::create_dir_all(r.join("a/b")));
            say!(fs::create_dir(r.join("a")));
            say!(fs::write(r.join("a/f"), b"hello"));
            say!(fs::write(r.join("gone/f"), b"x"));
            say!(fs::write(r.join("a/f/x"), b"x"));
            say!(fs::read(r.join("a/f")));
            say!(fs::read(r.join("a/./b/../f")));
            say!(fs::read(r.join("a/none")));
            say!(fs::read_to_string(r.join("a/f")));
            say!(fs::exists(r.join("a/b")));
            say!(fs::metadata(r.join("a/f")).map(|m| (m.len(), m.is_file(), m.is_dir())));
            say!(fs::metadata(r.join("a/b")).map(|m| (m.is_file(), m.is_dir())));
            say!(fs::remove_dir(r.join("a")));
            say!(fs::remove_file(r.join("a/none")));
            // An open file goes on under a new name, and after it's gone.
            let mut f = fs::OpenOptions::new().read(true).write(true).open(r.join("a/f")).unwrap();
            say!(fs::rename(r.join("a/f"), r.join("a/b/g")));
            say!(f.seek(SeekFrom::End(-1)));
            say!(f.write_all(b"p!"));
            say!(fs::read(r.join("a/b/g")));
            say!(fs::remove_file(r.join("a/b/g")));
            say!(f.seek(SeekFrom::Start(3)));
            let mut rest = vec![];
            say!(f.read_to_end(&mut rest));
            said.push(format!("{rest:?}"));
            say!(f.set_len(2));
            say!(f.metadata().map(|m| m.len()));
            // Append, create_new, truncate.
            fs::write(r.join("log"), b"1").unwrap();
            say!(fs::OpenOptions::new().append(true).open(r.join("log")).and_then(|mut f| f.write_all(b"23")));
            say!(fs::read(r.join("log")));
            say!(fs::OpenOptions::new().write(true).create_new(true).open(r.join("log")).map(drop));
            say!(fs::OpenOptions::new().append(true).open(r.join("none")).map(drop));
            say!(fs::copy(r.join("log"), r.join("copy")));
            say!(fs::hard_link(r.join("log"), r.join("copy")));
            say!(fs::hard_link(r.join("log"), r.join("link")));
            say!(fs::File::create(r.join("log")).map(drop));
            say!(fs::read(r.join("link")));
            // Whole folders move, over an empty one too.
            fs::write(r.join("a/b/in"), b"in").unwrap();
            fs::create_dir(r.join("empty")).unwrap();
            say!(fs::rename(r.join("a"), r.join("empty")));
            say!(fs::read(r.join("empty/b/in")));
            say!(fs::exists(r.join("a")));
            let mut names: Vec<_> = fs::read_dir(&r).unwrap().map(|e| { let e = e.unwrap(); (e.file_name(), e.file_type().unwrap().is_dir()) }).collect();
            names.sort();
            said.push(format!("{names:?}"));
            say!(fs::read_dir(r.join("log")).map(|d| d.count()));
            // One lock at a time, let go with its file.
            let (one, two) = (fs::File::open(r.join("log")).unwrap(), fs::File::open(r.join("log")).unwrap());
            said.push(format!("{} {}", one.try_lock().is_ok(), two.try_lock().is_ok()));
            drop(one);
            said.push(format!("{}", two.try_lock().is_ok()));
            say!(fs::remove_dir_all(r.join("empty")));
            say!(fs::remove_dir_all(r.join("empty")));
            said
        }};
    }

    #[test]
    fn answers_as_std_does() {
        let real = std::env::temp_dir().join(format!("web-std-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&real);
        std::fs::create_dir_all(&real).unwrap();
        let theirs = steps!(std::fs, real.clone());
        create_dir_all("/case").unwrap();
        let ours = steps!(crate::fs, PathBuf::from("/case"));
        let _ = std::fs::remove_dir_all(&real);
        assert_eq!(ours, theirs);
    }
}
