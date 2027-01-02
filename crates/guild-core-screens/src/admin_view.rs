//! What we may do in a server, and the admin screens' words, decided once
//! here so the desktop and the phone draw the same answer (see
//! docs/design/shared-logic.md). Each permission rule is the one
//! `Manifest::validate_update` enforces, so neither app offers what core
//! would refuse, nor hides what it would allow.
//!
//! The functions read a manifest and who we are; `client/admin_view.rs`
//! gives them to the apps, and `views.rs` carries `Can` and `ServerCaps` on
//! the channel tree.

use crate::backend::Contact;
use crate::ids::*;
use crate::manifest::*;
use crate::template::Template;
use crate::lang::{bold, Line, Word};
use crate::when::Local;
use crate::{lang, tr, tr_n, word};
pub use crate::confirm::Confirm;
pub use crate::manifest::ROLE_COLORS;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

// ------------------------------------------------------------ permissions

/// What we may do across a server: our permissions with Administrator
/// (and ownership) expanded, so no app compares permission names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Can {
    pub invite: bool,
    pub kick: bool,
    pub ban: bool,
    /// Time members out (moderate_members).
    pub timeout: bool,
    pub manage_roles: bool,
    pub manage_channels: bool,
    pub manage_server: bool,
    pub manage_emoji: bool,
    pub manage_events: bool,
    pub manage_webhooks: bool,
    pub mention_everyone: bool,
    pub administrator: bool,
}

impl Can {
    pub fn of(m: &Manifest, me: &Aci) -> Can {
        let p = m.permissions_of(me);
        let has = |x: Permissions| p.contains(x);
        Can {
            invite: has(Permissions::INVITE_MEMBERS),
            kick: has(Permissions::KICK_MEMBERS),
            ban: has(Permissions::BAN_MEMBERS),
            timeout: has(Permissions::MODERATE_MEMBERS),
            manage_roles: has(Permissions::MANAGE_ROLES),
            manage_channels: has(Permissions::MANAGE_CHANNELS),
            manage_server: has(Permissions::MANAGE_SERVER),
            manage_emoji: has(Permissions::MANAGE_EMOJI),
            manage_events: has(Permissions::MANAGE_EVENTS),
            manage_webhooks: has(Permissions::MANAGE_WEBHOOKS),
            mention_everyone: has(Permissions::MENTION_EVERYONE),
            administrator: has(Permissions::ADMINISTRATOR),
        }
    }
}

/// Which server settings pages we may use: each is what `validate_update`
/// asks of the change the page makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerCaps {
    /// Name, description and icon (manage_server).
    pub overview: bool,
    pub roles: bool,
    /// Emoji and sticker packs (manage_emoji).
    pub emoji: bool,
    pub automod: bool,
    pub rules: bool,
    /// Onboarding gives roles, so it needs manage_server and manage_roles.
    pub onboarding: bool,
    pub invites: bool,
    /// People asking to join: only an Ask to join link brings them, so
    /// it shows with one, or while someone still waits.
    pub join_requests: bool,
    /// The vanity name and the Discovery listing (manage_server).
    pub discovery: bool,
    pub webhooks: bool,
    /// Who may use which bot command (manage_webhooks).
    pub commands: bool,
    /// Announcement channels followed into this server (manage_channels).
    pub follows: bool,
    /// Create channels and categories (manage_channels).
    pub channels: bool,
    pub bans: bool,
    pub template: bool,
    pub audit: bool,
    /// Delete Server, at the bottom of the settings in red: the owner's
    /// alone, as in Discord (`Client::delete_server`).
    #[serde(default)]
    pub delete: bool,
    /// Server Settings is offered (the server menu's, the rail's): some
    /// page of it is ours. The phone asked for the overview page alone and
    /// the computer for any page, so the same member saw it on one only.
    #[serde(default)]
    pub settings: bool,
}

impl ServerCaps {
    /// Some settings page is ours: what [`ServerCaps::settings`] says.
    fn any_page(&self) -> bool {
        let ServerCaps { overview, roles, emoji, automod, rules, onboarding, invites, join_requests, discovery, webhooks, commands, follows, channels, bans, template, audit, delete, settings: _ } = *self;
        overview || roles || emoji || automod || rules || onboarding || invites || join_requests || discovery || webhooks || commands || follows || channels || bans || template || audit || delete
    }
}

pub fn server_caps(m: &Manifest, me: &Aci, join_requests: usize) -> ServerCaps {
    let c = Can::of(m, me);
    let mut caps = ServerCaps {
        overview: c.manage_server,
        roles: c.manage_roles,
        emoji: c.manage_emoji,
        automod: c.manage_server,
        rules: c.manage_server,
        onboarding: c.manage_server && c.manage_roles,
        invites: c.invite,
        join_requests: c.invite && (m.invites == InviteMode::Approval || join_requests > 0),
        discovery: c.manage_server,
        webhooks: c.manage_webhooks,
        commands: c.manage_webhooks,
        follows: c.manage_channels,
        channels: c.manage_channels,
        bans: c.ban,
        template: c.manage_server,
        audit: c.manage_server,
        delete: &m.owner == me,
        settings: false,
    };
    caps.settings = caps.any_page();
    caps
}

// ---------------------------------------------------------------- members

/// What we may do to one member, from their card or the member list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberActions {
    pub aci: String,
    /// It's us.
    pub me: bool,
    /// Change their nickname here: our own, or (manage_roles) someone
    /// ranked below us.
    pub nickname: bool,
    pub kick: bool,
    pub ban: bool,
    /// Time them out, or change their timeout: moderate_members, over
    /// someone ranked below us who isn't an administrator (as Discord).
    pub timeout: bool,
    /// Lift their timeout (they're timed out, and we may).
    pub untimeout: bool,
    /// Hand them the server (the owner, to someone else).
    pub transfer: bool,
    /// Introduce to…: set by the client (`Client::can_introduce`), in a
    /// server or not.
    #[serde(default)]
    pub introduce: bool,
    /// The servers they could be invited to: ones we may invite to, that
    /// they're neither in nor banned from. The client's, as are the rest
    /// of a person's menu: whether they're blocked, and its rows.
    #[serde(default)]
    pub invite_to: Vec<crate::person_menu::InviteServer>,
    #[serde(default)]
    pub blocked: bool,
    /// The friend map's rows (friend_map/person.rs): Buzz, and Share
    /// Location's words when we may share with them.
    #[serde(default)]
    pub buzz: bool,
    #[serde(default)]
    pub share_location: Option<String>,
    #[serde(default)]
    pub rows: Vec<crate::person_menu::PersonRow>,
    /// The roles their card shows: theirs, and any we could give them.
    pub roles: Vec<RoleToggle>,
    /// Kick and Ban ask first (as Discord): the question, when we may,
    /// with an optional reason for the audit log (it rides on the change:
    /// see `mod_reason.rs`). Deleting their recent messages isn't
    /// offered: core can't.
    #[serde(default)]
    pub kick_confirm: Option<Confirm>,
    #[serde(default)]
    pub ban_confirm: Option<Confirm>,
    /// The reason field beside Time Out's lengths, when we may time them
    /// out.
    #[serde(default)]
    pub timeout_reason: Option<crate::mod_reason::ReasonField>,
    /// Their rows' words, naming them where Discord's do ("Kick Ada").
    #[serde(default)]
    pub labels: crate::menu_words::MemberLabels,
    /// The nickname form, when we may change theirs (`nickname`): set by
    /// the client, which knows their Signal name.
    #[serde(default)]
    pub nickname_form: Option<crate::menu_words::NicknameForm>,
}

/// A role on a member's card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleToggle {
    pub id: String,
    pub name: String,
    pub color: u32,
    #[serde(default)]
    pub emoji: Option<String>,
    /// They hold it.
    pub has: bool,
    /// We may give it or take it away.
    pub toggle: bool,
}

/// Whether we outrank `who` (the owner outranks everyone): what kicks,
/// bans, timeouts, nicknames and role changes on someone else need.
fn outranks(m: &Manifest, me: &Aci, who: &Aci) -> bool {
    m.top_position(me) > m.top_position(who)
}

