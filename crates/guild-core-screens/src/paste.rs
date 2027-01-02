//! A picture or files pasted into a composer: whether they can wait above
//! it ([`upload_refusal`]), and what becomes of them when they're pasted
//! into an edit ([`edit_paste`]); a paste that can't wait is refused before
//! its picture is read ([`refusal`]). Both apps ask here, so they do the
//! same thing and say it in the same words (see DESIGN.md, Pasting pictures).
//!
//! An edit carries text only (docs/design/message-view.md, Edit: our own
//! text only): Signal's apps only edit text, and Discord doesn't let an
//! edit add files. A picture pasted while editing used to do nothing at
//! all, with nothing said: the phone hid Paste image while editing and the
//! desktop's edit box ignored it. Now it waits in that chat's composer to
//! go as a new message, as a paste there would, the edit stays open as it
//! was, and the person is told why.

use crate::views::{ChannelView, ThreadView};
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// The open chat, as far as files waiting above its composer go. The
/// phone sends its channel view as it is, and these are read out of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    /// "text", "forum", "media", "dm" ...: a forum's or media channel's
    /// files start a post, not a message in it.
    #[serde(default)]
    pub kind: String,
    /// We may post here (joined, allowed, not timed out).
    #[serde(default)]
    pub can_send: bool,
    /// Age-restricted, and we haven't said we're old enough yet.
    #[serde(default)]
    pub age_gate: bool,
}

impl From<&ChannelView> for Chat {
    fn from(c: &ChannelView) -> Self {
        Chat { kind: c.kind.clone(), can_send: c.can_send, age_gate: c.age_gate }
    }
}

/// The open thread, as far as files waiting above its composer go. The
/// phone sends its thread view as it is, as it does its channel view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    #[serde(default)]
    pub archived: bool,
    /// A post of ours still on its way: its thread is made once it has gone.
    /// In a thread view it's the post's sending state, so anything there
    /// but null reads as true.
    #[serde(default, deserialize_with = "there")]
    pub sending: bool,
}

/// Whether a field is there at all, whatever it holds (null: not there).
fn there<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(!matches!(v, serde_json::Value::Null | serde_json::Value::Bool(false)))
}

impl From<&ThreadView> for Thread {
    fn from(t: &ThreadView) -> Self {
        Thread { archived: t.archived, sending: t.sending.is_some() }
    }
}

/// Which composer the files would wait above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Composer {
    /// The chat's own, under its messages.
    Chat,
    /// A thread's (or a forum post's), in its panel: the thread, or None
    /// while none is open.
    Thread(Option<Thread>),
}

/// Words a send core refuses shares with [`upload_refusal`]
/// (`ClientError::user_text`), so a file the composer won't take and a
/// send core won't make say the same.
pub(crate) const AGE_GATED: Word = word!("This channel is age-restricted: confirm you're old enough first.");
pub(crate) const ARCHIVED: Word = word!("This thread is archived.");
// For translators: "New Post" is a button's name.
pub(crate) const FILES_IN_POSTS: Word = word!("Files go in a post here: start one with New Post.");

/// Why files can't wait above that composer now, in a few words; None if
/// they can. Discord's way: a picture that can't go says why, rather than
/// pasting nothing.
///
/// Slowmode isn't a reason: it holds the send, not what waits for it.
/// Files are picked and pasted during the wait, as text is typed, and
/// Send takes them once it's over (Discord's way too). The phone used to
/// refuse them for the whole wait, as it shut its box.
pub fn upload_refusal(chat: Option<&Chat>, at: Composer) -> Option<&'static str> {
    let Some(c) = chat else {
        return Some(tr!("Open a chat to send files."));
    };
    if !c.can_send {
        return Some(tr!("You don't have permission to send files here."));
    }
    if c.age_gate {
        return Some(AGE_GATED.text());
    }
    match at {
        // A forum's or media channel's files start a post (or go in one).
        Composer::Chat if matches!(c.kind.as_str(), "forum" | "media") => Some(FILES_IN_POSTS.text()),
        Composer::Chat => None,
        Composer::Thread(None) => Some(tr!("Open a thread to send files in it.")),
        Composer::Thread(Some(t)) if t.archived => Some(ARCHIVED.text()),
        Composer::Thread(Some(t)) if t.sending => Some(tr!("Replies open once the post has been sent.")),
        Composer::Thread(Some(_)) => None,
    }
}

