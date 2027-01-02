//! The app's folder on Linux and Windows, as an update sees it (DESIGN.md,
//! Linux and Windows from the same group): what the Mac
//! keeps in sigcord.app's Info.plist, here `sigcord-build.json` beside the
//! executable, and what's different about swapping it.
//!
//! The package is a zip of one folder, `sigcord/`: the executable, Twemoji
//! and Remove background's model beside it, and the manifest, which lists
//! every file the package holds (`listing.rs`). Unlike a Mac's bundle, the
//! app's folder is wherever the person unzipped it: `sigcord/` with their
//! own things saved in it, or Downloads itself. So an update moves only
//! what the lists name, a file or a folder at a time, never the folder
//! (Windows wouldn't rename it anyway while the .exe inside runs, though it
//! renames the .exe), and removes only what it listed in the folders it
//! made beside the app ([`MADE`]). Anything else stays where it is.
//!
//! Not translated: what's wrong with a package, and with going back, is for
//! the log. What the card says is [`InstallError`]'s.

use super::bundle::{self, BundleInfo, InstallError};
use guild_core::tr;
use super::listing;
use super::Build;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use super::listing::MANIFEST;

/// In each folder an update makes beside the app (the backup, the incoming
/// copy, a build that didn't start): what it put there, written before
/// anything goes in. Only that is ever removed from it, and a folder by
/// one of those names without this isn't ours: it's left alone.
pub const MADE: &str = "sigcord-swap.json";

/// The app's id, as on the Mac (the bundle id keeps the old name), which
/// the packages' manifests carry (`publish-update-desktop.sh`).
#[cfg(test)]
pub const ID: &str = "org.signalguilds.desktop";

/// `app`'s manifest: `{"id", "name", "build", "exe"}`.
pub fn read_info(app: &Path) -> Result<BundleInfo, String> {
    let text = std::fs::read(app.join(MANIFEST)).map_err(|_| format!("it has no {MANIFEST}"))?;
    let j: serde_json::Value = serde_json::from_slice(&text).map_err(|_| format!("its {MANIFEST} can't be read"))?;
    let s = |k: &str| j.get(k).and_then(|v| v.as_str()).map(str::to_string).ok_or_else(|| format!("its {MANIFEST} has no {k}"));
    let build_text = s("build")?;
    Ok(BundleInfo {
        id: s("id")?,
        name: s("name")?,
        build: Build::parse(&build_text).ok_or_else(|| format!("its build {build_text:?} isn't a version number"))?,
        exe: s("exe")?,
    })
}

/// The app's folder this process runs from: the executable's, if its
/// manifest names this executable. A build run from cargo has none, so it
/// never updates (as `cargo run` on a Mac).
pub fn running() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Windows gives the real path already, and canonical paths there are
    // `\\?\` ones, which a process can't start in.
    let exe = if cfg!(windows) { exe } else { exe.canonicalize().ok()? };
    folder_of(&exe)
}

pub fn folder_of(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let info = read_info(dir).ok()?;
    let name = exe.file_name()?.to_string_lossy();
    // Windows' names ignore case.
    let same = if cfg!(windows) { info.exe.eq_ignore_ascii_case(&name) } else { info.exe == name };
    same.then(|| dir.to_path_buf())
}

/// What an executable for `platform` starts with: ELF on Linux, a PE's
/// `MZ` on Windows. A Linux build posted as Windows' (or the reverse) is
/// the publisher's slip; this catches it before it's installed.
fn magic(platform: guild_core::updates::Platform) -> &'static [u8] {
    match platform {
        guild_core::updates::Platform::Windows => b"MZ",
        _ => b"\x7fELF",
    }
}

/// Why `staged` may not replace `ours` as the update `name (build)` for
/// `platform` announced: it must be our app (its manifest's id), newer than
/// ours, the version the post named, with its executable there, a plain
/// file of that platform's kind. The update key's signature over the zip
/// says who made it; there's no code signature here to check.
pub fn check(staged: &Path, ours: &BundleInfo, name: &str, build: &Build, platform: guild_core::updates::Platform) -> Result<BundleInfo, String> {
    let info = read_info(staged)?;
    if info.id != ours.id {
        return Err(format!("it's {}, not sigcord ({})", info.id, ours.id));
    }
    if info.build <= ours.build {
        return Err(format!("it's build {}, not newer than ours ({})", info.build, ours.build));
    }
    if info.build != *build || info.name != name {
        return Err(format!("it's {} ({}), not {name} ({build}) as posted", info.name, info.build));
    }
    let exe = staged.join(&info.exe);
    let plain = !info.exe.is_empty() && !info.exe.contains(['/', '\\']) && info.exe != "." && info.exe != "..";
    if !plain || !std::fs::symlink_metadata(&exe).is_ok_and(|m| m.is_file()) {
        return Err(format!("it has no {}", info.exe));
    }
    let mut head = [0u8; 4];
    let n = std::fs::File::open(&exe).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    if !head[..n].starts_with(magic(platform)) {
        return Err(format!("its {} isn't a {platform:?} program", info.exe));
    }
    #[cfg(unix)]
    if platform == guild_core::updates::Platform::Linux {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(&exe).is_ok_and(|m| m.permissions().mode() & 0o111 == 0) {
            return Err(format!("its {} can't be run", info.exe));
        }
    }
    // What it holds is what it lists, and the list names nothing outside it.
    let list = read_list(staged)?;
    Tree::of(&list)?;
    let held = listing::files_in(staged)?;
    let mut listed = list;
    listed.sort();
    if let Some(x) = held.iter().find(|h| listed.binary_search(h).is_err()) {
        return Err(format!("it holds {x}, which its list doesn't name"));
    }
    if let Some(x) = listed.iter().find(|l| held.binary_search(l).is_err()) {
        return Err(format!("its list names {x}, which it doesn't hold"));
    }
    if listed.iter().any(|l| l == MADE) {
        return Err(format!("it holds {MADE}, which is the update's own"));
    }
    Ok(info)
}

/// What `app`'s manifest lists: every file its package put there.
pub fn read_list(app: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read(app.join(MANIFEST)).map_err(|_| format!("it has no {MANIFEST}"))?;
    let j: serde_json::Value = serde_json::from_slice(&text).map_err(|_| format!("its {MANIFEST} can't be read"))?;
    list_of(&j).ok_or_else(|| format!("its {MANIFEST} doesn't list its files"))
}

fn list_of(j: &serde_json::Value) -> Option<Vec<String>> {
    j.get("files")?.as_array()?.iter().map(|v| v.as_str().map(str::to_string)).collect()
}

