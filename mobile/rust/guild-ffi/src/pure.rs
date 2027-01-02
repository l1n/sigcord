//! Core's pure helpers for the phone: no session, answered at once. Dart
//! calls them synchronously on its UI isolate (lib/pure.dart), as it does
//! `sg_log_info`, so a widget can ask core while it builds instead of
//! keeping a copy of core's logic; and Flutter's unit tests load a host
//! build of this library to call them for real. See
//! docs/design/shared-logic.md, which also says how to add one.
//!
//! ```text
//! char *sg_pure(const char *request)   // {"method":...} -> {"ok":...} or {"err":"..."}; free with sg_free
//! ```
//!
//! `sg_call` answers them too, by the same names (`automod_presets` and
//! `story_backgrounds` were `sg_call` methods first).
//!
//! ```text
//! size_text {bytes}                  → "820 B", "2.1 KB", "15 KB", "3.4 MB"
//! clock {ms}                         → "0:07", "1:02:03"
//! short_duration {secs}              → "30s", "1m 30s", "1w"
//! long_duration {secs}               → "30 seconds", "1 minute 30 seconds", "1 week"
//! countdown {secs}                   → "now", "45s", "5m"
//! expiry_tip {expires_at?, expires_in?, now} → "Disappears in 5m 3s"
//! avatar_index {seed}                → 0..5 (the theme's avatarColors)
//! gif_label_fits {w, h, text}        → whether the "GIF" label goes on a GIF drawn that big
//! initials {name}                    → "AL", "🦉", "?"
//! presence_label {state, me}         → "Online", "Do Not Disturb", "Invisible" / "Offline"
//! when_label {at, now, clock24}      → "Today at 2:05 PM", "Mon, Dec 15 at 14:05"
//! when_short {at, now, clock24}      → "11:00 PM" today, else as when_label
//! month_label {at, now}              → "December", "December 2025"
//! since_label {at, now, clock24}     → "10:15 PM", "yesterday at …", "Dec 13 at …"
//! unread_bar {count, more, at, now, clock24} → "4 new messages since 10:15 PM"
//! file_stamp {at}                    → "20261215-191402-123"
//!   (at, now: {ms, offset}, offset the UTC offset in seconds east where
//!   it's read, at that moment: guild_core::when)
//! call_end_words {phase, reason?, incoming, answered, name} → {text, bad} or null
//! group_end_words {reason}           → "The call is full", or null
//! peek_wait {failures}               → ms till a group's call is looked into again
//! parse_call_link {text}             → the link's key, or null
//! call_link_title {name}             → "Book club", or "Call link"
//! map_distance {m}                   → "40 m", "1.3 km"
//! map_eta {secs}                     → "about 10 min"
//! map_ago {ms, now}                  → "5 min ago"
//! map_share_label {mode, until?, now} → "Precise · for 30 more min", "Not sharing"
//! in_common_summary {servers, groups} → "2 servers and 1 group in common"
//! member_of {names}                  → "Member of A, B and C" or null
//! story_text_layout {story}          → TextLayout (story: a text story's draft)
//! story_backgrounds                  → [Background] (the composer's, in Signal's order)
//! automod_presets                    → [{id, label, words (how many)}]
//! typing_line {names}                → "Ada and Bo are typing…" ("" for no one)
//! new_emoji {file}                   → {name, fallback} (a custom emoji's from its file name)
//! animated_emoji_too_big {size}      → why it can't go up as it is, or null (Signal's 300 KB)
//! listing_tags {tags, text}          → [tag] (typed Discovery tags added)
//! automod_words {words, text}        → [word] (typed AutoMod words added)
//! join_input {text}                  → {kind: "link" | "vanity", value}
//! template_preview {text}            → {line, error}
//! default_category {categories: [{id, name, kinds}], kind} → id or null
//! invite_choices {max_uses}          → {modes, expiries, max_uses}
//! audit_groups                       → [{key, label}]
//! update_config {text}               → {enabled, link, publishers, developer, error} (update.json)
//! notify_fold {batch, state?, open?, now, locked?} → {gone, shown, wake_at, state}
//!   (batch: core's notifications, as `sg_next_change` gives them; state:
//!   the last fold's, kept by the caller; gone: tags to take down first;
//!   locked: App lock has sigcord locked;
//!   guild_core::notify_fold)
//! reply_failed {group, server?, why} → Shown (a notification's Reply that didn't go;
//!   notify_fold::reply_failed)
//! unopened {group?, text?}           → {reply: Shown, buzz, away: Shown} (a notification's
//!   Reply, a widget's Buzz, and that nothing comes in, while the account's files can't
//!   be opened; notify_fold::reply_unopened)
//! verify_words                       → {text, not_asking} (Verify's, guild_core::challenge)
//! limits                             → {profile_name, report_note, listing_chars, poll_max_options, …}
//!   (guild_core::limits: what the apps' boxes and counters allow)
//! verify_answered {sent}             → "Done. Your 2 messages are going again."
//! verify_failed {why}                → "Couldn't verify: …."
//! status_line {text?, emoji?}        → "🦉 on owl watch", or null
//! status_clear_at {choice, now, probes?} → ms, or null (MyPresenceView.clear_after's index;
//!   probes: midnight_probes' moments with their offsets, for Today on a night the clocks change)
//! search_count {hits}                → "1 Result", "50+ Results"
//! account_here {db}                  → whether an account's files are here (its database's path)
//! switch_empty {query}               → what an empty quick switcher says
//! view_once_ext {path, name?, mime?} → "jpg", or null: it can't go view-once
//! stage_files {waiting, adding}      → {take, notice?} (files: {path, name?, size?, mime?};
//!   take: the places in `adding` that wait now, after `waiting`; guild_core::staging)
//! view_once_ok {waiting, thread?}    → whether what waits may go view-once (one
//!   photo or video, in a chat's composer)
//! files_unread {failed}              → what to say of files that couldn't be read, or null
//! edit_paste {pasted, chat, thread?}  → {stage, notice} (pasted: "picture" or {"files": n};
//!   chat: the open chat's channel view, or null; thread: the open thread's
//!   view, when the edit is in its panel, so its composer takes them; guild_core::paste)
//! upload_refusal {chat, thread?}     → why files can't wait above that composer, or null
//!   (the chat's, or the thread's when given; slowmode isn't a reason)
//! voice_refusal {chat, thread?, waiting?} → why a voice message can't be recorded there now
//!   (a file's reasons, or `waiting` files above the box), or null: slowmode isn't one
//! paste_refusal {chat, thread?, editing?} → why a paste there (into an edit, with editing)
//!   can't wait, in its words, or null: asked before the clipboard's picture is read
//! sticker_link {text}                → {pack_id, pack_key}, or null
//! story_text_colors {mode, color}    → {text, fill} (mode: none, background, inverse)
//! mention_query_at {text, cursor, picked: [{start, len}]} → {at, query}, or null
//!   (offsets in UTF-16 code units, as Dart counts)
//! emoji_query_at {text, cursor, picked} → {at, query, header}, or null (the :query the
//!   composer's cursor is after, as mention_query_at, and its list's heading)
//! typed_runs {text, reply}           → whether run_command takes this text (a "/" command,
//!   +:emoji: or s/old/new) rather than start_text; reply: it's in one
//! new_message_matching {people, query} → [people] (people: new_message_people's)
//! twemoji_files {emoji}              → ["1f44d.png"] (Twemoji's file names to try, best first)
//! block_confirm {name}               → Confirm (Block's question: guild_core::asks)
//! request_confirm {answer, name}     → Confirm, or null for "accept" (a message request's
//!   Block, Delete and Block & Delete: "block", "delete", "block_and_delete")
//! delete_chat_confirm {name}         → Confirm (Delete Chat's question)
//! leave_server_confirm {name}        → Confirm (Leave Server's)
//! report_spam_confirm {target}       → SpamConfirm {title, body, report, report_and_block, danger}
//!   (target: spam_target's answer)
//! delete_message_confirm {author, ours} → Confirm (Delete for everyone's)
//! delete_channel_confirm {name}      → Confirm
//! delete_category_confirm {name, channels} → Confirm
//! remove_emoji_confirm {name}        → Confirm
//! transfer_ownership_confirm {name, server} → Confirm
//! delete_server_confirm {name}       → TypeToConfirm {title, body, label, expect, wrong, action, danger}
//!   (Delete Server's: the name typed first)
//! typed_matches {expect, typed}      → whether what's typed is what a TypeToConfirm expects
//! end_poll_confirm, stories_off_confirm, delete_story_confirm → Confirm
//! hide_story_confirm {name}          → Confirm
//!   (Delete Role's comes on role_editor's delete.confirm)
//! unban_confirm {name}, delete_thread_confirm {name}, cancel_event_confirm {name},
//! delete_event_confirm {name}, delete_invite_confirm {code}, delete_webhook_confirm {name},
//! remove_commands_confirm {name, commands}, stop_following_confirm {source, target},
//! unfollow_channel_confirm {name},
//! end_stage_confirm, reset_invite_link_confirm → Confirm
//! call_link_words                    → {title, about, rename, delete, …}
//! delete_call_link_confirm {name}    → Confirm
//! remove_from_call_ask {name}        → {title, body, remove, block}
//! join_requests_line {names}         → "Ada would like to join"
//! share_matching {targets, query}    → [targets] (targets: share_targets')
//! chat_media_words                   → {title, end, loading, go_to, forward, tabs: [{id, name, empty}]}
//! chat_media_line {size?, author, at, now, clock24} → "12 KB · Ada · Today at 2:05 PM"
//! picture_line {size?: [w, h], bytes, at, of} → "1280×720 · 1.3 MB · 2 of 5" (`at` from 0)
//! invite_line {line, expires?, now, clock24} → "Used once · Expires Tomorrow at 9:00 AM"
//! forward_picked {n}                 → "2 chats", under the Forward picker
//! call_state, call_log_track, call_screen, ring_words, call_place_label,
//! call_status, video_react           → see call_state.rs
//! timeout_choices, automod_timeout_choices, mute_choices,
//! slowmode_choices, disappearing_choices → see choices.rs
//! timeout_gate, slowmode_note, type_of_name, ext_of_type,
//! media_post_ext, view_once_failed, rings_members → see held.rs
//! ```
//!
//! Each method has golden vectors in crates/guild-core/tests/vectors/ (the
//! test below checks it has, and runs them through `sg_pure`).