/// What was pasted, as the app read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pasted {
    /// A picture: a screenshot, a browser's Copy Image, a keyboard's.
    Picture,
    /// Copied files (Finder's Copy), this many.
    Files(usize),
}

/// What a picture or files pasted into an edit become.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditPaste {
    /// Stage them in that chat's composer, as a paste there does, to go as
    /// a new message. False when that composer can't take files.
    pub stage: bool,
    /// What to tell the person: that an edit takes only text, and where
    /// the paste went, or why it couldn't wait.
    pub notice: String,
}

/// The first half of every [`EditPaste::notice`].
const EDITS_ARE_TEXT: Word = word!("Edits can only change text.");

/// A picture or files pasted into an edit of a message in `chat`, whose
/// composer is `at` (the one under the edit). The edit itself is left as
/// it was, open, its text unchanged.
pub fn edit_paste(pasted: Pasted, chat: Option<&Chat>, at: Composer) -> EditPaste {
    if let Some(why) = upload_refusal(chat, at) {
        return EditPaste { stage: false, notice: lang::sentences([EDITS_ARE_TEXT.text(), why]) };
    }
    let waits = match pasted {
        Pasted::Picture => tr!("The picture is waiting below to send as a new message."),
        Pasted::Files(1) => tr!("The file is waiting below to send as a new message."),
        // Each file goes as a message of its own.
        Pasted::Files(_) => tr!("The files are waiting below to send as new messages."),
    };
    EditPaste { stage: true, notice: lang::sentences([EDITS_ARE_TEXT.text(), waits]) }
}