/// Copy `src` (a folder) to `dst`, a new path, keeping file modes: for
/// when the update and the app are on two volumes and a rename can't move
/// it. Links aren't in our packages, and are refused.
fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let (from, to) = (e.path(), dst.join(e.file_name()));
        let t = e.file_type()?;
        if t.is_dir() {
            copy_tree(&from, &to)?;
        } else if t.is_file() {
            std::fs::copy(&from, &to)?;
        } else {
            return Err(std::io::Error::other(format!("{} isn't a file or folder", from.display())));
        }
    }
    Ok(())
}

/// A list as its folders and files, to move and remove by.
#[derive(Debug, Default)]
struct Tree(BTreeMap<String, Node>);

#[derive(Debug)]
enum Node {
    File,
    Dir(Tree),
}

impl Tree {
    /// Refuses a path that isn't plain (`listing::plain`), and one listed
    /// twice or as both a file and a folder.
    fn of(list: &[String]) -> Result<Tree, String> {
        let mut t = Tree::default();
        for p in list {
            if !listing::plain(p) {
                return Err(format!("its list has {p:?}, which isn't a path inside it"));
            }
            let names: Vec<&str> = p.split('/').collect();
            let (last, dirs) = names.split_last().ok_or_else(|| format!("its list has {p:?}"))?;
            let mut at = &mut t;
            for d in dirs {
                at = match at.0.entry(d.to_string()).or_insert_with(|| Node::Dir(Tree::default())) {
                    Node::Dir(sub) => sub,
                    Node::File => return Err(format!("its list has {p:?} under a file")),
                };
            }
            if at.0.insert(last.to_string(), Node::File).is_some() {
                return Err(format!("its list has {p:?} twice, or as a file and a folder"));
            }
        }
        Ok(t)
    }
}

/// The list an update wrote in a folder it made, if it made it.
fn made_list(folder: &Path) -> Option<Vec<String>> {
    let text = std::fs::read(folder.join(MADE)).ok()?;
    list_of(&serde_json::from_slice(&text).ok()?)
}

/// Make `folder` (it isn't there) as ours, its list first.
fn make(folder: &Path, list: &[String]) -> std::io::Result<()> {
    std::fs::create_dir(folder)?;
    std::fs::write(folder.join(MADE), serde_json::json!({ "files": list }).to_string()).inspect_err(|_| {
        let _ = std::fs::remove_file(folder.join(MADE));
        let _ = std::fs::remove_dir(folder);
    })
}

/// What [`clear`] couldn't remove.
#[derive(Debug, PartialEq)]
enum Left {
    /// No update made the folder (it has no list of ours): left whole.
    NotOurs,
    /// Ours, but it wouldn't go (on Windows, a program still ending).
    Stuck(String),
    /// Ours went; these, not ours, stay, and so does the folder.
    Yours(Vec<String>),
}

/// Remove what an update put in `folder`, by its list, then the folder if
/// that empties it. Fine if it isn't there.
fn clear(folder: &Path) -> Result<(), Left> {
    let Ok(m) = std::fs::symlink_metadata(folder) else { return Ok(()) };
    let tree = made_list(folder).and_then(|l| Tree::of(&l).ok());
    let (true, Some(tree)) = (m.is_dir(), tree) else { return Err(Left::NotOurs) };
    let mut stuck = vec![];
    remove_listed(folder, &tree, &mut stuck);
    if !stuck.is_empty() {
        return Err(Left::Stuck(stuck.join(", ")));
    }
    let _ = std::fs::remove_file(folder.join(MADE));
    match std::fs::remove_dir(folder) {
        Ok(()) => Ok(()),
        Err(e) => {
            let mut left: Vec<String> = std::fs::read_dir(folder).map(|r| r.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
            left.sort();
            if left.is_empty() {
                Err(Left::Stuck(format!("{}: {e}", folder.display())))
            } else {
                Err(Left::Yours(left))
            }
        }
    }
}

/// Remove `tree`'s files under `dir`, then its folders that leaves empty.
/// Not a link, nor what's a different kind than listed.
fn remove_listed(dir: &Path, tree: &Tree, stuck: &mut Vec<String>) {
    for (name, node) in &tree.0 {
        let p = dir.join(name);
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        match node {
            Node::File if m.is_file() => {
                if let Err(e) = std::fs::remove_file(&p) {
                    stuck.push(format!("{}: {e}", p.display()));
                }
            }
            Node::Dir(sub) if m.is_dir() => {
                remove_listed(&p, sub, stuck);
                let _ = std::fs::remove_dir(&p);
            }
            _ => {}
        }
    }
}

/// Whether everything in the folder `dir` is in `tree`, as the kind listed.
fn only_listed(dir: &Path, tree: &Tree) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut r| {
        r.all(|e| {
            let Ok(e) = e else { return false };
            let (Some(name), Ok(t)) = (e.file_name().to_str().map(str::to_string), e.file_type()) else { return false };
            match tree.0.get(&name) {
                Some(Node::File) => t.is_file(),
                Some(Node::Dir(sub)) => t.is_dir() && only_listed(&e.path(), sub),
                None => false,
            }
        })
    })
}

/// One step of a move, to undo.
enum Step {
    Moved(PathBuf, PathBuf),
    Made(PathBuf),
}

/// Why a move stopped.
#[derive(Debug)]
enum Stop {
    /// Something already where ours would go.
    InTheWay(PathBuf),
    Io(std::io::Error),
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::InTheWay(p) => write!(f, "{} is in the way", p.display()),
            Stop::Io(e) => e.fmt(f),
        }
    }
}

/// Move what `tree` lists from `from` into `to`, noting each step: a
/// folder whole if all it holds is listed and `to` has none, else what's
/// listed in it. What isn't listed, or isn't the kind listed (a link, say),
/// stays. Never over anything already there.
fn move_listed(from: &Path, to: &Path, tree: &Tree, steps: &mut Vec<Step>, rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>) -> Result<(), Stop> {
    for (name, node) in &tree.0 {
        let (a, b) = (from.join(name), to.join(name));
        let Ok(m) = std::fs::symlink_metadata(&a) else { continue };
        let there = std::fs::symlink_metadata(&b).ok();
        match node {
            Node::File if m.is_file() => {
                if there.is_some() {
                    return Err(Stop::InTheWay(b));
                }
                rename(&a, &b).map_err(Stop::Io)?;
                steps.push(Step::Moved(a, b));
            }
            Node::Dir(sub) if m.is_dir() => match there {
                None if only_listed(&a, sub) => {
                    rename(&a, &b).map_err(Stop::Io)?;
                    steps.push(Step::Moved(a, b));
                }
                None => {
                    std::fs::create_dir(&b).map_err(Stop::Io)?;
                    steps.push(Step::Made(b.clone()));
                    move_listed(&a, &b, sub, steps, rename)?;
                }
                Some(t) if t.is_dir() => move_listed(&a, &b, sub, steps, rename)?,
                Some(_) => return Err(Stop::InTheWay(b)),
            },
            _ => {}
        }
    }
    Ok(())
}

