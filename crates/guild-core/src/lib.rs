//! signal-guilds core: a Discord-style layer (servers, channels, roles,
//! custom emoji and reactions) on top of plain Signal groups.
//!
//! * [`manifest`]: the server document and its permission rules.
//! * [`control`]: the wire format our clients use in each server's hidden
//!   control group.
//! * [`reactions`]: merging Signal reactions with our overlay.
//! * [`planner`]: turning roles into Signal group membership.
//! * [`engine`]: the synchronous state machine; [`client`]: the async shell.
//! * [`backend`]: what a Signal implementation must provide; [`mock`] is an
//!   in-memory one used by tests and [`demo`].

// In a browser, std has files and clocks, tokio is the page's event loop and
// the ciphers aren't assembly (docs/design/web.md, The platform layer).
#[cfg(target_arch = "wasm32")]
extern crate web_std as std;
#[cfg(target_arch = "wasm32")]
extern crate web_tokio as tokio;
#[cfg(target_arch = "wasm32")]
extern crate web_crypto as verified_garbage;

pub use guild_core_engine::*;
pub use guild_core_friends::*;
pub use guild_core_engine::at_rest;
pub use guild_core_engine::chats;
pub use guild_core_engine::clean_media;
pub use guild_core_engine::notify_profiles;
pub use guild_core_engine::switcher;
pub use guild_core_engine::server_folders;
pub use guild_core_engine::voice_note;

pub mod calls;
pub mod client;
pub mod demo;
pub mod friend_map;
pub mod mock;
pub mod updates;

pub use client::{Client, ClientError, ClientOptions};
