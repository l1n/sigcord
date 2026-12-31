//! Is a file there? As `Path::exists`, `is_file` and `is_dir` say, but
//! asked of `std::fs`, which a browser has too: those are methods of std's
//! own type, and always say no there (docs/design/web.md, The platform
//! layer).

use std::path::Path;

pub fn exists(p: impl AsRef<Path>) -> bool {
    std::fs::metadata(p).is_ok()
}

pub fn is_file(p: impl AsRef<Path>) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file())
}

pub fn is_dir(p: impl AsRef<Path>) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_dir())
}

/// `Path::is_absolute`, which wants a drive on a target it doesn't know.
pub fn is_absolute(p: impl AsRef<Path>) -> bool {
    let p = p.as_ref();
    if cfg!(target_arch = "wasm32") { p.has_root() } else { p.is_absolute() }
}

/// Signal's limit for one file.
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// Remove files that were ours, and the folders each was alone in:
/// the outbox's, and the phones' for a picked file.
pub fn remove_files(files: &[std::path::PathBuf]) {
    for f in files {
        let _ = std::fs::remove_file(f);
        let parent = f.parent();
        if parent.and_then(|p| p.parent()).and_then(|p| p.file_name()).is_some_and(|n| n == "outbox" || n == "outgoing") {
            let _ = std::fs::remove_dir(parent.unwrap());
        }
    }
}
