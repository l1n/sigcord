//! The part of `guild_core_files::clean_media` that needs the crates above it,
//! and the rest of it.

pub use guild_core_files::clean_media::*;

mod pack;
pub use pack::clean_pack;
