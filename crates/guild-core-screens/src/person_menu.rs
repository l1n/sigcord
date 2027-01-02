//! A person's menu (see DESIGN.md, A person's menu): on the computer, a
//! right-click on them, wherever they are (the member list, a message's
//! name or picture, a mention, a 1:1 chat); on the phone, the sheet a long
//! press or a tap opens. Which rows, in which order, in which words, is
//! decided here for both; what a row opens is the app's.
//!
//! In a server they're Discord's. Outside one, only what makes sense
//! there: no roles, kicks or timeouts.

use crate::admin_view::MemberActions;
use crate::lang::{self, Word};
use crate::menu_words;
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// The row whose page is [`MemberActions::invite_to`], and its title.
pub const INVITE_TO_SERVER: Word = word!("Invite to Server", in "somebody's menu, and the title of what it opens: to one of yours");

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRow {
    /// What it does: "profile", "message", "introduce", "invite", "buzz",
    /// "share_location" (the map's share editor for them), "apps"
    /// (where the bots' user commands go, if there are any), "nickname",
    /// "transfer", "untimeout", "timeout", "kick", "ban", "report" or
    /// "block" (Unblock's too: `MemberActions::blocked`).
    pub key: String,
    pub label: String,
    /// Red.
    pub danger: bool,
    /// The first of its part of the menu: a line above it.
    pub first: bool,
}

/// A server someone can be invited to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteServer {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon_emoji: Option<String>,
}

/// How an invite went, once Signal's groups were asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invited {
    /// In, or on their way.
    Done,
    /// Signal couldn't add them directly, so it asks them (pending).
    Asked,
    /// On the server's list, but Signal took no change with them yet.
    NotYet,
    /// We may invite but not change the Signal groups: an owner's or
    /// admin's device does that.
    ByAnAdmin,
}

/// What an invite says, wherever it was clicked.
pub fn invited_notice(who: &str, server: &str, how: Invited) -> String {
    let done = tr!("Invited {name} to {server}.", name = who);
    let then = match how {
        Invited::Done => return done,
        Invited::Asked => tr!("Signal asks them first, so they're in once they accept.", in "after: Invited Ada to Night Owls.").into(),
        Invited::NotYet => tr!("Signal hasn't let them in yet: it may need {name} to message you first.", in "after: Invited Ada to Night Owls.", name = who),
        Invited::ByAnAdmin => tr!("They're in once an admin's sigcord is online to add them.", in "after: Invited Ada to Night Owls.").into(),
    };
    lang::sentences([done, then])
}

/// The rows for what `a` says we may do. Copy ID's, with Developer Mode,
/// come after them (`copy_items`).
pub fn rows(a: &MemberActions, in_server: bool) -> Vec<PersonRow> {
    let l = &a.labels;
    let red = |c: &Option<crate::admin_view::Confirm>| c.as_ref().is_some_and(|c| c.danger);
    let parts = [
        vec![
            (true, "profile", menu_words::PROFILE.text(), false),
            (!a.me, "message", menu_words::MESSAGE.text(), false),
            (a.introduce, "introduce", crate::new_group::words().introduce_to, false),
            (!a.invite_to.is_empty(), "invite", INVITE_TO_SERVER.text(), false),
        ],
        vec![
            (a.buzz, "buzz", crate::app_words::BUZZ.text(), false),
            (a.share_location.is_some(), "share_location", a.share_location.as_deref().unwrap_or_default(), false),
        ],
        vec![(in_server, "apps", menu_words::APPS.text(), false)],
        vec![(a.nickname, "nickname", l.nickname.as_str(), false), (a.transfer, "transfer", l.transfer.as_str(), false)],
        vec![
            (a.untimeout, "untimeout", l.remove_timeout.as_str(), false),
            (a.timeout, "timeout", l.time_out.as_str(), true),
            (a.kick, "kick", l.kick.as_str(), red(&a.kick_confirm)),
            (a.ban, "ban", l.ban.as_str(), red(&a.ban_confirm)),
        ],
        vec![
            (in_server && !a.me, "report", crate::report_words::REPORT.text(), true),
            (!a.me, "block", crate::dm_words::block_label(a.blocked), !a.blocked && crate::asks::block_confirm("").danger),
        ],
    ];
    parts
        .into_iter()
        .flat_map(|part| {
            let shown = part.into_iter().filter(|(on, ..)| *on);
            shown.enumerate().map(|(i, (_, key, label, danger))| PersonRow { key: key.into(), label: label.into(), danger, first: i == 0 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(a: &MemberActions, in_server: bool) -> String {
        rows(a, in_server).iter().map(|r| format!("{}{}", if r.first { "|" } else { "," }, r.key)).collect()
    }

    #[test]
    fn an_invite_says_how_it_went() {
        let said = |how| invited_notice("Ada", "Night Owls", how);
        assert_eq!(said(Invited::Done), "Invited Ada to Night Owls.");
        assert_eq!(said(Invited::Asked), "Invited Ada to Night Owls. Signal asks them first, so they're in once they accept.");
        assert!(said(Invited::NotYet).contains("hasn't let them in yet") && said(Invited::ByAnAdmin).contains("an admin's sigcord"));
    }

    #[test]
    fn rows_in_discords_order_and_only_what_makes_sense() {
        let all = MemberActions {
            introduce: true,
            invite_to: vec![InviteServer::default()],
            buzz: true,
            share_location: Some("Share Location…".into()),
            nickname: true,
            transfer: true,
            untimeout: true,
            timeout: true,
            kick: true,
            ban: true,
            ..Default::default()
        };
        assert_eq!(keys(&all, true), "|profile,message,introduce,invite|buzz,share_location|apps|nickname,transfer|untimeout,timeout,kick,ban|report,block");
        assert_eq!(keys(&MemberActions::default(), false), "|profile,message|block");
        assert_eq!(keys(&MemberActions { me: true, nickname: true, ..Default::default() }, true), "|profile|apps|nickname");
        // Block is red, Unblock isn't.
        let block = |blocked| rows(&MemberActions { blocked, ..Default::default() }, false).pop().map(|r| (r.label, r.danger)).unwrap();
        assert_eq!((block(false), block(true)), (("Block".into(), true), ("Unblock".into(), false)));
    }
}
