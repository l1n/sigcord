//! What we keep on disk and play: encryption at rest, media without its metadata, voice and video.
//! A piece of guild-core, which gives all of it: see
//! docs/design/core-crates.md.

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;
#[cfg(target_arch = "wasm32")]
extern crate web_crypto as verified_garbage;

pub use guild_core_base::*;

pub mod at_rest;
pub mod capture;
pub mod clean_media;
pub mod files;
pub mod video_play;
pub mod voice_note;
pub mod voice_m4a;
pub mod voice_play;