/// Undo `steps`, last first, as far as it goes: what's stuck, if anything.
fn undo(steps: &[Step]) -> Result<(), String> {
    let mut stuck = vec![];
    for s in steps.iter().rev() {
        match s {
            Step::Moved(a, b) => {
                let r = if std::fs::symlink_metadata(a).is_ok() { Err(std::io::Error::other("something is there now")) } else { std::fs::rename(b, a) };
                if let Err(e) = r {
                    stuck.push(format!("{}: {e}", a.display()));
                }
            }
            Step::Made(d) => {
                let _ = std::fs::remove_dir(d);
            }
        }
    }
    if stuck.is_empty() {
        Ok(())
    } else {
        Err(stuck.join(", "))
    }
}

/// The first thing in `app` that isn't ours (`old` doesn't list it) where
/// `new` would put something.
fn in_the_way(app: &Path, new: &Tree, old: &Tree) -> Option<PathBuf> {
    for (name, node) in &new.0 {
        let p = app.join(name);
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        match (node, old.0.get(name)) {
            (_, None) => return Some(p),
            (Node::Dir(n), Some(Node::Dir(o))) if m.is_dir() => {
                if let Some(p) = in_the_way(&p, n, o) {
                    return Some(p);
                }
            }
            // A kind changed (ours, as far as the lists go): the move finds
            // anything else in the way, and undoes itself.
            _ => {}
        }
    }
    None
}

/// The card's words for something not ours where the update would go.
fn in_its_way(p: &Path) -> InstallError {
    InstallError::failed(|| tr!("{file} is in its way, and isn't sigcord's. Nothing was moved: move that, then try again.", in "why an update didn't install", file = p.display()))
}

/// A package whose list is bad: one that passed its checks has a good one,
/// so the card says it as the log does.
fn bad_list(why: String) -> InstallError {
    InstallError::Failed(why.into())
}

/// The update beside the app as `incoming`, listing `new`, so the swap is
/// renames on one volume: `staged` itself if it moves there, else a copy.
/// Whether it moved.
fn stage(staged: &Path, incoming: &Path, new: &[String], tree: &Tree) -> std::io::Result<bool> {
    if std::fs::rename(staged, incoming).is_ok() {
        if let Err(e) = std::fs::write(incoming.join(MADE), serde_json::json!({ "files": new }).to_string()) {
            let _ = std::fs::rename(incoming, staged);
            return Err(e);
        }
        return Ok(true);
    }
    make(incoming, new)?;
    let copied = tree.0.iter().try_for_each(|(name, node)| match node {
        Node::File => std::fs::copy(staged.join(name), incoming.join(name)).map(|_| ()),
        Node::Dir(_) => copy_tree(&staged.join(name), &incoming.join(name)),
    });
    if let Err(e) = copied {
        let _ = clear(incoming);
        return Err(e);
    }
    Ok(false)
}

/// Linux's and Windows' swap: `staged` (unpacked and checked) into `app`'s
/// folder, the old build's files (its manifest's list) aside into the
/// backup, the new one's into their places. Nothing else moves, and
/// nothing moves at all if something not ours is where the new build would
/// go. On failure, `app` and `staged` are as they were.
pub(super) fn install(staged: &Path, app: &Path, rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>) -> Result<(), InstallError> {
    let dir = app.parent().ok_or_else(|| InstallError::Failed(bundle::NO_FOLDER.into()))?;
    let old = read_list(app).map_err(|e| InstallError::failed(|| tr!("this copy's files can't be told from what's beside them: {why}", in "why an update didn't install", why = e)))?;
    let new = read_list(staged).map_err(bad_list)?;
    let (old_tree, new_tree) = (Tree::of(&old).map_err(bad_list)?, Tree::of(&new).map_err(bad_list)?);
    let (incoming, backup) = (bundle::incoming_of(app), bundle::backup_of(app));
    // What an earlier update left (a crash, a backup not yet cleared) goes;
    // anything else by those names stops it.
    for p in [&incoming, &backup] {
        match clear(p) {
            Ok(()) => {}
            Err(Left::Stuck(why)) => return Err(InstallError::failed(|| tr!("the last update's {folder} won't go: {why}", in "why an update didn't install", folder = p.display()))),
            Err(left) => {
                tracing::warn!("updates: {} isn't ours to clear: {left:?}", p.display());
                return Err(in_its_way(p));
            }
        }
    }
    if let Some(p) = in_the_way(app, &new_tree, &old_tree) {
        return Err(in_its_way(&p));
    }
    let moved = stage(staged, &incoming, &new, &new_tree).map_err(|e| InstallError::failed(|| tr!("couldn't copy the update to {folder}: {why}", in "why an update didn't install", folder = dir.display(), why = e)))?;
    // On failure the update goes back where it was, for another try.
    let unstage = || {
        if moved && std::fs::rename(&incoming, staged).is_ok() {
            let _ = std::fs::remove_file(staged.join(MADE));
        } else {
            let _ = clear(&incoming);
        }
    };
    if let Err(e) = make(&backup, &old) {
        unstage();
        return Err(match e.kind() {
            std::io::ErrorKind::PermissionDenied => InstallError::NotWritable(dir.to_path_buf()),
            _ => InstallError::failed(|| tr!("couldn't make {folder}: {why}", in "why an update didn't install", folder = backup.display(), why = e)),
        });
    }
    let mut out = vec![];
    if let Err(e) = move_listed(app, &backup, &old_tree, &mut out, rename) {
        let back = undo(&out);
        if back.is_ok() {
            let _ = clear(&backup);
        }
        unstage();
        let none_moved = !out.iter().any(|s| matches!(s, Step::Moved(..)));
        return Err(match (e, back) {
            (Stop::Io(e), Ok(())) if e.kind() == std::io::ErrorKind::PermissionDenied && none_moved => InstallError::NotWritable(app.to_path_buf()),
            (e, Ok(())) => InstallError::failed(|| tr!("couldn't move the old app aside: {why}", in "why an update didn't install", why = e)),
            (e, Err(stuck)) => InstallError::failed(|| tr!("couldn't move the old app aside ({why}), nor all of it back ({stuck}): the rest is in {folder}", in "why an update didn't install", why = e, folder = backup.display())),
        });
    }
    let mut into = vec![];
    if let Err(e) = move_listed(&incoming, app, &new_tree, &mut into, rename) {
        let back = undo(&into).and(undo(&out));
        if back.is_ok() {
            let _ = clear(&backup);
            unstage();
        }
        return Err(match (e, back) {
            (Stop::InTheWay(p), Ok(())) => in_its_way(&p),
            (e, Ok(())) => InstallError::failed(|| tr!("couldn't move the new app into place: {why}", in "why an update didn't install", why = e)),
            (e, Err(stuck)) => InstallError::failed(|| tr!("couldn't move the new app into place ({why}), nor all of the old one back ({stuck}): it's in {folder}", in "why an update didn't install", why = e, folder = backup.display())),
        });
    }
    if let Err(left) = clear(&incoming) {
        tracing::warn!("updates: {} stays: {left:?}", incoming.display());
    }
    Ok(())
}