/// `name`: theirs as the apps show it.
pub fn member_actions(m: &Manifest, me: &Aci, who: &Aci, name: &str, now: u64) -> MemberActions {
    let c = Can::of(m, me);
    let me_too = who == me;
    let other = !me_too && m.is_member(who);
    let over = other && outranks(m, me, who);
    let mine = m.top_position(me);
    let held = m.permissions_of(me);
    let theirs = m.members.get(who).map(|x| x.roles.clone()).unwrap_or_default();
    // Role changes: manage_roles, on ourselves or someone below us, of a
    // role below our top one, giving only what we hold (check_role_grant).
    let may_change = c.manage_roles && (me_too || over);
    let roles = m
        .sorted_roles()
        .into_iter()
        .filter_map(|r| {
            let has = theirs.contains(&r.id);
            let toggle = may_change && (r.position as i64) < mine && (has || held.contains(r.permissions));
            (has || toggle).then(|| RoleToggle { id: r.id.0.clone(), name: r.name.clone(), color: r.color, emoji: r.emoji.clone(), has, toggle })
        })
        .collect();
    let timed_out = m.timed_out(who, now).is_some();
    let (kick, ban) = (over && c.kick, over && c.ban);
    let timeout = over && c.timeout && !m.permissions_of(who).contains(Permissions::ADMINISTRATOR);
    MemberActions {
        aci: who.0.clone(),
        me: me_too,
        nickname: (me_too && m.is_member(me)) || (over && c.manage_roles),
        kick,
        ban,
        timeout,
        untimeout: over && c.timeout && timed_out,
        transfer: other && &m.owner == me,
        introduce: false,
        invite_to: vec![],
        blocked: false,
        buzz: false,
        share_location: None,
        rows: vec![],
        roles,
        kick_confirm: kick.then(|| kick_confirm(name, &m.name)),
        ban_confirm: ban.then(|| ban_confirm(name, &m.name)),
        timeout_reason: timeout.then(crate::mod_reason::field),
        labels: crate::menu_words::member_labels(name, me_too, timed_out),
        nickname_form: None,
    }
}

/// Kick's question, with the reason field: the member menu's and the
/// reports inbox's.
pub fn kick_confirm(name: &str, server: &str) -> Confirm {
    Confirm {
        title: tr!("Kick {name} from {server}?"),
        body: tr!("They leave every channel's Signal group. A new invite brings them back.").into(),
        action: tr!("Kick", in "a button: takes somebody out of a server; they can come back").into(),
        danger: true,
        reason: Some(crate::mod_reason::field()),
    }
}

/// Ban's question, with the reason field: the member menu's and the
/// reports inbox's.
pub fn ban_confirm(name: &str, server: &str) -> Confirm {
    Confirm {
        title: tr!("Ban {name} from {server}?"),
        body: tr!("They leave every channel's Signal group, and nobody can invite them back until they're unbanned. Their messages stay.").into(),
        action: tr!("Ban", in "a button: takes somebody out of a server; they can't come back").into(),
        danger: true,
        reason: Some(crate::mod_reason::field()),
    }
}

/// The member list as Discord orders it once anyone shares presence: who's
/// on first within each section, then whoever doesn't share, and everyone
/// offline in one "Offline" section at the end, A to Z.
pub fn by_presence(sections: Vec<crate::views::MemberSection>) -> Vec<crate::views::MemberSection> {
    use crate::views::{MemberSection, MemberView};
    if !sections.iter().flat_map(|s| &s.members).any(|m| !m.presence.is_empty()) {
        return sections;
    }
    let rank = |p: &str| match p {
        "online" | "idle" | "dnd" => 0,
        _ => 1,
    };
    let (mut out, mut offline) = (vec![], vec![]);
    for s in sections {
        let (mut on, off): (Vec<MemberView>, Vec<MemberView>) = s.members.into_iter().partition(|m| m.presence != "offline");
        on.sort_by_key(|m| rank(&m.presence));
        offline.extend(off);
        if !on.is_empty() {
            out.push(MemberSection { members: on, ..s });
        }
    }
    if !offline.is_empty() {
        offline.sort_by_key(|m| m.name.to_lowercase());
        out.push(MemberSection { title: tr!("Offline", in "a heading in the list of members: those who aren't there now").into(), color: None, offline: true, members: offline });
    }
    out
}

/// A channel view with what follows from its own fields: its count
/// (views.rs, `Badge`), whether Mark As Read does anything (or Mark
/// Unread is offered), and its timer's words (views/chat_flags.rs).
pub fn with_badge(mut c: crate::views::ChannelView) -> crate::views::ChannelView {
    c.badge = crate::views::Badge::for_channel(&c);
    c.can_mark_read = crate::views::chat_flags::can_mark_read(&c);
    c.can_mark_unread = crate::views::chat_flags::can_mark_unread(&c);
    c.timer_note = crate::views::chat_flags::timer_note(&c);
    c.spoken = crate::spoken::channel(&c);
    c
}

// ------------------------------------------------------------------ roles

/// The role editor, for a new role or one of ours.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleEditor {
    /// We may save it: we manage roles, and it sits below our top role.
    pub editable: bool,
    /// Every permission, in `Permissions::LABELS`' order.
    pub permissions: Vec<PermissionChoice>,
    /// For a role that exists: what deleting it does.
    #[serde(default)]
    pub delete: Option<RoleDelete>,
    /// What the form starts with: the role's own, or a new role's
    /// defaults. Both apps wrote the defaults themselves.
    #[serde(default)]
    pub start: RoleStart,
    /// The colours to pick from, the role's own first if it isn't one.
    #[serde(default)]
    pub colors: Vec<u32>,
}

/// A role's name, colour, badge and switches, as its form starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleStart {
    pub name: String,
    pub color: u32,
    pub emoji: String,
    /// Shown apart in the member list.
    pub hoist: bool,
    pub mentionable: bool,
}

/// A role with no colour (0) shows Discord's grey.
pub const NO_ROLE_COLOR: u32 = 0x99AAB5;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionChoice {
    pub key: String,
    pub label: String,
    /// Ticked to start with: the role's, or a new role's defaults.
    pub on: bool,
    /// We may tick it (we hold it), or untick it (it's on).
    pub can_change: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleDelete {
    /// How many members hold it.
    pub holders: u32,
    /// Channels only it opens ("#staff"): only administrators see them after.
    pub orphaned: Vec<String>,
    /// Delete's question, the same on every app (`asks::delete_role_confirm`).
    pub confirm: Confirm,
}

/// What a new role starts with: Discord's defaults, @everyone's, as far as
/// we may hand them out.
pub fn new_role_permissions(m: &Manifest, me: &Aci) -> Permissions {
    let held = m.permissions_of(me);
    Permissions::LABELS
        .iter()
        .filter(|(p, _, _)| Permissions::DEFAULT_EVERYONE.contains(*p) && held.contains(*p))
        .fold(Permissions::NONE, |a, (p, _, _)| a.union(*p))
}

/// We may change or delete `role`: we manage roles, and it sits below our
/// top role (the owner's is above them all).
pub fn role_editable(m: &Manifest, me: &Aci, role: &Role) -> bool {
    m.permissions_of(me).contains(Permissions::MANAGE_ROLES) && (role.position as i64) < m.top_position(me)
}

pub fn role_editor(m: &Manifest, me: &Aci, role: Option<&RoleId>) -> RoleEditor {
    let held = m.permissions_of(me);
    let r = role.and_then(|id| m.role(id));
    let on = r.map(|r| r.permissions).unwrap_or_else(|| new_role_permissions(m, me));
    let editable = match r {
        Some(r) => role_editable(m, me, r),
        None => held.contains(Permissions::MANAGE_ROLES),
    };
    let permissions = Permissions::LABELS
        .iter()
        .map(|(p, key, label)| {
            let is_on = on.0 & p.0 != 0;
            PermissionChoice { key: (*key).into(), label: label.text().into(), on: is_on, can_change: editable && (is_on || held.contains(*p)) }
        })
        .collect();
    let delete = r.map(|r| {
        let holders = m.members.values().filter(|x| x.roles.contains(&r.id)).count() as u32;
        let orphaned: Vec<String> = m
            .channels
            .iter()
            .filter(|c| matches!(&c.visibility, Visibility::Roles(rs) if rs.len() == 1 && rs.contains(&r.id)))
            .map(|c| format!("#{}", c.name))
            .collect();
        let confirm = crate::asks::delete_role_confirm(&r.name, holders, &orphaned);
        RoleDelete { holders, orphaned, confirm }
    });
    // A new role: the first colour, shown apart, not mentionable.
    let start = r.map_or(RoleStart { color: ROLE_COLORS[0], hoist: true, ..Default::default() }, |r| RoleStart {
        name: r.name.clone(),
        color: r.color,
        emoji: r.emoji.clone().unwrap_or_default(),
        hoist: r.hoist,
        mentionable: r.mentionable,
    });
    let colors = std::iter::once(start.color).filter(|c| !ROLE_COLORS.contains(c)).chain(ROLE_COLORS).collect();
    RoleEditor { editable, permissions, delete, start, colors }
}

// ---------------------------------------------------------------- invites

/// An invite's limits in words. Times are the app's to word for now (core
/// has no time words yet), so `line` stops where the expiry's time goes:
/// "3 of 10 uses · Expires", then the app's " Tue 14:00".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteStatus {
    /// "3 of 10 uses · Never expires", "Used once", or why it stopped:
    /// "Expired", "Used up".
    pub line: String,
    /// When it ends: [`InviteStatus::with_time`] says so after `line`.
    #[serde(default)]
    pub expires_at: Option<u64>,
    /// It lets nobody in any more.
    pub spent: bool,
}

