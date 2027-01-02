//! A chat's words both apps draw (see DESIGN.md, Shared logic): a
//! message's actions, the reaction chip's tooltip, the mention popup's
//! header, the welcome at the top of a chat, what the box and the strip
//! say while files wait, and the attach menu's rows. Each app wrote its
//! own, and they differed:
//! - the phone's message sheet said "Create thread", "Pin message", "Edit
//!   message" and "Delete for everyone", the computer's "Create Thread",
//!   "Pin Message", "Edit" and "Delete"; Discord's menu words here;
//! - the reaction tooltip listed super reactions apart on the computer
//!   and as everyone on the phone, and said "Signal shows" on one and
//!   "(official Signal shows …)" on the other;
//! - the mention popup said "MEMBERS MATCHING @AD" on the phone, though
//!   roles are in it too, and "MATCHING @AD" on the computer;
//! - a chat's welcome: a plain group was "Welcome to Family!" on the
//!   computer and its bare name on the phone, a voice channel "#lounge"
//!   on the computer, and the phone still said only desktop users could
//!   join a voice channel's call;
//! - only the phone said a caption could go with waiting files, and only
//!   the computer what typing does with a view-once;
//! - the phone's attach menu wrote Signal's 100 MB and a poll's 2 to 10
//!   answers again, and named its rows "File" and "Poll" where the
//!   computer has Discord's "Upload a File" and "Create Poll".

use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

/// A message's actions: the computer's hover bar (as tooltips) and right
/// click menu, the phone's sheet. Discord's context menu words.
pub const ADD_REACTION: Word = word!("Add Reaction", in "an action on a message");
/// On our own row of who reacted.
pub const REMOVE_REACTION: Word = word!("Remove", in "a button: takes back the reaction you gave a message");
/// In a message's menu, on one with reactions (Discord's words).
pub const VIEW_REACTIONS: Word = word!("View Reactions", in "an action on a message: who reacted to it, and how");
pub const REPLY: Word = word!("Reply", in "an action on a message: answers it");
/// Signal's words.
pub const REPLY_PRIVATELY: Word = word!("Reply Privately", in "an action on a message in a group: answers only the person who wrote it, in a chat of the two of you");
pub const CREATE_THREAD: Word = word!("Create Thread", in "an action on a message: a conversation of its own, beside the channel");
pub const APPS: Word = word!("Apps", in "a row in a menu: what bots can do with this message or person");
pub const PIN_MESSAGE: Word = word!("Pin Message", in "an action on a message");
pub const UNPIN_MESSAGE: Word = word!("Unpin Message", in "an action on a message");
pub const EDIT_MESSAGE: Word = word!("Edit Message", in "an action on a message");
pub const DELETE_MESSAGE: Word = word!("Delete Message", in "an action on a message");
pub const REPORT_MESSAGE: Word = word!("Report Message", in "an action on a message: tells the server's moderators");

/// Under Pin Message, where there's room (the phone's sheet).
pub const PIN_NOTE: Word = word!("For everyone in this chat", in "under: Pin Message");
/// Under Delete Message on someone else's message: why we may.
pub const DELETE_ADMIN_NOTE: Word = word!("As an admin of this Signal group", in "under: Delete Message, on somebody else's: why you may");
/// Under Report Message: who it goes to.
pub const REPORT_NOTE: Word = word!("To this server's moderators", in "under: Report Message: whom it goes to");

/// The cross on a waiting file.
pub const REMOVE_ATTACHMENT: Word = word!("Remove Attachment", in "a button on a file that waits to be sent");
/// A waiting photo or video's switch, and what it does.
pub const VIEW_ONCE: Word = word!("View once", in "a switch on a photo or video that waits to be sent: it can be opened one time");
pub const VIEW_ONCE_OFFER: Word = word!("Let them open it once, then it's gone.", in "a photo or video");
/// In the box while a file waits, and under a story's picture.
pub(crate) const ADD_CAPTION: Word = word!("Add a caption");

/// The composer's attach menu: Discord's two rows, each with what it
/// takes, in core's numbers.
pub const UPLOAD_FILE: Word = word!("Upload a File");
pub const CREATE_POLL: Word = word!("Create Poll", in "a row in a menu");

