//! Calls: links, the stage, what each side shows.
//! A piece of guild-core, which gives all of it: see
//! docs/design/core-crates.md.

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;
#[cfg(target_arch = "wasm32")]
extern crate web_tokio as tokio;
#[cfg(target_arch = "wasm32")]
extern crate web_crypto as verified_garbage;

pub use guild_core_screens::*;

pub mod calls;
