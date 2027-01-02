//! The words of a channel's, a category's and a member's menus, and of the
//! member list (see DESIGN.md, Shared logic). Each app wrote its own and
//! they differed: the computer's menus in Discord's Title Case, the
//! phone's sheets in sentence case ("Edit channel", "Rename category",
//! "Server owner"); a member's rows named them on the phone ("Kick Ada")
//! and not on the computer ("Kick"); "Set nickname" and "Change nickname"
//! on the phone where the computer said "Nickname" and "Edit Server
//! Profile"; Transfer Ownership "to Ada" on the phone; and the app someone
//! uses was "the official Signal app" on the phone, which also never said
//! someone hadn't started sigcord yet. Discord's words and casing, its
//! context menu's ("Kick Ada", "Ban Ada", "Change Nickname", "Edit Server
//! Profile" for ourselves).

use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

/// A channel's menu, for who manages channels (Permissions with Manage
/// Roles as well: overrides are manage_roles in core).
pub const EDIT_CHANNEL: Word = word!("Edit Channel", in "a channel's menu, and the title of what it opens");
pub const PERMISSIONS: Word = word!("Permissions", in "a channel's menu: who may do what in it");
pub const DELETE_CHANNEL: Word = word!("Delete Channel", in "a channel's menu");

/// A category's menu, in Discord's order: Edit, Create Channel, then
/// Delete apart. Create Channel and Create Category are the server
/// menu's too, and their forms' titles.
pub const EDIT_CATEGORY: Word = word!("Edit Category", in "a category's menu, and the title of what it opens");
pub const CREATE_CHANNEL: Word = word!("Create Channel", in "a menu, and the title of its form");
pub const CREATE_CATEGORY: Word = word!("Create Category", in "a menu, and the title of its form");
pub const DELETE_CATEGORY: Word = word!("Delete Category", in "a category's menu");
/// Edit Category's one box.
pub const CATEGORY_NAME: Word = word!("Category Name", in "over the box where a category is given its name");

/// A member's menu and card.
pub const PROFILE: Word = word!("Profile", in "somebody's menu: opens who they are");
pub const MESSAGE: Word = word!("Message", in "somebody's menu: opens your chat with them");
pub const REMOVE_TIMEOUT: Word = word!("Remove Timeout", in "somebody's menu: they can write again");
pub const CHANGE_TIMEOUT: Word = word!("Change Timeout", in "somebody's menu: for how long they can't write");
pub const TRANSFER_OWNERSHIP: Word = word!("Transfer Ownership", in "somebody's menu: makes them the server's owner");
/// Our own nickname, from the server menu or our own card.
pub const EDIT_SERVER_PROFILE: Word = word!("Edit Server Profile", in "a menu, and the title of what it opens: your name in this server");
/// Someone else's.
pub const CHANGE_NICKNAME: Word = word!("Change Nickname", in "somebody's menu, and the title of what it opens: their name in this server");
/// The bots' user commands under a member's menu (Discord's Apps), the
/// word a message's menu uses for theirs.
pub use crate::chat_words::APPS;

/// The member list's crown.
pub const SERVER_OWNER: Word = word!("Server Owner", in "said of the crown beside somebody's name");

/// A member's rows that name them, or change with their state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct MemberLabels {
    /// "Time Out Ada", or "Change Timeout" while they're timed out.
    pub time_out: String,
    pub remove_timeout: String,
    pub kick: String,
    pub ban: String,
    /// "Edit Server Profile" for ourselves, "Change Nickname" for others.
    pub nickname: String,
    pub transfer: String,
}

/// `name`: theirs as the apps show it; `me`: it's us; `timed_out`: they
/// are now.
pub fn member_labels(name: &str, me: bool, timed_out: bool) -> MemberLabels {
    MemberLabels {
        time_out: if timed_out { CHANGE_TIMEOUT.text().into() } else { tr!("Time Out {name}", in "somebody's menu: they can't write for a while") },
        remove_timeout: REMOVE_TIMEOUT.text().into(),
        kick: tr!("Kick {name}", in "somebody's menu: takes them out of the server; they can come back"),
        ban: tr!("Ban {name}", in "somebody's menu: takes them out of the server; they can't come back"),
        nickname: if me { EDIT_SERVER_PROFILE } else { CHANGE_NICKNAME }.text().into(),
        transfer: TRANSFER_OWNERSHIP.text().into(),
    }
}

