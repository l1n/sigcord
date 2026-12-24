//! The questions before something hard to undo, worded once for every
//! app: blocking someone, a message request's Block, Delete and Block &
//! Delete, deleting a chat, leaving a server, Report Spam, deleting a
//! message, a channel, a category or a role, removing an emoji, handing a
//! server over or deleting it (its name typed first), ending a poll,
//! turning stories off, hiding or deleting one, and in a plain Signal
//! group, leaving it, removing someone or an admin, and resetting its
//! link; in a server, unbanning, deleting a thread, cancelling or
//! deleting an event, ending a stage, resetting the invite link or
//! deleting an invite, deleting a webhook, removing a bot's commands,
//! stopping a follow and unfollowing an opt-in channel. Signal and Discord both ask before these; the button is red
//! where it deletes, removes, blocks or gives something up
//! (`Confirm::danger`).
//! The desktop calls these; the phone asks through `sg_pure` (each by its
//! name) or reads them on a view (a role's, `RoleDelete::confirm`).
//! Unblocking asks on neither app, so it has no question here.

use crate::admin_view::Confirm;
use crate::backend::RequestAnswer;
use crate::report::SpamTarget;
use serde::{Deserialize, Serialize};

/// Link Again's question, on the card that says older messages didn't come
/// or that Signal unlinked us.
pub fn link_again_confirm() -> Confirm {
    Confirm {
        title: "Link again?".into(),
        body: "sigcord unlinks itself from Signal and shows a new code to scan. Your messages, servers and settings here stay. When your phone asks, choose Transfer to bring your older messages over.".into(),
        action: "Link Again".into(),
        danger: false,
        reason: None,
    }
}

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

/// Leave Group's question, for a plain Signal group (its menu, its
/// settings, or /leave), in Signal's words. An empty `name` is "this
/// group".
pub fn leave_group_confirm(name: &str) -> Confirm {
    let name = match name.trim() {
        "" => "this group",
        n => n,
    };
    ask(
        "Leave group?".into(),
        format!("You'll leave {name} and stop getting its messages, on all your devices. You can only come back if someone adds you or you join through its link."),
        "Leave",
        true,
    )
}

/// Removing someone from a plain Signal group (its settings, or /kick):
/// they leave it on every Signal app.
pub fn remove_from_group_confirm(name: &str, group: &str) -> Confirm {
    ask(
        format!("Remove {name}?"),
        format!("Remove {name} from {group}? They stop getting its messages, on Signal's own apps too. An admin can add them back."),
        "Remove",
        true,
    )
}

/// Taking someone's admin powers in a plain Signal group: they stay in it.
pub fn remove_admin_confirm(name: &str) -> Confirm {
    ask(format!("Remove {name} as an admin?"), format!("{name} stays in the group, without an admin's powers."), "Remove as admin", true)
}

/// A plain Signal group's Reset link: the link given out so far stops
/// working.
pub fn reset_group_link_confirm() -> Confirm {
    ask(
        "Reset the group link?".into(),
        "Anyone who has the current link won't be able to join with it. The group gets a new link to share.".into(),
        "Reset link",
        true,
    )
}

/// A question whose red button works only with something typed first:
/// Delete Server's, where the owner types the server's name, as Discord
/// asks. The apps draw the box and check what's typed with
/// [`typed_matches`] (the phone through `sg_pure`), showing `wrong` under
/// the box until it does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeToConfirm {
    pub title: String,
    pub body: String,
    /// Above the box.
    pub label: String,
    /// What has to be typed.
    pub expect: String,
    /// Under the box when the button is pressed with anything else.
    pub wrong: String,
    pub action: String,
    pub danger: bool,
}