/// What a file sent from the attach menu may be: Signal's limit.
pub fn upload_note() -> String {
    tr!("Any files, up to {most} MB each", most = crate::staging::MAX_FILE_BYTES / (1024 * 1024))
}

/// What a poll from the attach menu asks: Signal's least and most answers.
pub fn poll_note() -> String {
    tr_n!(most = crate::limits::POLL_MAX_OPTIONS, "Ask a question with {least} to {most} answers", least = crate::limits::POLL_MIN_OPTIONS)
}

/// The mention popup's header for what's typed after "@": members, roles
/// and @everyone are all in it, so not only "MEMBERS". Upper case, as
/// Discord draws its headers.
pub fn mention_header(query: &str) -> String {
    if query.is_empty() {
        lang::capitals(tr!("Members and roles", in "a heading: whom an @ in a message can be about")).into()
    } else {
        lang::capitals(&tr!("Matching @{query}", in "a heading over people and roles: what was typed of a name")).into()
    }
}

/// "Ada, Bo and Cy reacted with 🔥", Discord's tooltip, with the super
/// reactions on a line of their own first, and what official Signal
/// shows for a custom emoji (`fallback`) after.
pub fn reaction_tip(users: &[String], burst_users: &[String], label: &str, fallback: Option<&str>) -> String {
    let and = |names: &[String]| lang::list(names);
    let mut lines = vec![];
    if !burst_users.is_empty() {
        lines.push(tr!("✨ {names} super reacted with {emoji}", names = and(burst_users), emoji = label));
    }
    if !users.is_empty() {
        lines.push(tr!("{names} reacted with {emoji}", names = and(users), emoji = label));
    }
    if let Some(f) = fallback {
        lines.push(tr!("Signal shows {emoji}", in "under who reacted with a server's own emoji: what people on Signal's app see of it", emoji = f));
    }
    lines.join("\n")
}

/// The top of a chat, above its first message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Welcome {
    pub title: String,
    pub body: String,
}

/// A chat's welcome, for a channel view's `kind` and `name`: a 1:1 chat's
/// name and Discord's "beginning of your direct message history", a group
/// as Discord's group chats ("Welcome to the beginning of …"), a channel
/// as Discord's ("Welcome to #general!"), no "#" before a voice channel or
/// stage. Each says it's Signal underneath; a role-gated (`locked`)
/// channel says who is in its group.
pub fn welcome(kind: &str, name: &str, note_to_self: bool, locked: bool) -> Welcome {
    let (title, body) = match kind {
        "dm" if note_to_self => (name.to_string(), tr!("Notes to yourself. They sync to your other Signal devices.").to_string()),
        "dm" => (name.to_string(), tr!("This is the beginning of your direct message history with {name}, end-to-end encrypted by Signal.")),
        "group" => (name.to_string(), tr!("Welcome to the beginning of the {name} group. It's a plain Signal group, outside any server.")),
        _ => {
            let chat = crate::place::chat_name(kind, name);
            let group = if locked {
                tr!("It's role-gated: its Signal group has only the people who can see it.")
            } else {
                tr!("It's a Signal group underneath, end-to-end encrypted by Signal.")
            };
            let start = tr!("This is the start of the {channel} channel.", channel = chat);
            (tr!("Welcome to {channel}!", channel = chat), lang::sentences([start.as_str(), group]))
        }
    };
    Welcome { title, body }
}

/// The composer's placeholder while files wait above it to go as a new
/// message (not under an edit): a view-once goes alone, so the box takes
/// no caption then.
pub fn waiting_placeholder(view_once: bool) -> &'static str {
    if view_once {
        tr!("View-once media has no caption")
    } else {
        ADD_CAPTION.text()
    }
}

/// A waiting picture or video's thumbnail, said aloud: a click opens it
/// full size (docs/design/image-viewer.md, Before it's sent).
pub fn open_waiting(name: &str) -> String {
    tr!("Open {file}", in "a photo or video that waits to be sent, as a screen reader says it: a tap shows it large", file = name)
}

