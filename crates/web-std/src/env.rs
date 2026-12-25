//! std's, with a temporary folder (std's panics in a browser).

pub use std::env::*;

pub fn temp_dir() -> std::path::PathBuf {
    "/tmp".into()
}
