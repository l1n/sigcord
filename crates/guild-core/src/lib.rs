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

pub mod backend;
pub mod activity;
pub mod admin_view;
pub mod app_lock;
pub mod asks;
pub mod attach_menu;
pub mod auto_download;
pub mod at_rest;
pub mod calls;
pub mod capture;
pub mod cdn;
pub mod challenge;
pub mod chats;
pub mod channel_icon;
pub mod chat_media;
pub mod chat_style;
pub mod chat_words;
pub mod choices;
pub mod clean_media;
pub mod client;
pub mod composer_note;
pub mod control;
pub mod data_settings;
pub mod delta;
pub mod delete_server;
pub mod dm_words;
pub mod demo;
pub mod desktop_os;
pub mod emoji;
pub mod emoji_use;
pub mod engine;
pub mod feed;
pub mod file_types;
pub mod files;
pub mod fmt;
pub mod forward;
pub mod friend_map;
pub mod group_retry;
pub mod ids;
pub mod invite_code;
pub mod invite_words;
pub mod event_rules;
pub mod channel_editor;
pub mod keep_messages;
pub mod limits;
pub mod link_code;
pub mod linking;
pub mod local_clock;
pub mod manifest;
pub mod map_stage;
pub mod mark_unread;
pub mod media;
pub mod mention;
pub mod mock;
pub mod my_profile;
pub mod new_group;
pub mod new_message;
pub mod notify_fold;
pub mod notify_buttons;
pub mod notify_menu;
pub mod notify_profiles;
pub mod outbox;
pub mod own_username;
pub mod paste;
pub mod staging;
pub mod planner;
pub mod removals;
pub mod scheduled;
pub mod unfinished;
pub mod person_menu;
pub mod photo_quality;
pub mod picker;
pub mod plain_group;
pub mod slash_builtin;
pub mod typed_shortcut;
pub mod png;
pub mod reactions;
pub mod report;
pub mod audit;
pub mod automod;
pub mod backup;
pub mod backup_import;
pub mod bridge;
pub mod bridge_emoji;
pub mod history;
pub mod history_progress;
pub mod webhook;
pub mod presence;
pub mod template;
pub mod updates;
pub mod rich;
pub mod search;
pub mod share;
pub mod share_contact;
pub mod soundboard;
pub mod sticker_art;
pub mod sticker_maker;
pub mod modal;
pub mod mod_reason;
pub mod options;
pub mod gifsearch;
pub mod gif_words;
pub mod spam;
pub mod special;
pub mod storage_use;
pub mod stories;
pub mod switcher;
pub mod poll_words;
pub mod place;
pub mod app_words;
pub mod spoken;
pub mod debug_log_words;
pub mod thread_words;
pub mod forum_words;
pub mod rules_words;
pub mod stage_words;
pub mod automod_notice;
pub mod join_words;
pub mod inbox_words;
pub mod automod_mentions;
pub mod story_compose;
pub mod present;
pub mod copied;
pub mod menu_words;
pub mod report_words;
pub mod server_folders;
pub mod server_pages;
pub mod store;
pub mod views;
pub mod video_play;
pub mod voice_note;
pub mod voice_m4a;
pub mod voice_play;
pub mod when;

pub use backend::*;
pub use client::{Client, ClientError, ClientOptions};
pub use control::ReactionEmoji;
pub use engine::{Change, HOME};
pub use ids::*;
pub use manifest::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("decode error: {0}")]
    Decode(String),
}

/// How a bot's answer for one person starts (sent to them 1:1): our apps
/// show it in the channel it names, marked as only theirs.
pub const EPHEMERAL_HEAD: &str = "🔒 Only you can see this · ";

