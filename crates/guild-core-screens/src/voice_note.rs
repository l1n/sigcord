//! The part of `guild_core_files::voice_note` that needs the crates above it,
//! and the rest of it.

pub use guild_core_signal::voice_note::*;

mod composer;
pub use composer::refusal;