/// Delete Server's question, from Server Settings, the owner's alone:
/// Discord's words (its title, "This action cannot be undone", Enter
/// Server Name), then what deleting does to a server made of Signal
/// groups (see DESIGN.md, Deleting a server).
pub fn delete_server_confirm(name: &str) -> TypeToConfirm {
    TypeToConfirm {
        title: format!("Delete '{name}'"),
        body: format!(
            "Are you sure you want to delete {name}? This action cannot be undone. Everyone is taken out of its Signal groups and its invite link stops working. sigcord removes it and its messages from members' devices; people on the regular Signal app keep the messages they have."
        ),
        label: "Enter server name".into(),
        expect: name.into(),
        wrong: "You didn't enter the server name correctly".into(),
        action: "Delete Server".into(),
        danger: true,
    }
}

/// Whether what was typed is what a [`TypeToConfirm`] expects: the same
/// letters, case and all, spaces around them aside.
pub fn typed_matches(expect: &str, typed: &str) -> bool {
    let expect = expect.trim();
    !expect.is_empty() && typed.trim() == expect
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

// Questions each app once asked alone (the computer's Delete Thread,
// Cancel and Delete Event; the phone's Unban, End Stage, Reset link,
// Delete invite, Delete webhook, Remove commands, Stop following and
// Unfollow):
// now both ask them, in these words.

/// Unbanning someone from Server Settings → Bans. Nothing goes (they
/// aren't added back), so it isn't red.
pub fn unban_confirm(name: &str) -> Confirm {
    ask(format!("Unban {name}?"), format!("{name} can be invited back to the server again. Unbanning doesn't add them back."), "Unban", false)
}

/// Deleting a thread or forum post: its messages stay in the channel, as
/// the replies they are to Signal's apps.
pub fn delete_thread_confirm(name: &str) -> Confirm {
    ask("Delete Thread".into(), format!("Delete {name}? Its messages stay in the channel as plain replies."), "Delete Thread", true)
}

/// Cancelling a scheduled event: it stays in the list, marked
/// cancelled, so it isn't red (as ending a poll isn't).
pub fn cancel_event_confirm(name: &str) -> Confirm {
    ask("Cancel Event".into(), format!("Cancel {name}? It stays in the list, marked cancelled, so people know."), "Cancel Event", false)
}

/// Deleting a scheduled event: it goes for everyone.
pub fn delete_event_confirm(name: &str) -> Confirm {
    ask("Delete Event".into(), format!("Delete {name}? It's removed for everyone."), "Delete Event", true)
}

/// Ending a stage, from its call: everyone on it goes back to the
/// audience, and we leave the call, as Discord's End Stage disconnects
/// (we can only take ourselves out).
pub fn end_stage_confirm() -> Confirm {
    ask("End Stage".into(), "End the stage? Everyone on it goes back to the audience, and you leave the call.".into(), "End Stage", true)
}

/// A server's Reset link (Server Settings → Invites, or the invite
/// sheet): the link given out so far stops working, as a plain group's
/// ([`reset_group_link_confirm`]).
pub fn reset_invite_link_confirm() -> Confirm {
    ask(
        "Reset the invite link?".into(),
        "Anyone who has the current link won't be able to join with it. The server gets a new link to share.".into(),
        "Reset link",
        true,
    )
}

/// Deleting one of the invite codes carried inside the server's link.
pub fn delete_invite_confirm(code: &str) -> Confirm {
    ask(format!("Delete invite {code}?"), "Its link stops letting people straight in. The server's own link still lets them ask.".into(), "Delete", true)
}

/// Deleting a webhook: whatever posts to its URL gets an error.
pub fn delete_webhook_confirm(name: &str) -> Confirm {
    ask(format!("Delete {name}?"), "Its URL stops working. Anything still posting to it gets an error.".into(), "Delete", true)
}

/// Removing a bot's slash commands (`commands` of them) from the server.
pub fn remove_commands_confirm(name: &str, commands: usize) -> Confirm {
    let what = match commands {
        1 => "Its command".to_string(),
        n => format!("Its {n} commands"),
    };
    ask(format!("Remove {name}'s commands?"), format!("{what} won't be offered any more, and {name}'s app stops answering them here."), "Remove", true)
}

/// Unfollowing an opt-in channel: we leave its Signal group, and can
/// follow it again. Nothing is deleted, so it isn't red.
pub fn unfollow_channel_confirm(name: &str) -> Confirm {
    ask(format!("Unfollow #{name}?"), "You'll be removed from its Signal group. You can follow it again any time.".into(), "Unfollow", false)
}

/// Stopping a follow of `source` (another server's announcement channel)
/// into our `#target`.
pub fn stop_following_confirm(source: &str, target: &str) -> Confirm {
    ask("Stop following?".into(), format!("New posts from {source} stop coming into #{target}."), "Stop following", true)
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
    fn deleting_a_server_wants_its_name_typed() {
        let q = delete_server_confirm("Night Owls");
        assert_eq!((q.title.as_str(), q.action.as_str(), q.label.as_str(), q.expect.as_str(), q.danger), ("Delete 'Night Owls'", "Delete Server", "Enter server name", "Night Owls", true));
        assert!(q.body.starts_with("Are you sure you want to delete Night Owls? This action cannot be undone."), "{}", q.body);
        assert!(typed_matches("Night Owls", "Night Owls") && typed_matches("Night Owls", "  Night Owls "));
        for typed in ["night owls", "Night Owl", "", "Night  Owls"] {
            assert!(!typed_matches("Night Owls", typed), "{typed:?}");
        }
        assert!(!typed_matches(" ", " "), "an empty name matches nothing");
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
            leave_group_confirm("Family"),
            remove_from_group_confirm("Ada", "Family"),
            remove_admin_confirm("Ada"),
            reset_group_link_confirm(),
        ] {
            assert!(q.danger && q.reason.is_none(), "{q:?}");
        }
        // Nothing goes: the results stay; their stories stay, out of the way.
        assert!(!end_poll_confirm().danger && !hide_story_confirm("Ada").danger);
        assert_eq!(transfer_ownership_confirm("Ada", "Night Owls").body, "Make Ada the owner of Night Owls? They get full control of it, and only they can give it back. You stay a member, with your roles.");
        assert!(remove_emoji_confirm("party").body.starts_with(":party: will stop working"));
    }

    #[test]
    fn a_plain_groups_questions() {
        assert!(leave_group_confirm("Family").body.starts_with("You'll leave Family and"));
        assert!(leave_group_confirm(" ").body.starts_with("You'll leave this group and"));
        assert_eq!(remove_from_group_confirm("Ada", "Family").title, "Remove Ada?");
        assert!(remove_from_group_confirm("Ada", "Family").body.starts_with("Remove Ada from Family?"));
        assert_eq!(remove_admin_confirm("Ada").action, "Remove as admin");
        assert_eq!(reset_group_link_confirm().action, "Reset link");
    }

    #[test]
    fn questions_once_asked_on_one_app() {
        // Red where something goes for everyone; not where it stays
        // (a cancelled event) or nothing is taken (an unban).
        for q in [
            delete_thread_confirm("Plans"),
            delete_event_confirm("Movie night"),
            end_stage_confirm(),
            reset_invite_link_confirm(),
            delete_invite_confirm("owls"),
            delete_webhook_confirm("Deploys"),
            remove_commands_confirm("Weatherbot", 2),
            stop_following_confirm("News #updates", "general"),
        ] {
            assert!(q.danger && q.reason.is_none(), "{q:?}");
        }
        assert!(!unban_confirm("Linus").danger && !cancel_event_confirm("Movie night").danger && !unfollow_channel_confirm("lfg").danger);
        assert_eq!(unfollow_channel_confirm("lfg").title, "Unfollow #lfg?");
        assert_eq!(unban_confirm("Linus").title, "Unban Linus?");
        assert_eq!(delete_thread_confirm("Plans").body, "Delete Plans? Its messages stay in the channel as plain replies.");
        assert_eq!(remove_commands_confirm("Weatherbot", 1).body, "Its command won't be offered any more, and Weatherbot's app stops answering them here.");
        assert!(remove_commands_confirm("Weatherbot", 3).body.starts_with("Its 3 commands"));
        assert_eq!(stop_following_confirm("News #updates", "general").body, "New posts from News #updates stop coming into #general.");
    }
}