/// The nickname form: its title, what it changes, its box, and what's in
/// it. The phone's put their name as shown in the box, so saving it
/// unchanged made their Signal name a nickname; the box holds the
/// nickname only, with the Signal name as its placeholder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct NicknameForm {
    pub title: String,
    pub body: String,
    pub label: String,
    /// Under the box: an empty one shows the Signal name.
    pub hint: String,
    /// Their nickname here, or "".
    pub current: String,
    /// Their Signal name, which an empty box leaves.
    pub placeholder: String,
}

/// `me`: our own; `server`: its name; `signal_name`: theirs on Signal;
/// `current`: their nickname here, if any.
pub fn nickname_form(me: bool, server: &str, signal_name: &str, current: Option<&str>) -> NicknameForm {
    NicknameForm {
        title: if me { EDIT_SERVER_PROFILE } else { CHANGE_NICKNAME }.text().into(),
        body: if me {
            tr!("How you appear in {server}. Other servers and the regular Signal app keep showing your Signal name.")
        } else {
            tr!("How {name} appears to everyone in {server}.", name = signal_name)
        },
        label: tr!("Nickname", in "over the box for somebody's name in this server").into(),
        hint: tr!("Leave it empty to show the Signal name, {name}.", in "under the box for somebody's name in this server", name = signal_name),
        current: current.unwrap_or_default().into(),
        placeholder: signal_name.into(),
    }
}

/// Someone who syncs, but whom we haven't seen run sigcord: they may just
/// not have checked in, so it doesn't say they use the Signal app.
/// `would_have_heard`: they'd have said hello to this device, had they
/// started. A device linked since doesn't know.
fn not_seen(would_have_heard: bool) -> &'static str {
    if would_have_heard {
        tr!("Hasn’t started sigcord yet", in "about somebody who was added to it")
    } else {
        tr!("Not seen on sigcord yet", in "about somebody who may not have started it")
    }
}

/// Which app someone uses, on their card and when picking whom to hand
/// the server to: the computer's three, in Signal's words for its own app.
/// [`sub_line`] says the same in the member list.
pub fn client_line(uses_client: bool, syncs: bool, would_have_heard: bool) -> &'static str {
    if uses_client {
        tr!("Uses sigcord", in "about somebody")
    } else if syncs {
        not_seen(would_have_heard)
    } else {
        tr!("Uses the regular Signal app", in "about somebody")
    }
}

/// The line under someone's name in the member list: their top role, and
/// [`client_line`] in short.
pub fn sub_line(role: Option<&str>, uses_client: bool, syncs: bool, would_have_heard: bool) -> String {
    let app = if uses_client {
        // Not translated: a name.
        "sigcord"
    } else if syncs {
        not_seen(would_have_heard)
    } else {
        tr!("Signal app", in "what someone uses, beside their role in the member list")
    };
    lang::facts([role.unwrap_or_default(), app])
}

/// "Timed out until Today at 2:05 PM", by their name in the list, on
/// their card and in their menu; None once it's over.
pub fn timed_out_line(until: crate::when::Local, now: crate::when::Local, clock24: bool) -> Option<String> {
    (until.ms > now.ms).then(|| tr!("Timed out until {when}", in "about somebody: they can't write until then", when = crate::when::when_label(until, now, clock24)))
}

/// A member's menu lists the bots' user commands (Apps) in a server,
/// where the open channel takes our messages: the command goes there. On
/// ourselves too, as Discord's; the phone left us out.
pub fn apps_shown(in_server: bool, can_send: bool) -> bool {
    in_server && can_send
}

/// The words above, for the phone (`sg_pure`'s `menu_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub edit_channel: &'static str,
    pub permissions: &'static str,
    pub delete_channel: &'static str,
    pub edit_category: &'static str,
    pub create_channel: &'static str,
    pub create_category: &'static str,
    pub delete_category: &'static str,
    pub category_name: &'static str,
    pub profile: &'static str,
    pub message: &'static str,
    pub transfer_ownership: &'static str,
    pub edit_server_profile: &'static str,
    pub apps: &'static str,
    pub server_owner: &'static str,
}

