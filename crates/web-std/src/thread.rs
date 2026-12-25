//! std's, without its sleep: a page's one thread can't wait. Nothing else
//! can run meanwhile either, so what a caller waits for wouldn't come.

pub use std::thread::*;

pub fn sleep(_: std::time::Duration) {}
