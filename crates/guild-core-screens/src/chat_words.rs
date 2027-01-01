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

use crate::lang::Word;
use crate::word;
use serde::Serialize;

/// A message's actions: the computer's hover bar (as tooltips) and right
/// click menu, the phone's sheet. Discord's context menu words.
pub const ADD_REACTION: &str = "Add Reaction";
/// On our own row of who reacted.
pub const REMOVE_REACTION: &str = "Remove";
/// In a message's menu, on one with reactions (Discord's words).
pub const VIEW_REACTIONS: &str = "View Reactions";
pub const REPLY: &str = "Reply";
pub const CREATE_THREAD: &str = "Create Thread";
pub const APPS: &str = "Apps";
pub const PIN_MESSAGE: &str = "Pin Message";
pub const UNPIN_MESSAGE: &str = "Unpin Message";
pub const EDIT_MESSAGE: &str = "Edit Message";
pub const DELETE_MESSAGE: &str = "Delete Message";
pub const REPORT_MESSAGE: &str = "Report Message";

/// Under Pin Message, where there's room (the phone's sheet).
pub const PIN_NOTE: &str = "For everyone in this chat";
/// Under Delete Message on someone else's message: why we may.
pub const DELETE_ADMIN_NOTE: &str = "As an admin of this Signal group";
/// Under Report Message: who it goes to.
pub const REPORT_NOTE: &str = "To this server's moderators";

/// The cross on a waiting file.
pub const REMOVE_ATTACHMENT: &str = "Remove Attachment";
/// A waiting photo or video's switch, and what it does.
pub const VIEW_ONCE: &str = "View once";
pub const VIEW_ONCE_OFFER: &str = "Let them open it once, then it's gone.";

/// The composer's attach menu: Discord's two rows, each with what it
/// takes, in core's numbers.
pub const UPLOAD_FILE: &str = "Upload a File";
pub const CREATE_POLL: &str = "Create Poll";

/// What a file sent from the attach menu may be: Signal's limit.
pub fn upload_note() -> String {
    format!("Any files, up to {} MB each", crate::staging::MAX_FILE_BYTES / (1024 * 1024))
}

/// What a poll from the attach menu asks: Signal's least and most answers.
pub fn poll_note() -> String {
    format!("Ask a question with {} to {} answers", crate::limits::POLL_MIN_OPTIONS, crate::limits::POLL_MAX_OPTIONS)
}

/// The mention popup's header for what's typed after "@": members, roles
/// and @everyone are all in it, so not only "MEMBERS". Upper case, as
/// Discord draws its headers.
pub fn mention_header(query: &str) -> String {
    if query.is_empty() {
        "MEMBERS AND ROLES".into()
    } else {
        format!("MATCHING @{}", query.to_uppercase())
    }
}

/// "Ada, Bo and Cy reacted with 🔥", Discord's tooltip, with the super
/// reactions on a line of their own first, and what official Signal
/// shows for a custom emoji (`fallback`) after.
pub fn reaction_tip(users: &[String], burst_users: &[String], label: &str, fallback: Option<&str>) -> String {
    let and = |names: &[String]| crate::lang::list(names);
    let mut lines = vec![];
    if !burst_users.is_empty() {
        lines.push(format!("✨ {} super reacted with {label}", and(burst_users)));
    }
    if !users.is_empty() {
        lines.push(format!("{} reacted with {label}", and(users)));
    }
    if let Some(f) = fallback {
        lines.push(format!("Signal shows {f}"));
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
        "dm" if note_to_self => (name.to_string(), "Notes to yourself. They sync to your other Signal devices.".to_string()),
        "dm" => (name.to_string(), format!("This is the beginning of your direct message history with {name}, end-to-end encrypted by Signal.")),
        "group" => (name.to_string(), format!("Welcome to the beginning of the {name} group. It's a plain Signal group, outside any server.")),
        _ => {
            let chat = crate::place::chat_name(kind, name);
            let group = if locked {
                "It's role-gated: its Signal group has only the people who can see it."
            } else {
                "It's a Signal group underneath, end-to-end encrypted by Signal."
            };
            (format!("Welcome to {chat}!"), format!("This is the start of the {chat} channel. {group}"))
        }
    };
    Welcome { title, body }
}

/// The composer's placeholder while files wait above it to go as a new
/// message (not under an edit): a view-once goes alone, so the box takes
/// no caption then.
pub fn waiting_placeholder(view_once: bool) -> &'static str {
    if view_once {
        "View-once media has no caption"
    } else {
        "Add a caption"
    }
}

/// A waiting picture or video's thumbnail, said aloud: a click opens it
/// full size (docs/design/image-viewer.md, Before it's sent).
pub fn open_waiting(name: &str) -> String {
    format!("Open {name}")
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
                parts.push("view once: no caption, and no copy kept here".into());
            } else if caption {
                parts.push("add a caption below, or just send".into());
            }
        }
        n => {
            parts.push(format!("{n} files"));
            parts.extend(size);
            if caption {
                parts.push("a message each, the caption with the first".into());
            }
        }
    }
    parts.join(" · ")
}

/// The words above that take nothing, for the phone (`sg_pure`'s
/// `chat_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub add_reaction: &'static str,
    pub remove_reaction: &'static str,
    pub view_reactions: &'static str,
    pub reply: &'static str,
    pub create_thread: &'static str,
    pub apps: &'static str,
    pub pin_message: &'static str,
    pub unpin_message: &'static str,
    pub edit_message: &'static str,
    /// The phone's setting (engine/enter_key.rs).
    pub enter_sends: Word,
    pub enter_sends_note: Word,
    /// The setting for when a chat is read (`engine/read_at_newest.rs`).
    pub read_at_newest: Word,
    pub read_at_newest_note: Word,
    /// A notification's chat, left or deleted since (docs/design/
    /// notifications.md, What a tap opens).
    pub chat_gone: &'static str,
    pub delete_message: &'static str,
    pub report_message: &'static str,
    pub pin_note: &'static str,
    pub delete_admin_note: &'static str,
    pub report_note: &'static str,
    pub remove_attachment: &'static str,
    pub view_once: &'static str,
    pub view_once_offer: &'static str,
    pub upload_file: &'static str,
    pub upload_note: String,
    pub create_poll: &'static str,
    pub poll_note: String,
    /// The inbox's, the search panel's and the GIF picker's (inbox_words,
    /// search, gif_words).
    pub inbox_empty: &'static str,
    pub inbox_empty_note: &'static str,
    pub no_results: &'static str,
    pub no_results_note: &'static str,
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
pub const NO_RESULTS: &str = "No results found";
pub const NO_RESULTS_NOTE: &str = "Try other words, or fewer filters.";

/// Settings the engine keeps (engine/enter_key.rs, read_at_newest.rs).
pub const ENTER_SENDS: Word = word!("Enter key sends");
pub const ENTER_SENDS_NOTE: Word = word!("Pressing the keyboard's Enter key sends the message. Off, it starts a new line. Only on this phone.");
pub const READ_AT_NEWEST: Word = word!("Mark as read only at the newest message");
pub const READ_AT_NEWEST_NOTE: Word =
    word!("A chat you open stays unread, here and for whoever wrote, until you scroll down to its newest message. Off, opening it is enough. Only on this device.");

/// The chat went (left, deleted, no longer ours to see) while its
/// notification was up: the app stays where it is and says so.
pub const CHAT_GONE: &str = "That chat isn't here any more.";

#[cfg(test)]
mod tests {
    use super::*;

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
