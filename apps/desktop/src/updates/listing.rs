//! What a Linux or Windows package holds: the list in its manifest
//! (DESIGN.md, Linux and Windows from the same group), so that an update
//! moves and removes only what a package put there, never what the person
//! keeps beside it or inside its folders. `sigcord-update-sign pack`
//! writes the list (`pack.rs`); the app checks a package against it and
//! swaps by it (`folder.rs`).
//!
//! Not translated: for whoever publishes, and for the log.

use std::path::Path;

/// The manifest, beside the executable: what Info.plist says on a Mac.
pub const MANIFEST: &str = "sigcord-build.json";

/// Whether `path`, from a list, names something inside the package's
/// folder and nothing else: relative, `/` between names, no `.` or `..`,
/// and no `\` or `:` (Windows reads them as a separator and a drive) or
/// control characters.
pub fn plain(path: &str) -> bool {
    !path.is_empty() && path.split('/').all(|n| !n.is_empty() && n != "." && n != ".." && !n.chars().any(|c| c == '\\' || c == ':' || c.is_control()))
}

/// Every file in `folder`, as a list has it: its path from the folder,
/// `/` between names, in order. A package holds only files and folders,
/// and each folder holds a file, so a link (or anything else), an empty
/// folder and a name that isn't UTF-8 or plain are refused.
pub fn files_in(folder: &Path) -> Result<Vec<String>, String> {
    let mut out = vec![];
    walk(folder, "", &mut out)?;
    out.sort();
    Ok(out)
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<(), String> {
    let before = out.len();
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = e.path();
        let name = e.file_name().into_string().map_err(|_| format!("{}: a name that isn't UTF-8", path.display()))?;
        let rel = format!("{prefix}{name}");
        if !plain(&rel) {
            return Err(format!("{}: a name a package can't hold", path.display()));
        }
        let t = e.file_type().map_err(|err| format!("{}: {err}", path.display()))?;
        if t.is_dir() {
            walk(&path, &format!("{rel}/"), out)?;
        } else if t.is_file() {
            out.push(rel);
        } else {
            return Err(format!("{}: only files and folders go in a package", path.display()));
        }
    }
    if out.len() == before && !prefix.is_empty() {
        return Err(format!("{}: an empty folder, which a package's list can't hold", dir.display()));
    }
    Ok(())
}
