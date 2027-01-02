//! A thread's words, once for both apps (see DESIGN.md, Shared logic):
//! the name Create Thread suggests, its longest name, how many messages
//! it has, and its line in the threads list. The apps differed: the
//! computer suggested the message's first 40 characters as they were
//! (line breaks too), the phone with its breaks made spaces and "…" after;
//! the list's line put the time before who started it on the computer and
//! after on the phone; a thread with no messages was "No messages yet" on
//! one and "0 messages" on the other; only the phone stopped a name at
//! 100 characters, which is Discord's. Discord's words. Also the thread
//! menus' words, the threads list's parts and what closes a thread's
//! composer (`gate`).

use crate::when::{self, Local};
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// Discord's longest thread name; core refuses a longer one.
pub const NAME_MAX: usize = 100;

/// What's typed as a thread's name, as it's saved, or why it can't be. The
/// apps' Create and Save are off (and Enter does nothing) while it can't:
/// saving a blank name closed the phone's dialog and left the computer's
/// open, and core said nothing of it.
pub fn name_of(typed: &str) -> Result<String, &'static str> {
    let name = typed.trim();
    if name.is_empty() {
        return Err(tr!("A thread needs a name."));
    }
    if name.chars().count() > NAME_MAX {
        return Err(tr!("A thread's name is 100 characters at most."));
    }
    Ok(name.into())
}

/// How much of the message Create Thread suggests as the name.
const SUGGEST: usize = 40;

/// The name Create Thread suggests for a thread on a message saying
/// `body`: its start, on one line, without what's covered in it: everybody
/// reads a thread's name.
pub fn suggested_name(body: &str) -> String {
    let flat = body.replace(crate::rich::COVER, "…").split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.trim_matches(['…', ' ']).is_empty() {
        return String::new();
    }
    flat.chars().take(SUGGEST).collect::<String>().trim_end().to_string()
}

/// "No messages yet", "1 message", "12 messages".
pub fn count_label(count: u32) -> String {
    match count {
        0 => tr!("No messages yet").into(),
        n => tr_n!(n, "1 message", "{n} messages"),
    }
}

/// A thread's line in the threads list: how many messages, when the last
/// was (if any), who started it.
pub fn list_line(count: u32, last_at: Option<Local>, now: Local, clock24: bool, started_by: &str) -> String {
    let last = last_at.filter(|a| a.ms > 0).map(|at| when::when_label(at, now, clock24));
    lang::facts([count_label(count), last.unwrap_or_default(), tr!("started by {name}", in "a thread, after how many messages it has: 3 messages · started by Ada", name = started_by)])
}

/// Create Thread's or Rename Thread's dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameForm {
    pub title: String,
    /// Under the title, or empty.
    pub note: String,
    /// What the box says while empty.
    pub hint: String,
    /// What the box starts with.
    pub name: String,
    pub max: usize,
    pub action: String,
}

/// Create Thread on a message saying `body`.
pub fn create_form(body: &str) -> NameForm {
    NameForm {
        title: tr!("Create Thread", in "a dialog's title, and its button").into(),
        note: tr!("Give the thread a name. Replies in it stay out of the channel, like Discord.").into(),
        hint: tr!("Thread name", in "what the box says while it's empty").into(),
        name: suggested_name(body),
        max: NAME_MAX,
        action: tr!("Create Thread", in "a dialog's title, and its button").into(),
    }
}

/// Rename Thread, for the thread now named `name`.
pub fn rename_form(name: &str) -> NameForm {
    NameForm {
        title: RENAME.text().into(),
        note: String::new(),
        hint: tr!("Thread name", in "what the box says while it's empty").into(),
        name: name.into(),
        max: NAME_MAX,
        action: tr!("Save", in "a button: a thread's new name").into(),
    }
}

