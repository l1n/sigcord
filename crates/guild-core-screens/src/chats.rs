//! The part of `guild_core_signal::chats` that needs the crates above it,
//! and the rest of it.

pub use guild_core_signal::chats::*;

// Taken by the parts with `use super::*`.
use crate::ids::GroupId;
use std::collections::BTreeMap;

mod home;
pub use home::{hidden_line, home_view, order};
