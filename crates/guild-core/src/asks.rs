//! The questions before something hard to undo, worded once for every
//! app: blocking someone, a message request's Block, Delete and Block &
//! Delete, deleting a chat, leaving a server, Report Spam, deleting a
//! message, a channel, a category or a role, removing an emoji, handing a
//! server over, ending a poll, and turning stories off, hiding or deleting
//! one. Signal and Discord both ask before these; the button is red where
//! it deletes, removes, blocks or gives something up (`Confirm::danger`).
//! The desktop calls these; the phone asks through `sg_pure` (each by its
//! name) or reads them on a view (a role's, `RoleDelete::confirm`).
//! Unblocking asks on neither app, so it has no question here.

use crate::admin_view::Confirm;
use crate::backend::RequestAnswer;
use crate::report::SpamTarget;
use serde::{Deserialize, Serialize};

/// Block's question, wherever someone is blocked: a chat's menu or
/// header, a member's card or menu, a message request.
pub fn block_confirm(name: &str) -> Confirm {
    Confirm {
        title: format!("Block {name}?"),
        body: format!("{name} won't be able to message or call you, and you won't see their messages in any chat, on any of your devices. They aren't told."),
        action: "Block".into(),
        danger: true,
        reason: None,
    }
}

/// A message request's answer's question, `name` theirs. None for Accept,
/// which goes straight ahead.
pub fn request_confirm(answer: RequestAnswer, name: &str) -> Option<Confirm> {
    Some(match answer {
        RequestAnswer::Accept => return None,
        RequestAnswer::Block => block_confirm(name),
        RequestAnswer::Delete => Confirm {
            title: format!("Delete the request from {name}?"),
            body: format!("The chat is removed from this device. {name} isn't told."),
            action: "Delete".into(),
            danger: true,
            reason: None,
        },
        RequestAnswer::BlockAndDelete => Confirm {
            title: format!("Block and delete {name}?"),
            body: format!("{name} won't be able to message or call you, and this chat is removed from this device. They aren't told."),
            action: "Block & Delete".into(),
            danger: true,
            reason: None,
        },
    })
}

/// Delete Chat's question, from a 1:1 chat's menu (`name`: the chat's,
/// "Note to Self" too): it goes from this device only.
pub fn delete_chat_confirm(name: &str) -> Confirm {
    Confirm {
        title: "Delete this chat?".into(),
        body: format!("Your chat with {name} and its messages are removed from this device. Your other devices keep theirs, and you can message {name} again any time."),
        action: "Delete".into(),
        danger: true,
        reason: None,
    }
}

/// A plain question: what it says and its button.
fn ask(title: String, body: String, action: &str, danger: bool) -> Confirm {
    Confirm { title, body, action: action.into(), danger, reason: None }
}

/// Leave Server's question, from the server menu or the phone's server
/// sheet: Discord's words, for a server made of Signal groups. An empty
/// `name` (a server not read yet) is "this server".
pub fn leave_server_confirm(name: &str) -> Confirm {
    let (title, name) = match name.trim() {
        "" => ("Leave Server".to_string(), "this server"),
        n => (format!("Leave '{n}'"), n),
    };
    ask(
        title,
        format!("Are you sure you want to leave {name}? You'll leave every one of its Signal groups, and you won't be able to rejoin unless you're invited again."),
        "Leave Server",
        true,
    )
}

/// Report Spam's question: two answers beside Cancel, reporting alone and
/// reporting and blocking, as Signal's apps ask.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpamConfirm {
    pub title: String,
    pub body: String,
    /// Reporting alone.
    pub report: String,
    /// Reporting and blocking: its button red when `danger`, as Block's.
    pub report_and_block: String,
    pub danger: bool,
}

/// Report Spam's question for `t`, what `Client::spam_target` found: who
/// it reports and what Signal gets (`t.text`), then what blocking adds.
pub fn report_spam_confirm(t: &SpamTarget) -> SpamConfirm {
    let name = &t.name;
    SpamConfirm {
        title: format!("Report {name} as spam?"),
        body: format!("{} Report Spam and Block also blocks {name}: they can't message or call you, and aren't told.", t.text),
        report: "Report Spam".into(),
        report_and_block: "Report Spam and Block".into(),
        danger: true,
    }
}