/// The line under files waiting above a composer (their `sizes`, 0 where
/// unknown): one file's size and, as it goes, a view-once's terms or that
/// a caption may go with it (`caption`: the box is for a new message, not
/// an edit); several files' count, total and how they go (Signal's: a
/// message each, the text with the first).
pub fn waiting_line(sizes: &[u64], view_once: bool, caption: bool) -> String {
    let total: u64 = sizes.iter().sum();
    let size = (total > 0).then(|| crate::fmt::size_text(total));
    let mut parts: Vec<String> = vec![];
    match sizes.len() {
        0 => return String::new(),
        1 => {
            parts.extend(size);
            if view_once {
                parts.push(tr!("view once: no caption, and no copy kept here", in "beside the size of a photo that waits to be sent").into());
            } else if caption {
                parts.push(tr!("add a caption below, or just send", in "beside the size of a file that waits to be sent").into());
            }
        }
        n => {
            parts.push(tr_n!(n, "1 file", "{n} files"));
            parts.extend(size);
            if caption {
                parts.push(tr!("a message each, the caption with the first", in "how several files that wait will be sent").into());
            }
        }
    }
    lang::facts(parts)
}

/// The words above that take nothing, for the phone (`sg_pure`'s
/// `chat_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub add_reaction: Word,
    pub remove_reaction: Word,
    pub view_reactions: Word,
    pub reply: Word,
    pub reply_privately: Word,
    pub create_thread: Word,
    pub apps: Word,
    pub pin_message: Word,
    pub unpin_message: Word,
    pub edit_message: Word,
    /// The phone's setting (engine/enter_key.rs).
    pub enter_sends: Word,
    pub enter_sends_note: Word,
    /// The setting for when a chat is read (`engine/read_at_newest.rs`).
    pub read_at_newest: Word,
    pub read_at_newest_note: Word,
    /// A notification's chat, left or deleted since (docs/design/
    /// notifications.md, What a tap opens).
    pub chat_gone: Word,
    pub delete_message: Word,
    pub report_message: Word,
    pub pin_note: Word,
    pub delete_admin_note: Word,
    pub report_note: Word,
    pub remove_attachment: Word,
    pub view_once: Word,
    pub view_once_offer: Word,
    pub upload_file: Word,
    pub upload_note: String,
    pub create_poll: Word,
    pub poll_note: String,
    /// The inbox's, the search panel's and the GIF picker's (inbox_words,
    /// search, gif_words).
    pub inbox_empty: Word,
    pub inbox_empty_note: Word,
    pub no_results: Word,
    pub no_results_note: Word,
    pub gifs: crate::gif_words::Words,
    /// The expression panel's (picker.rs).
    pub picker: crate::picker::Words,
    /// Forward and its picker's (forward.rs).
    pub forward: crate::forward::Words,
}

pub fn words() -> Words {
    Words {
        add_reaction: ADD_REACTION,
        remove_reaction: REMOVE_REACTION,
        view_reactions: VIEW_REACTIONS,
        reply: REPLY,
        reply_privately: REPLY_PRIVATELY,
        create_thread: CREATE_THREAD,
        apps: APPS,
        pin_message: PIN_MESSAGE,
        unpin_message: UNPIN_MESSAGE,
        edit_message: EDIT_MESSAGE,
        enter_sends: ENTER_SENDS,
        enter_sends_note: ENTER_SENDS_NOTE,
        read_at_newest: READ_AT_NEWEST,
        read_at_newest_note: READ_AT_NEWEST_NOTE,
        chat_gone: CHAT_GONE,
        delete_message: DELETE_MESSAGE,
        report_message: REPORT_MESSAGE,
        pin_note: PIN_NOTE,
        delete_admin_note: DELETE_ADMIN_NOTE,
        report_note: REPORT_NOTE,
        remove_attachment: REMOVE_ATTACHMENT,
        view_once: VIEW_ONCE,
        view_once_offer: VIEW_ONCE_OFFER,
        upload_file: UPLOAD_FILE,
        upload_note: upload_note(),
        create_poll: CREATE_POLL,
        poll_note: poll_note(),
        inbox_empty: crate::inbox_words::EMPTY,
        inbox_empty_note: crate::inbox_words::EMPTY_NOTE,
        no_results: NO_RESULTS,
        no_results_note: NO_RESULTS_NOTE,
        gifs: crate::gif_words::words(),
        picker: crate::picker::WORDS,
        forward: crate::forward::WORDS,
    }
}

