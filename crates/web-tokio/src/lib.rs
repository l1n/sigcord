//! tokio for our crates in a browser (docs/design/web.md, The platform
//! layer). Their wasm builds call this crate tokio, as they call web-std std:
//! its channels and macros are tokio's own, and its tasks, timers and
//! runtime are the page's event loop, on the page's one thread.
//!
//! What that changes: nothing can wait for a future by blocking
//! (`Runtime::block_on` isn't here, so using it doesn't compile), and
//! `spawn_blocking` holds the page up while it runs.
#![cfg(target_arch = "wasm32")]

pub use tokio::{io, join, pin, select, sync, try_join};

pub mod runtime;
pub mod task;
pub mod time;

pub use task::spawn;