/// The thread menus' and panel's words, Discord's Title Case. The phone
/// wrote its menu in sentence case ("Rename thread", "Edit tags", "Post
/// tags"); its sheet's notes under Archive and Delete are both apps' now.
pub const THREADS: Word = word!("Threads", in "a button and the list it opens: a channel's threads");
pub const RENAME: Word = word!("Rename Thread", in "a menu's row, and its dialog's title");
pub const ARCHIVE: Word = word!("Archive Thread", in "a menu's row");
pub const UNARCHIVE: Word = word!("Unarchive Thread", in "a menu's row: it was archived");
pub const DELETE: Word = word!("Delete Thread", in "a menu's row");
pub const OPTIONS: Word = word!("Thread Options", in "a button: opens a thread's menu");
pub const ADD_TAGS: Word = word!("Add Tags", in "a menu's row: to a forum post that has none");
pub const EDIT_TAGS: Word = word!("Edit Tags", in "a menu's row: a forum post's");
/// Retagging a post: its dialog's title, and what it says over the tags.
pub const POST_TAGS: Word = word!("Post Tags", in "a dialog's title: the tags of a forum post");
pub const TAGS_NONE: Word = word!("This forum has no tags. Add some in its channel settings.");
pub const TAGS_PICK: Word = word!("Pick the tags that fit this post.");
/// Under Archive Thread and Delete Thread, where a menu has room for it.
pub const ARCHIVE_NOTE: Word = word!("Hidden from the active list; it can still be read.", in "under: Archive Thread");
pub const DELETE_NOTE: Word = word!("Its messages stay in Signal as replies.", in "under: Delete Thread");
/// A channel with no threads. The computer said "Hover a message", the
/// phone "Long-press a message": both open a message's menu.
pub const EMPTY_TITLE: Word = word!("There are no threads.");
pub const EMPTY_BODY: Word = word!("Open a message's menu and pick Create Thread to keep a side conversation out of the channel.");

/// Under a thread's first message, over its replies: how many, or (none
/// yet) an invitation. The computer said "No replies yet" there, the
/// phone the same at the foot with "Start the conversation."
pub fn panel_line(count: u32) -> String {
    match count {
        0 => tr!("No replies yet. Start the conversation.").into(),
        n => count_label(n),
    }
}

/// A part of the threads list: its heading and its threads (places in
/// the list as given, which keeps core's order).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Section {
    pub title: String,
    pub rows: Vec<usize>,
}

/// The threads list in its parts, active then archived, each headed with
/// how many ("ACTIVE — 2"), and none left empty. Only the phone split it;
/// the computer drew one list with "3 threads" over it.
pub fn sections(archived: &[bool]) -> Vec<Section> {
    [(tr!("ACTIVE", in "a heading: threads that aren't archived"), false), (tr!("ARCHIVED", in "a heading: archived threads"), true)]
        .into_iter()
        .filter_map(|(title, a)| {
            let rows: Vec<usize> = archived.iter().enumerate().filter(|(_, x)| **x == a).map(|(i, _)| i).collect();
            (!rows.is_empty()).then(|| Section { title: lang::headed(title, rows.len()), rows })
        })
        .collect()
}

/// What takes the place of a thread's composer, and the button beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Gate {
    pub text: String,
    pub action: Option<GateAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GateAction {
    /// "unarchive" or "rules" (open the server's rules).
    pub id: String,
    pub label: String,
}

/// Why a thread's composer is closed, or None. In this order: archived
/// (whoever manages it may Unarchive), a post of ours not yet sent
/// (`sending`: Some(whether its message has gone, its thread not made
/// yet)), and the server's rules not agreed to. The app checks a timeout
/// (`composer_note::timeout_gate`) and the channel's own refusal after.
/// The phone said only "This thread is archived" in the box and let a
/// reply go before the rules were agreed to, which core refused.
pub fn gate(archived: bool, sending: Option<bool>, must_agree: bool, can_manage: bool) -> Option<Gate> {
    let act = |id: &str, label: &str| Some(GateAction { id: id.into(), label: label.into() });
    if archived {
        return Some(Gate {
            text: tr!("This thread is archived. It's read-only until someone who manages it unarchives it.").into(),
            action: if can_manage { act("unarchive", tr!("Unarchive", in "a button: a thread")) } else { None },
        });
    }
    if let Some(posted) = sending {
        let text = if posted { tr!("Replies open once the post's thread is made.") } else { tr!("Replies open once the post has been sent.") };
        return Some(Gate { text: text.into(), action: None });
    }
    must_agree.then(|| Gate { text: tr!("Agree to the server's rules to reply.").into(), action: act("rules", crate::rules_words::READ_RULES.text()) })
}

/// The words above, for the phone (`sg_pure`'s `thread_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub threads: &'static str,
    pub rename: &'static str,
    pub archive: &'static str,
    pub unarchive: &'static str,
    pub delete: &'static str,
    pub options: &'static str,
    pub add_tags: &'static str,
    pub edit_tags: &'static str,
    pub post_tags: &'static str,
    pub tags_none: &'static str,
    pub tags_pick: &'static str,
    pub archive_note: &'static str,
    pub delete_note: &'static str,
    pub empty_title: &'static str,
    pub empty_body: &'static str,
}