/// Delete for everyone's question: our own message (`ours`), or someone
/// else's (`author`'s), which we may delete as an admin of the chat's
/// Signal group. Both reach people on Signal's own app too.
pub fn delete_message_confirm(author: &str, ours: bool) -> Confirm {
    let body = if ours {
        "Are you sure you want to delete this message? It's deleted for everyone, including people on the regular Signal app.".to_string()
    } else {
        format!("Are you sure you want to delete this message from {author}? As an admin of this chat's Signal group you can delete anyone's message, and it's deleted for everyone, including people on the regular Signal app.")
    };
    ask("Delete Message".into(), body, "Delete", true)
}

/// Delete Channel's question, from its settings or menu.
pub fn delete_channel_confirm(name: &str) -> Confirm {
    ask(
        "Delete Channel".into(),
        format!("Are you sure you want to delete #{name}? This can't be undone. Everyone is taken out of its Signal group; messages stay only on devices that already have them."),
        "Delete Channel",
        true,
    )
}

/// Delete Category's question: its `channels` stay, as in Discord, at the
/// top of the list without a category.
pub fn delete_category_confirm(name: &str, channels: usize) -> Confirm {
    let what = match channels {
        0 => "It has no channels.".to_string(),
        1 => "Its channel stays, moved to the top of the list without a category.".to_string(),
        n => format!("Its {n} channels stay, moved to the top of the list without a category."),
    };
    ask("Delete Category".into(), format!("Are you sure you want to delete {name}? {what}"), "Delete Category", true)
}

