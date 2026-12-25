//! std for our crates in a browser (docs/design/web.md, The platform layer).
//!
//! On wasm32-unknown-unknown std compiles, and then its clocks panic and
//! every file call fails. A crate that says
//!
//! ```ignore
//! #[cfg(target_arch = "wasm32")]
//! extern crate web_std as std;
//! ```
//!
//! at its root gets this one under the name `std` instead: std itself, with
//! those parts replaced. So the code that uses them stays one code, and new
//! code works in a browser without knowing of it. Native builds never see
//! this crate.
//!
//! Not replaced, because they're methods on std's own types: `Path::exists`,
//! `is_file`, `is_dir` and `metadata` always say no here. Ask `std::fs`.

pub use std::*;

pub mod env;
pub mod fs;
pub mod process;
pub mod thread;

/// std's, with clocks that run in a browser.
pub mod time {
    pub use std::time::*;
    pub use web_time::{Instant, SystemTime, SystemTimeError, UNIX_EPOCH};
}
