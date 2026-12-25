//! std's, with a process id (std's panics in a browser). Files don't
//! outlive the page, so one number does for telling runs apart.

pub use std::process::*;

pub fn id() -> u32 {
    1
}