impl InviteStatus {
    /// "Used once · Expires Tomorrow at 9:00 AM". `expires`: `expires_at`
    /// with its offset.
    pub fn with_time(&self, expires: Option<Local>, now: Local, clock24: bool) -> String {
        invite_line(&self.line, expires, now, clock24)
    }
}

pub fn invite_line(line: &str, expires: Option<Local>, now: Local, clock24: bool) -> String {
    let ends = expires.map(|t| tr!("Expires {when}", in "an invite link, after how often it was used", when = crate::when::when_label(t, now, clock24)));
    lang::facts([line.to_string(), ends.unwrap_or_default()])
}

pub fn invite_status(l: &InviteLimits, now: u64) -> InviteStatus {
    if l.expired(now) {
        return InviteStatus { line: tr!("Expired", in "an invite link").into(), expires_at: None, spent: true };
    }
    if l.used_up() {
        return InviteStatus { line: tr!("Used up", in "an invite link").into(), expires_at: None, spent: true };
    }
    let uses = match l.max_uses {
        Some(n) => tr_n!(n, "{used} of 1 use", "{used} of {n} uses", in "an invite link: how often it was used, and how often it may be", used = l.uses),
        None => tr_n!(n = l.uses, "Used once", "Used {n} times", in "an invite link"),
    };
    let line = match l.expires_at {
        Some(_) => uses,
        None => lang::facts([uses.as_str(), tr!("Never expires", in "an invite link")]),
    };
    InviteStatus { line, expires_at: l.expires_at, spent: false }
}

/// The invite link's modes: core's word, its name, what it does.
pub const INVITE_MODES: [(&str, Word, Word); 3] = [
    ("off", word!("Off", in "who can join with a server's invite link"), word!("No link. Only people you add can join.")),
    ("approval", word!("Ask to join", in "who can join with a server's invite link"), word!("Anyone with the link asks to join. Someone who may invite lets them in.")),
    ("open", word!("Anyone with the link", in "who can join with a server's invite link"), word!("Anyone with the link joins right away.")),
];

/// Discord's "Expire after" choices, in seconds (None: never).
pub const INVITE_EXPIRIES: [(Option<u64>, Word); 7] = [
    (Some(30 * 60), word!("30 minutes", in "after how long an invite link expires")),
    (Some(3_600), word!("1 hour", in "after how long an invite link expires")),
    (Some(6 * 3_600), word!("6 hours", in "after how long an invite link expires")),
    (Some(12 * 3_600), word!("12 hours", in "after how long an invite link expires")),
    (Some(86_400), word!("1 day", in "after how long an invite link expires")),
    (Some(7 * 86_400), word!("7 days", in "after how long an invite link expires")),
    (None, word!("Never", in "after how long an invite link expires")),
];

/// Discord's "Max uses" choices (None: no limit).
pub const INVITE_MAX_USES: [Option<u32>; 7] = [None, Some(1), Some(5), Some(10), Some(25), Some(50), Some(100)];

pub fn max_uses_label(n: Option<u32>) -> String {
    match n {
        None => tr!("No limit", in "how often an invite link can be used").into(),
        Some(n) => tr_n!(n, "1 use", "{n} uses", in "how often an invite link can be used"),
    }
}

/// The invite pickers' choices. A max uses set elsewhere that isn't one of
/// Discord's (`current`) stays a choice, so picking an expiry keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteChoices {
    pub modes: Vec<ModeChoice>,
    pub expiries: Vec<ExpiryChoice>,
    pub max_uses: Vec<MaxUsesChoice>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeChoice {
    pub mode: String,
    pub label: String,
    pub meaning: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpiryChoice {
    /// Seconds from now; None: never.
    pub secs: Option<u64>,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaxUsesChoice {
    pub max: Option<u32>,
    pub label: String,
}

pub fn invite_choices(current: Option<u32>) -> InviteChoices {
    let mut max: Vec<Option<u32>> = INVITE_MAX_USES.to_vec();
    if !max.contains(&current) {
        let at = max.iter().position(|m| m.is_some_and(|m| Some(m) > current)).unwrap_or(max.len());
        max.insert(at, current);
    }
    InviteChoices {
        modes: INVITE_MODES.iter().map(|(m, l, w)| ModeChoice { mode: (*m).into(), label: l.text().into(), meaning: w.text().into() }).collect(),
        expiries: INVITE_EXPIRIES.iter().map(|(s, l)| ExpiryChoice { secs: *s, label: l.text().into() }).collect(),
        max_uses: max.into_iter().map(|m| MaxUsesChoice { max: m, label: max_uses_label(m) }).collect(),
    }
}

/// Someone in our contacts who could be invited.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteCandidate {
    pub aci: String,
    /// Their name, else their number, else "Unknown".
    pub label: String,
    /// Their name ("" when they have none), for an avatar's initial.
    #[serde(default)]
    pub name: String,
    /// Under a name, the number, which tells apart people with the same name.
    #[serde(default)]
    pub number: Option<String>,
}

/// What the invite list shows for a contact: its name, else its number.
pub fn contact_label(c: &Contact) -> String {
    let name = c.name.trim();
    if !name.is_empty() {
        return name.into();
    }
    match c.number.as_deref().map(str::trim) {
        Some(n) if !n.is_empty() => n.into(),
        _ => tr!("Unknown", in "somebody in your contacts who has neither a name nor a number").into(),
    }
}

/// Named contacts first, A to Z (case ignored); then ones known only by
/// number, then nameless ones.
pub fn invite_order(a: &Contact, b: &Contact) -> Ordering {
    let rank = |c: &Contact| {
        if !c.name.trim().is_empty() {
            0
        } else if c.number.as_deref().is_some_and(|n| !n.trim().is_empty()) {
            1
        } else {
            2
        }
    };
    rank(a).cmp(&rank(b)).then_with(|| contact_label(a).to_lowercase().cmp(&contact_label(b).to_lowercase()))
}

/// Whether `c` matches what was typed: its name, or its number (digits only,
/// so "+1 555" finds "+15550100").
pub fn invite_matches(c: &Contact, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() || contact_label(c).to_lowercase().contains(&q) {
        return true;
    }
    let digits: String = q.chars().filter(char::is_ascii_digit).collect();
    !digits.is_empty() && c.number.as_deref().is_some_and(|n| n.chars().filter(char::is_ascii_digit).collect::<String>().contains(&digits))
}

/// Who from `contacts` could be invited to the server: not us, not already
/// in it, not banned (core refuses them), in invite order, matching `query`.
pub fn invite_candidates(m: &Manifest, me: &Aci, contacts: &[Contact], query: &str) -> Vec<InviteCandidate> {
    let mut list: Vec<&Contact> =
        contacts.iter().filter(|c| &c.aci != me && !m.members.contains_key(&c.aci) && !m.bans.contains(&c.aci) && invite_matches(c, query)).collect();
    list.sort_by(|a, b| invite_order(a, b));
    list.dedup_by(|a, b| a.aci == b.aci);
    list.into_iter()
        .map(|c| InviteCandidate {
            aci: c.aci.0.clone(),
            label: contact_label(c),
            name: c.name.trim().into(),
            number: c.number.as_deref().map(str::trim).filter(|n| !n.is_empty() && !c.name.trim().is_empty()).map(String::from),
        })
        .collect()
}

/// What "Join a server" was given: a link to look up, or a vanity name
/// ("nightowls.01") to ask its account for the link. Anything that isn't
/// a link is taken as a name, so core's check says what a name looks like.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum JoinInput {
    Link(String),
    Vanity(String),
}

