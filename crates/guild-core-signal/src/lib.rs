//! What a Signal connection needs: the backend's trait, what it sends and gets, the outbox.
//! A piece of guild-core, which gives all of it: see
//! docs/design/core-crates.md.

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;
#[cfg(target_arch = "wasm32")]
extern crate web_tokio as tokio;
#[cfg(target_arch = "wasm32")]
extern crate web_crypto as verified_garbage;

pub use guild_core_files::*;

pub mod backend;
pub mod card_video;
pub mod cdn;
pub mod chats;
pub mod chat_style;
pub mod clean_media;
pub mod file_types;
pub mod files_again;
pub mod forward;
pub mod group_retry;
pub mod entry;
pub mod limits;
pub mod link_code;
pub mod linking;
pub mod media;
pub mod my_profile;
pub mod notify_profiles;
pub mod outbox;
pub mod own_username;
pub mod photo_quality;
pub mod report;
pub mod backup_import;
pub mod history;
pub mod send_offers;
pub mod share_contact;
pub mod special;
pub mod stories;
pub mod server_folders;
pub mod stored;

pub use backend::*;
pub use stored::HOME;
