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

use serde::Serialize;

/// A channel's menu, for who manages channels (Permissions with Manage
/// Roles as well: overrides are manage_roles in core).
pub const EDIT_CHANNEL: &str = "Edit Channel";
pub const PERMISSIONS: &str = "Permissions";
pub const DELETE_CHANNEL: &str = "Delete Channel";

/// A category's menu, in Discord's order: Edit, Create Channel, then
/// Delete apart. Create Channel and Create Category are the server
/// menu's too, and their forms' titles.
pub const EDIT_CATEGORY: &str = "Edit Category";
pub const CREATE_CHANNEL: &str = "Create Channel";
pub const CREATE_CATEGORY: &str = "Create Category";
pub const DELETE_CATEGORY: &str = "Delete Category";
/// Edit Category's one box.
pub const CATEGORY_NAME: &str = "Category Name";

/// A member's menu and card.
pub const PROFILE: &str = "Profile";
pub const MESSAGE: &str = "Message";
pub const REMOVE_TIMEOUT: &str = "Remove Timeout";
pub const CHANGE_TIMEOUT: &str = "Change Timeout";
pub const TRANSFER_OWNERSHIP: &str = "Transfer Ownership";
/// Our own nickname, from the server menu or our own card.
pub const EDIT_SERVER_PROFILE: &str = "Edit Server Profile";
/// Someone else's.
pub const CHANGE_NICKNAME: &str = "Change Nickname";
/// The bots' user commands under a member's menu (Discord's Apps), the
/// word a message's menu uses for theirs.
pub use crate::chat_words::APPS;

/// The member list's crown.
pub const SERVER_OWNER: &str = "Server Owner";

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
        time_out: if timed_out { CHANGE_TIMEOUT.into() } else { format!("Time Out {name}") },
        remove_timeout: REMOVE_TIMEOUT.into(),
        kick: format!("Kick {name}"),
        ban: format!("Ban {name}"),
        nickname: if me { EDIT_SERVER_PROFILE } else { CHANGE_NICKNAME }.into(),
        transfer: TRANSFER_OWNERSHIP.into(),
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
        title: if me { EDIT_SERVER_PROFILE } else { CHANGE_NICKNAME }.into(),
        body: if me {
            format!("How you appear in {server}. Other servers and the regular Signal app keep showing your Signal name.")
        } else {
            format!("How {signal_name} appears to everyone in {server}.")
        },
        label: "Nickname".into(),
        hint: format!("Leave it empty to show the Signal name, {signal_name}."),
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
        NOT_STARTED
    } else {
        "Not seen on sigcord yet"
    }
}

const NOT_STARTED: &str = "Hasn’t started sigcord yet";

/// Which app someone uses, on their card and when picking whom to hand
/// the server to: the computer's three, in Signal's words for its own app.
/// [`sub_line`] says the same in the member list.
pub fn client_line(uses_client: bool, syncs: bool, would_have_heard: bool) -> &'static str {
    if uses_client {
        "Uses sigcord"
    } else if syncs {
        not_seen(would_have_heard)
    } else {
        "Uses the regular Signal app"
    }
}

/// The line under someone's name in the member list: their top role, and
/// [`client_line`] in short.
pub fn sub_line(role: Option<&str>, uses_client: bool, syncs: bool, would_have_heard: bool) -> String {
    let app = if uses_client {
        "sigcord"
    } else if syncs {
        not_seen(would_have_heard)
    } else {
        "Signal app"
    };
    match role {
        Some(r) => format!("{r} · {app}"),
        None => app.into(),
    }
}

/// "Timed out until Today at 2:05 PM", by their name in the list, on
/// their card and in their menu; None once it's over.
pub fn timed_out_line(until: crate::when::Local, now: crate::when::Local, clock24: bool) -> Option<String> {
    (until.ms > now.ms).then(|| format!("Timed out until {}", crate::when::when_label(until, now, clock24)))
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
        edit_channel: EDIT_CHANNEL,
        permissions: PERMISSIONS,
        delete_channel: DELETE_CHANNEL,
        edit_category: EDIT_CATEGORY,
        create_channel: CREATE_CHANNEL,
        create_category: CREATE_CATEGORY,
        delete_category: DELETE_CATEGORY,
        category_name: CATEGORY_NAME,
        profile: PROFILE,
        message: MESSAGE,
        transfer_ownership: TRANSFER_OWNERSHIP,
        edit_server_profile: EDIT_SERVER_PROFILE,
        apps: APPS,
        server_owner: SERVER_OWNER,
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
