//! The friend map.
//! A piece of guild-core, which gives all of it: see
//! docs/design/core-crates.md.

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;

pub use guild_core_signal::*;

pub mod friend_map;
pub mod map_stage;
