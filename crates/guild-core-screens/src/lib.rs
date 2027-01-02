//! What the apps draw: views, words, menus, pages, drafts.
//! A piece of guild-core, which gives all of it: see
//! docs/design/core-crates.md.

#[cfg(target_arch = "wasm32")]
extern crate web_std as std;
#[cfg(target_arch = "wasm32")]
extern crate web_crypto as verified_garbage;

pub use guild_core_signal::*;

pub mod above;
pub mod admin_view;
pub mod asks;
pub mod attach_menu;
pub mod auto_download;
pub mod chats;
pub mod chat_media;
pub mod chat_pages;
pub mod chat_words;
pub mod choices;
pub mod client_error;
pub mod data_settings;
pub mod delete_server;
pub mod dm_words;
pub mod keep_messages;
pub mod new_group;
pub mod new_message;
pub mod notify_fold;
pub mod notify_buttons;
pub mod notify_menu;
pub mod notify_profiles;
pub mod paste;
pub mod staging;
pub mod planner;
pub mod removals;
pub mod scheduled;
pub mod unfinished;
pub mod person_menu;
pub mod picker;
pub mod plain_group;
pub mod backup;
pub mod bridge_emoji;
pub mod history_progress;
pub mod share;
pub mod sticker_maker;
pub mod storage_use;
pub mod switcher;
pub mod poll_words;
pub mod spoken;
pub mod debug_log_words;
#[cfg(test)]
mod all_whole;
pub mod backup_words;
pub mod move_words;
pub mod profile_words;
pub mod start_words;
pub mod notice_words;
pub mod update_words;
pub mod join_words;
pub mod inbox_words;
pub mod story_compose;
pub mod present;
pub mod menu_words;
pub mod message_line;
pub mod name_tag;
pub mod report_words;
pub mod server_folders;
pub mod server_pages;
pub mod server_words;
pub mod views;
pub mod voice_note;