/// The way back, when the new build at `app` didn't start: its files (its
/// manifest's list) aside into the failed copy, and the backup's (the list
/// the swap made it with) back. Nothing else moves. On failure, as much as
/// moved goes back.
pub fn put_back(app: &Path) -> Result<(), String> {
    let (backup, failed) = (bundle::backup_of(app), bundle::failed_of(app));
    let old = made_list(&backup).ok_or_else(|| format!("there's no {} of ours to go back to", backup.display()))?;
    let new = read_list(app).map_err(|e| format!("the new build's files can't be told from what's beside them: {e}"))?;
    let (old_tree, new_tree) = (Tree::of(&old)?, Tree::of(&new)?);
    if let Err(left) = clear(&failed) {
        return Err(format!("{} is in the way: {left:?}", failed.display()));
    }
    make(&failed, &new).map_err(|e| format!("couldn't make {}: {e}", failed.display()))?;
    let mut rename = |a: &Path, b: &Path| std::fs::rename(a, b);
    let mut out = vec![];
    if let Err(e) = move_listed(app, &failed, &new_tree, &mut out, &mut rename) {
        if undo(&out).is_ok() {
            let _ = clear(&failed);
        }
        return Err(format!("couldn't move the new app aside: {e}"));
    }
    let mut back = vec![];
    if let Err(e) = move_listed(&backup, app, &old_tree, &mut back, &mut rename) {
        if undo(&back).and(undo(&out)).is_ok() {
            let _ = clear(&failed);
        }
        return Err(format!("couldn't move the old app back: {e}"));
    }
    if let Err(left) = clear(&backup) {
        tracing::warn!("updates: {} stays: {left:?}", backup.display());
    }
    Ok(())
}

