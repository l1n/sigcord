//! Plain Signal groups (the ones outside servers, under Home), managed as
//! Signal's own apps do: who's in it and who's an admin, the group link and
//! whether joining through it waits for an admin, requests to join, the
//! name, description and photo, and who may edit those or add people (see
//! DESIGN.md, Plain Signal groups).
//!
//! Signal's rules for who may do what live here once. The client checks
//! them before asking the backend, so the apps offer only what Signal
//! would allow and say why not in plain words, and the mock network
//! applies them as Signal's group server does.

use crate::confirm::Confirm;
use crate::backend::{GroupChange, GroupInfo, WhoMay};
use crate::ids::Aci;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// Why Signal's group server would refuse `who` making `change` to the
/// group as it is (None: it would take it). Checked against what's left to
/// do, as Signal's apps send only that.
pub fn refusal(info: &GroupInfo, who: &Aci, change: &GroupChange) -> Option<&'static str> {
    if info.ended {
        return Some(ENDED.text());
    }
    if !info.members.contains(who) {
        return Some(tr!("You're not in this group."));
    }
    let admin = info.admins.contains(who);
    if admin {
        return None;
    }
    let approving = change.add_members.iter().any(|a| info.requesting.contains(a));
    if approving || change.remove_members.iter().any(|a| info.requesting.contains(a)) {
        return Some(tr!("Only admins can approve or deny requests to join."));
    }
    if !change.add_members.is_empty() && info.access.members == WhoMay::Admins {
        return Some(tr!("Only admins can add people to this group."));
    }
    if !change.remove_members.is_empty() {
        return Some(tr!("Only admins can remove people from this group."));
    }
    if !change.make_admin.is_empty() || !change.revoke_admin.is_empty() {
        return Some(tr!("Only admins can make or remove admins."));
    }
    let details = change.title.is_some() || change.description.is_some() || change.avatar.is_some();
    if details && info.access.details == WhoMay::Admins {
        return Some(DETAILS_BY_ADMINS.text());
    }
    if change.invite_link.is_some() || change.reset_invite_link || change.link_approval.is_some() {
        return Some(tr!("Only admins can change the group link."));
    }
    if change.announcement_only.is_some() || change.details_access.is_some() || change.members_access.is_some() {
        return Some(tr!("Only admins can change what members may do."));
    }
    None
}

/// Who may change a group's name, description and photo, where only admins do.
pub const DETAILS_BY_ADMINS: Word = word!("Only admins can change this group's name, description or photo.");

/// An admin ended it (docs/design/ended-groups.md).
pub const ENDED: Word = word!("This group has ended.", in "a Signal group");

/// The longest group name Signal takes, in characters.
pub const TITLE_MAX: usize = 32;

/// A group's name as it's sent, or why it can't be.
pub fn title_ok(title: &str) -> Result<String, &'static str> {
    let t = title.trim();
    match t.chars().count() {
        0 => Err(tr!("A group needs a name.")),
        n if n > TITLE_MAX => Err(tr!("A group's name can be at most 32 characters.")),
        _ => Ok(t.into()),
    }
}

/// What we may do in a plain group, by Signal's rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Powers {
    pub admin: bool,
    /// Change the name, description and photo.
    pub edit_details: bool,
    /// Add people.
    pub add: bool,
}

pub fn powers(info: &GroupInfo, me: &Aci) -> Powers {
    // Nobody changes one that has ended.
    let member = !info.ended && info.members.contains(me);
    let admin = member && info.admins.contains(me);
    let may = |w: WhoMay| admin || (member && w == WhoMay::Members);
    Powers { admin, edit_details: may(info.access.details), add: may(info.access.members) }
}

/// Signal's group permissions, as its settings list them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// "Add members".
    AddMembers,
    /// "Edit group info".
    EditDetails,
    /// "Send messages" (Signal's announcement-only groups).
    SendMessages,
}

impl Permission {
    pub const ALL: [Permission; 3] = [Permission::AddMembers, Permission::EditDetails, Permission::SendMessages];

    /// The one a [`PermissionView`]'s `key` names.
    pub fn by_key(key: &str) -> Option<Permission> {
        Permission::ALL.into_iter().find(|p| p.key() == key)
    }