/// A search found nothing. The phone said only "No messages match."; the
/// computer's words.
pub const NO_RESULTS: Word = word!("No results found");
pub const NO_RESULTS_NOTE: Word = word!("Try other words, or fewer filters.", in "under: No results found, for a search in messages");

/// Settings the engine keeps (engine/enter_key.rs, read_at_newest.rs).
pub const ENTER_SENDS: Word = word!("Enter key sends");
pub const ENTER_SENDS_NOTE: Word = word!("Pressing the keyboard's Enter key sends the message. Off, it starts a new line. Only on this phone.");
pub const READ_AT_NEWEST: Word = word!("Mark as read only at the newest message");
pub const READ_AT_NEWEST_NOTE: Word =
    word!("A chat you open stays unread, here and for whoever wrote, until you scroll down to its newest message. Off, opening it is enough. Only on this device.");

/// The chat went (left, deleted, no longer ours to see) while its
/// notification was up: the app stays where it is and says so.
pub const CHAT_GONE: Word = word!("That chat isn't here any more.");

#[cfg(test)]
mod tests {
    use super::*;

    /// The words in `v`: every text but the keys apps go by.
    fn texts(v: &serde_json::Value, out: &mut Vec<String>) {
        use serde_json::Value as V;
        match v {
            V::String(s) => out.push(s.clone()),
            V::Array(a) => a.iter().for_each(|v| texts(v, out)),
            V::Object(o) => o.iter().filter(|(k, _)| !["id", "key", "kind", "act", "level", "icon", "link", "pack", "model_file", "cover", "tag", "stack", "group"].contains(&k.as_str())).for_each(|(_, v)| texts(v, out)),
            _ => {}
        }
    }