pub fn join_input(typed: &str) -> JoinInput {
    let t = typed.trim();
    if t.is_empty() || t.contains("://") || t.starts_with("signal.group") || t.contains('/') || t.contains('#') {
        return JoinInput::Link(t.into());
    }
    JoinInput::Vanity(t.trim_start_matches('@').into())
}

// ------------------------------------------------------------- small forms

/// A new custom emoji's name from its file's: lowercase letters, digits and
/// single underscores, at most 32 ("Party Parrot!.png" → "party_parrot").
pub fn emoji_name_for_file(file: &str) -> String {
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let base = match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    };
    let mut out = String::new();
    for c in base.to_lowercase().chars() {
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { '_' };
        if c == '_' && (out.is_empty() || out.ends_with('_')) {
            continue;
        }
        out.push(c);
    }
    let out = out.trim_end_matches('_');
    out.chars().take(32).collect::<String>().trim_end_matches('_').into()
}

/// The fallback a new custom emoji starts with: what official Signal shows
/// in its place.
pub const EMOJI_FALLBACK: &str = "🙂";

/// Why an animated emoji's file can't go up as it is, if it can't: it's a
/// sticker, so Signal's sticker limit is its own. (A still one is made
/// small enough first.) `Client::upload_emoji` refuses it anyway; this
/// says so before the name is asked.
pub fn animated_emoji_too_big(size: usize) -> Option<String> {
    let max = crate::sticker_maker::MAX_BYTES;
    (size > max).then(|| tr!("Animated emoji must be under {most} KB (this one is {size} KB).", most = max / 1024, size = size.div_ceil(1024)))
}

/// Typed Discovery tags added to `tags`: split on commas and new lines,
/// each made a tag core keeps (lowercase letters, digits and dashes, 20 at
/// most), repeats dropped, five in all.
pub fn listing_tags(tags: &[String], typed: &str) -> Vec<String> {
    let mut out: Vec<String> = tags.to_vec();
    for t in typed.split([',', '\n']) {
        let t = t.trim().trim_start_matches('#').to_lowercase();
        let t: String = t.chars().map(|c| if c.is_whitespace() || c == '_' { '-' } else { c }).filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-').collect();
        let mut t = t.trim_matches('-').to_string();
        while t.contains("--") {
            t = t.replace("--", "-");
        }
        let t: String = t.chars().take(20).collect::<String>().trim_end_matches('-').into();
        if !t.is_empty() && !out.contains(&t) && out.len() < MAX_LISTING_TAGS {
            out.push(t);
        }
    }
    out
}

/// Typed AutoMod words added to `words`: split on commas and new lines,
/// trimmed, lowercased (AutoMod ignores case), repeats and bare `*`s
/// dropped. A `*` at either end still means "any word starting or ending so".
pub fn automod_words(words: &[String], typed: &str) -> Vec<String> {
    let mut out: Vec<String> = words.to_vec();
    for w in typed.split([',', '\n']) {
        let w = w.trim().to_lowercase();
        if !w.trim_matches('*').is_empty() && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// A pasted server template, read before creating anything.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplatePreview {
    /// "Night Owls — 6 channels · 3 roles · 2 categories · AutoMod · 4 rules".
    #[serde(default)]
    pub line: Option<String>,
    /// Why it can't be used.
    #[serde(default)]
    pub error: Option<String>,
}

pub fn template_preview(text: &str) -> TemplatePreview {
    match Template::parse(text.trim()) {
        Ok(t) => TemplatePreview { line: Some(t.line()), error: None },
        Err(e) => TemplatePreview { line: None, error: Some(e) },
    }
}

/// A channel view's kind word as the manifest's kind ("forum" and "media"
/// are text channels).
pub fn channel_kind(word: &str) -> ChannelKind {
    match word {
        "voice" => ChannelKind::Voice,
        "stage" => ChannelKind::Stage,
        "announcement" => ChannelKind::Announcement,
        _ => ChannelKind::Text,
    }
}

/// A category a new channel could go in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub id: String,
    pub name: String,
    /// The kinds of the channels in it, as their views have them.
    #[serde(default)]
    pub kinds: Vec<String>,
}

impl Shelf {
    /// One with a name of its own (not the channels in none).
    pub fn of(c: &crate::views::CategoryView) -> Option<Shelf> {
        Some(Shelf { id: c.id.clone()?, name: c.name.clone(), kinds: c.channels.iter().map(|c| c.kind.clone()).collect() })
    }
}

/// Where a new channel goes when no category was picked. A voice or stage
/// channel: under one its owner called "Voice" or "Voice Channels", or that
/// holds only such channels, whatever it's called in their language. Else
/// the first category.
pub fn default_category(categories: &[Shelf], kind: ChannelKind) -> Option<&str> {
    let talks = |k: ChannelKind| matches!(k, ChannelKind::Voice | ChannelKind::Stage);
    let named = |c: &&Shelf| matches!(c.name.trim().to_lowercase().as_str(), "voice" | "voice channels");
    let only = |c: &&Shelf| !c.kinds.is_empty() && c.kinds.iter().all(|k| talks(channel_kind(k)));
    let voice = || categories.iter().find(named).or_else(|| categories.iter().find(only));
    talks(kind).then(voice).flatten().or(categories.first()).map(|c| c.id.as_str())
}

// -------------------------------------------------------------- audit log

/// The audit log's filter groups: key, label. Every kind falls in one.
pub const AUDIT_GROUPS: [(&str, Word); 9] = [
    ("server", word!("Server", in "what the audit log can be narrowed to: changes to these")),
    ("channels", word!("Channels", in "what the audit log can be narrowed to: changes to these")),
    ("roles", word!("Roles", in "what the audit log can be narrowed to: changes to these")),
    ("members", word!("Members", in "what the audit log can be narrowed to: changes to these")),
    ("invites", word!("Invites", in "what the audit log can be narrowed to: changes to these")),
    ("emoji", word!("Emoji & Stickers", in "what the audit log can be narrowed to: changes to these")),
    ("events", word!("Events", in "what the audit log can be narrowed to: changes to these")),
    ("threads", word!("Threads", in "what the audit log can be narrowed to: changes to these")),
    ("integrations", word!("Integrations", in "what the audit log can be narrowed to: changes to these")),
];

pub fn audit_group(kind: &str) -> &'static str {
    match kind.split('_').next().unwrap_or("") {
        "channel" | "category" | "directory" | "follow" => "channels",
        "role" => "roles",
        "member" => "members",
        "invites" | "invite" => "invites",
        "emoji" | "sticker" => "emoji",
        "event" => "events",
        "thread" => "threads",
        "webhook" => "integrations",
        // server, owner, automod, rules, onboarding, vanity, listing, and
        // kinds newer than this app.
        _ => "server",
    }
}

mod audit_detail;
use audit_detail::audit_detail;

/// An audit record in words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditWords {
    /// "Ada banned Linus: spamming", the names bold.
    pub line: Line,
    /// Under it, unless it's a time: then `until` is, as [`audit_until`]
    /// says it.
    pub detail: String,
    #[serde(default)]
    pub until: Option<u64>,
}

/// "Until Today at 2:05 PM": under a time out in the audit log.
pub fn audit_until(until: Local, now: Local, clock24: bool) -> String {
    tr!("Until {when}", in "under a member's time out, in the audit log", when = crate::when::when_label(until, now, clock24))
}