    pub fn key(self) -> &'static str {
        match self {
            Permission::AddMembers => "add_members",
            Permission::EditDetails => "edit_details",
            Permission::SendMessages => "send_messages",
        }
    }

    /// The change that sets it to `who`.
    pub fn change(self, who: WhoMay) -> GroupChange {
        match self {
            Permission::AddMembers => GroupChange { members_access: Some(who), ..Default::default() },
            Permission::EditDetails => GroupChange { details_access: Some(who), ..Default::default() },
            Permission::SendMessages => GroupChange { announcement_only: Some(who == WhoMay::Admins), ..Default::default() },
        }
    }

    pub fn of(self, info: &GroupInfo) -> WhoMay {
        match self {
            Permission::AddMembers => info.access.members,
            Permission::EditDetails => info.access.details,
            Permission::SendMessages if info.announcement_only => WhoMay::Admins,
            Permission::SendMessages => WhoMay::Members,
        }
    }

    fn words(self) -> (&'static str, &'static str) {
        match self {
            Permission::AddMembers => (tr!("Add members", in "what members of a Signal group may be allowed"), tr!("Who can add people to this group.")),
            Permission::EditDetails => (tr!("Edit group info", in "what members of a Signal group may be allowed"), tr!("Who can change this group's name, description and photo.")),
            Permission::SendMessages => (tr!("Send messages", in "what members of a Signal group may be allowed"), tr!("Who can send messages in this group.")),
        }
    }
}

/// A plain group's own rows, in its chat's menu and header: Invite people
/// (where `powers.add` says), Copy group link (where its link is on) and
/// Group settings, in Signal's words and casing (it's Signal's group). The
/// computer's menu said "Group settings…"; one copy now, as the phone's.
pub const INVITE_PEOPLE: Word = word!("Invite people", in "a Signal group's menu, and a button");
pub const COPY_GROUP_LINK: Word = word!("Copy group link", in "a Signal group's menu");
pub const GROUP_SETTINGS: Word = word!("Group settings", in "a Signal group's menu, and the title of what it opens");

/// The rows above, for the phone (`sg_pure`'s `plain_group_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub invite_people: &'static str,
    pub copy_group_link: &'static str,
    pub group_settings: &'static str,
}

pub fn words() -> Words {
    Words { invite_people: INVITE_PEOPLE.text(), copy_group_link: COPY_GROUP_LINK.text(), group_settings: GROUP_SETTINGS.text() }
}

/// Signal's words for a permission's setting.
pub fn who_may_label(w: WhoMay) -> &'static str {
    match w {
        WhoMay::Members => tr!("All members", in "who may do something in a Signal group"),
        WhoMay::Admins => tr!("Only admins", in "who may do something in a Signal group"),
    }
}

/// A plain group's settings, as both apps draw them: its details, people,
/// link and permissions, with what we may do to each and the questions
/// before the hard-to-undo ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlainGroupView {
    /// Base64 Signal group id.
    pub group: String,
    pub title: String,
    pub description: String,
    /// The photo's key ("" for none): it changes when the photo does.
    pub photo: String,
    /// "4 members"; over that, that the group has ended.
    pub member_line: String,
    pub powers: Powers,
    /// Members: us first, then admins, then the rest, by name.
    pub members: Vec<GroupMemberView>,
    /// Invited and not yet in.
    pub invited: Vec<GroupMemberView>,
    /// Asking to join through the link, for an admin to approve or deny.
    pub requesting: Vec<GroupMemberView>,
    pub link: GroupLinkView,
    pub permissions: Vec<PermissionView>,
    /// Leave's question.
    pub leave: Confirm,
    /// Why we can't leave yet ("" if we can): the group's only admin must
    /// make someone else one first, as in Signal.
    pub leave_first: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GroupMemberView {
    pub aci: String,
    pub name: String,
    pub admin: bool,
    pub me: bool,
    pub can_remove: bool,
    pub can_make_admin: bool,
    pub can_remove_admin: bool,
    /// Remove's question (for a member; an invite or a request goes without
    /// one, as in Signal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove: Option<Confirm>,
    /// Remove as admin's question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove_admin: Option<Confirm>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GroupLinkView {
    pub on: bool,
    /// Joining through it waits for an admin.
    pub approval: bool,
    /// The link, while it's on and we may share it ("" otherwise).
    pub url: String,
    /// Only admins turn it on or off, set approval and reset it.
    pub can_change: bool,
    /// "Off", "On", "On · an admin approves new members".
    pub line: String,
    pub reset: Confirm,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PermissionView {
    pub key: String,
    pub title: String,
    pub description: String,
    /// "members" or "admins".
    pub value: String,
    /// "All members" or "Only admins".
    pub label: String,
    pub can_change: bool,
    /// What to pick from, in Signal's order, with `value`'s on. Both
    /// apps wrote the two words themselves.
    #[serde(default)]
    pub choices: Vec<WhoMayChoice>,
}

/// One of a permission's answers: core's value, Signal's words for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WhoMayChoice {
    /// "members" or "admins".
    pub value: String,
    pub label: String,
    pub on: bool,
}

