//! What needs no Signal and no files: ids, the server document and its rules, texts, words.
//! A piece of guild-core, which gives all of it: see
//! docs/design/core-crates.md.

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;
#[cfg(target_arch = "wasm32")]
extern crate web_tokio as tokio;
#[cfg(target_arch = "wasm32")]
extern crate web_crypto as verified_garbage;

pub mod activity;
pub mod app_lock;
pub mod bidi;
pub mod challenge;
pub mod channel_icon;
pub mod composer_note;
pub mod confirm;
pub mod control;
pub mod days;
pub mod delta;
pub mod discord;
pub mod desktop_os;
pub mod emoji;
pub mod emoji_use;
mod guest_emoji;
pub mod feed;
pub mod fmt;
pub mod ids;
pub mod invite_code;
pub mod invite_words;
pub mod event_rules;
pub mod channel_editor;
pub mod local_clock;
pub mod manifest;
pub mod matching;
pub mod mark_unread;
pub mod mention;
pub mod slash_builtin;
pub mod typed_shortcut;
pub mod png;
pub mod reactions;
pub mod audit;
pub mod automod;
pub mod bridge;
pub mod webhook;
pub mod presence;
pub mod template;
pub mod rich;
pub mod soundboard;
pub mod pictures;
pub mod pane_width;
#[cfg(target_os = "macos")]
pub mod big_blocks;
pub mod sticker_art;
pub mod modal;
pub mod mod_reason;
pub mod options;
pub mod gifsearch;
pub mod gif_words;
pub mod spam;
pub mod place;
pub mod app_invite;
pub mod app_words;
pub mod button_words;
pub mod independence;
pub mod flavour;
pub mod thread_words;
pub mod forum_words;
pub mod rules_words;
pub mod stage_words;
pub mod automod_notice;
pub mod automod_mentions;
pub mod copied;
pub mod settings_words;
pub mod when;
pub mod zoom;
// Last, so its macros are taken by name everywhere (`use crate::tr;`).
pub mod lang;

pub use control::ReactionEmoji;
pub use ids::*;
pub use manifest::*;

// Not translated: for us.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("decode error: {0}")]
    Decode(String),
}

/// How a bot's answer for one person starts (sent to them 1:1): our apps
/// show it in the channel it names, marked as only theirs.
// Not translated: every app knows such an answer by it.
pub const EPHEMERAL_HEAD: &str = "🔒 Only you can see this · ";
