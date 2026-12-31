//! The part of `guild_core_signal::notify_profiles` that needs the crates above it,
//! and the rest of it.

pub use guild_core_signal::notify_profiles::*;

// Taken by the parts with `use super::*`.
use crate::local_clock::{moment, Zone};
use serde::{Deserialize, Serialize};

pub mod page;