/// A permission's answers, `now`'s on.
pub fn who_may_choices(now: WhoMay) -> Vec<WhoMayChoice> {
    [(WhoMay::Members, "members"), (WhoMay::Admins, "admins")]
        .into_iter()
        .map(|(w, value)| WhoMayChoice { value: value.into(), label: who_may_label(w).into(), on: w == now })
        .collect()
}

/// The settings view of `info` for `me`; `name_of` names people.
pub fn view(info: &GroupInfo, me: &Aci, name_of: &dyn Fn(&Aci) -> String) -> PlainGroupView {
    let p = powers(info, me);
    let group = info.title.trim();
    let group = if group.is_empty() { tr!("this group", in "in place of the name of a group that has none: Remove Ada from this group?") } else { group };
    let person = |a: &Aci, admin: bool, full: bool| {
        let name = name_of(a);
        let mine = a == me;
        GroupMemberView {
            aci: a.0.clone(),
            name: name.clone(),
            admin,
            me: mine,
            can_remove: p.admin && !mine,
            can_make_admin: p.admin && full && !admin,
            can_remove_admin: p.admin && full && admin && !mine,
            remove: (p.admin && full && !mine).then(|| crate::asks::remove_from_group_confirm(&name, group)),
            remove_admin: (p.admin && full && admin && !mine).then(|| crate::asks::remove_admin_confirm(&name)),
        }
    };
    let mut members: Vec<GroupMemberView> = info.members.iter().map(|a| person(a, info.admins.contains(a), true)).collect();
    members.sort_by_key(|m| (!m.me, !m.admin, m.name.to_lowercase()));
    let sorted = |set: &std::collections::BTreeSet<Aci>| {
        let mut v: Vec<GroupMemberView> = set.iter().map(|a| person(a, false, false)).collect();
        v.sort_by_key(|m| m.name.to_lowercase());
        v
    };
    let link = info.invite_link.as_ref();
    let shareable = link.is_some() && (p.admin || p.add);
    let n = info.members.len();
    let on = tr!("On", in "a group's link");
    let only_admin = p.admin && info.admins.len() == 1 && n > 1;
    PlainGroupView {
        group: info.group.id.to_base64(),
        title: info.title.clone(),
        description: info.description.clone(),
        photo: info.avatar.clone(),
        member_line: {
            let people = tr_n!(n, "1 member", "{n} members");
            if info.ended { lang::sentences([ENDED.text(), &people]) } else { people }
        },
        powers: p,
        members,
        invited: sorted(&info.pending),
        requesting: if p.admin { sorted(&info.requesting) } else { vec![] },
        link: GroupLinkView {
            on: link.is_some(),
            approval: link.is_some_and(|l| l.approval),
            url: link.filter(|_| shareable).map(|l| l.url.clone()).unwrap_or_default(),
            can_change: p.admin,
            line: match link {
                None => tr!("Off", in "a group's link").into(),
                Some(l) if l.approval => lang::facts([on, tr!("an admin approves new members", in "a group's link that is on")]),
                Some(_) => on.into(),
            },
            reset: crate::asks::reset_group_link_confirm(),
        },
        permissions: Permission::ALL
            .iter()
            .map(|&k| {
                let (title, description) = k.words();
                let w = k.of(info);
                PermissionView {
                    key: k.key().into(),
                    title: title.into(),
                    description: description.into(),
                    value: if w == WhoMay::Members { "members".into() } else { "admins".into() },
                    label: who_may_label(w).into(),
                    can_change: p.admin,
                    choices: who_may_choices(w),
                }
            })
            .collect(),
        leave: crate::asks::leave_group_confirm(&info.title),
        leave_first: if only_admin { tr!("You're this group's only admin. Make someone else an admin first, then leave.").into() } else { String::new() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{GroupAccess, GroupLink};
    use crate::ids::{GroupId, GroupRef};

    fn a(s: &str) -> Aci {
        Aci(s.into())
    }

    fn info() -> GroupInfo {
        GroupInfo {
            group: GroupRef { id: GroupId([3; 32]), master_key: None },
            title: "Family".into(),
            description: String::new(),
            members: [a("me"), a("ada"), a("bo")].into(),
            admins: [a("ada")].into(),
            announcement_only: false,
            pending: [a("inv")].into(),
            requesting: [a("asks")].into(),
            invite_link: Some(GroupLink { url: "https://signal.group/#x".into(), approval: true }),
            disappearing_timer: None,
            access: GroupAccess { details: WhoMay::Members, members: WhoMay::Admins },
            avatar: String::new(),
            ended: false,
        }
    }

    fn name(x: &Aci) -> String {
        let mut c = x.0.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    }

    #[test]
    fn signal_refuses_what_only_admins_may_do() {
        let g = info();
        let add = GroupChange { add_members: vec![a("zed")], ..Default::default() };
        assert_eq!(refusal(&g, &a("me"), &add), Some("Only admins can add people to this group."));
        assert_eq!(refusal(&g, &a("ada"), &add), None);
        let mut open = g.clone();
        open.access.members = WhoMay::Members;
        assert_eq!(refusal(&open, &a("me"), &add), None, "all members may add");
        let approve = GroupChange { add_members: vec![a("asks")], ..Default::default() };
        assert_eq!(refusal(&open, &a("me"), &approve), Some("Only admins can approve or deny requests to join."));
        let rename = GroupChange { title: Some("Fam".into()), ..Default::default() };
        assert_eq!(refusal(&g, &a("me"), &rename), None, "all members may edit details");
        let mut closed = g.clone();
        closed.access.details = WhoMay::Admins;
        assert!(refusal(&closed, &a("me"), &rename).unwrap().contains("name, description or photo"));
        for c in [
            GroupChange { remove_members: vec![a("bo")], ..Default::default() },
            GroupChange { make_admin: vec![a("bo")], ..Default::default() },
            GroupChange { reset_invite_link: true, ..Default::default() },
            GroupChange { link_approval: Some(false), ..Default::default() },
            GroupChange { members_access: Some(WhoMay::Members), ..Default::default() },
            GroupChange { announcement_only: Some(true), ..Default::default() },
        ] {
            assert!(refusal(&g, &a("me"), &c).is_some_and(|w| w.starts_with("Only admins")), "{c:?}");
            assert_eq!(refusal(&g, &a("ada"), &c), None);
        }
        assert_eq!(refusal(&g, &a("stranger"), &rename), Some("You're not in this group."));
    }

    #[test]
    fn the_view_says_what_we_may_do() {
        let g = info();
        let v = view(&g, &a("me"), &name);
        for (p, k) in v.permissions.iter().zip(Permission::ALL) {
            assert_eq!((Permission::by_key(&p.key), serde_json::to_value(k).unwrap()), (Some(k), serde_json::json!(p.key)), "the key is serde's");
        }
        assert_eq!(v.member_line, "3 members");
        assert_eq!(v.powers, Powers { admin: false, edit_details: true, add: false });
        assert_eq!(v.members.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Me", "Ada", "Bo"], "us, then admins, then the rest");
        assert!(v.members.iter().all(|m| !m.can_remove && !m.can_make_admin && m.remove.is_none()));
        assert!(v.requesting.is_empty(), "only admins see requests");
        assert_eq!((v.link.on, v.link.approval, v.link.url.as_str(), v.link.can_change), (true, true, "", false), "no link to share for someone who may not add people");
        assert_eq!(v.link.line, "On · an admin approves new members");
        assert_eq!(v.permissions.iter().map(|p| (p.key.as_str(), p.label.as_str())).collect::<Vec<_>>(), [("add_members", "Only admins"), ("edit_details", "All members"), ("send_messages", "All members")]);
        assert!(v.leave_first.is_empty());
        let picks = |p: &PermissionView| p.choices.iter().map(|c| (c.label.clone(), c.on)).collect::<Vec<_>>();
        assert_eq!(picks(&v.permissions[0]), [("All members".to_string(), false), ("Only admins".to_string(), true)], "Signal's two answers, the one set on");
        assert_eq!(picks(&v.permissions[1]), [("All members".to_string(), true), ("Only admins".to_string(), false)]);

        let v = view(&g, &a("ada"), &name);
        assert!(v.powers.admin && v.link.can_change && v.link.url.starts_with("https://signal.group/"));
        let bo = v.members.iter().find(|m| m.aci == "bo").unwrap();
        assert!(bo.can_remove && bo.can_make_admin && !bo.can_remove_admin);
        assert_eq!(bo.remove.as_ref().unwrap().title, "Remove Bo?");
        let me = v.members.iter().find(|m| m.me).unwrap();
        assert!(!me.can_remove && !me.can_remove_admin, "not ourselves");
        assert_eq!(v.requesting.len(), 1);
        assert!(v.invited[0].can_remove && v.invited[0].remove.is_none());
        assert_eq!(v.leave_first, "You're this group's only admin. Make someone else an admin first, then leave.");
    }
}
