//! The inbox's words for each mention, once for both apps (see DESIGN.md,
//! Shared logic): where it was, why it's there when it isn't an @ of us by
//! name, and what stands in for a message with no text. Each app wrote its
//! own: "@everyone" on the computer, "everyone" on the phone; a poll as
//! "Poll: …" on one and the bare question on the other; two files as "2
//! attachments" on one and "Attachment" on the other. They come on the
//! inbox's items ([`crate::engine::inbox::InboxItem`]). The computer's
//! words, Discord's.

use crate::lang::{self, Word};
use crate::views::MessageView;
use crate::{tr, tr_n, word};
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
pub const EMPTY: Word = word!("You're all caught up");
pub const EMPTY_NOTE: Word = word!("Mentions of you, your roles and @everyone, and replies to you, show up here.");

/// Where a mention was: "#general · Night Owls", in a thread "#general ›
/// Plans · Night Owls", or a Home chat's name.
pub fn place(chat: &str, kind: &str, thread: Option<&str>, server: Option<&str>) -> String {
    let chat = crate::place::chat_name(kind, chat);
    let chat = match thread {
        Some(thread) => tr!("{chat} › {thread}", in "where a message is: a channel, and the thread in it"),
        None => chat,
    };
    lang::facts([chat.as_str(), server.unwrap_or_default()])
}

/// Said beside the place for a mention that isn't of us by name.
pub fn why(kind: MentionKind) -> Option<&'static str> {
    match kind {
        MentionKind::Me => None,
        MentionKind::Role => Some(tr!("your role", in "why a message is in your inbox, beside where it was: it mentions a role you have")),
        // Not translated: as it's typed.
        MentionKind::Everyone => Some("@everyone"),
        MentionKind::Reply => Some(tr!("replied to you", in "why a message is in your inbox, beside where it was")),
    }
}

/// What a photo and a video are called where nothing else names them: a
/// message's line here, the story composer's file.
pub(crate) const PHOTO: Word = word!("Photo", in "a picture in a message or a story, in place of a name");
pub(crate) const VIDEO: Word = word!("Video", in "a video in a message or a story, in place of a name");

/// In place of a message that was deleted for everyone.
pub const DELETED: Word = word!("This message was deleted.");

/// A line for what a message has besides its text (or instead of it): a
/// poll's question, a view-once's (Signal's words), a contact, payment or
/// gift's summary, a sticker, its files; or that it was deleted. None for
/// plain text. A search hit's too (`SearchHit::preview`): the phone said
/// only "Attachment" there.
pub fn preview(m: &MessageView) -> Option<String> {
    // Photos and videos come without a name, and a voice message's says
    // nothing.
    let word = |a: &crate::backend::Attachment| match &a.content_type {
        _ if a.voice => Some(crate::chat_pages::voice::WORDS.voice_message.text()),
        t if t.starts_with("image/") => Some(PHOTO.text()),
        t if t.starts_with("video/") => Some(VIDEO.text()),
        _ => None,
    };
    let files: Vec<Option<&str>> = m.attachments.iter().map(|a| a.file_name.as_deref().filter(|n| !a.voice && !n.trim().is_empty()).or_else(|| word(a))).collect();
    preview_of(m.deleted, m.poll.as_ref().map(|p| p.question.as_str()), m.view_once, m.special.as_ref().map(|s| s.summary.as_str()), m.sticker.is_some(), &files)
}

/// [`preview`] from a message's parts: deleted, its poll's question,
/// view-once, its special summary, a sticker, and its files' names.
fn preview_of(deleted: bool, poll: Option<&str>, view_once: bool, special: Option<&str>, sticker: bool, files: &[Option<&str>]) -> Option<String> {
    if deleted {
        return Some(DELETED.to_string());
    }
    if let Some(question) = poll {
        return Some(tr!("Poll: {question}", in "a message in a list: a poll, and what it asks"));
    }
    if view_once {
        return Some(tr!("View-once media", in "a message in a list: a photo or video that can be seen once").into());
    }
    if let Some(s) = special {
        return Some(s.into());
    }
    if sticker {
        return Some(tr!("Sticker", in "a message in a list: a sticker").into());
    }
    match files {
        [] => None,
        [Some(name)] if !name.trim().is_empty() => Some(name.to_string()),
        n => Some(tr_n!(n = n.len(), "1 attachment", "{n} attachments")),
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