pub fn words() -> Words {
    Words {
        threads: THREADS.text(),
        rename: RENAME.text(),
        archive: ARCHIVE.text(),
        unarchive: UNARCHIVE.text(),
        delete: DELETE.text(),
        options: OPTIONS.text(),
        add_tags: ADD_TAGS.text(),
        edit_tags: EDIT_TAGS.text(),
        post_tags: POST_TAGS.text(),
        tags_none: TAGS_NONE.text(),
        tags_pick: TAGS_PICK.text(),
        archive_note: ARCHIVE_NOTE.text(),
        delete_note: DELETE_NOTE.text(),
        empty_title: EMPTY_TITLE.text(),
        empty_body: EMPTY_BODY.text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_the_start_on_one_line() {
        assert_eq!(suggested_name("Picnic on Saturday?"), "Picnic on Saturday?");
        assert_eq!(suggested_name("  Line one\nline two\n"), "Line one line two");
        let long = "word ".repeat(20);
        let s = suggested_name(&long);
        assert!(s.chars().count() <= 40 && !s.ends_with(' '), "{s:?}");
        assert_eq!(suggested_name(""), "");
        assert_eq!(suggested_name("the killer is ■■■■, sorry"), "the killer is …, sorry");
        assert_eq!(suggested_name("■■■■\n■■■■"), "", "nothing of it may be said");
        // Characters, not bytes.
        assert_eq!(suggested_name(&"é".repeat(50)).chars().count(), 40);
    }

    #[test]
    fn counts_and_lines() {
        assert_eq!(count_label(0), "No messages yet");
        assert_eq!(count_label(1), "1 message");
        assert_eq!(count_label(3), "3 messages");
        let day = 20_000 * 86_400_000;
        let now = Local::new(day + 15 * 3_600_000, 0);
        let at = Local::new(day + 14 * 3_600_000 + 5 * 60_000, 0);
        assert_eq!(list_line(3, Some(at), now, false, "Ada"), "3 messages · Today at 2:05 PM · started by Ada");
        assert_eq!(list_line(0, None, now, false, "Ada"), "No messages yet · started by Ada");
        assert_eq!(list_line(1, Some(Local::new(0, 0)), now, true, "Bo"), "1 message · started by Bo", "no last message");
    }

    #[test]
    fn the_dialogs() {
        let c = create_form("Picnic\non Saturday");
        assert_eq!((c.title.as_str(), c.name.as_str(), c.max, c.action.as_str()), ("Create Thread", "Picnic on Saturday", 100, "Create Thread"));
        let r = rename_form("Plans");
        assert_eq!((r.title.as_str(), r.name.as_str(), r.action.as_str()), ("Rename Thread", "Plans", "Save"));
    }

    #[test]
    fn the_panel_and_the_list() {
        assert_eq!(panel_line(0), "No replies yet. Start the conversation.");
        assert_eq!(panel_line(1), "1 message");
        assert_eq!(panel_line(4), "4 messages");
        let s = sections(&[false, true, false]);
        assert_eq!(s, vec![Section { title: "ACTIVE — 2".into(), rows: vec![0, 2] }, Section { title: "ARCHIVED — 1".into(), rows: vec![1] }]);
        assert_eq!(sections(&[true]).len(), 1, "no empty part");
        assert!(sections(&[]).is_empty());
        assert_eq!(words().rename, "Rename Thread");
    }

    #[test]
    fn the_composers_gate() {
        let g = gate(true, None, true, true).unwrap();
        assert!(g.text.starts_with("This thread is archived."), "archived first");
        assert_eq!(g.action.unwrap().id, "unarchive");
        assert_eq!(gate(true, None, false, false).unwrap().action, None, "only who manages it");
        assert_eq!(gate(false, Some(false), true, false).unwrap().text, "Replies open once the post has been sent.");
        assert_eq!(gate(false, Some(true), false, false).unwrap().text, "Replies open once the post's thread is made.");
        let r = gate(false, None, true, false).unwrap();
        assert_eq!((r.text.as_str(), r.action.unwrap().label.as_str()), ("Agree to the server's rules to reply.", "Read Rules"));
        assert_eq!(gate(false, None, false, true), None);
    }
}