use crate::refusal::{bad_request, panicked};
use crate::{from_c, into_c};
use guild_core::admin_view;
use guild_core::engine::in_common;
use guild_core::calls::words as calls;
use guild_core::fmt;
use guild_core::friend_map::words as map;
use guild_core::notify_fold::{self, FoldState};
use guild_core::paste;
use guild_core::emoji::complete;
use guild_core::staging;
use guild_core::views::Notification;
use guild_core::when::{self, Local};
use guild_core::new_message::NewMessagePerson;
use guild_core::share::ShareTarget;
use guild_core::asks;
use guild_core::report::SpamTarget;
use guild_core::RequestAnswer;
use guild_core::stories::{self, TextStory};
use serde::Deserialize;
use serde_json::{json, Value};
use std::ffi::c_char;
use std::panic::catch_unwind;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum PureReq {
    SizeText { bytes: u64 },
    Clock { ms: u64 },
    ShortDuration { secs: u64 },
    LongDuration { secs: u64 },
    Countdown { secs: u64 },
    ExpiryTip { expires_at: Option<u64>, expires_in: Option<u32>, now: u64 },
    AvatarIndex { seed: String },
    GifLabelFits { w: f32, h: f32, text: f32 },
    Initials { name: String },
    PresenceLabel { state: String, me: bool },
    WhenLabel { at: Local, now: Local, clock24: bool },
    WhenShort { at: Local, now: Local, clock24: bool },
    SinceLabel { at: Local, now: Local, clock24: bool },
    MonthLabel { at: Local, now: Local },
    ChatMediaWords,
    PictureLine { size: Option<(u32, u32)>, bytes: u64, at: usize, of: usize },
    InviteLine { line: String, expires: Option<Local>, now: Local, clock24: bool },
    ChatMediaLine { size: Option<u64>, author: String, at: Local, now: Local, clock24: bool },
    UnreadBar { count: usize, more: bool, at: Local, now: Local, clock24: bool },
    FileStamp { at: Local },
    CallEndWords { phase: String, reason: Option<String>, incoming: bool, answered: bool, name: String },
    GroupEndWords { reason: String },
    PeekWait { failures: u32 },
    ParseCallLink { text: String },
    FromRight { text: String },
    CallLinkTitle { name: String },
    MapDistance { m: f64 },
    MapEta { secs: u32 },
    MapAgo { ms: u64, now: u64 },
    MapShareLabel { mode: String, until: Option<u64>, now: u64 },
    InCommonSummary { servers: usize, groups: usize },
    MemberOf { names: Vec<String> },
    StoryTextLayout { story: TextStory },
    StoryBackgrounds,
    AutomodPresets,
    TypingLine { names: Vec<String> },
    NewEmoji { file: String },
    AnimatedEmojiTooBig { size: usize },
    ListingTags { #[serde(default)] tags: Vec<String>, text: String },
    AutomodWords { #[serde(default)] words: Vec<String>, text: String },
    JoinInput { text: String },
    TemplatePreview { text: String },
    DefaultCategory { categories: Vec<admin_view::Shelf>, #[serde(default)] kind: String },
    InviteChoices { #[serde(default)] max_uses: Option<u32> },
    AuditGroups,
    UpdateConfig { text: String },
    NotifyFold { batch: Vec<Notification>, #[serde(default)] state: FoldState, #[serde(default)] open: Option<String>, now: u64, #[serde(default)] locked: bool },
    ReplyFailed { group: String, #[serde(default)] server: Option<String>, why: String },
    Unopened { #[serde(default)] group: String, #[serde(default)] text: Option<String> },
    VerifyWords,
    Limits,
    VerifyAnswered { sent: usize },
    VerifyFailed { why: String },
    StatusLine { #[serde(default)] text: Option<String>, #[serde(default)] emoji: Option<String> },
    StatusClearAt { choice: usize, now: Local, #[serde(default)] probes: Vec<Local> },
    SearchCount { hits: usize },
    AccountHere { db: String },
    SwitchEmpty { query: String },
    ViewOnceExt { path: String, #[serde(default)] name: String, #[serde(default)] mime: String },
    StageFiles { #[serde(default)] waiting: Vec<staging::File>, adding: Vec<staging::File> },
    ViewOnceOk { waiting: Vec<staging::File>, #[serde(default)] thread: bool },
    FilesUnread { failed: usize },
    EditPaste { pasted: paste::Pasted, #[serde(default)] chat: Option<paste::Chat>, #[serde(default)] thread: Option<paste::Thread> },
    UploadRefusal { #[serde(default)] chat: Option<paste::Chat>, #[serde(default)] thread: Option<paste::Thread> },
    VoiceRefusal { #[serde(default)] chat: Option<paste::Chat>, #[serde(default)] thread: Option<paste::Thread>, #[serde(default)] waiting: usize },
    PasteRefusal { #[serde(default)] chat: Option<paste::Chat>, #[serde(default)] thread: Option<paste::Thread>, #[serde(default)] editing: bool },
    StickerLink { text: String },
    StoryTextColors { mode: stories::TextBg, color: u32 },
    EmojiQueryAt { text: String, cursor: usize, #[serde(default)] picked: Vec<Picked> },
    TypedRuns { text: String, reply: bool },
    MentionQueryAt { text: String, cursor: usize, #[serde(default)] picked: Vec<Picked> },
    NewMessageMatching { people: Vec<NewMessagePerson>, #[serde(default)] query: String },
    TwemojiFiles { emoji: String },
    BlockConfirm { name: String },
    RequestConfirm { answer: RequestAnswer, name: String },
    DeleteChatConfirm { name: String },
    LeaveServerConfirm { name: String },
    ReportSpamConfirm { target: SpamTarget },
    DeleteMessageConfirm { author: String, ours: bool },
    DeleteChannelConfirm { name: String },
    DeleteCategoryConfirm { name: String, channels: usize },
    RemoveEmojiConfirm { name: String },
    TransferOwnershipConfirm { name: String, server: String },
    DeleteServerConfirm { name: String },
    TypedMatches { expect: String, typed: String },
    EndPollConfirm,
    StoriesOffConfirm,
    HideStoryConfirm { name: String },
    DeleteStoryConfirm,
    UnbanConfirm { name: String },
    DeleteThreadConfirm { name: String },
    CancelEventConfirm { name: String },
    DeleteEventConfirm { name: String },
    EndStageConfirm,
    CallLinkWords,
    DeleteCallLinkConfirm { name: String },
    RemoveFromCallAsk { name: String },
    JoinRequestsLine { names: Vec<String> },
    ResetInviteLinkConfirm,
    DeleteInviteConfirm { code: String },
    DeleteWebhookConfirm { name: String },
    RemoveCommandsConfirm { name: String, commands: usize },
    StopFollowingConfirm { source: String, target: String },
    UnfollowChannelConfirm { name: String },
    ShareMatching { targets: Vec<ShareTarget>, #[serde(default)] query: String },
    ForwardPicked { n: usize },
    /// Not a pure method: `sg_call`'s to answer.
    #[serde(other)]
    Other,
}

/// A picked mention in the composer, in UTF-16 code units.
#[derive(Deserialize)]
struct Picked {
    start: usize,
    len: usize,
}

/// The composer files would wait above: the open thread's, when the phone
/// sends one (its thread screen), else the chat's.
fn composer(thread: Option<paste::Thread>) -> paste::Composer {
    thread.map_or(paste::Composer::Chat, |t| paste::Composer::Thread(Some(t)))
}

fn answer(r: PureReq) -> Option<Value> {
    Some(match r {
        PureReq::SizeText { bytes } => json!(fmt::size_text(bytes)),
        PureReq::Clock { ms } => json!(fmt::clock(ms)),
        PureReq::ShortDuration { secs } => json!(fmt::short_duration(secs)),
        PureReq::LongDuration { secs } => json!(fmt::long_duration(secs)),
        PureReq::Countdown { secs } => json!(fmt::countdown(secs)),
        PureReq::ExpiryTip { expires_at, expires_in, now } => json!(fmt::expiry_tip(expires_at, expires_in, now)),
        PureReq::AvatarIndex { seed } => json!(fmt::avatar_index(&seed)),
        PureReq::GifLabelFits { w, h, text } => json!(guild_core::media::gif_label_fits(w, h, text)),
        PureReq::Initials { name } => json!(fmt::initials(&name)),
        PureReq::PresenceLabel { state, me } => json!(fmt::presence_label(&state, me)),
        PureReq::WhenLabel { at, now, clock24 } => json!(when::when_label(at, now, clock24)),
        PureReq::WhenShort { at, now, clock24 } => json!(when::when_short(at, now, clock24)),
        PureReq::MonthLabel { at, now } => json!(when::month_label(at, now)),
        PureReq::PictureLine { size, bytes, at, of } => json!(guild_core::chat_media::picture_line(size, bytes, at, of)),
        PureReq::InviteLine { line, expires, now, clock24 } => json!(admin_view::invite_line(&line, expires, now, clock24)),
        PureReq::ChatMediaLine { size, author, at, now, clock24 } => json!(guild_core::chat_media::line(size, &author, at, now, clock24)),
        PureReq::ChatMediaWords => json!(guild_core::chat_media::words()),
        PureReq::SinceLabel { at, now, clock24 } => json!(when::since_label(at, now, clock24)),
        PureReq::UnreadBar { count, more, at, now, clock24 } => json!(when::unread_bar(count, more, at, now, clock24)),
        PureReq::FileStamp { at } => json!(when::file_stamp(at)),
        PureReq::CallEndWords { phase, reason, incoming, answered, name } => {
            json!(calls::end_words_named(&phase, reason.as_deref().unwrap_or(""), incoming, answered, &name))
        }
        PureReq::GroupEndWords { reason } => json!(calls::group_end_words(&reason)),
        PureReq::PeekWait { failures } => json!(guild_core::calls::peek_wait_ms(failures)),
        PureReq::ParseCallLink { text } => json!(calls::parse_call_link(&text)),
        PureReq::FromRight { text } => json!(guild_core::bidi::from_right(&text)),
        PureReq::CallLinkTitle { name } => json!(calls::link_title(&name)),
        PureReq::MapDistance { m } => json!(map::distance(m)),
        PureReq::MapEta { secs } => json!(map::eta(secs)),
        PureReq::MapAgo { ms, now } => json!(map::ago(ms, now)),
        PureReq::MapShareLabel { mode, until, now } => json!(map::share_label(&mode, until, now)),
        PureReq::InCommonSummary { servers, groups } => json!(in_common::summary(servers, groups)),
        PureReq::MemberOf { names } => json!(in_common::member_of(&names.iter().map(String::as_str).collect::<Vec<_>>())),
        PureReq::StoryTextLayout { story } => json!(stories::text_layout(&story)),
        PureReq::StoryBackgrounds => json!(stories::backgrounds()),
        PureReq::AutomodPresets => json!(guild_core::Client::automod_presets()
            .into_iter()
            .map(|(id, label, words)| json!({"id": id, "label": label, "words": words}))
            .collect::<Vec<_>>()),
        PureReq::TypingLine { names } => json!(guild_core::views::message::typing_line(&names)),
        PureReq::NewEmoji { file } => json!({"name": admin_view::emoji_name_for_file(&file), "fallback": admin_view::EMOJI_FALLBACK}),
        PureReq::AnimatedEmojiTooBig { size } => json!(admin_view::animated_emoji_too_big(size)),
        PureReq::ListingTags { tags, text } => json!(admin_view::listing_tags(&tags, &text)),
        PureReq::AutomodWords { words, text } => json!(admin_view::automod_words(&words, &text)),
        PureReq::JoinInput { text } => json!(admin_view::join_input(&text)),
        PureReq::TemplatePreview { text } => json!(admin_view::template_preview(&text)),
        PureReq::DefaultCategory { categories, kind } => {
            json!(admin_view::default_category(&categories, admin_view::channel_kind(&kind)))
        }
        PureReq::InviteChoices { max_uses } => json!(admin_view::invite_choices(max_uses)),
        PureReq::AuditGroups => json!(admin_view::AUDIT_GROUPS.iter().map(|(key, label)| json!({"key": key, "label": label})).collect::<Vec<_>>()),
        PureReq::UpdateConfig { text } => json!(guild_core::updates::config_view(&text)),
        PureReq::NotifyFold { batch, mut state, open, now, locked } => {
            state.lock(locked);
            let f = notify_fold::fold(&mut state, batch, open.as_deref(), now);
            json!({"gone": f.gone, "shown": f.shown, "wake_at": f.wake_at, "state": state})
        }
        PureReq::ReplyFailed { group, server, why } => json!(notify_fold::reply_failed(&group, server, why)),
        PureReq::Unopened { group, text } => json!({"reply": notify_fold::reply_unopened(&group, text.as_deref()), "buzz": notify_fold::BUZZ_UNOPENED, "away": notify_fold::unopened()}),
        PureReq::Limits => json!(guild_core::limits::limits()),
        PureReq::VerifyWords => json!(guild_core::challenge::WORDS),
        PureReq::VerifyAnswered { sent } => json!(guild_core::challenge::answered(sent)),
        PureReq::VerifyFailed { why } => json!(guild_core::challenge::not_verified(&why)),
        PureReq::StatusLine { text, emoji } => json!(guild_core::presence::status_line(text.as_deref(), emoji.as_deref())),
        PureReq::StatusClearAt { choice, now, probes } => json!(guild_core::presence::clear_at(choice, now, &probes)),
        PureReq::SearchCount { hits } => json!(guild_core::search::count_label(hits)),
        PureReq::AccountHere { db } => json!(guild_core::at_rest::account_here(std::path::Path::new(&db))),
        PureReq::SwitchEmpty { query } => json!(guild_core::switcher::empty_words(&query)),
        PureReq::ViewOnceExt { path, name, mime } => json!(guild_core::outbox::view_once_ext(&path, &name, &mime)),
        PureReq::StageFiles { waiting, adding } => json!(staging::stage(&waiting, &adding)),
        PureReq::ViewOnceOk { waiting, thread } => json!(staging::view_once_ok(&waiting, if thread { paste::Composer::Thread(None) } else { paste::Composer::Chat })),
        PureReq::FilesUnread { failed } => json!(staging::unread_notice(failed)),
        // The chat's composer, or the open thread's when one is given.
        PureReq::EditPaste { pasted, chat, thread } => json!(paste::edit_paste(pasted, chat.as_ref(), composer(thread))),
        PureReq::UploadRefusal { chat, thread } => json!(paste::upload_refusal(chat.as_ref(), composer(thread))),
        PureReq::VoiceRefusal { chat, thread, waiting } => json!(guild_core::voice_note::refusal(chat.as_ref(), composer(thread), waiting)),
        PureReq::PasteRefusal { chat, thread, editing } => json!(paste::refusal(chat.as_ref(), composer(thread), editing)),
        PureReq::StickerLink { text } => json!(guild_core::ids::PackRef::from_link(&text)),
        PureReq::StoryTextColors { mode, color } => json!(stories::text_colors(mode, color)),
        PureReq::EmojiQueryAt { text, cursor, picked } => {
            let picked: Vec<(usize, usize)> = picked.iter().map(|p| (p.start, p.len)).collect();
            json!(complete::query_at_utf16(&text, cursor, &picked).map(|(at, query)| json!({"at": at, "query": query, "header": complete::header(&query)})))
        }
        PureReq::TypedRuns { text, reply } => json!(guild_core::typed_shortcut::runs(&text, reply)),
        PureReq::MentionQueryAt { text, cursor, picked } => {
            let picked: Vec<(usize, usize)> = picked.iter().map(|p| (p.start, p.len)).collect();
            json!(guild_core::mention::query_at_utf16(&text, cursor, &picked).map(|(at, query)| json!({"at": at, "query": query})))
        }
        PureReq::NewMessageMatching { people, query } => json!(guild_core::new_message::matching(&people, &query)),
        PureReq::TwemojiFiles { emoji } => json!(guild_core::emoji::twemoji_files(&emoji)),
        PureReq::BlockConfirm { name } => json!(guild_core::asks::block_confirm(&name)),
        PureReq::RequestConfirm { answer, name } => json!(guild_core::asks::request_confirm(answer, &name)),
        PureReq::DeleteChatConfirm { name } => json!(guild_core::asks::delete_chat_confirm(&name)),
        PureReq::LeaveServerConfirm { name } => json!(asks::leave_server_confirm(&name)),
        PureReq::ReportSpamConfirm { target } => json!(asks::report_spam_confirm(&target)),
        PureReq::DeleteMessageConfirm { author, ours } => json!(asks::delete_message_confirm(&author, ours)),
        PureReq::DeleteChannelConfirm { name } => json!(asks::delete_channel_confirm(&name)),
        PureReq::DeleteCategoryConfirm { name, channels } => json!(asks::delete_category_confirm(&name, channels)),
        PureReq::RemoveEmojiConfirm { name } => json!(asks::remove_emoji_confirm(&name)),
        PureReq::TransferOwnershipConfirm { name, server } => json!(asks::transfer_ownership_confirm(&name, &server)),
        PureReq::DeleteServerConfirm { name } => json!(asks::delete_server_confirm(&name)),
        PureReq::TypedMatches { expect, typed } => json!(asks::typed_matches(&expect, &typed)),
        PureReq::EndPollConfirm => json!(asks::end_poll_confirm()),
        PureReq::StoriesOffConfirm => json!(asks::stories_off_confirm()),
        PureReq::HideStoryConfirm { name } => json!(asks::hide_story_confirm(&name)),
        PureReq::DeleteStoryConfirm => json!(asks::delete_story_confirm()),
        PureReq::UnbanConfirm { name } => json!(asks::unban_confirm(&name)),
        PureReq::DeleteThreadConfirm { name } => json!(asks::delete_thread_confirm(&name)),
        PureReq::CancelEventConfirm { name } => json!(asks::cancel_event_confirm(&name)),
        PureReq::DeleteEventConfirm { name } => json!(asks::delete_event_confirm(&name)),
        PureReq::CallLinkWords => json!(guild_core::calls::links::WORDS),
        PureReq::DeleteCallLinkConfirm { name } => json!(guild_core::calls::links::delete_confirm(&name)),
        PureReq::RemoveFromCallAsk { name } => json!(guild_core::calls::links::remove_ask(&name)),
        PureReq::JoinRequestsLine { names } => json!(guild_core::calls::links::requests_line(&names)),
        PureReq::EndStageConfirm => json!(asks::end_stage_confirm()),
        PureReq::ResetInviteLinkConfirm => json!(asks::reset_invite_link_confirm()),
        PureReq::DeleteInviteConfirm { code } => json!(asks::delete_invite_confirm(&code)),
        PureReq::DeleteWebhookConfirm { name } => json!(asks::delete_webhook_confirm(&name)),
        PureReq::RemoveCommandsConfirm { name, commands } => json!(asks::remove_commands_confirm(&name, commands)),
        PureReq::StopFollowingConfirm { source, target } => json!(asks::stop_following_confirm(&source, &target)),
        PureReq::UnfollowChannelConfirm { name } => json!(asks::unfollow_channel_confirm(&name)),
        PureReq::ShareMatching { targets, query } => json!(guild_core::share::matching(&targets, &query)),
        PureReq::ForwardPicked { n } => json!(guild_core::forward::picked_line(n)),
        PureReq::Other => return None,
    })
}

/// A pure method, answered; None for every other method.
pub(crate) fn route(request: &str) -> Option<String> {
    // The call state's (call_state.rs).
    if let Some(out) = crate::call_state::route(request) {
        return Some(out);
    }
    // Rules the apps each decided (held.rs).
    if let Some(out) = crate::held::route(request) {
        return Some(out);
    }
    // The pickers' lengths (choices.rs).
    if let Some(out) = crate::choices::route(request) {
        return Some(out);
    }
    // Invites', events' and the channel editor's words and rules.
    for route in [crate::invite_words::route, crate::event_rules::route, crate::channel_editor::route] {
        if let Some(out) = route(request) {
            return Some(out);
        }
    }
    // The areas' own doors (areas.rs: polls, threads, the inbox, …).
    if let Some(out) = crate::areas::route(request) {
        return Some(out);
    }
    let out = match serde_json::from_str::<PureReq>(request) {
        Ok(r) => json!({"ok": answer(r)?}),
        // A pure method with the wrong parameters (an unknown or missing
        // method is sg_call's to answer, or refuse).
        Err(e) => {
            let head: Value = serde_json::from_str(request).ok()?;
            let m = head.get("method")?.as_str()?;
            if matches!(serde_json::from_value::<PureReq>(json!({"method": m})), Ok(PureReq::Other)) {
                return None;
            }
            json!({"err": bad_request(e).to_string()})
        }
    };
    Some(out.to_string())
}

/// The Rust side of `sg_pure`, usable from tests.
// Not translated: the app's own mistake.
pub fn pure(request: &str) -> String {
    route(request).unwrap_or_else(|| {
        let head: Value = serde_json::from_str(request).unwrap_or(Value::Null);
        json!({"err": format!("no such pure method: {}", head["method"].as_str().unwrap_or("(none)"))}).to_string()
    })
}

/// # Safety
/// `request` must be a valid NUL-terminated string. Free the result with `sg_free`.
#[no_mangle]
// Not translated: the app's own mistake.
pub unsafe extern "C" fn sg_pure(request: *const c_char) -> *mut c_char {
    let out = catch_unwind(|| match from_c(request) {
        Some(req) => pure(req),
        None => json!({"err": "request is missing or not UTF-8"}).to_string(),
    })
    .unwrap_or_else(|_| json!({"err": panicked().to_string()}).to_string());
    into_c(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    /// Asked as it runs: a worktree's clone of a test was built in main (scripts/worktree.sh).
    fn vectors() -> String {
        format!("{}/../../../crates/guild-core/tests/vectors", std::env::var("CARGO_MANIFEST_DIR").unwrap())
    }

    fn ask(req: Value) -> Value {
        serde_json::from_str(&pure(&req.to_string())).unwrap()
    }

    /// PureReq's methods, read from this file (as lanes.rs reads Req).
    fn methods() -> BTreeSet<String> {
        let src = include_str!("pure.rs");
        let body = &src[src.find("\nenum PureReq {\n").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        body.lines()
            .filter(|l| l.starts_with("    ") && l[4..].starts_with(|c: char| c.is_ascii_uppercase()))
            .map(|l| l[4..].chars().take_while(|c| c.is_alphanumeric()).collect::<String>())
            .filter(|v| v != "Other")
            .map(|v| v.chars().enumerate().fold(String::new(), |mut s, (i, c)| {
                if c.is_ascii_uppercase() && i > 0 {
                    s.push('_');
                }
                s.push(c.to_ascii_lowercase());
                s
            }))
            .collect()
    }

    /// Every vector file's cases with a `pure` method, through sg_pure: the
    /// same answers core's own test (crates/guild-core/tests/it/vectors.rs)
    /// gets calling core directly. And every method here has vectors.
    #[test]
    fn every_pure_method_answers_its_vectors() {
        let mut vectored = BTreeSet::new();
        let mut files: Vec<_> = std::fs::read_dir(vectors()).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        files.sort();
        for path in files {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let Some(method) = v["pure"].as_str() else { continue };
            vectored.insert(method.to_string());
            for case in v["cases"].as_array().unwrap() {
                let mut req = case["in"].clone();
                req["method"] = json!(method);
                let out = ask(req.clone());
                assert_eq!(out["ok"], case["out"], "{}: {req} -> {out}", Path::new(&path).file_name().unwrap().to_string_lossy());
            }
        }
        let methods = methods();
        assert!(methods.contains("size_text") && methods.contains("automod_presets"), "the scan reads the enum: {methods:?}");
        let missing: Vec<_> = methods.difference(&vectored).collect();
        assert!(missing.is_empty(), "these pure methods have no vectors in crates/guild-core/tests/vectors/: {missing:?}");
    }

    #[test]
    fn errors_and_other_methods() {
        assert_eq!(ask(json!({"method": "size_text", "bytes": 2100})), json!({"ok": "2.1 KB"}));
        // Wrong parameters: refused here. Not a pure method: sg_call's.
        assert!(ask(json!({"method": "size_text", "bytes": "lots"}))["err"].as_str().unwrap().starts_with("bad request"));
        assert!(route(r#"{"method":"servers"}"#).is_none());
        assert!(route(r#"{"method":"size_text_please"}"#).is_none());
        assert!(route("not json").is_none());
        assert_eq!(ask(json!({"method": "servers"}))["err"], "no such pure method: servers");
        // No session needed, and quick: the story composer's backgrounds.
        assert_eq!(ask(json!({"method": "story_backgrounds"}))["ok"].as_array().unwrap().len(), 8);
        let presets = ask(json!({"method": "automod_presets"}))["ok"].clone();
        assert!(presets.as_array().unwrap().iter().any(|p| p["id"] == "profanity"), "{presets}");
    }

    #[test]
    fn the_c_door() {
        let req = std::ffi::CString::new(r#"{"method":"clock","ms":75000}"#).unwrap();
        unsafe {
            let p = sg_pure(req.as_ptr());
            assert_eq!(std::ffi::CStr::from_ptr(p).to_str().unwrap(), r#"{"ok":"1:15"}"#);
            crate::sg_free(p);
            let p = sg_pure(std::ptr::null());
            assert!(std::ffi::CStr::from_ptr(p).to_str().unwrap().contains("missing"));
            crate::sg_free(p);
        }
    }

    /// sg_call answers the same methods by name, on a session.
    #[test]
    fn sg_call_answers_them_too() {
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let out: Value = serde_json::from_str(&crate::call(h, r#"{"method":"size_text","bytes":15000}"#)).unwrap();
        assert_eq!(out, json!({"ok": "15 KB"}));
        let out: Value = serde_json::from_str(&crate::call(h, r#"{"method":"story_backgrounds"}"#)).unwrap();
        assert_eq!(out["ok"].as_array().unwrap().len(), 8);
        crate::sg_stop(h);
    }
}