/// `who` did it. `channel` names a channel by id ("#builds"), for the kinds
/// whose target is one.
pub fn audit_words(kind: &str, who: &str, target: &str, detail: &str, reason: &str, channel: &dyn Fn(&str) -> Option<String>) -> AuditWords {
    let ch = |id: &str| channel(id).unwrap_or_else(|| tr!("a deleted channel", in "the audit log: where something was done, and the channel is gone").into());
    let until = (kind == "member_timeout").then(|| detail.strip_prefix("until ").and_then(|u| u.parse().ok())).flatten();
    let line = audit_line(kind, &bold(who), target, detail, &ch);
    AuditWords {
        line: Line::marked(&if reason.is_empty() { line } else { lang::because(&line, reason) }),
        detail: if until.is_some() { String::new() } else { audit_detail(kind, target, detail, &ch) },
        until,
    }
}

/// Who did what to whom. One phrase for each kind: a verb by itself has no
/// place to stand in most languages.
fn audit_line(kind: &str, who: &str, target: &str, detail: &str, ch: &dyn Fn(&str) -> String) -> String {
    let (name, given) = (bold(target), bold(detail));
    match kind {
        "server_update" => tr!("{who} updated the server {name}"),
        "owner_transfer" => tr!("{who} transferred ownership to {name}"),
        "automod_update" => tr!("{who} updated AutoMod"),
        "rules_update" => tr!("{who} updated the rules"),
        "onboarding_update" => tr!("{who} updated onboarding"),
        "vanity_update" if detail == "off" || detail.is_empty() => tr!("{who} turned off the vanity name"),
        "vanity_update" => tr!("{who} set the vanity name to {name}", name = given),
        "listing_update" if detail == "unlisted" => tr!("{who} unlisted the server from Discovery"),
        "listing_update" => tr!("{who} updated the server's Discovery listing"),
        "directory_create" => tr!("{who} made a directory of {channel}", channel = name),
        "directory_delete" => tr!("{who} turned off the directory in {channel}", channel = name),
        "invites_update" => {
            let mode = INVITE_MODES.iter().find(|m| m.0 == detail).map_or(detail, |m| m.1.text());
            tr!("{who} set the invite link to {mode}", in "the audit log; mode is one of a menu's: Off, Ask to join, Anyone with the link", mode = bold(mode))
        }
        "invite_limits_update" => tr!("{who} changed the invite link's limits"),
        "invite_create" => tr!("{who} created invite {code}", code = given),
        "invite_delete" => tr!("{who} deleted invite {code}", code = given),
        "follow_create" => tr!("{who} followed an announcement channel into {channel}", in "the audit log: its news are posted in that channel now", channel = bold(&ch(target))),
        "follow_delete" => tr!("{who} stopped following into {channel}", in "the audit log: an announcement channel's news aren't posted in that channel any more", channel = bold(&ch(target))),
        "webhook_create" => tr!("{who} created webhook {name}", name = given),
        "webhook_delete" => tr!("{who} deleted webhook {name}", name = given),
        "channel_create" => tr!("{who} created channel {channel}", channel = name),
        "channel_update" => tr!("{who} updated channel {channel}", channel = name),
        "channel_delete" => tr!("{who} deleted channel {channel}", channel = name),
        "category_create" => tr!("{who} created category {name}"),
        "category_update" => tr!("{who} renamed category {name}"),
        "category_delete" => tr!("{who} deleted category {name}"),
        "role_create" => tr!("{who} created role {role}", role = name),
        "role_update" => tr!("{who} updated role {role}", role = name),
        "role_delete" => tr!("{who} deleted role {role}", role = name),
        "member_add" => tr!("{who} added {name}"),
        // The target is whoever left: the one who did it.
        "member_leave" => tr!("{who} left", in "the audit log: somebody left the server"),
        "member_kick" => tr!("{who} kicked {name}"),
        "member_ban" => tr!("{who} banned {name}"),
        "member_unban" => tr!("{who} unbanned {name}"),
        "member_role_add" => tr!("{who} gave a role to {name}"),
        "member_role_remove" => tr!("{who} took a role from {name}"),
        "member_nickname" if detail == "(cleared)" => tr!("{who} cleared the nickname of {name}"),
        "member_nickname" => tr!("{who} changed the nickname of {name}"),
        "member_timeout" => tr!("{who} timed out {name}", in "the audit log: they can't write for a while"),
        "member_timeout_remove" => tr!("{who} removed the timeout of {name}"),
        "emoji_create" => tr!("{who} added emoji {emoji}", emoji = name),
        "emoji_delete" => tr!("{who} removed emoji {emoji}", emoji = name),
        "sticker_update" => tr!("{who} updated the sticker packs"),
        "event_create" => tr!("{who} scheduled event {event}", event = name),
        "event_update" => tr!("{who} updated event {event}", event = name),
        "event_cancel" => tr!("{who} cancelled event {event}", event = name),
        "event_delete" => tr!("{who} deleted event {event}", event = name),
        "thread_create" => tr!("{who} started thread {thread}", thread = name),
        "thread_update" => tr!("{who} renamed thread {thread}", thread = name),
        "thread_archive" => tr!("{who} archived thread {thread}", thread = name),
        "thread_unarchive" => tr!("{who} unarchived thread {thread}", thread = name),
        "thread_delete" => tr!("{who} deleted thread {thread}", thread = name),
        // Not translated: a kind newer than this app, by its own name.
        other => format!("{who} {} {name}", other.replace('_', " ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct S {
        m: Manifest,
        owner: Aci,
        admin: Aci,
        mod_: Aci,
        user: Aci,
        r_admin: RoleId,
        r_mod: RoleId,
        r_vip: RoleId,
    }

    /// Owner; an Admin (position 30, administrator); a Mod (20: manage
    /// roles, kick, ban, time out); a user with VIP (5, a role with no
    /// permissions) and a Helper role nobody holds (2, manage_emoji).
    fn setup() -> S {
        let owner = Aci::new("owner");
        let (admin, mod_, user) = (Aci::new("admin"), Aci::new("mod"), Aci::new("user"));
        let mut m = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        let role = |id: &str, name: &str, pos: i32, p: Permissions, emoji: Option<&str>| Role {
            id: RoleId(id.into()),
            name: name.into(),
            color: 0,
            emoji: emoji.map(String::from),
            position: pos,
            permissions: p,
            hoist: false,
            mentionable: false,
        };
        let modp = Permissions(Permissions::MANAGE_ROLES.0 | Permissions::KICK_MEMBERS.0 | Permissions::BAN_MEMBERS.0 | Permissions::MODERATE_MEMBERS.0);
        m.roles.push(role("admin", "Admin", 30, Permissions::ADMINISTRATOR, None));
        m.roles.push(role("mod", "Mod", 20, modp, Some("🛡")));
        m.roles.push(role("vip", "VIP", 5, Permissions::NONE, Some("⭐")));
        m.roles.push(role("helper", "Helper", 2, Permissions::MANAGE_EMOJI, None));
        m.everyone_permissions = Permissions::DEFAULT_EVERYONE;
        for (who, r) in [(&admin, "admin"), (&mod_, "mod"), (&user, "vip")] {
            m.members.insert(who.clone(), Member { roles: [RoleId(r.into())].into(), ..Default::default() });
        }
        S { m, owner, admin, mod_, user, r_admin: RoleId("admin".into()), r_mod: RoleId("mod".into()), r_vip: RoleId("vip".into()) }
    }

    fn toggles(a: &MemberActions) -> Vec<(&str, bool, bool)> {
        a.roles.iter().map(|r| (r.name.as_str(), r.has, r.toggle)).collect()
    }

    #[test]
    fn a_moderator_acts_only_below_their_rank() {
        let s = setup();
        // Over the admin: nothing, though the permissions are there.
        let a = member_actions(&s.m, &s.mod_, &s.admin, "them", 0);
        assert!(!a.kick && !a.ban && !a.timeout && !a.nickname && !a.transfer, "{a:?}");
        assert!(a.kick_confirm.is_none() && a.ban_confirm.is_none() && a.timeout_reason.is_none(), "nothing to ask");
        assert_eq!(toggles(&a), [("Admin", true, false)], "their roles show, none ours to change");
        // Over a plain member: everything, and roles below Mod we hold
        // the permissions of (not Helper: we lack manage_emoji).
        let a = member_actions(&s.m, &s.mod_, &s.user, "Linus", 0);
        assert!(a.kick && a.ban && a.timeout && a.nickname && !a.untimeout && !a.transfer && !a.me, "{a:?}");
        // Kick and Ban ask first, in the same words on both apps.
        let kick = a.kick_confirm.clone().unwrap();
        assert_eq!((kick.title.as_str(), kick.action.as_str()), (format!("Kick Linus from {}?", s.m.name).as_str(), "Kick"));
        let ban = a.ban_confirm.clone().unwrap();
        assert_eq!(ban.title, format!("Ban Linus from {}?", s.m.name));
        assert!(ban.body.contains("until they're unbanned"), "{}", ban.body);
        assert!(kick.danger && ban.danger, "red buttons, as Discord's");
        // Each takes an optional reason, as does Time Out.
        assert_eq!(kick.reason.as_ref().map(|r| r.max), Some(512));
        assert_eq!(ban.reason, kick.reason);
        assert_eq!(a.timeout_reason, kick.reason);
        assert_eq!(toggles(&a), [("VIP", true, true)]);
        // Ourselves: our nickname, and roles below our own.
        let a = member_actions(&s.m, &s.mod_, &s.mod_, "them", 0);
        assert!(a.me && a.nickname && !a.kick && !a.ban && !a.timeout);
        assert_eq!(toggles(&a), [("Mod", true, false), ("VIP", false, true)]);
    }

    #[test]
    fn administrators_can_do_it_all_but_time_out_an_administrator() {
        let mut s = setup();
        // Administrator alone expands: the desktop once missed Time out.
        let a = member_actions(&s.m, &s.admin, &s.mod_, "them", 0);
        assert!(a.kick && a.ban && a.timeout && a.nickname, "{a:?}");
        assert!(Can::of(&s.m, &s.admin).timeout && Can::of(&s.m, &s.admin).manage_server);
        // Nobody times out an administrator (as Discord), not even the owner.
        let a = member_actions(&s.m, &s.owner, &s.admin, "them", 0);
        assert!(a.kick && a.ban && !a.timeout && a.transfer, "{a:?}");
        // A timed-out member: the moderator may lift it.
        s.m.members.get_mut(&s.user).unwrap().timeout_until = Some(100);
        let a = member_actions(&s.m, &s.mod_, &s.user, "them", 50);
        assert!(a.timeout && a.untimeout);
        assert!(!member_actions(&s.m, &s.mod_, &s.user, "them", 200).untimeout, "over by then");
        // Nobody acts on the owner.
        let a = member_actions(&s.m, &s.admin, &s.owner, "them", 0);
        assert!(!a.kick && !a.ban && !a.timeout && !a.nickname);
        // A plain member: nickname of their own only.
        let a = member_actions(&s.m, &s.user, &s.mod_, "them", 0);
        assert_eq!(
            a,
            MemberActions {
                aci: "mod".into(),
                roles: vec![RoleToggle { id: "mod".into(), name: "Mod".into(), emoji: Some("🛡".into()), has: true, ..Default::default() }],
                labels: crate::menu_words::member_labels("them", false, false),
                ..Default::default()
            }
        );
    }

    /// The actions agree with what validate_update lets through.
    #[test]
    fn every_offered_action_is_one_core_accepts() {
        let s = setup();
        let people = [&s.owner, &s.admin, &s.mod_, &s.user];
        for me in people {
            for who in people {
                let a = member_actions(&s.m, me, who, "them", 0);
                let try_ = |f: &dyn Fn(&mut Manifest)| {
                    let mut n = s.m.next_version(me);
                    f(&mut n);
                    s.m.validate_update(&n, me).is_ok()
                };
                if me != who {
                    assert_eq!(a.kick, try_(&|n| {
                        n.members.remove(who);
                        n.removed.insert(who.clone());
                    }), "kick {me} → {who}");
                    assert_eq!(a.ban, try_(&|n| {
                        n.members.remove(who);
                        n.removed.insert(who.clone());
                        n.bans.insert(who.clone());
                    }), "ban {me} → {who}");
                    assert_eq!((a.kick, a.ban), (a.kick_confirm.is_some(), a.ban_confirm.is_some()), "asked before, whenever offered");
                    assert_eq!(a.timeout, try_(&|n| n.members.get_mut(who).unwrap().timeout_until = Some(u64::MAX)), "timeout {me} → {who}");
                    assert_eq!(a.timeout, a.timeout_reason.is_some(), "a reason beside the lengths, whenever offered");
                }
                assert_eq!(a.nickname, try_(&|n| n.members.get_mut(who).unwrap().nickname = Some("x".into())), "nickname {me} → {who}");
                for r in s.m.sorted_roles() {
                    let shown = a.roles.iter().find(|t| t.id == r.id.0);
                    let ok = try_(&|n| {
                        let roles = &mut n.members.get_mut(who).unwrap().roles;
                        if !roles.remove(&r.id) {
                            roles.insert(r.id.clone());
                        }
                    });
                    assert_eq!(shown.is_some_and(|t| t.toggle), ok, "role {} {me} → {who}", r.name);
                }
            }
        }
    }

    #[test]
    fn settings_pages_need_what_their_changes_need() {
        let mut s = setup();
        let c = server_caps(&s.m, &s.owner, 0);
        assert!(c.overview && c.onboarding && c.audit && c.bans && !c.join_requests, "{c:?}");
        // Manage Server without Manage Roles: no onboarding (the desktop
        // once offered it, and saving failed).
        s.m.roles.push(Role { id: RoleId("srv".into()), name: "Srv".into(), color: 0, emoji: None, position: 1, permissions: Permissions::MANAGE_SERVER, hoist: false, mentionable: false });
        s.m.members.get_mut(&s.user).unwrap().roles.insert(RoleId("srv".into()));
        let c = server_caps(&s.m, &s.user, 0);
        assert!(c.overview && c.automod && !c.onboarding && !c.roles && c.invites && !c.webhooks);
        // Join requests: an Ask to join link, or someone still waiting.
        assert!(!server_caps(&s.m, &s.user, 0).join_requests);
        assert!(server_caps(&s.m, &s.user, 1).join_requests);
        s.m.invites = InviteMode::Open;
        assert!(!server_caps(&s.m, &s.user, 0).join_requests, "an open link lets people straight in");
        s.m.invites = InviteMode::Approval;
        assert!(server_caps(&s.m, &s.user, 0).join_requests);
        // Manage Channels alone doesn't invite (the phone once offered it).
        let mut m = setup().m;
        m.everyone_permissions = Permissions::SEND_MESSAGES;
        m.roles.push(Role { id: RoleId("ch".into()), name: "Ch".into(), color: 0, emoji: None, position: 1, permissions: Permissions::MANAGE_CHANNELS, hoist: false, mentionable: false });
        let u = Aci::new("user");
        m.members.get_mut(&u).unwrap().roles.insert(RoleId("ch".into()));
        let can = Can::of(&m, &u);
        assert!(can.manage_channels && !can.invite);
    }

    /// Server Settings shows wherever some page of it is ours, on both apps
    /// (the phone asked for the overview page alone): a channel manager's
    /// Integrations, a member's Invites; nobody's with no page.
    #[test]
    fn server_settings_shows_with_any_page() {
        let s = setup();
        assert!(server_caps(&s.m, &s.owner, 0).settings);
        let c = server_caps(&s.m, &s.user, 0);
        assert!(!c.overview && c.invites && c.settings, "everyone may invite here: {c:?}");
        let mut m = setup().m;
        m.everyone_permissions = Permissions::SEND_MESSAGES;
        let u = Aci::new("user");
        let c = server_caps(&m, &u, 0);
        assert!(!c.settings, "no page: {c:?}");
        m.roles.push(Role { id: RoleId("ch".into()), name: "Ch".into(), color: 0, emoji: None, position: 1, permissions: Permissions::MANAGE_CHANNELS, hoist: false, mentionable: false });
        m.members.get_mut(&u).unwrap().roles.insert(RoleId("ch".into()));
        let c = server_caps(&m, &u, 0);
        assert!(!c.overview && c.follows && c.settings, "{c:?}");
        // Each page alone is enough.
        for i in 0..17 {
            let mut v = serde_json::to_value(ServerCaps::default()).unwrap();
            let key = v.as_object().unwrap().keys().filter(|k| *k != "settings").nth(i).unwrap().clone();
            v[&key] = true.into();
            assert!(serde_json::from_value::<ServerCaps>(v).unwrap().any_page(), "{key}");
        }
    }

    #[test]
    fn the_role_editor_offers_what_we_may_grant() {
        let s = setup();
        // A new role starts with @everyone's defaults (Discord's).
        let e = role_editor(&s.m, &s.mod_, None);
        let on: Vec<&str> = e.permissions.iter().filter(|p| p.on).map(|p| p.key.as_str()).collect();
        assert_eq!(on, ["send_messages", "add_reactions", "invite_members"]);
        assert!(e.editable && e.delete.is_none());
        let changeable: Vec<&str> = e.permissions.iter().filter(|p| p.can_change).map(|p| p.key.as_str()).collect();
        assert_eq!(changeable, ["send_messages", "add_reactions", "invite_members", "manage_roles", "kick_members", "ban_members", "moderate_members"]);
        assert_eq!(e.permissions.len(), 14);
        assert_eq!(e.permissions[8].label, "Time Out Members");
        // A role at or above ours: nothing to change.
        let e = role_editor(&s.m, &s.mod_, Some(&s.r_mod));
        assert!(!e.editable && e.permissions.iter().all(|p| !p.can_change));
        assert!(!role_editor(&s.m, &s.mod_, Some(&s.r_admin)).editable);
        // A plain member edits nothing.
        assert!(!role_editor(&s.m, &s.user, None).editable);
        // A lower role carrying a permission we lack: we may take it off.
        let e = role_editor(&s.m, &s.mod_, Some(&RoleId("helper".into())));
        let emoji = e.permissions.iter().find(|p| p.key == "manage_emoji").unwrap();
        assert!(e.editable && emoji.on && emoji.can_change);
    }

    #[test]
    fn the_role_form_starts_with_the_role_or_the_defaults() {
        let mut s = setup();
        let new = role_editor(&s.m, &s.mod_, None);
        assert_eq!(new.start, RoleStart { name: String::new(), color: ROLE_COLORS[0], emoji: String::new(), hoist: true, mentionable: false });
        assert_eq!(new.colors, ROLE_COLORS, "a new role's colour is one of them");
        let helper = RoleId("helper".into());
        let r = s.m.roles.iter_mut().find(|r| r.id == helper).unwrap();
        (r.color, r.emoji, r.hoist, r.mentionable) = (0x123456, Some("🛡️".into()), false, true);
        let e = role_editor(&s.m, &s.mod_, Some(&helper));
        assert_eq!((e.start.color, e.start.emoji.as_str(), e.start.hoist, e.start.mentionable), (0x123456, "🛡️", false, true));
        assert_eq!((e.colors[0], e.colors.len()), (0x123456, ROLE_COLORS.len() + 1), "its own colour first");
    }

    #[test]
    fn deleting_a_role_says_who_loses_it_and_what_closes() {
        let mut s = setup();
        let ch = |name: &str, vis: Visibility| Channel {
            id: ChannelId(name.into()),
            group: GroupRef { id: GroupId([name.len() as u8; 32]), master_key: None },
            name: name.into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility: vis,
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        };
        s.m.channels.push_back(ch("vip", Visibility::Roles([s.r_vip.clone()].into())));
        s.m.channels.push_back(ch("lounge", Visibility::Roles([s.r_vip.clone()].into())));
        s.m.channels.push_back(ch("shared", Visibility::Roles([s.r_vip.clone(), s.r_mod.clone()].into())));
        let d = role_editor(&s.m, &s.owner, Some(&s.r_vip)).delete.unwrap();
        assert_eq!(d.holders, 1);
        assert_eq!(d.orphaned, ["#vip", "#lounge"]);
        assert_eq!(d.confirm, crate::asks::delete_role_confirm("VIP", 1, &d.orphaned));
        assert_eq!(d.confirm.body, "Are you sure you want to delete the VIP role? 1 member will lose it. This can't be undone. Only administrators will still see #vip and #lounge.");
        let d = role_editor(&s.m, &s.owner, Some(&RoleId("helper".into()))).delete.unwrap();
        assert_eq!(d.confirm.body, "Are you sure you want to delete the Helper role? Nobody will lose it. This can't be undone.");
        assert!(d.confirm.danger && d.confirm.title == "Delete Role");
    }

    #[test]
    fn invite_status_lines() {
        let l = |expires_at, max_uses, uses| InviteLimits { expires_at, max_uses, uses };
        let st = |x: InviteLimits| invite_status(&x, 1_000);
        assert_eq!(st(l(None, Some(1), 0)).line, "0 of 1 use · Never expires");
        assert_eq!(st(l(None, None, 3)).line, "Used 3 times · Never expires");
        assert_eq!(st(l(None, None, 1)).line, "Used once · Never expires");
        assert_eq!(st(l(Some(5_000), Some(10), 3)), InviteStatus { line: "3 of 10 uses".into(), expires_at: Some(5_000), spent: false });
        assert_eq!(st(l(Some(5_000), Some(10), 3)).with_time(Some(Local::new(1_797_343_500_000, 0)), Local::new(1_797_350_000_000, 0), false), "3 of 10 uses · Expires Today at 2:05 PM");
        assert_eq!(st(l(Some(1_000), None, 0)), InviteStatus { line: "Expired".into(), expires_at: None, spent: true });
        assert_eq!(st(l(None, Some(5), 5)).line, "Used up");
    }

    #[test]
    fn invite_choices_keep_a_max_set_elsewhere() {
        let c = invite_choices(None);
        assert_eq!(c.max_uses.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["No limit", "1 use", "5 uses", "10 uses", "25 uses", "50 uses", "100 uses"]);
        assert_eq!(c.modes[1].label, "Ask to join");
        let c = invite_choices(Some(7));
        assert_eq!(c.max_uses[3], MaxUsesChoice { max: Some(7), label: "7 uses".into() });
        assert_eq!(invite_choices(Some(500)).max_uses.last().unwrap().max, Some(500));
    }

    #[test]
    fn invite_candidates_leave_out_members_and_the_banned() {
        let s = {
            let mut s = setup();
            s.m.bans.insert(Aci::new("banned"));
            s
        };
        let c = |aci: &str, name: &str, number: Option<&str>| Contact { aci: Aci::new(aci), name: name.into(), number: number.map(String::from) };
        let contacts = [c("x", "", None), c("bo", "bo", Some("+15550102")), c("banned", "Banned Bob", None), c("user", "Already Here", None), c("n", "", Some("+15550103")), c("ada", "Ada", Some("+15550101")), c("owner", "Me", None)];
        let all = invite_candidates(&s.m, &s.owner, &contacts, "");
        assert_eq!(all.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Ada", "bo", "+15550103", "Unknown"]);
        assert_eq!(all[0].number.as_deref(), Some("+15550101"));
        assert_eq!(all[2].number, None, "the number is already the label");
        let found = |q: &str| invite_candidates(&s.m, &s.owner, &contacts, q).into_iter().map(|c| c.aci).collect::<Vec<_>>();
        assert_eq!(found("AD"), ["ada"]);
        assert_eq!(found("555 0103"), ["n"]);
        assert!(found("bob").is_empty(), "banned");
    }

    #[test]
    fn join_input_is_a_link_or_a_name() {
        assert_eq!(join_input("https://signal.group/#abc"), JoinInput::Link("https://signal.group/#abc".into()));
        assert_eq!(join_input(" @nightowls.01 "), JoinInput::Vanity("nightowls.01".into()));
        // Not a name core accepts, but not a link either: core says what
        // a name looks like.
        assert_eq!(join_input("night owls"), JoinInput::Vanity("night owls".into()));
        assert_eq!(serde_json::to_value(join_input("a.01")).unwrap(), serde_json::json!({"kind": "vanity", "value": "a.01"}));
    }

    #[test]
    fn small_form_helpers() {
        assert_eq!(emoji_name_for_file("Party Parrot!.png"), "party_parrot");
        assert_eq!(emoji_name_for_file("my--emoji.png"), "my_emoji");
        assert_eq!(emoji_name_for_file("café.png"), "caf");
        assert_eq!(emoji_name_for_file("/tmp/x/Big_Cat.webp"), "big_cat");
        assert_eq!(emoji_name_for_file(".png"), "png");
        assert_eq!(emoji_name_for_file(&format!("{}.png", "a".repeat(40))).len(), 32);
        assert_eq!(animated_emoji_too_big(300 * 1024), None);
        assert_eq!(animated_emoji_too_big(300 * 1024 + 1).as_deref(), Some("Animated emoji must be under 300 KB (this one is 301 KB)."));
        let none: Vec<String> = vec![];
        assert_eq!(listing_tags(&none, "late_night, #Owls ,-owls-, late night"), ["late-night", "owls"]);
        assert_eq!(listing_tags(&none, "a-very-long-tag-name-x"), ["a-very-long-tag-name"]);
        assert_eq!(listing_tags(&["a".into(), "b".into(), "c".into(), "d".into()], "e\nf"), ["a", "b", "c", "d", "e"]);
        assert_eq!(automod_words(&none, "spam, scam\nHeck\nheck\n*\n *darn* "), ["spam", "scam", "heck", "*darn*"]);
        assert_eq!(automod_words(&["spam".into()], "SPAM, eggs"), ["spam", "eggs"]);
        let shelf = |id: &str, name: &str, kinds: &[&str]| Shelf { id: id.into(), name: name.into(), kinds: kinds.iter().map(|k| k.to_string()).collect() };
        let cats = [shelf("t", "Text Channels", &["text", "voice"]), shelf("v", "Voice Channels", &[])];
        assert_eq!(default_category(&cats, ChannelKind::Voice), Some("v"));
        assert_eq!(default_category(&cats, ChannelKind::Text), Some("t"));
        assert_eq!(default_category(&cats[..1], ChannelKind::Stage), Some("t"));
        assert_eq!(default_category(&[], ChannelKind::Voice), None);
        // Whatever its owner calls it.
        let cats = [shelf("t", "Textkanäle", &["text", "voice"]), shelf("e", "Leer", &[]), shelf("s", "Sprachkanäle", &["voice", "stage"])];
        assert_eq!((default_category(&cats, ChannelKind::Voice), default_category(&cats, ChannelKind::Text)), (Some("s"), Some("t")));
    }

    #[test]
    fn offline_people_last() {
        use crate::views::{MemberSection, MemberView};
        let mv = |name: &str, presence: &str| MemberView { aci: name.into(), name: name.into(), presence: presence.into(), ..Default::default() };
        let sections = vec![
            MemberSection { title: "Moderator".into(), color: Some(1), offline: false, members: vec![mv("Ada", "offline")] },
            MemberSection { title: "Members".into(), color: None, offline: false, members: vec![mv("Bo", ""), mv("Cy", "idle"), mv("Di", "offline"), mv("Ed", "online")] },
        ];
        let out = by_presence(sections);
        let names: Vec<Vec<&str>> = out.iter().map(|s| s.members.iter().map(|m| m.name.as_str()).collect()).collect();
        assert_eq!(out.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Members", "Offline"]);
        assert_eq!(names, [vec!["Cy", "Ed", "Bo"], vec!["Ada", "Di"]]);
        // Nobody shares: as they were.
        let quiet = vec![MemberSection { title: "Members".into(), color: None, offline: false, members: vec![mv("Bo", "")] }];
        assert_eq!(by_presence(quiet.clone()), quiet);
    }

    #[test]
    fn badges_count_what_discord_counts() {
        use crate::views::{Badge, ChannelView};
        let b = |kind: &str, text: &str| Some(Badge { kind: kind.into(), text: text.into() });
        // Servers: mentions only (the unread pill says the rest); Home: every unread message.
        assert_eq!(Badge::for_server(false, 5, 0), None);
        assert_eq!(Badge::for_server(false, 5, 3), b("mention", "3"));
        assert_eq!(Badge::for_server(true, 3, 1), b("unread", "3"));
        assert_eq!(Badge::for_server(false, 0, 150), b("mention", "99+"));
        let ch = |kind: &str, unread, mentions, muted| ChannelView { kind: kind.into(), unread, mentions, muted, ..Default::default() };
        assert_eq!(Badge::for_channel(&ch("text", 7, 0, false)), None, "a server channel's unread is its bold name");
        assert_eq!(Badge::for_channel(&ch("text", 7, 150, true)), b("mention", "99+"));
        assert_eq!(Badge::for_channel(&ch("dm", 4, 0, false)), b("unread", "4"));
        assert_eq!(Badge::for_channel(&ch("group", 4, 1, true)), b("mention", "1"), "muted: mentions only");
        assert_eq!(Badge::for_channel(&ch("group", 4, 0, true)), None);
    }

    #[test]
    fn template_preview_reads_before_creating() {
        let p = template_preview("not json");
        assert!(p.error.unwrap().starts_with("not a server template"));
        let t = crate::template::Template::of(&setup().m);
        let p = template_preview(&serde_json::to_string(&t).unwrap());
        assert_eq!(p.line.as_deref(), Some("S — 1 channel · 4 roles · 0 categories"));
    }

    #[test]
    fn audit_words_resolve_channels_and_say_it_in_sentences() {
        let ch = |id: &str| (id == "c0ffee").then(|| "#builds".to_string());
        let words = |kind: &str, target: &str, detail: &str| audit_words(kind, "Ada", target, detail, "", &ch);
        let line = |kind: &str, target: &str, detail: &str| words(kind, target, detail).line.plain();
        let w = words("webhook_create", "c0ffee", "CI bot");
        assert_eq!((w.line.plain().as_str(), w.detail.as_str()), ("Ada created webhook CI bot", "In #builds"));
        assert_eq!(w.line.0.iter().filter(|s| s.bold).map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Ada", "CI bot"]);
        let w = words("follow_delete", "gone", "Other #news");
        assert_eq!((w.line.plain().as_str(), w.detail.as_str()), ("Ada stopped following into a deleted channel", "From Other #news"));
        assert_eq!(line("invites_update", "S", "approval"), "Ada set the invite link to Ask to join");
        assert_eq!(line("vanity_update", "S", "nightowls.01"), "Ada set the vanity name to nightowls.01");
        assert_eq!(line("member_leave", "Ada", ""), "Ada left");
        assert_eq!(audit_words("member_ban", "Ada", "Bo", "", "spamming", &ch).line.plain(), "Ada banned Bo: spamming");
        let t = words("member_timeout", "Bo", "until 1797174000000");
        assert_eq!((t.line.plain().as_str(), t.detail.as_str(), t.until), ("Ada timed out Bo", "", Some(1_797_174_000_000)));
        assert_eq!(audit_until(Local::new(1_797_343_500_000, 0), Local::new(1_797_350_000_000, 0), false), "Until Today at 2:05 PM");
        assert_eq!(words("role_update", "Mod", "name: A → B, permissions +kick_members -ban_members").detail, "name: A → B, permissions: +Kick Members −Ban Members");
        assert_eq!(words("role_update", "Mod", "permissions ").detail, "permissions: ", "no panic on an empty list");
        assert_eq!(words("role_update", "Mod", "permissions +é").detail, "permissions: +é");
        assert_eq!(line("some_new_kind", "x", "y"), "Ada some new kind x");
        // Every kind describe() logs has its own words and a group.
        for k in [
            "server_update", "owner_transfer", "automod_update", "rules_update", "onboarding_update", "vanity_update", "listing_update", "directory_create",
            "directory_delete", "invites_update", "invite_limits_update", "invite_create", "invite_delete", "follow_create", "follow_delete", "webhook_create",
            "webhook_delete", "channel_create", "channel_update", "channel_delete", "category_create", "category_update", "category_delete", "role_create",
            "role_update", "role_delete", "member_add", "member_leave", "member_kick", "member_ban", "member_unban", "member_role_add", "member_role_remove",
            "member_nickname", "member_timeout", "member_timeout_remove", "emoji_create", "emoji_delete", "sticker_update", "event_create", "event_update",
            "event_cancel", "event_delete", "thread_create", "thread_update", "thread_archive", "thread_unarchive", "thread_delete",
        ] {
            assert!(!line(k, "t", "d").contains(&k.replace('_', " ")), "{k} has no words");
            assert!(AUDIT_GROUPS.iter().any(|g| g.0 == audit_group(k)), "{k}");
        }
        assert_eq!(audit_group("webhook_create"), "integrations");
        assert_eq!(audit_group("invite_create"), "invites");
        assert_eq!(audit_group("onboarding_update"), "server");
    }
}
