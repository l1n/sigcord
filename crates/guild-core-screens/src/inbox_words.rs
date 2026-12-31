//! The inbox's words for each mention, once for both apps (see DESIGN.md,
//! Shared logic): where it was, why it's there when it isn't an @ of us by
//! name, and what stands in for a message with no text. Each app wrote its
//! own: "@everyone" on the computer, "everyone" on the phone; a poll as
//! "Poll: …" on one and the bare question on the other; two files as "2
//! attachments" on one and "Attachment" on the other. They come on the
//! inbox's items ([`crate::engine::inbox::InboxItem`]). The computer's
//! words, Discord's.

use crate::views::MessageView;
use serde::{Deserialize, Serialize};

/// How a message mentions us.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MentionKind {
    /// @us, by name.
    Me,
    /// A role we have.
    Role,
    /// @everyone or @here.
    Everyone,
    /// A reply to one of our messages.
    Reply,
}

/// Mentions the inbox lists, newest first, on every app.
pub const SHOWN: usize = 100;

/// The inbox with nothing in it. The phone said "No recent mentions" and
/// listed the kinds at length; the computer's words.
pub const EMPTY: &str = "You're all caught up";
pub const EMPTY_NOTE: &str = "Mentions of you, your roles and @everyone, and replies to you, show up here.";

/// Where a mention was: "#general · Night Owls", in a thread "#general ›
/// Plans · Night Owls", or a Home chat's name.
pub fn place(chat: &str, kind: &str, thread: Option<&str>, server: Option<&str>) -> String {
    let mut out = crate::place::chat_name(kind, chat);
    if let Some(t) = thread {
        out = format!("{out} › {t}");
    }
    match server {
        Some(s) => format!("{out} · {s}"),
        None => out,
    }
}

/// Said beside the place for a mention that isn't of us by name.
pub fn why(kind: MentionKind) -> Option<&'static str> {
    match kind {
        MentionKind::Me => None,
        MentionKind::Role => Some("your role"),
        MentionKind::Everyone => Some("@everyone"),
        MentionKind::Reply => Some("replied to you"),
    }
}

/// A line for what a message has besides its text (or instead of it): a
/// poll's question, a view-once's (Signal's words), a contact, payment or
/// gift's summary, a sticker, its files; or that it was deleted. None for
/// plain text. A search hit's too (`SearchHit::preview`): the phone said
/// only "Attachment" there.
pub fn preview(m: &MessageView) -> Option<String> {
    // Photos and videos come without a name.
    let word = |a: &crate::backend::Attachment| match &a.content_type {
        t if t.starts_with("image/") => Some("Photo"),
        t if t.starts_with("video/") => Some("Video"),
        _ => None,
    };
    let files: Vec<Option<&str>> = m.attachments.iter().map(|a| a.file_name.as_deref().filter(|n| !n.trim().is_empty()).or_else(|| word(a))).collect();
    preview_of(m.deleted, m.poll.as_ref().map(|p| p.question.as_str()), m.view_once, m.special.as_ref().map(|s| s.summary.as_str()), m.sticker.is_some(), &files)
}

/// [`preview`] from a message's parts: deleted, its poll's question,
/// view-once, its special summary, a sticker, and its files' names.
fn preview_of(deleted: bool, poll: Option<&str>, view_once: bool, special: Option<&str>, sticker: bool, files: &[Option<&str>]) -> Option<String> {
    if deleted {
        return Some("This message was deleted.".into());
    }
    if let Some(q) = poll {
        return Some(format!("Poll: {q}"));
    }
    if view_once {
        return Some("View-once media".into());
    }
    if let Some(s) = special {
        return Some(s.into());
    }
    if sticker {
        return Some("Sticker".into());
    }
    match files {
        [] => None,
        [one] => Some(one.filter(|n| !n.trim().is_empty()).map_or_else(|| "1 attachment".into(), str::to_string)),
        n => Some(format!("{} attachments", n.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(place("general", "text", None, Some("Night Owls")), "#general · Night Owls");
        assert_eq!(place("general", "text", Some("Plans"), Some("Night Owls")), "#general › Plans · Night Owls");
        assert_eq!(place("lounge", "voice", None, Some("Night Owls")), "lounge · Night Owls");
        assert_eq!(place("Family", "group", None, None), "Family");
    }

    #[test]
    fn whys() {
        assert_eq!(why(MentionKind::Me), None);
        assert_eq!(why(MentionKind::Everyone), Some("@everyone"));
        assert_eq!(why(MentionKind::Reply), Some("replied to you"));
        assert_eq!(why(MentionKind::Role), Some("your role"));
    }

    #[test]
    fn previews() {
        assert_eq!(preview_of(false, None, false, None, false, &[]), None, "plain text");
        assert_eq!(preview_of(false, None, false, None, false, &[Some("plan.pdf")]).as_deref(), Some("plan.pdf"));
        assert_eq!(preview_of(false, None, false, None, false, &[None]).as_deref(), Some("1 attachment"));
        assert_eq!(preview_of(false, None, false, None, false, &[None, Some("b.png")]).as_deref(), Some("2 attachments"));
        assert_eq!(preview_of(false, None, false, None, true, &[]).as_deref(), Some("Sticker"));
        assert_eq!(preview_of(false, None, false, Some("Contact: Ada"), false, &[]).as_deref(), Some("Contact: Ada"));
        assert_eq!(preview_of(false, Some("Lunch?"), false, None, false, &[None]).as_deref(), Some("Poll: Lunch?"));
        assert_eq!(preview_of(true, Some("Lunch?"), false, None, false, &[]).as_deref(), Some("This message was deleted."));
        assert_eq!(preview_of(false, None, true, None, false, &[None]).as_deref(), Some("View-once media"));
    }
}
