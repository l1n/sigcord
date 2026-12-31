//! What an account keeps in files of its own, beside its state and its
//! messages: saved GIFs, the friend map, a moderator's reports... A backup
//! leaves them out (the friend map's places and visits never leave the
//! device). Moving to another install of ours on the same phone takes them
//! along, since the old one is then uninstalled (docs/design/updates.md,
//! The move).

use std::io;
use std::path::{Component, Path, PathBuf};

pub const FILES: [&str; 7] = ["friend-map.json.z", "stickers.json", "emoji.json", "picker.json", "reports.json", "apps.json", "gif-search.json"];
pub const FOLDERS: [&str; 2] = ["gifs", "sticker_drafts"];
/// These stay: what's still being sent and what's scheduled (sent from the
/// old one, or not at all: once), and what's only there while it's shown.
pub const STAY: [&str; 4] = ["outbox", "outgoing", "view-once", "play"];

/// Their folder in the backup, and in a restore's until they're in place.
pub const IN: &str = "along";

/// A name for one of them, `gifs/ab12.gif`: nothing else, and nothing that
/// reaches out of its folder.
fn ours(name: &str) -> bool {
    let plain = !name.contains(['\\', ':']) && !name.contains("//") && Path::new(name).components().all(|c| matches!(c, Component::Normal(_)));
    plain && (FILES.contains(&name) || name.split_once('/').is_some_and(|(d, rest)| FOLDERS.contains(&d) && !rest.is_empty()))
}

fn walk(dir: &Path, at: &str, out: &mut Vec<String>) -> io::Result<()> {
    let list = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        l => l?,
    };
    for e in list {
        let e = e?;
        let Ok(name) = e.file_name().into_string() else { continue };
        let name = format!("{at}/{name}");
        let kind = e.file_type()?;
        if kind.is_dir() {
            walk(&e.path(), &name, out)?;
        } else if kind.is_file() && !name.ends_with(".tmp") {
            out.push(name);
        }
    }
    Ok(())
}

/// Those there are in `dir`, by name.
pub fn names(dir: &Path) -> io::Result<Vec<String>> {
    let mut out: Vec<String> = FILES.iter().filter(|n| crate::files::exists(dir.join(n))).map(|n| n.to_string()).collect();
    for d in FOLDERS {
        walk(&dir.join(d), d, &mut out)?;
    }
    out.retain(|n| ours(n));
    out.sort();
    Ok(out)
}

/// Where a backup's entry goes in a restore's folder, if it's one of these.
pub fn path(part: &Path, entry: &str) -> Option<PathBuf> {
    entry.strip_prefix(IN)?.strip_prefix('/').filter(|n| ours(n)).map(|n| part.join(IN).join(n))
}

/// A restore's, put in place. Done over if the app ended halfway.
pub fn put(part: &Path, dir: &Path) -> io::Result<()> {
    let from = part.join(IN);
    for n in names(&from)? {
        let to = dir.join(&n);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::rename(from.join(&n), to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_these_and_nowhere_else() {
        let part = Path::new("part");
        assert_eq!(path(part, "along/gifs/ab.gif"), Some(part.join("along").join("gifs/ab.gif")));
        assert_eq!(path(part, "along/sticker_drafts/a1/b2.src.png"), Some(part.join("along").join("sticker_drafts/a1/b2.src.png")));
        assert_eq!(path(part, "along/emoji.json"), Some(part.join("along").join("emoji.json")));
        for bad in [
            "emoji.json", "along/", "along/gifs", "along/gifs/", "along/gifs/../../presage.db", "along/../emoji.json", "along//etc/hosts", "along/gifs//etc/hosts",
            "along/presage.db", "along/outbox/1", "along/messages.redb", "along/guild-state.json.z", "along/gifs/..\\x", "along/emoji.json/x", "alongside/gifs/a",
        ] {
            assert_eq!(path(part, bad), None, "{bad}");
        }
    }

    /// Whatever an account keeps is in a backup, comes along, or is named
    /// as staying.
    #[test]
    fn everything_an_account_keeps_is_accounted_for() {
        let mut all: Vec<&str> = [&super::super::restore::DATA[..], &FILES, &FOLDERS, &STAY].concat();
        let mut kept = super::super::kept();
        all.sort();
        kept.sort();
        assert_eq!(all, kept);
    }
}