/// The app has run a minute (`guard.rs`): what an update left beside it
/// (the backup, a half-done swap's incoming copy, a build that didn't
/// start) goes, by the lists it was made with. Anything else in those
/// folders stays, and the log says so.
pub fn after_start(app: &Path) {
    for p in [bundle::backup_of(app), bundle::incoming_of(app), bundle::failed_of(app)] {
        if std::fs::symlink_metadata(&p).is_err() {
            continue;
        }
        // On Windows the relaunch's helper (the old .exe) may still be
        // ending: a running .exe can't be deleted. A few tries, then the
        // next start's minute tries again.
        let mut r = clear(&p);
        for _ in 0..if cfg!(windows) { 5 } else { 0 } {
            if !matches!(r, Err(Left::Stuck(_))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
            r = clear(&p);
        }
        match r {
            Ok(()) => tracing::info!("updates: removed {}", p.display()),
            Err(Left::NotOurs) => tracing::info!("updates: left {} alone: no update made it", p.display()),
            Err(Left::Stuck(why)) => tracing::warn!("updates: couldn't remove all of {}: {why}", p.display()),
            Err(Left::Yours(names)) => tracing::warn!("updates: removed what an update put in {}, and left what it didn't: {}", p.display(), names.join(", ")),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::updates::bundle;
    use crate::updates::unzip::tests::tmp;
    use guild_core::updates::Platform;

    /// A fake app folder at `dir/name`: its manifest, an "executable" (the
    /// platform's magic and a marker, mode 755) and a resource saying which
    /// it is, all in the manifest's list (as `pack` writes it).
    pub fn fake_folder(dir: &Path, name: &str, id: &str, short: &str, build: &str, marker: &str, platform: Platform) -> PathBuf {
        let app = dir.join(name);
        let exe = exe_name(platform);
        std::fs::create_dir_all(app.join("twemoji/72x72")).unwrap();
        std::fs::write(app.join(MANIFEST), serde_json::json!({"id": id, "name": short, "build": build, "exe": exe}).to_string()).unwrap();
        let mut bytes = magic(platform).to_vec();
        bytes.extend_from_slice(marker.as_bytes());
        std::fs::write(app.join(exe), bytes).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(app.join(exe), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(app.join("twemoji/72x72/marker"), marker).unwrap();
        relist(&app);
        app
    }

    /// `app`'s manifest lists what's in it now.
    pub fn relist(app: &Path) {
        let mut j: serde_json::Value = serde_json::from_slice(&std::fs::read(app.join(MANIFEST)).unwrap()).unwrap();
        j["files"] = crate::updates::listing::files_in(app).unwrap().into();
        std::fs::write(app.join(MANIFEST), j.to_string()).unwrap();
    }

    pub fn exe_name(platform: Platform) -> &'static str {
        if platform == Platform::Windows {
            "guild-desktop.exe"
        } else {
            "guild-desktop"
        }
    }

    pub fn marker(app: &Path) -> String {
        std::fs::read_to_string(app.join("twemoji/72x72/marker")).unwrap()
    }

    fn b(s: &str) -> Build {
        Build::parse(s).unwrap()
    }

    #[test]
    fn reads_the_manifest_and_finds_the_folder() {
        let d = tmp("folder-info");
        let app = fake_folder(&d, "sigcord", ID, "0.1.0", "20261215.1432", "old", Platform::Linux);
        let info = read_info(&app).unwrap();
        assert_eq!(info, BundleInfo { id: ID.into(), name: "0.1.0".into(), build: b("20261215.1432"), exe: "guild-desktop".into() });
        assert_eq!(folder_of(&app.join("guild-desktop")), Some(app.clone()));
        // Another program in the folder, or a folder with no manifest: not ours.
        assert_eq!(folder_of(&app.join("other")), None);
        assert_eq!(folder_of(&d.join("guild-desktop")), None);
        std::fs::write(app.join(MANIFEST), r#"{"id": "x", "name": "1", "build": "1.2.3.4", "exe": "guild-desktop"}"#).unwrap();
        assert!(read_info(&app).unwrap_err().contains("isn't a version number"));
        // Tests run from cargo's folder: no updates.
        assert_eq!(running(), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn checks_the_update_as_the_mac_does() {
        for p in [Platform::Linux, Platform::Windows] {
            let d = tmp("folder-check");
            let ours = read_info(&fake_folder(&d.join("a"), "sigcord", ID, "0.1.0", "1", "old", p)).unwrap();
            let new = fake_folder(&d.join("b"), "sigcord", ID, "0.1.1", "2", "new", p);
            assert_eq!(check(&new, &ours, "0.1.1", &b("2"), p).map(|i| i.name), Ok("0.1.1".into()), "{p:?}");
            assert!(check(&new, &ours, "0.1.1", &b("3"), p).unwrap_err().contains("as posted"));
            assert!(check(&new, &ours, "0.1.2", &b("2"), p).unwrap_err().contains("as posted"));
            // Another app, ours again, older.
            let other = fake_folder(&d.join("c"), "sigcord", "com.example.other", "0.1.1", "2", "x", p);
            assert!(check(&other, &ours, "0.1.1", &b("2"), p).unwrap_err().contains("com.example.other"));
            let same = fake_folder(&d.join("d"), "sigcord", ID, "0.1.0", "1", "x", p);
            assert!(check(&same, &ours, "0.1.0", &b("1"), p).unwrap_err().contains("not newer"));
            // The other platform's build, or no program at all.
            let wrong = if p == Platform::Linux { Platform::Windows } else { Platform::Linux };
            let other_os = fake_folder(&d.join("e"), "sigcord", ID, "0.1.1", "2", "x", wrong);
            std::fs::write(other_os.join(MANIFEST), serde_json::json!({"id": ID, "name": "0.1.1", "build": "2", "exe": exe_name(p)}).to_string()).unwrap();
            std::fs::rename(other_os.join(exe_name(wrong)), other_os.join(exe_name(p))).unwrap();
            assert!(check(&other_os, &ours, "0.1.1", &b("2"), p).unwrap_err().contains("isn't a"), "{p:?}");
            std::fs::remove_file(new.join(exe_name(p))).unwrap();
            assert!(check(&new, &ours, "0.1.1", &b("2"), p).unwrap_err().contains("has no"));
            std::fs::write(new.join(MANIFEST), serde_json::json!({"id": ID, "name": "0.1.1", "build": "2", "exe": "../../evil"}).to_string()).unwrap();
            assert!(check(&new, &ours, "0.1.1", &b("2"), p).unwrap_err().contains("has no"));
            std::fs::remove_dir_all(&d).unwrap();
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_linux_program_must_run() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("folder-exec");
        let ours = read_info(&fake_folder(&d.join("a"), "sigcord", ID, "0.1.0", "1", "old", Platform::Linux)).unwrap();
        let new = fake_folder(&d.join("b"), "sigcord", ID, "0.1.1", "2", "new", Platform::Linux);
        std::fs::set_permissions(new.join("guild-desktop"), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(check(&new, &ours, "0.1.1", &b("2"), Platform::Linux).unwrap_err().contains("can't be run"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The publisher's zip (`sigcord-update-sign pack`) is what the app
    /// unpacks and takes, the same bytes every time.
    #[test]
    fn a_packed_folder_unpacks_and_checks() {
        for p in [Platform::Linux, Platform::Windows] {
            let d = tmp("folder-pack");
            let ours = read_info(&fake_folder(&d.join("a"), "sigcord", ID, "0.1.0", "1", "old", p)).unwrap();
            let new = fake_folder(&d.join("b"), "sigcord", ID, "0.1.1", "2", "new", p);
            #[cfg(unix)]
            std::fs::set_permissions(new.join(exe_name(p)), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
            let zip = crate::updates::pack::pack(&new, exe_name(p)).unwrap();
            assert_eq!(crate::updates::pack::pack(&new, exe_name(p)).unwrap(), zip, "the same bytes");
            let app = crate::updates::unzip::extract_folder(&zip, &d.join("out")).unwrap();
            assert_eq!(app, d.join("out/sigcord"));
            assert_eq!(check(&app, &ours, "0.1.1", &b("2"), p).map(|i| i.build), Ok(b("2")), "{p:?}: its program runs, wherever it was made");
            assert_eq!(marker(&app), "new");
            std::fs::remove_dir_all(&d).unwrap();
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_link_is_never_packed() {
        let d = tmp("folder-pack-link");
        let app = fake_folder(&d, "sigcord", ID, "0.1.1", "2", "new", Platform::Linux);
        std::os::unix::fs::symlink("/etc", app.join("etc")).unwrap();
        assert!(crate::updates::pack::pack(&app, "guild-desktop").unwrap_err().contains("only files and folders"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn copies_a_folder_whole() {
        let d = tmp("folder-copy");
        let app = fake_folder(&d, "sigcord", ID, "0.1.0", "1", "old", Platform::Linux);
        copy_tree(&app, &d.join("copy")).unwrap();
        assert_eq!(marker(&d.join("copy")), "old");
        assert_eq!(read_info(&d.join("copy")).unwrap().build, b("1"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join("copy/guild-desktop")).unwrap().permissions().mode() & 0o777, 0o755);
        }
        assert!(copy_tree(&app, &d.join("copy")).is_err(), "never over something there");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The swap, on any computer: the folder stays, what the old package
    /// listed waits in the backup, the new one's takes its place; and back,
    /// as after a crash on the first start.
    #[test]
    fn swaps_by_the_lists_and_back() {
        let d = tmp("entries");
        let bundle = fake_folder(&d.join("Programs"), "sigcord", ID, "0.1.0", "1", "old", Platform::Windows);
        std::fs::write(bundle.join("old-only.dll"), b"x").unwrap();
        relist(&bundle);
        let staged = fake_folder(&d.join("cache/staged-2-1"), "sigcord", ID, "0.1.1", "2", "new", Platform::Windows);
        let backup = bundle::backup_of(&bundle);
        bundle::install_as(bundle::Swap::Entries, &staged, &bundle, &mut |a, b| std::fs::rename(a, b)).unwrap();
        assert_eq!((marker(&bundle), marker(&backup)), ("new".into(), "old".into()));
        assert!(!bundle.join("old-only.dll").exists() && backup.join("old-only.dll").exists(), "what the new build lacks goes with the old");
        assert!(!staged.exists() && !bundle::incoming_of(&bundle).exists(), "moved, not copied, and nothing left half done");
        assert_eq!(made_list(&backup).unwrap(), read_list(&backup).unwrap(), "the backup lists what went in it");

        let failed = bundle::failed_of(&bundle);
        put_back(&bundle).unwrap();
        assert_eq!((marker(&bundle), marker(&failed)), ("old".into(), "new".into()));
        assert!(bundle.join("old-only.dll").exists());
        assert!(!backup.exists());
        after_start(&bundle);
        assert!(!failed.exists());
        assert_eq!(listing::files_in(&bundle).unwrap(), read_list(&bundle).unwrap(), "the old build, whole, and nothing else");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The update and the app on two volumes, so a rename can't move the
    /// update beside the app: it's copied there instead, and stays in the
    /// cache.
    #[test]
    #[cfg(unix)]
    fn copies_the_update_when_it_cant_move() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("entries-copy");
        let bundle = fake_folder(&d.join("Programs"), "sigcord", ID, "0.1.0", "1", "old", Platform::Linux);
        let staged = fake_folder(&d.join("cache/staged-2-1"), "sigcord", ID, "0.1.1", "2", "new", Platform::Linux);
        // Its folder read-only stands for the other volume: read, not moved.
        // (Root moves it anyway: then this is the plain install.)
        let parent = staged.parent().unwrap().to_path_buf();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();
        let root = std::fs::rename(&staged, parent.join("probe")).is_ok();
        if root {
            std::fs::rename(parent.join("probe"), &staged).unwrap();
        }
        let r = bundle::install_as(bundle::Swap::Entries, &staged, &bundle, &mut |a, b| std::fs::rename(a, b));
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
        r.unwrap();
        assert_eq!((marker(&bundle), marker(&bundle::backup_of(&bundle))), ("new".into(), "old".into()));
        assert!(!bundle::incoming_of(&bundle).exists());
        if !root {
            assert_eq!(marker(&staged), "new", "copied: the update is still in the cache");
            assert!(!staged.join(MADE).exists());
            assert_eq!(std::fs::metadata(bundle.join("guild-desktop")).unwrap().permissions().mode() & 0o777, 0o755);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The whole install from the update cache: a failure puts the update
    /// back in the cache, for another try, and the next works.
    #[test]
    fn a_failed_install_puts_the_update_back() {
        let d = tmp("entries-install");
        let bundle = fake_folder(&d.join("Programs"), "sigcord", ID, "0.1.0", "1", "old", Platform::Windows);
        let staged = fake_folder(&d.join("cache/staged-2-1"), "sigcord", ID, "0.1.1", "2", "new", Platform::Windows);
        // The new program won't go in (the old one's moved out first).
        let mut fail = |a: &Path, b: &Path| -> std::io::Result<()> {
            if a.ends_with("guild-desktop.exe") && b.starts_with(&bundle) {
                Err(std::io::Error::other("in use"))
            } else {
                std::fs::rename(a, b)
            }
        };
        assert!(matches!(bundle::install_as(bundle::Swap::Entries, &staged, &bundle, &mut fail), Err(InstallError::Failed(_))));
        assert_eq!((marker(&bundle), marker(&staged)), ("old".into(), "new".into()), "nothing changed; the update is where it was");
        assert!(!bundle::incoming_of(&bundle).exists() && !bundle::backup_of(&bundle).exists());
        assert!(!staged.join(MADE).exists(), "the update as it was unpacked");
        bundle::install_as(bundle::Swap::Entries, &staged, &bundle, &mut |a, b| std::fs::rename(a, b)).unwrap();
        assert_eq!((marker(&bundle), marker(&bundle::backup_of(&bundle))), ("new".into(), "old".into()));
        assert!(!staged.exists() && !bundle::incoming_of(&bundle).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Whichever of the swap's moves fails, everything goes back.
    #[test]
    fn a_swap_that_fails_at_any_step_puts_everything_back() {
        for n in 1.. {
            let d = tmp("entries-fail");
            let bundle = fake_folder(&d.join("Programs"), "sigcord", ID, "0.1.0", "1", "old", Platform::Windows);
            std::fs::write(bundle.join("twemoji/mine.png"), "yours").unwrap();
            let staged = fake_folder(&d.join("cache/staged-2-1"), "sigcord", ID, "0.1.1", "2", "new", Platform::Windows);
            let mut i = 0;
            let r = bundle::install_as(bundle::Swap::Entries, &staged, &bundle, &mut |a, b| {
                i += 1;
                if i == n {
                    Err(std::io::Error::other("disk full"))
                } else {
                    std::fs::rename(a, b)
                }
            });
            if r.is_ok() {
                assert!(n > 4, "a swap is several moves");
                std::fs::remove_dir_all(&d).unwrap();
                break;
            }
            assert!(matches!(&r, Err(InstallError::Failed(m)) if m.contains("disk full")), "{n}: {r:?}");
            assert_eq!((marker(&bundle), marker(&staged)), ("old".into(), "new".into()), "{n}");
            assert_eq!(read_info(&bundle).unwrap().build, b("1"));
            assert_eq!(std::fs::read_to_string(bundle.join("twemoji/mine.png")).unwrap(), "yours");
            assert!(!bundle::backup_of(&bundle).exists() && !bundle::incoming_of(&bundle).exists(), "{n}");
            std::fs::remove_dir_all(&d).unwrap();
        }

        // The running .exe can't be moved (say): nothing moves.
        let d = tmp("entries-denied");
        let bundle = fake_folder(&d.join("Programs"), "sigcord", ID, "0.1.0", "1", "old", Platform::Windows);
        let staged = fake_folder(&d.join("cache/staged-2-1"), "sigcord", ID, "0.1.1", "2", "new", Platform::Windows);
        let r = bundle::install_as(bundle::Swap::Entries, &staged, &bundle, &mut |_, _| Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)));
        assert_eq!(r, Err(InstallError::NotWritable(bundle.clone())));
        assert_eq!((marker(&bundle), marker(&staged)), ("old".into(), "new".into()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A package lists what it holds, and only paths inside it: the update
    /// refuses one that doesn't, before anything is installed.
    #[test]
    fn a_package_holds_what_it_lists() {
        let d = tmp("folder-list");
        let p = Platform::Linux;
        let ours = read_info(&fake_folder(&d.join("a"), "sigcord", ID, "0.1.0", "1", "old", p)).unwrap();
        let fresh = |tag: &str| fake_folder(&d.join(tag), "sigcord", ID, "0.1.1", "2", "new", p);
        let refused = |app: &Path| check(app, &ours, "0.1.1", &b("2"), p).unwrap_err();
        let with_list = |app: &Path, f: &dyn Fn(&mut Vec<String>)| {
            let mut list = read_list(app).unwrap();
            f(&mut list);
            let mut j: serde_json::Value = serde_json::from_slice(&std::fs::read(app.join(MANIFEST)).unwrap()).unwrap();
            j["files"] = list.into();
            std::fs::write(app.join(MANIFEST), j.to_string()).unwrap();
        };
        assert_eq!(check(&fresh("ok"), &ours, "0.1.1", &b("2"), p).map(|i| i.build), Ok(b("2")));

        let extra = fresh("extra");
        std::fs::write(extra.join("stowaway"), "x").unwrap();
        assert!(refused(&extra).contains("holds stowaway, which its list doesn't name"));
        let missing = fresh("missing");
        with_list(&missing, &|l| l.push("twemoji/72x72/gone.png".into()));
        assert!(refused(&missing).contains("names twemoji/72x72/gone.png, which it doesn't hold"));
        for trick in ["/etc/passwd", "../outside", "twemoji/../../outside", "twemoji//marker", "twemoji/", "./marker", "twemoji\\72x72", "C:x", "", "line\nbreak"] {
            let app = fresh("trick");
            with_list(&app, &|l| l.push(trick.into()));
            assert!(refused(&app).contains("isn't a path inside it"), "{trick:?}");
            std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
        }
        let twice = fresh("twice");
        with_list(&twice, &|l| l.push("twemoji/72x72/marker".into()));
        assert!(refused(&twice).contains("twice"));
        let file_and_folder = fresh("both");
        with_list(&file_and_folder, &|l| l.push("guild-desktop/x".into()));
        assert!(refused(&file_and_folder).contains("under a file"));
        let ours_too = fresh("made");
        std::fs::write(ours_too.join(MADE), "{}").unwrap();
        relist(&ours_too);
        assert!(refused(&ours_too).contains("the update's own"));
        let empty = fresh("empty");
        std::fs::create_dir(empty.join("nothing")).unwrap();
        assert!(refused(&empty).contains("an empty folder"));
        let unlisted = fresh("unlisted");
        std::fs::write(unlisted.join(MANIFEST), serde_json::json!({"id": ID, "name": "0.1.1", "build": "2", "exe": "guild-desktop"}).to_string()).unwrap();
        assert!(refused(&unlisted).contains("doesn't list its files"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// `pack` writes the list: a folder whose manifest has none (as the
    /// package step makes it) unpacks with one, and is taken.
    #[test]
    fn packing_lists_what_the_folder_holds() {
        let d = tmp("folder-pack-list");
        let p = Platform::Linux;
        let ours = read_info(&fake_folder(&d.join("a"), "sigcord", ID, "0.1.0", "1", "old", p)).unwrap();
        let new = fake_folder(&d.join("b"), "sigcord", ID, "0.1.1", "2", "new", p);
        std::fs::create_dir_all(new.join("cutout")).unwrap();
        std::fs::write(new.join("cutout/model.onnx"), "m").unwrap();
        std::fs::write(new.join(MANIFEST), serde_json::json!({"id": ID, "name": "0.1.1", "build": "2", "exe": "guild-desktop"}).to_string()).unwrap();
        let zip = crate::updates::pack::pack(&new, "guild-desktop").unwrap();
        assert!(read_list(&new).is_err(), "the folder itself is left as it was");
        let app = crate::updates::unzip::extract_folder(&zip, &d.join("out")).unwrap();
        assert_eq!(read_list(&app).unwrap(), vec!["cutout/model.onnx", "guild-desktop", MANIFEST, "twemoji/72x72/marker"]);
        assert_eq!(check(&app, &ours, "0.1.1", &b("2"), p).map(|i| i.build), Ok(b("2")));
        // A folder with nothing in it can't be listed, so isn't packed.
        std::fs::create_dir(new.join("nothing")).unwrap();
        assert!(crate::updates::pack::pack(&new, "guild-desktop").unwrap_err().contains("an empty folder"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn plain_paths_only() {
        for ok in ["guild-desktop", "twemoji/72x72/1f600.png", "cutout/LICENSE-APACHE-2.0", "a b/c"] {
            assert!(listing::plain(ok), "{ok}");
        }
        for bad in ["", "/a", "a/", "a//b", ".", "..", "a/./b", "a/../b", "a\\b", "C:", "c:/x", "a\u{0}b", "a\tb"] {
            assert!(!listing::plain(bad), "{bad:?}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn linux_and_windows_swap_by_the_lists() {
        assert_eq!(bundle::Swap::current(), bundle::Swap::Entries);
    }
}

#[cfg(test)]
mod yours_tests {
    //! An update moves and removes only what a package put there: never what
    //! the person keeps beside the app or in its folders (DESIGN.md, Linux
    //! and Windows from the same group).
    use super::tests::{exe_name, fake_folder, marker, relist};
    use super::*;
    use crate::updates::bundle;
    use crate::updates::unzip::tests::tmp;
    use guild_core::updates::Platform;

    const HERE: Platform = if cfg!(windows) { Platform::Windows } else { Platform::Linux };

    fn swap_in(staged: &Path, app: &Path, rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>) -> Result<(), InstallError> {
        bundle::install_as(bundle::Swap::Entries, staged, app, rename)
    }

    fn clean_up(app: &Path) {
        after_start(app)
    }

    fn go_back(app: &Path) -> Result<(), String> {
        put_back(app)
    }

    /// The person's own files at `paths` under `dir`, each saying where it is.
    fn yours(dir: &Path, paths: &[&str]) -> Vec<(PathBuf, String)> {
        paths
            .iter()
            .map(|p| {
                let f = dir.join(p);
                std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                let s = format!("yours: {p}");
                std::fs::write(&f, &s).unwrap();
                (f, s)
            })
            .collect()
    }

    fn still_yours(mine: &[(PathBuf, String)]) {
        for (f, s) in mine {
            assert_eq!(std::fs::read_to_string(f).ok().as_deref(), Some(s.as_str()), "{} is where it was, as it was", f.display());
        }
    }

    /// The swap's renames, each checked: nothing of the person's moves, nor
    /// a folder holding it.
    fn only_ours<'a>(mine: &'a [(PathBuf, String)]) -> impl FnMut(&Path, &Path) -> std::io::Result<()> + 'a {
        move |a, b| {
            assert!(!mine.iter().any(|(f, _)| f.starts_with(a)), "moved {} (to {}), with what's yours in it", a.display(), b.display());
            std::fs::rename(a, b)
        }
    }

    fn nothing_moves(a: &Path, _: &Path) -> std::io::Result<()> {
        panic!("nothing should move, but {} did", a.display())
    }

    /// The new build, unpacked in the update cache.
    fn staged(d: &Path) -> PathBuf {
        fake_folder(&d.join("cache/staged-2-1"), "sigcord", ID, "0.1.1", "2", "new", HERE)
    }

    /// Unzipped flat among the person's own things (in Downloads, say): only
    /// what the package put there moves, and only that goes with the old
    /// build after its minute.
    #[test]
    fn flat_among_your_things_only_ours_moves() {
        let d = tmp("yours-flat");
        let app = fake_folder(&d.join("home"), "Downloads", ID, "0.1.0", "1", "old", HERE);
        let mine = yours(&app, &["notes.txt", "photos/cat.jpg", "photos/2025/dog.jpg"]);
        let new = staged(&d);
        swap_in(&new, &app, &mut only_ours(&mine)).unwrap();
        assert_eq!(marker(&app), "new");
        still_yours(&mine);
        let backup = bundle::backup_of(&app);
        assert_eq!(marker(&backup), "old");
        assert!(!backup.join("notes.txt").exists() && !backup.join("photos").exists(), "only ours went aside");
        clean_up(&app);
        assert!(!backup.exists(), "the old build has gone");
        still_yours(&mine);
        assert_eq!(read_info(&app).unwrap().build, Build::parse("2").unwrap());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Things of the person's inside sigcord/ and its twemoji/: where they
    /// were, through the swap and the old build's removal.
    #[test]
    fn your_things_in_our_folders_stay() {
        let d = tmp("yours-inside");
        let app = fake_folder(&d.join("home"), "sigcord", ID, "0.1.0", "1", "old", HERE);
        let mine = yours(&app, &["mine.txt", "saved/x.txt", "twemoji/mine.png", "twemoji/72x72/mine.png"]);
        swap_in(&staged(&d), &app, &mut only_ours(&mine)).unwrap();
        assert_eq!(marker(&app), "new");
        still_yours(&mine);
        clean_up(&app);
        assert!(!bundle::backup_of(&app).exists());
        still_yours(&mine);
        assert_eq!(marker(&app), "new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A new package's file or folder where something of the person's is:
    /// nothing moves, and the card says what's in the way.
    #[test]
    fn an_update_never_lands_on_your_things() {
        for (theirs, ours, in_the_way) in [
            ("readme.txt", "readme.txt", "readme.txt"),
            ("docs/a.txt", "docs/b.txt", "docs"),
            ("twemoji/new.png", "twemoji/new.png", "new.png"),
            ("lib", "lib/x.so", "lib"),
        ] {
            let d = tmp("yours-collide");
            let app = fake_folder(&d.join("home"), "sigcord", ID, "0.1.0", "1", "old", HERE);
            let mine = yours(&app, &[theirs]);
            let new = staged(&d);
            std::fs::create_dir_all(new.join(ours).parent().unwrap()).unwrap();
            std::fs::write(new.join(ours), "ours").unwrap();
            relist(&new);
            let r = swap_in(&new, &app, &mut nothing_moves);
            assert!(matches!(&r, Err(InstallError::Failed(m)) if m.contains("in its way") && m.contains(in_the_way)), "{theirs}: {r:?}");
            assert_eq!((marker(&app), marker(&new)), ("old".into(), "new".into()), "{theirs}: nothing changed");
            still_yours(&mine);
            assert!(!bundle::backup_of(&app).exists() && !bundle::incoming_of(&app).exists());
            std::fs::remove_dir_all(&d).unwrap();
        }
    }

    /// The new program won't go in, after the old moved aside: what moved
    /// goes back, nothing of the person's moved at all, and the next try works.
    #[test]
    fn a_swap_that_fails_part_way_moves_nothing_of_yours() {
        let d = tmp("yours-part-way");
        let app = fake_folder(&d.join("home"), "Downloads", ID, "0.1.0", "1", "old", HERE);
        let mine = yours(&app, &["notes.txt", "twemoji/mine.png"]);
        let new = staged(&d);
        let exe = app.join(exe_name(HERE));
        let mut checked = only_ours(&mine);
        let r = swap_in(&new, &app, &mut |a, b| if b == exe { Err(std::io::Error::other("in use")) } else { checked(a, b) });
        assert!(matches!(&r, Err(InstallError::Failed(m)) if m.contains("in use")), "{r:?}");
        assert_eq!((marker(&app), marker(&new)), ("old".into(), "new".into()));
        assert_eq!(read_info(&app).unwrap().build, Build::parse("1").unwrap());
        still_yours(&mine);
        assert!(!bundle::backup_of(&app).exists() && !bundle::incoming_of(&app).exists());
        swap_in(&new, &app, &mut only_ours(&mine)).unwrap();
        assert_eq!(marker(&app), "new");
        still_yours(&mine);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The way back, after the new build crashed on its first start, then
    /// the failed build's removal after the old one's minute: only ours
    /// moves, including what the person saved there since the swap.
    #[test]
    fn the_way_back_moves_only_ours() {
        let d = tmp("yours-back");
        let app = fake_folder(&d.join("home"), "Downloads", ID, "0.1.0", "1", "old", HERE);
        let mut mine = yours(&app, &["notes.txt", "photos/cat.jpg", "twemoji/mine.png"]);
        swap_in(&staged(&d), &app, &mut only_ours(&mine)).unwrap();
        mine.extend(yours(&app, &["saved-since.txt", "twemoji/72x72/since.png"]));
        go_back(&app).unwrap();
        assert_eq!((marker(&app), marker(&bundle::failed_of(&app))), ("old".into(), "new".into()));
        assert!(!bundle::backup_of(&app).exists());
        still_yours(&mine);
        clean_up(&app);
        assert!(!bundle::failed_of(&app).exists(), "the failed build has gone");
        assert_eq!(marker(&app), "old");
        still_yours(&mine);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Folders beside the app with the backup's, failed copy's or incoming
    /// copy's name that an update didn't make: never removed, never added
    /// to. One in the way of an update stops it, saying so.
    #[test]
    fn folders_we_didnt_make_are_left_alone() {
        let d = tmp("yours-backup");
        let app = fake_folder(&d.join("home"), "sigcord", ID, "0.1.0", "1", "old", HERE);
        let backup = bundle::backup_of(&app);
        let mut mine = yours(&backup, &["mine.txt"]);
        let new = staged(&d);
        let r = swap_in(&new, &app, &mut nothing_moves);
        assert!(matches!(&r, Err(InstallError::Failed(m)) if m.contains("in its way") && m.contains("sigcord.backup")), "{r:?}");
        assert_eq!((marker(&app), marker(&new)), ("old".into(), "new".into()));
        still_yours(&mine);
        mine.extend(yours(&bundle::failed_of(&app), &["mine.txt"]));
        mine.extend(yours(&bundle::incoming_of(&app), &["mine.txt"]));
        clean_up(&app);
        still_yours(&mine);
        // Even a copy of sigcord of the person's own, by that name.
        std::fs::remove_dir_all(&backup).unwrap();
        let copy = fake_folder(&d.join("home"), "sigcord.backup", ID, "0.0.9", "0", "a copy", HERE);
        clean_up(&app);
        assert_eq!(marker(&copy), "a copy");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Something of the person's put in the backup folder during the new
    /// build's first minute: the old build goes, theirs stays.
    #[test]
    fn the_old_build_goes_but_not_your_things_with_it() {
        let d = tmp("yours-in-backup");
        let app = fake_folder(&d.join("home"), "sigcord", ID, "0.1.0", "1", "old", HERE);
        swap_in(&staged(&d), &app, &mut |a, b| std::fs::rename(a, b)).unwrap();
        let backup = bundle::backup_of(&app);
        let mine = yours(&backup, &["mine.txt", "twemoji/72x72/mine.png"]);
        clean_up(&app);
        still_yours(&mine);
        assert!(!backup.join(exe_name(HERE)).exists() && !backup.join("twemoji/72x72/marker").exists(), "the old build has gone");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