pub fn words() -> Words {
    Words {
        edit_channel: EDIT_CHANNEL.text(),
        permissions: PERMISSIONS.text(),
        delete_channel: DELETE_CHANNEL.text(),
        edit_category: EDIT_CATEGORY.text(),
        create_channel: CREATE_CHANNEL.text(),
        create_category: CREATE_CATEGORY.text(),
        delete_category: DELETE_CATEGORY.text(),
        category_name: CATEGORY_NAME.text(),
        profile: PROFILE.text(),
        message: MESSAGE.text(),
        transfer_ownership: TRANSFER_OWNERSHIP.text(),
        edit_server_profile: EDIT_SERVER_PROFILE.text(),
        apps: APPS.text(),
        server_owner: SERVER_OWNER.text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::Local;

    #[test]
    fn a_members_rows_name_them_as_discords() {
        let l = member_labels("Ada", false, false);
        assert_eq!((l.kick.as_str(), l.ban.as_str(), l.time_out.as_str()), ("Kick Ada", "Ban Ada", "Time Out Ada"));
        assert_eq!((l.nickname.as_str(), l.transfer.as_str(), l.remove_timeout.as_str()), ("Change Nickname", "Transfer Ownership", "Remove Timeout"));
        assert_eq!(member_labels("Ada", false, true).time_out, "Change Timeout");
        assert_eq!(member_labels("Me", true, false).nickname, "Edit Server Profile");
    }

    #[test]
    fn the_nickname_form_holds_the_nickname_only() {
        let f = nickname_form(false, "Night Owls", "Ada Lovelace", None);
        assert_eq!((f.title.as_str(), f.current.as_str(), f.placeholder.as_str()), ("Change Nickname", "", "Ada Lovelace"));
        assert_eq!(f.body, "How Ada Lovelace appears to everyone in Night Owls.");
        let f = nickname_form(true, "Night Owls", "Me", Some("Owl"));
        assert_eq!((f.title.as_str(), f.current.as_str()), ("Edit Server Profile", "Owl"));
        assert!(f.body.starts_with("How you appear in Night Owls."), "{}", f.body);
    }

    #[test]
    fn which_app_they_use() {
        assert_eq!(client_line(false, true, true), "Hasn’t started sigcord yet");
        assert_eq!(client_line(false, true, false), "Not seen on sigcord yet");
        for heard in [true, false] {
            assert_eq!(client_line(true, true, heard), "Uses sigcord");
            assert_eq!(client_line(false, false, heard), "Uses the regular Signal app");
            assert_eq!(sub_line(None, true, true, heard), "sigcord");
            assert_eq!(sub_line(None, false, true, heard), client_line(false, true, heard));
            assert_eq!(sub_line(None, false, false, heard), "Signal app");
            assert_eq!(sub_line(Some("Moderator"), true, false, heard), "Moderator · sigcord");
        }
        assert_eq!(sub_line(Some("Moderator"), false, true, true), "Moderator · Hasn’t started sigcord yet");
    }

    #[test]
    fn a_timeout_over_says_nothing() {
        let now = Local::new(1_765_000_000_000, 0);
        assert_eq!(timed_out_line(Local::new(now.ms, 0), now, false), None);
        assert_eq!(timed_out_line(Local::new(now.ms - 1, 0), now, false), None);
        let line = timed_out_line(Local::new(now.ms + 3_600_000, 0), now, false).unwrap();
        assert!(line.starts_with("Timed out until "), "{line}");
    }

    #[test]
    fn apps_in_a_server_where_we_may_send() {
        assert!(apps_shown(true, true));
        assert!(!apps_shown(false, true), "Home has no bots' user commands");
        assert!(!apps_shown(true, false), "the command would go nowhere");
    }

    #[test]
    fn discords_casing() {
        let w = words();
        assert_eq!((w.edit_channel, w.delete_channel, w.edit_category, w.delete_category), ("Edit Channel", "Delete Channel", "Edit Category", "Delete Category"));
        assert_eq!((w.create_channel, w.create_category, w.server_owner), ("Create Channel", "Create Category", "Server Owner"));
    }
}
