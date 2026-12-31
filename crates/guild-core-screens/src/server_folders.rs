//! The part of `guild_core_signal::server_folders` that needs the crates above it,
//! and the rest of it.

pub use guild_core_signal::server_folders::*;

// Taken by the parts with `use super::*`.
use serde::{Deserialize, Serialize};

mod rail;
pub use rail::*;