/// Delete Role's question: who loses it (`holders`), and the channels
/// only it opens (`orphaned`, "#staff"), which only administrators see
/// after. The role editor carries it (`RoleDelete::confirm`).
pub fn delete_role_confirm(name: &str, holders: u32, orphaned: &[String]) -> Confirm {
    let who = match holders {
        0 => "Nobody will".to_string(),
        1 => "1 member will".to_string(),
        n => format!("{n} members will"),
    };
    let mut body = format!("Are you sure you want to delete the {name} role? {who} lose it. This can't be undone.");
    if !orphaned.is_empty() {
        body.push_str(&format!(" Only administrators will still see {}.", and_list(orphaned)));
    }
    ask("Delete Role".into(), body, "Delete Role", true)
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Removing a server's custom emoji: `:name:` stays in messages as text
/// (`emoji::segment` keeps names it doesn't know).
pub fn remove_emoji_confirm(name: &str) -> Confirm {
    ask(
        "Remove Emoji".into(),
        format!(":{name}: will stop working in messages and reactions here. Messages that used it show its name instead."),
        "Remove",
        true,
    )
}

/// Transfer Ownership's question: `name` becomes the owner of `server`.
/// Red, as Discord's: we give it up, and only they can give it back.
pub fn transfer_ownership_confirm(name: &str, server: &str) -> Confirm {
    ask(
        "Transfer Ownership".into(),
        format!("Make {name} the owner of {server}? They get full control of it, and only they can give it back. You stay a member, with your roles."),
        "Transfer Ownership",
        true,
    )
}

/// Ending our own poll early. Nothing is deleted (the results stay), so
/// its button isn't red.
pub fn end_poll_confirm() -> Confirm {
    ask("End Poll".into(), "End this poll now? Nobody can vote once it's closed, and everyone sees the final results.".into(), "End Poll", false)
}

/// Turning stories off, Signal's words: the stories we shared lately go.
pub fn stories_off_confirm() -> Confirm {
    ask(
        "Turn off stories?".into(),
        "You will no longer be able to share or view stories. Story updates you have recently shared will also be deleted.".into(),
        "Turn Off",
        true,
    )
}

/// Hiding `name`'s stories, Signal's words. Nothing is deleted.
pub fn hide_story_confirm(name: &str) -> Confirm {
    ask("Hide story?".into(), format!("New story updates from {name} won't appear at the top of the stories list anymore."), "Hide", false)
}

/// Deleting a story of ours, Signal's words: it goes for everyone.
pub fn delete_story_confirm() -> Confirm {
    ask("Delete this story?".into(), "It will also be deleted for everyone who received it.".into(), "Delete", true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocking_asks_with_a_red_button() {
        let q = block_confirm("Sam");
        assert_eq!((q.title.as_str(), q.action.as_str(), q.danger, q.reason), ("Block Sam?", "Block", true, None));
        assert!(q.body.starts_with("Sam won't be able to message or call you") && q.body.ends_with("They aren't told."), "{}", q.body);
    }

    #[test]
    fn a_requests_answers_ask_except_accept() {
        assert_eq!(request_confirm(RequestAnswer::Accept, "Sam"), None);
        assert_eq!(request_confirm(RequestAnswer::Block, "Sam"), Some(block_confirm("Sam")), "one question for blocking");
        let d = request_confirm(RequestAnswer::Delete, "Sam").unwrap();
        assert_eq!((d.title.as_str(), d.action.as_str()), ("Delete the request from Sam?", "Delete"));
        let bd = request_confirm(RequestAnswer::BlockAndDelete, "Sam").unwrap();
        assert_eq!((bd.title.as_str(), bd.action.as_str()), ("Block and delete Sam?", "Block & Delete"));
        for q in [d, bd, delete_chat_confirm("Sam")] {
            assert!(q.danger && q.reason.is_none(), "{q:?}");
        }
    }

    #[test]
    fn leaving_a_server_asks_as_discord_does() {
        let q = leave_server_confirm("Night Owls");
        assert_eq!((q.title.as_str(), q.action.as_str(), q.danger, q.reason), ("Leave 'Night Owls'", "Leave Server", true, None));
        assert!(q.body.starts_with("Are you sure you want to leave Night Owls? You'll leave every one of its Signal groups"), "{}", q.body);
        // A server not read yet.
        let q = leave_server_confirm(" ");
        assert_eq!(q.title, "Leave Server");
        assert!(q.body.starts_with("Are you sure you want to leave this server?"), "{}", q.body);
    }

    #[test]
    fn report_spam_says_what_signal_gets_then_what_blocking_adds() {
        let t = SpamTarget { who: "linus".into(), name: "Linus".into(), messages: 2, group: false, text: crate::report::spam_text("Linus", 2, false) };
        let q = report_spam_confirm(&t);
        assert_eq!(q.title, "Report Linus as spam?");
        assert!(q.body.starts_with(&t.text) && q.body.ends_with("Report Spam and Block also blocks Linus: they can't message or call you, and aren't told."), "{}", q.body);
        assert_eq!((q.report.as_str(), q.report_and_block.as_str(), q.danger), ("Report Spam", "Report Spam and Block", true));
    }

    #[test]
    fn deleting_ours_and_someone_elses() {
        let ours = delete_message_confirm("Ada", true);
        assert!(!ours.body.contains("Ada") && ours.body.contains("deleted for everyone"), "{}", ours.body);
        let theirs = delete_message_confirm("Linus", false);
        assert!(theirs.body.contains("this message from Linus") && theirs.body.contains("As an admin"), "{}", theirs.body);
        for q in [&ours, &theirs] {
            assert_eq!((q.title.as_str(), q.action.as_str(), q.danger), ("Delete Message", "Delete", true));
        }
    }

    #[test]
    fn a_category_counts_the_channels_that_stay() {
        let b = |n| delete_category_confirm("Voice", n).body;
        assert_eq!(b(0), "Are you sure you want to delete Voice? It has no channels.");
        assert_eq!(b(1), "Are you sure you want to delete Voice? Its channel stays, moved to the top of the list without a category.");
        assert_eq!(b(3), "Are you sure you want to delete Voice? Its 3 channels stay, moved to the top of the list without a category.");
    }

    #[test]
    fn a_role_names_who_loses_it_and_what_closes() {
        let q = delete_role_confirm("VIP", 2, &["#vip".into(), "#lounge".into(), "#den".into()]);
        assert_eq!(q.body, "Are you sure you want to delete the VIP role? 2 members will lose it. This can't be undone. Only administrators will still see #vip, #lounge and #den.");
        assert_eq!((q.title.as_str(), q.action.as_str()), ("Delete Role", "Delete Role"));
    }

    #[test]
    fn red_where_something_goes_or_is_given_up() {
        for q in [
            delete_channel_confirm("general"),
            delete_category_confirm("Voice", 2),
            delete_role_confirm("VIP", 0, &[]),
            remove_emoji_confirm("party"),
            transfer_ownership_confirm("Ada", "Night Owls"),
            stories_off_confirm(),
            delete_story_confirm(),
        ] {
            assert!(q.danger && q.reason.is_none(), "{q:?}");
        }
        // Nothing goes: the results stay; their stories stay, out of the way.
        assert!(!end_poll_confirm().danger && !hide_story_confirm("Ada").danger);
        assert_eq!(transfer_ownership_confirm("Ada", "Night Owls").body, "Make Ada the owner of Night Owls? They get full control of it, and only they can give it back. You stay a member, with your roles.");
        assert!(remove_emoji_confirm("party").body.starts_with(":party: will stop working"));
    }
}