/// Why a paste into that composer (into an edit over it, with `editing`)
/// can't wait there, in the words it gets ([`upload_refusal`]'s, or
/// [`edit_paste`]'s); None if it can. It never depends on what was
/// pasted, so the apps ask before they read the picture: Android says
/// "sigcord pasted from your clipboard" on every read, and a paste that
/// was going to be refused read it for nothing.
pub fn refusal(chat: Option<&Chat>, at: Composer, editing: bool) -> Option<String> {
    let why = upload_refusal(chat, at)?;
    Some(if editing { lang::sentences([EDITS_ARE_TEXT.text(), why]) } else { why.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(kind: &str) -> Chat {
        Chat { kind: kind.into(), can_send: true, age_gate: false }
    }

    const OPEN: Composer = Composer::Thread(Some(Thread { archived: false, sending: false }));

    #[test]
    fn files_wait_where_we_may_post() {
        for kind in ["text", "announcement", "dm", "group", "voice"] {
            assert_eq!(upload_refusal(Some(&chat(kind)), Composer::Chat), None, "{kind}");
        }
        assert_eq!(upload_refusal(Some(&chat("text")), OPEN), None);
        // A forum post's thread takes them, though the forum's own composer doesn't.
        assert_eq!(upload_refusal(Some(&chat("forum")), OPEN), None);
    }

    #[test]
    fn and_say_why_where_they_cant() {
        assert_eq!(upload_refusal(None, Composer::Chat), Some("Open a chat to send files."));
        let barred = Chat { can_send: false, ..chat("text") };
        assert_eq!(upload_refusal(Some(&barred), Composer::Chat), Some("You don't have permission to send files here."));
        assert_eq!(upload_refusal(Some(&barred), OPEN), Some("You don't have permission to send files here."), "a thread is the channel's");
        let gated = Chat { age_gate: true, ..chat("text") };
        assert_eq!(upload_refusal(Some(&gated), Composer::Chat), Some("This channel is age-restricted: confirm you're old enough first."));
        for kind in ["forum", "media"] {
            assert_eq!(upload_refusal(Some(&chat(kind)), Composer::Chat), Some("Files go in a post here: start one with New Post."), "{kind}");
        }
        let text = chat("text");
        assert_eq!(upload_refusal(Some(&text), Composer::Thread(None)), Some("Open a thread to send files in it."));
        let archived = Composer::Thread(Some(Thread { archived: true, sending: false }));
        assert_eq!(upload_refusal(Some(&text), archived), Some("This thread is archived."));
        let sending = Composer::Thread(Some(Thread { archived: false, sending: true }));
        assert_eq!(upload_refusal(Some(&text), sending), Some("Replies open once the post has been sent."));
    }

    /// An edit takes text only: what else is pasted into one waits in that
    /// chat's composer, and the person is told so.
    #[test]
    fn a_paste_into_an_edit_waits_as_a_new_message() {
        let text = chat("text");
        assert_eq!(
            edit_paste(Pasted::Picture, Some(&text), Composer::Chat),
            EditPaste { stage: true, notice: "Edits can only change text. The picture is waiting below to send as a new message.".into() }
        );
        assert_eq!(edit_paste(Pasted::Files(1), Some(&text), Composer::Chat).notice, "Edits can only change text. The file is waiting below to send as a new message.");
        assert_eq!(edit_paste(Pasted::Files(3), Some(&text), OPEN).notice, "Edits can only change text. The files are waiting below to send as new messages.");
        assert!(edit_paste(Pasted::Files(3), Some(&text), OPEN).stage, "in a thread, its composer");
    }

    /// Where that composer can't take files, nothing waits, and the
    /// notice says why in the same words a paste there would.
    #[test]
    fn a_paste_into_an_edit_that_cant_wait_says_why() {
        let barred = Chat { can_send: false, ..chat("announcement") };
        assert_eq!(
            edit_paste(Pasted::Picture, Some(&barred), Composer::Chat),
            EditPaste { stage: false, notice: "Edits can only change text. You don't have permission to send files here.".into() }
        );
        let archived = Composer::Thread(Some(Thread { archived: true, sending: false }));
        assert_eq!(
            edit_paste(Pasted::Files(2), Some(&chat("text")), archived),
            EditPaste { stage: false, notice: "Edits can only change text. This thread is archived.".into() }
        );
        // Every refusal reads the same way.
        for (c, at) in [(None, Composer::Chat), (Some(chat("forum")), Composer::Chat), (Some(chat("text")), Composer::Thread(None))] {
            let e = edit_paste(Pasted::Picture, c.as_ref(), at);
            assert!(!e.stage);
            assert_eq!(e.notice, format!("Edits can only change text. {}", upload_refusal(c.as_ref(), at).unwrap()));
        }
    }

    /// The phone sends its channel view whole: the facts are read out of
    /// it, and what's missing reads as can't.
    #[test]
    fn a_channel_view_gives_its_facts() {
        let v = ChannelView { kind: "forum".into(), can_send: true, age_gate: true, name: "help".into(), ..Default::default() };
        assert_eq!(Chat::from(&v), Chat { kind: "forum".into(), can_send: true, age_gate: true });
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(serde_json::from_value::<Chat>(json).unwrap(), Chat::from(&v));
        assert_eq!(serde_json::from_value::<Chat>(serde_json::json!({"name": "x"})).unwrap(), Chat::default());
        assert!(!edit_paste(Pasted::Picture, Some(&Chat::default()), Composer::Chat).stage);
        let t = ThreadView { archived: true, sending: None, ..Default::default() };
        assert_eq!(Thread::from(&t), Thread { archived: true, sending: false });
        assert_eq!(serde_json::to_value(Pasted::Files(2)).unwrap(), serde_json::json!({"files": 2}));
        assert_eq!(serde_json::from_value::<Pasted>(serde_json::json!("picture")).unwrap(), Pasted::Picture);
    }

    /// The phone sends its thread view whole too: a post still on its way
    /// has its sending state there, which reads as sending.
    #[test]
    fn a_thread_view_gives_its_facts() {
        let going = ThreadView { id: "t1".into(), name: "Build fails".into(), sending: Some(Default::default()), ..Default::default() };
        let json = serde_json::to_value(&going).unwrap();
        assert!(json["sending"].is_object(), "{json}");
        assert_eq!(serde_json::from_value::<Thread>(json).unwrap(), Thread::from(&going));
        assert_eq!(Thread::from(&going), Thread { archived: false, sending: true });
        let archived = ThreadView { archived: true, ..Default::default() };
        let json = serde_json::to_value(&archived).unwrap();
        assert!(json.get("sending").is_none(), "{json}");
        assert_eq!(serde_json::from_value::<Thread>(json).unwrap(), Thread { archived: true, sending: false });
        // Its own form round-trips; null is not sending.
        let t = Thread { archived: false, sending: true };
        assert_eq!(serde_json::from_value::<Thread>(serde_json::to_value(t).unwrap()).unwrap(), t);
        assert_eq!(serde_json::from_value::<Thread>(serde_json::json!({"sending": null})).unwrap(), Thread::default());
    }

    /// Slowmode holds the send, not the files: they wait above the composer
    /// during it, the channel's or a thread's, pasted into an edit too.
    #[test]
    fn slowmode_holds_the_send_not_the_files() {
        let v = ChannelView { kind: "text".into(), can_send: true, slowmode: 30, slowmode_wait: 12, ..Default::default() };
        let c = Chat::from(&v);
        assert_eq!(upload_refusal(Some(&c), Composer::Chat), None);
        assert_eq!(upload_refusal(Some(&c), OPEN), None);
        assert!(edit_paste(Pasted::Picture, Some(&c), Composer::Chat).stage);
        assert!(edit_paste(Pasted::Picture, Some(&c), OPEN).stage);
        // As the phone sends it.
        let sent: Chat = serde_json::from_value(serde_json::to_value(&v).unwrap()).unwrap();
        assert_eq!(upload_refusal(Some(&sent), Composer::Chat), None);
    }

    /// A paste's refusal, asked before the picture is read: the words a
    /// paste there gets, whatever it holds, and none where it may wait.
    #[test]
    fn a_paste_is_refused_before_its_picture_is_read() {
        let archived = Composer::Thread(Some(Thread { archived: true, sending: false }));
        let barred = Chat { can_send: false, ..chat("text") };
        for (c, at) in [(None, Composer::Chat), (Some(barred), Composer::Chat), (Some(chat("forum")), Composer::Chat), (Some(chat("text")), Composer::Thread(None)), (Some(chat("text")), archived)] {
            let why = upload_refusal(c.as_ref(), at).unwrap();
            assert_eq!(refusal(c.as_ref(), at, false).as_deref(), Some(why));
            // Into an edit, what edit_paste says, for a picture or files alike.
            for pasted in [Pasted::Picture, Pasted::Files(1), Pasted::Files(4)] {
                let e = edit_paste(pasted, c.as_ref(), at);
                assert!(!e.stage);
                assert_eq!(refusal(c.as_ref(), at, true), Some(e.notice), "{pasted:?}");
            }
        }
        for at in [Composer::Chat, OPEN] {
            assert_eq!(refusal(Some(&chat("text")), at, false), None);
            assert_eq!(refusal(Some(&chat("text")), at, true), None, "an edit's paste waits below");
        }
        assert_eq!(refusal(Some(&chat("text")), archived, true).as_deref(), Some("Edits can only change text. This thread is archived."));
    }
}