    /// What's in a chat, in another language: with names of no letters, one
    /// that's English is a word of ours still bare. (Here for all the files
    /// of a chat's words: asks.rs to story_compose.rs.)
    #[test]
    fn made_up() {
        use crate::{asks, attach_menu, chat_media, choices, dm_words, inbox_words, paste, picker, poll_words, scheduled, staging, sticker_maker, story_compose};
        use crate::views::sticker_pack::{self, PackAction};
        use serde_json::json;
        const N: &str = "★";
        let t = crate::when::Local::new(1_765_810_800_000, 0);
        let all = || {
            let mut all = vec![
                json!(words()),
                json!([mention_header(""), mention_header(N), waiting_placeholder(true), waiting_placeholder(false), open_waiting(N)]),
                json!([asks::link_again_confirm(), asks::block_confirm(N), asks::delete_chat_confirm(N), asks::leave_server_confirm(""), asks::leave_server_confirm(N), asks::leave_group_confirm(""), asks::leave_group_confirm(N)]),
                json!([asks::remove_from_group_confirm(N, N), asks::remove_admin_confirm(N), asks::reset_group_link_confirm(), asks::delete_server_confirm(N), asks::delete_message_confirm(N, true), asks::delete_message_confirm(N, false)]),
                json!([asks::delete_channel_confirm(N), asks::delete_category_confirm(N, 2), asks::delete_role_confirm(N, 2, &[]), asks::remove_emoji_confirm(N), asks::transfer_ownership_confirm(N, N), asks::end_poll_confirm(), asks::stories_off_confirm()]),
                json!([asks::hide_story_confirm(N), asks::delete_story_confirm(), asks::unban_confirm(N), asks::delete_thread_confirm(N), asks::cancel_event_confirm(N), asks::delete_event_confirm(N), asks::end_stage_confirm(), asks::reset_invite_link_confirm()]),
                json!([asks::delete_invite_confirm("1"), asks::delete_webhook_confirm(N), asks::remove_commands_confirm(N, 1), asks::remove_commands_confirm(N, 2), asks::unfollow_channel_confirm(N), asks::stop_following_confirm(N, N)]),
                json!(asks::report_spam_confirm(&crate::report::SpamTarget { who: N.into(), name: N.into(), messages: 1, group: false, text: N.into() })),
                json!([dm_words::words()]),
                json!([dm_words::request_gate(N), dm_words::blocked_gate(N)]),
                json!([dm_words::safety_compare(N), dm_words::safety_changed(N)]),
                json!([inbox_words::why(inbox_words::MentionKind::Role), inbox_words::why(inbox_words::MentionKind::Reply)]),
                json!([poll_words::words(true, false, 1), poll_words::words(false, true, 3), poll_words::words(false, false, 0)]),
                json!([poll_words::form(3, "", ""), poll_words::form(3, "group", N)]),
                json!([story_compose::file_label(false, None), story_compose::file_label(true, Some(9_000))]),
                json!(picker::WORDS),
                json!([picker::server_emoji_title(""), picker::server_emoji_title(N)]),
                json!([chat_media::words(), chat_media::Tab::ALL.map(chat_media::Tab::name), chat_media::Tab::ALL.map(chat_media::Tab::empty)]),
                json!([choices::timeout_choices(), choices::automod_timeout_choices(None), choices::mute_choices(), choices::slowmode_choices(0), choices::disappearing_choices(None)]),
                json!([choices::levels_under(Some(choices::Above::Server), Default::default()), choices::levels_under(Some(choices::Above::Category), Default::default())]),
                json!([choices::muted_until(Some(t), t, true), choices::muted_until(None, t, true)]),
                json!([staging::unread_notice(1), staging::unread_notice(3), paste::AGE_GATED, paste::ARCHIVED, paste::FILES_IN_POSTS, paste::upload_refusal(None, paste::Composer::Chat)]),
                json!([attach_menu::no_reply(attach_menu::Alone::Poll, N), attach_menu::no_reply(attach_menu::Alone::ViewOnce, N)]),
                json!([sticker_pack::summary(0, N), sticker_pack::summary(3, N), sticker_pack::add_to(N), sticker_pack::unreadable(&crate::client_error::ClientError::NoServer)]),
                json!([PackAction::Install, PackAction::Remove, PackAction::AddToServer].map(|a| sticker_pack::done(a, N, N))),
                json!([sticker_maker::DraftList::new(vec![]), sticker_maker::Draft::new("1".into(), N, 0).view(), sticker_maker::Draft::new("1".into(), N, 0).summary()]),
                json!([true, false].map(|has| sticker_maker::PackServer::new("1".into(), N.into(), has))),
                json!([scheduled::plain_reminder(), scheduled::delete_confirm(), scheduled::leaving_behind()]),
                json!([scheduled::time_refusal(1, 0), scheduled::time_refusal(0, u64::MAX), Some(scheduled::left_server("").as_str()), Some(scheduled::left_server(N).as_str()), Some(scheduled::blocked(N).as_str())]),
                json!([scheduled::NO_COMMANDS, scheduled::NOTHING, scheduled::JUST_WENT, scheduled::IN_A_POST, scheduled::PASSED_MEANWHILE]),
                json!([scheduled::WHILE_OPEN, scheduled::CUT_OFF, scheduled::CUT_COPYING, scheduled::CHAT_DELETED, scheduled::FAILED, scheduled::MAYBE, scheduled::LATE, scheduled::CHANNEL_GONE, scheduled::GROUP_GONE, scheduled::THREAD_GONE]),
            ];
            for kind in ["server", "category", "text", "group", "dm"] {
                all.push(json!([choices::mute_label(kind, None), choices::unmute_label(kind, None), choices::mute_label(kind, Some(N)), choices::unmute_label(kind, Some(N))]));
            }
            for answer in [crate::backend::RequestAnswer::Delete, crate::backend::RequestAnswer::BlockAndDelete] {
                all.push(json!(asks::request_confirm(answer, N)));
            }
            for runs in [scheduled::Runs::Computer, scheduled::Runs::Phone, scheduled::Runs::Open, scheduled::Runs::Unreminded] {
                all.push(json!(scheduled::words(runs)));
            }
            for n in [1, 2] {
                use scheduled::Leaving::{Backup, Move, Relink};
                let lost = scheduled::Unreadable { title: N.into(), ..Default::default() };
                all.push(json!([scheduled::leaving_confirm(Backup, n), scheduled::leaving_unsent(scheduled::leaving_confirm(Move, n), n), scheduled::leaving_confirm(Relink, n), scheduled::leaving_unsent(None, n), scheduled::leaving_last(n)]));
                all.push(json!([scheduled::bar(n, 0), scheduled::bar(3, n), scheduled::unreadable_line(&lost, n), scheduled::unreadable_line(&Default::default(), n)]));
                all.push(json!([scheduled::unreadable(&lost, n), scheduled::reminder(N, None, N)]));
            }
            for thread in [true, false] {
                let menu = attach_menu::menu(thread, true, true);
                all.push(json!([menu.tip, menu.title]));
                all.push(json!(menu.rows));
            }
            let mut out = vec![];
            all.iter().for_each(|v| texts(v, &mut out));
            out
        };
        let (english, made) = (all(), lang::with(lang::MADE_UP, all));
        assert!(english.len() == made.len() && english.len() > 330, "{}", english.len());
        let bare: Vec<_> = made.iter().filter(|s| s.chars().any(|c| c.is_ascii_alphabetic())).collect();
        assert!(bare.is_empty(), "{bare:#?}");
        // English, in turn, has nothing of the other's.
        assert!(english.iter().all(|s| !s.contains('[')), "{english:#?}");
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn the_numbers_are_cores() {
        assert_eq!(upload_note(), "Any files, up to 100 MB each");
        assert_eq!(poll_note(), "Ask a question with 2 to 10 answers");
    }

    #[test]
    fn mention_headers() {
        assert_eq!(mention_header(""), "MEMBERS AND ROLES");
        assert_eq!(mention_header("ad"), "MATCHING @AD");
        assert_eq!(mention_header("straße"), "MATCHING @STRASSE");
    }

    #[test]
    fn reaction_tips() {
        assert_eq!(reaction_tip(&s(&["Ada"]), &[], "🔥", None), "Ada reacted with 🔥");
        assert_eq!(reaction_tip(&s(&["Ada", "Bo", "Cy"]), &[], "🔥", None), "Ada, Bo and Cy reacted with 🔥");
        assert_eq!(reaction_tip(&s(&["Ada"]), &s(&["Bo", "Cy"]), "🔥", None), "✨ Bo and Cy super reacted with 🔥\nAda reacted with 🔥");
        assert_eq!(reaction_tip(&[], &s(&["Bo"]), ":parrot:", Some("🦜")), "✨ Bo super reacted with :parrot:\nSignal shows 🦜");
    }

    #[test]
    fn welcomes() {
        let w = welcome("text", "general", false, false);
        assert_eq!(w.title, "Welcome to #general!");
        assert_eq!(w.body, "This is the start of the #general channel. It's a Signal group underneath, end-to-end encrypted by Signal.");
        assert_eq!(welcome("voice", "Lounge", false, false).title, "Welcome to Lounge!");
        assert!(welcome("text", "mods", false, true).body.ends_with("only the people who can see it."));
        assert_eq!(welcome("dm", "Ada", false, false).title, "Ada");
        assert!(welcome("dm", "Ada", false, false).body.starts_with("This is the beginning of your direct message history with Ada"));
        assert_eq!(welcome("dm", "Note to Self", true, false).body, "Notes to yourself. They sync to your other Signal devices.");
        assert_eq!(welcome("group", "Family", false, false).title, "Family");
    }

    #[test]
    fn waiting_files() {
        assert_eq!(waiting_placeholder(false), "Add a caption");
        assert_eq!(waiting_placeholder(true), "View-once media has no caption");
        assert_eq!(waiting_line(&[], false, true), "");
        assert_eq!(waiting_line(&[2100], false, true), "2.1 KB · add a caption below, or just send");
        assert_eq!(waiting_line(&[2100], true, true), "2.1 KB · view once: no caption, and no copy kept here");
        assert_eq!(waiting_line(&[2100], false, false), "2.1 KB");
        assert_eq!(waiting_line(&[0], false, false), "");
        assert_eq!(waiting_line(&[1000, 2000], false, true), "2 files · 3 KB · a message each, the caption with the first");
        assert_eq!(waiting_line(&[0, 0, 0], false, false), "3 files");
    }
}
