//! The part of `guild_core_calls::calls` that needs the crates above it,
//! and the rest of it.

pub use guild_core_engine::calls::*;

// Taken by the parts with `use super::*`.
use std::sync::Arc;
use std::time::Duration;
use async_trait::async_trait;
use tokio::sync::mpsc::UnboundedReceiver;
use crate::ids::{Aci, GroupId};

mod demo;
mod logged;
pub use demo::{their_demo_link, DemoCalls};
pub use logged::{log_busy, log_call};
