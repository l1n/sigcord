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
