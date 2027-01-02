//! Core's tests on the mock network, but for stages.rs, as one program: each
//! file was one of its own that linked all of core, and sixty of them took
//! most of the time after an edit (docs/design/core-crates.md).
//! `./dev test --test NAME` runs one file's.

#[path = "../support/mod.rs"]
mod support;

mod app_badge;
mod at_rest;
mod backup_import;
mod bridge;
mod call_links;
mod card_video;
mod challenge;
mod chat_media;
mod chat_style;
mod clean_files;
mod data_and_storage;
mod debug_log;
mod demo_calls;
mod disappearing;
mod early_asks;
mod emoji_use;
mod ended_groups;
mod fetch_new;
mod files_again;
mod forward;
mod history_card;
mod in_common;
mod late_history;
mod link_passkeys;
mod made_up;
mod message_requests;
mod mod_reason_compat;
mod moving;
mod multiline;
mod names;
mod new_group;
mod notify_profiles;
mod outbox_copy;
mod outbox_kept;
mod outbox_posts;
mod own_username;
mod pending_members;
mod person_menu;
mod picked;
mod play;
mod private_reply;
mod props;
mod reaction_notes;
mod read_elsewhere;
mod relayed;
mod removals;
mod reply_sends;
mod reports;
mod saving;
mod scheduled;
mod sending;
mod sending_text;
mod sent_types;
mod server_folders;
mod share_contact;
mod special;
mod spoilers;
mod spoken;
mod stickers;
mod store_props;
mod stories;
mod transfer;
mod twemoji_assets;
mod typed_shortcut;
mod unfinished;
mod updates;
mod vectors;
mod viewed;
mod voice_notes;
mod words_that_leave;
