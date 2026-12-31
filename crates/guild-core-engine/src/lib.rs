//! The state machine, the store and search.
//! A piece of guild-core, which gives all of it: see
//! docs/design/core-crates.md.

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;

pub use guild_core_calls::*;

pub mod engine;
pub mod search;
pub mod switcher;
pub mod store;

pub use engine::Change;
