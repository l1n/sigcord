//! The server manifest: everything Discord has that Signal does not.
//!
//! A server is a set of Signal groups (one per channel, plus a hidden control
//! group) and this manifest, which travels as a full snapshot inside the
//! control group. Each snapshot carries a version; clients keep the highest
//! valid version they have seen (ties broken by author ACI so every client
//! converges on the same document).

use crate::ids::*;
use crate::lang::Word;
use crate::{tr, word};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The role colours the editor offers; a new role takes the first.
pub const ROLE_COLORS: [u32; 9] = [0x5865F2, 0x2ECC71, 0x9B59B6, 0xE91E63, 0xF1C40F, 0xE67E22, 0xE74C3C, 0x1ABC9C, 0x95A5A6];

/// Permission bits, a deliberately small subset of Discord's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Permissions(pub u32);

impl Permissions {
    pub const SEND_MESSAGES: Permissions = Permissions(1 << 0);
    pub const ADD_REACTIONS: Permissions = Permissions(1 << 1);
    pub const MANAGE_CHANNELS: Permissions = Permissions(1 << 2);
    pub const MANAGE_ROLES: Permissions = Permissions(1 << 3);
    pub const MANAGE_EMOJI: Permissions = Permissions(1 << 4);
    pub const KICK_MEMBERS: Permissions = Permissions(1 << 5);
    pub const BAN_MEMBERS: Permissions = Permissions(1 << 6);
    pub const MANAGE_SERVER: Permissions = Permissions(1 << 7);
    pub const INVITE_MEMBERS: Permissions = Permissions(1 << 8);
    /// Time members out (Discord's "moderate members").
    pub const MODERATE_MEMBERS: Permissions = Permissions(1 << 9);
    /// Create, edit and delete scheduled events.
    pub const MANAGE_EVENTS: Permissions = Permissions(1 << 10);
    /// @everyone, @here and roles that aren't mentionable ping people.
    pub const MENTION_EVERYONE: Permissions = Permissions(1 << 11);
    /// Create and remove incoming webhooks.
    pub const MANAGE_WEBHOOKS: Permissions = Permissions(1 << 12);
    pub const ADMINISTRATOR: Permissions = Permissions(1 << 31);

    pub const NONE: Permissions = Permissions(0);
    pub const ALL: Permissions = Permissions(u32::MAX);
    /// What @everyone gets in a new server.
    pub const DEFAULT_EVERYONE: Permissions =
        Permissions(Self::SEND_MESSAGES.0 | Self::ADD_REACTIONS.0 | Self::INVITE_MEMBERS.0);
    /// Anything that requires being a Signal group admin to carry out.
    pub const NEEDS_SIGNAL_ADMIN: Permissions = Permissions(
        Self::MANAGE_CHANNELS.0
            | Self::MANAGE_ROLES.0
            | Self::KICK_MEMBERS.0
            | Self::BAN_MEMBERS.0
            | Self::MANAGE_SERVER.0
            | Self::ADMINISTRATOR.0,
    );

    pub fn contains(self, other: Permissions) -> bool {
        if self.0 & Self::ADMINISTRATOR.0 != 0 {
            return true;
        }
        self.0 & other.0 == other.0
    }
    pub fn intersects(self, other: Permissions) -> bool {
        self.0 & other.0 != 0
    }
    pub fn union(self, other: Permissions) -> Permissions {
        Permissions(self.0 | other.0)
    }

    /// What a channel's overrides can change: posting and reacting
    /// (seeing it is the channel's visibility, kept by group membership).
    pub const CHANNEL_SCOPED: Permissions = Permissions(Self::SEND_MESSAGES.0 | Self::ADD_REACTIONS.0);

    const NAMED: [(Permissions, &'static str); 14] = [
            (Permissions::SEND_MESSAGES, "send_messages"),
            (Permissions::ADD_REACTIONS, "add_reactions"),
            (Permissions::MANAGE_CHANNELS, "manage_channels"),
            (Permissions::MANAGE_ROLES, "manage_roles"),
            (Permissions::MANAGE_EMOJI, "manage_emoji"),
            (Permissions::KICK_MEMBERS, "kick_members"),
            (Permissions::BAN_MEMBERS, "ban_members"),
            (Permissions::MANAGE_SERVER, "manage_server"),
            (Permissions::INVITE_MEMBERS, "invite_members"),
            (Permissions::MODERATE_MEMBERS, "moderate_members"),
            (Permissions::MANAGE_EVENTS, "manage_events"),
            (Permissions::MENTION_EVERYONE, "mention_everyone"),
            (Permissions::MANAGE_WEBHOOKS, "manage_webhooks"),
            (Permissions::ADMINISTRATOR, "administrator"),
        ];

    /// Every permission, its name and its words, in the role editor's
    /// order (Discord's: the everyday ones first, the dangerous ones last),
    /// cased as Discord's. Both apps show these words, in the role editor
    /// (`admin_view::role_editor`), a channel's overrides
    /// (`channel_editor::override_choices`) and the audit log; the role
    /// editor's were "Send messages" while the overrides' were "Send
    /// Messages".
    pub const LABELS: [(Permissions, &'static str, Word); 14] = [
        (Permissions::SEND_MESSAGES, "send_messages", word!("Send Messages", in "a permission")),
        (Permissions::ADD_REACTIONS, "add_reactions", word!("Add Reactions", in "a permission")),
        (Permissions::INVITE_MEMBERS, "invite_members", word!("Invite Members", in "a permission")),
        (Permissions::MANAGE_CHANNELS, "manage_channels", word!("Manage Channels", in "a permission")),
        (Permissions::MANAGE_ROLES, "manage_roles", word!("Manage Roles", in "a permission")),
        (Permissions::MANAGE_EMOJI, "manage_emoji", word!("Manage Emoji", in "a permission")),
        (Permissions::KICK_MEMBERS, "kick_members", word!("Kick Members", in "a permission")),
        (Permissions::BAN_MEMBERS, "ban_members", word!("Ban Members", in "a permission")),
        (Permissions::MODERATE_MEMBERS, "moderate_members", word!("Time Out Members", in "a permission")),
        (Permissions::MANAGE_EVENTS, "manage_events", word!("Manage Events", in "a permission")),
        (Permissions::MANAGE_WEBHOOKS, "manage_webhooks", word!("Manage Webhooks", in "a permission")),
        (Permissions::MENTION_EVERYONE, "mention_everyone", word!("Mention @everyone, @here and All Roles", in "a permission")),
        (Permissions::MANAGE_SERVER, "manage_server", word!("Manage Server", in "a permission")),
        (Permissions::ADMINISTRATOR, "administrator", word!("Administrator", in "a permission")),
    ];

    /// A permission's words, by its name ("kick_members" → "Kick Members").
    pub fn label(name: &str) -> Option<&'static str> {
        Self::LABELS.iter().find(|(_, n, _)| *n == name).map(|(_, _, l)| l.text())
    }

    pub fn intersection(self, other: Permissions) -> Permissions {
        Permissions(self.0 & other.0)
    }
    pub fn difference(self, other: Permissions) -> Permissions {
        Permissions(self.0 & !other.0)
    }

    /// A permission by its name ("send_messages").
    pub fn from_name(name: &str) -> Option<Permissions> {
        Self::NAMED.iter().find(|(_, n)| *n == name).map(|(p, _)| *p)
    }

    /// The union of the named permissions; unknown names are ignored.
    pub fn from_names<S: AsRef<str>>(names: &[S]) -> Permissions {
        names.iter().filter_map(|n| Self::from_name(n.as_ref())).fold(Permissions::NONE, Permissions::union)
    }

    pub fn names(self) -> Vec<&'static str> {
        const ALL: [(Permissions, &str); 14] = Permissions::NAMED;
        ALL.iter()
            .filter(|(p, _)| self.0 & p.0 != 0)
            .map(|(_, n)| *n)
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub id: RoleId,
    pub name: String,
    /// 0xRRGGBB
    pub color: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    /// Higher sorts first and outranks lower roles.
    pub position: i32,
    pub permissions: Permissions,
    /// Show members with this role as their own section in the member list.
    #[serde(default)]
    pub hoist: bool,
    /// Anyone may @mention it (else only people with mention_everyone).
    #[serde(default, skip_serializing_if = "is_false")]
    pub mentionable: bool,
}

/// The group mentions in a message's text that its author may make.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupMentions {
    /// @everyone or @here (there's no presence, so they're the same).
    pub everyone: bool,
    pub roles: Vec<RoleId>,
}

/// Whom one group mention names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupTarget {
    /// @everyone or @here.
    Everyone,
    Role(RoleId),
}

/// The length in bytes of `name` at the start of `text`, compared without
/// case (all of Unicode's, not only ASCII's), if it's there.
fn caseless_prefix(text: &str, name: &str) -> Option<usize> {
    let want: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
    let mut got = Vec::with_capacity(want.len());
    for (j, c) in text.char_indices() {
        got.extend(c.to_lowercase());
        if got.len() >= want.len() {
            return (got == want).then_some(j + c.len_utf8());
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: CategoryId,
    pub name: String,
    pub position: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    #[default]
    Text,
    /// Signal "only admins can send" group.
    Announcement,
    /// A voice channel: its Signal group's call is always there to join
    /// (anyone who can see the channel), and its chat is the call's chat.
    Voice,
    /// A stage (Discord's): a voice channel where only the speakers
    /// (`Manifest::stages`) talk and everyone else listens. Listeners raise
    /// a hand; stage moderators (manage_channels or moderate_members) bring
    /// them up. Our apps keep listeners muted, and moderators' apps ask any
    /// listener who unmutes anyway (from Signal's app) to mute, which
    /// Signal's apps do.
    Stage,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "roles")]
pub enum Visibility {
    #[default]
    Everyone,
    /// Only members holding at least one of these roles (plus administrators) are
    /// put in the channel's Signal group.
    Roles(BTreeSet<RoleId>),
}

/// Who a channel permission override is for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrideTarget {
    Everyone,
    Role(RoleId),
    Member(Aci),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Override {
    pub target: OverrideTarget,
    #[serde(default)]
    pub allow: Permissions,
    #[serde(default)]
    pub deny: Permissions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: ChannelId,
    pub group: GroupRef,
    pub name: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<CategoryId>,
    pub position: i32,
    #[serde(default)]
    pub kind: ChannelKind,
    #[serde(default)]
    pub visibility: Visibility,
    /// Only members who follow it are put in its Signal group. Big servers
    /// make most channels opt-in: nobody can be in (or decrypt the traffic
    /// of) 100k Signal groups.
    #[serde(default, skip_serializing_if = "is_false")]
    pub opt_in: bool,
    /// Seconds each member waits between messages (0: off). Members who
    /// can manage channels aren't held.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slowmode: u32,
    /// A forum (Discord's): every post is a thread, and plain messages
    /// aren't posted in it by our apps.
    #[serde(default, skip_serializing_if = "is_false")]
    pub forum: bool,
    /// A media channel (Discord's): a forum whose posts each carry an
    /// image or video, shown as a gallery.
    #[serde(default, skip_serializing_if = "is_false")]
    pub media: bool,
    /// Age-restricted: each member's app asks once whether they're 18 or
    /// over before showing it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub age_restricted: bool,
    /// Tags posts in a forum can carry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Discord's permission overwrites for this channel: @everyone's, then
    /// the roles' together, then a member's own, each taking bits away and
    /// then giving them. Only `Permissions::CHANNEL_SCOPED` bits count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<Override>,
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    #[serde(default)]
    pub roles: BTreeSet<RoleId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    /// Put this member in the hidden control group. Turn off for people who
    /// only use the official Signal app, so they don't see sync traffic.
    #[serde(default = "yes")]
    pub sync: bool,
    #[serde(default)]
    pub joined_at: u64,
    /// Opt-in channels this member follows. Following grants nothing: the
    /// channel must still be visible to them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub follows: BTreeSet<ChannelId>,
    /// Timed out until then (ms): they can read but not post or react.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_until: Option<u64>,
    /// Events this member is interested in (their own choice).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub interested: BTreeSet<String>,
    /// The revision of the server's rules this member agreed to.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub agreed_rules: u32,
    /// Their onboarding answers (question id → option ids), and whether
    /// they've been through it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, BTreeSet<String>>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub onboarded: bool,
}

/// A thread (Discord's): a named conversation hanging off one message.
/// Its messages are the ones replying to the root, or to another message in
/// the thread (so official Signal clients see replies, and their replies to
/// thread messages land in the thread too).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: String,
    pub channel: ChannelId,
    pub root_author: Aci,
    pub root_sent_at: u64,
    pub name: String,
    pub created_by: Aci,
    /// Replies to the root from before this stay in the channel.
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub archived: bool,
    /// A forum post's tags, from its channel's.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<String>,
}

impl Thread {
    /// When its oldest message can be from. Its root, but for a thread older
    /// than that: a bridged one someone wrote in before its past was copied
    /// hangs off a line naming it, newer than what was said in it.
    pub fn since(&self) -> u64 {
        self.root_sent_at.min(self.created_at)
    }
}

/// A scheduled event (Discord's), in a channel or at a place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Start and end, ms.
    pub start: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<ChannelId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    pub created_by: Aci,
    #[serde(default, skip_serializing_if = "is_false")]
    pub cancelled: bool,
}
fn yes() -> bool {
    true
}

/// A server emoji: one sticker in one of the server's sticker packs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomEmoji {
    /// Used as :name: in text.
    pub name: String,
    pub pack: PackRef,
    pub sticker_id: u32,
    /// The real emoji official Signal clients see instead (reactions must be
    /// real emoji or Signal-Android drops them).
    pub fallback: String,
    /// An APNG or animated WebP.
    #[serde(default, skip_serializing_if = "is_false")]
    pub animated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPackEntry {
    pub pack: PackRef,
    pub title: String,
}

/// Names a snapshot exactly: two devices of one account can both produce
/// "version 7 by Ada" from the same base, so the snapshot's chain id is part
/// of the name (see [`crate::delta`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParentRef {
    pub version: u64,
    pub author: Aci,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub server_id: ServerId,
    pub version: u64,
    pub updated_by: Aci,
    pub updated_at: u64,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_emoji: Option<String>,
    pub owner: Aci,
    pub control_group: GroupRef,
    /// The snapshot this one was edited from, as (version, author). Receivers
    /// validate the change against exactly that parent, so every client
    /// judges a snapshot the same way even when edits conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ParentRef>,
    /// This snapshot's chain id: H(parent id, delta), or a hash of the whole
    /// content for a server's first snapshot. Empty while being edited.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub everyone_permissions: Permissions,
    #[serde(default)]
    pub categories: Vec<Category>,
    #[serde(default)]
    /// Persistent (structure-sharing) collections: a server can have 100k
    /// channels, and every snapshot in the engine's history shares all but
    /// what changed. Cloning a manifest is O(1).
    pub channels: imbl::Vector<Channel>,
    #[serde(default)]
    pub roles: Vec<Role>,
    #[serde(default)]
    pub members: imbl::OrdMap<Aci, Member>,
    #[serde(default)]
    pub bans: imbl::OrdSet<Aci>,
    /// People who were kicked or left. The reconciler removes them from every
    /// group (even open channels, where it otherwise leaves strangers alone).
    /// Re-inviting someone takes them off this list.
    #[serde(default)]
    pub removed: imbl::OrdSet<Aci>,
    #[serde(default)]
    pub emoji: Vec<CustomEmoji>,
    #[serde(default)]
    pub sticker_packs: Vec<StickerPackEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Event>,
    #[serde(default, skip_serializing_if = "imbl::OrdMap::is_empty")]
    pub threads: imbl::OrdMap<String, Thread>,
    #[serde(default, skip_serializing_if = "AutoMod::is_off")]
    pub automod: AutoMod,
    /// Rules members agree to before posting (Discord's rules screening),
    /// and their revision: changing them asks everyone again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rules_rev: u32,
    /// Who the server's invite link lets in.
    #[serde(default, skip_serializing_if = "InviteMode::is_off")]
    pub invites: InviteMode,
    /// When the link stops working, and how many it may let in.
    #[serde(default, skip_serializing_if = "InviteLimits::is_none")]
    pub invite_limits: InviteLimits,
    /// Discord's many invites: codes riding on the one link, each with its
    /// own expiry and uses (see `invite_code.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invite_codes: Vec<InviteCode>,
    /// Discord's onboarding: questions whose answers give roles and
    /// follow channels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub onboarding: Vec<OnboardingQuestion>,
    /// Announcement channels of other servers followed into ours.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channel_follows: Vec<ChannelFollow>,
    /// Incoming webhooks (see `webhook.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub webhooks: Vec<Webhook>,
    /// Bridges to elsewhere (Discord): members whose posts headed
    /// `🪝 Name` show as that name (see `bridge.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bridges: Vec<Bridge>,
    /// Slash commands, each answered by a member's bot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<SlashCommand>,
    /// Discord's vanity URL: a short name to join by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vanity: Option<Vanity>,
    /// Discord's discovery listing, for directory channels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<Listing>,
    /// This server's directory channels: invite links posted there are
    /// listed in our apps' Discover view.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub directories: BTreeSet<ChannelId>,
    /// Who's on each stage channel's stage now (never an empty set).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stages: BTreeMap<ChannelId, BTreeSet<Aci>>,
    /// The owner deleted the server (see DESIGN.md, Deleting a server):
    /// final. Nothing builds on a deleted snapshot, and it outranks every
    /// other, so every client ends there whatever it saw first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// Why the change that made this snapshot was made (a moderator's
    /// reason), from the delta that carried it. Not part of the snapshot:
    /// never serialised, never compared (see `mod_reason.rs`).
    #[serde(skip)]
    pub reason: crate::mod_reason::ChangeReason,
}

/// The most speakers a stage has at once (Discord's).
pub const MAX_STAGE_SPEAKERS: usize = 50;

/// A name to join by: the Signal username (`nightowls.01`) of a member's
/// account (`host`, usually its guild-admind) that answers a direct
/// message "join" with the invite link. Official Signal users can do that
/// by hand; our apps do it for you.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vanity {
    pub name: String,
    pub host: Aci,
}

/// How the server describes itself in directories.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

pub const MAX_LISTING: usize = 300;
pub const MAX_LISTING_TAGS: usize = 5;
pub const MAX_DIRECTORIES: usize = 10;

/// A Signal username: a nickname of 3 to 32 letters, digits and
/// underscores (not starting with a digit), a dot, and 2 to 9 digits.
pub fn valid_username(s: &str) -> bool {
    let Some((nick, disc)) = s.split_once('.') else { return false };
    (3..=32).contains(&nick.len())
        && nick.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !nick.starts_with(|c: char| c.is_ascii_digit())
        && (2..=9).contains(&disc.len())
        && disc.bytes().all(|b| b.is_ascii_digit())
        && !(disc.len() > 2 && disc.starts_with('0'))
        && disc != "00"
}

/// A listing tag: 1 to 20 lowercase letters, digits and dashes.
pub fn valid_listing_tag(s: &str) -> bool {
    (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A slash command: `/name args` posted in a channel is answered by `bot`'s
/// app (guild-admind running the program its operator set up).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommand {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// What to type after it, for the autocomplete ("<city>").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub usage: String,
    pub bot: Aci,
    /// Typed (`/name args`), or used on a message or on a member.
    #[serde(default, skip_serializing_if = "CommandKind::is_chat")]
    pub kind: CommandKind,
    /// Only members with one of these roles may use it (empty: everyone).
    /// Whoever can manage commands always may. A deleted role matches no one.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub roles: BTreeSet<RoleId>,
    /// Only in these channels (empty: all of them).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub channels: BTreeSet<ChannelId>,
    /// What it takes after its name (Discord's options): `/name city: Paris`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<crate::options::CommandOption>,
}

/// How many roles or channels a command can be limited to.
pub const MAX_COMMAND_LIMITS: usize = 50;

/// What a command is used on (Discord's command types). Using one is
/// always an ordinary message, so official Signal users can use them too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandKind {
    /// Typed in the message box: `/name args`.
    #[default]
    Chat,
    /// From a message's Apps menu: sent as `/name`, replying to it.
    Message,
    /// From a member's Apps menu: sent as `/name @them`.
    User,
}

impl CommandKind {
    pub fn is_chat(&self) -> bool {
        *self == CommandKind::Chat
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            CommandKind::Chat => "chat",
            CommandKind::Message => "message",
            CommandKind::User => "user",
        }
    }

    pub fn parse(s: &str) -> Option<CommandKind> {
        match s {
            "" | "chat" => Some(CommandKind::Chat),
            "message" => Some(CommandKind::Message),
            "user" => Some(CommandKind::User),
            _ => None,
        }
    }
}

pub const MAX_COMMANDS: usize = 100;

/// A command's name: 1 to 32 of a-z, 0-9, - and _.
pub fn valid_command_name(n: &str) -> bool {
    (1..=32).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// An incoming webhook: posts to its URL show in `channel`, passed on by
/// `host`'s always-on app. Only the token's hash is kept here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Webhook {
    pub id: String,
    pub name: String,
    pub channel: ChannelId,
    pub host: Aci,
    /// SHA-256 (hex) of the URL's secret token.
    pub token_sha256: String,
    pub created_by: Aci,
}

pub const MAX_WEBHOOKS: usize = 50;

/// A bridge to another chat service (Discord). Its `host` is the bridge's
/// own account: its posts headed `🪝 Name` show as Name, in any channel,
/// as webhook posts do. Unlike a webhook it covers every channel, since a
/// bridged Discord server has hundreds, and it has no URL or token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bridge {
    pub id: String,
    /// What it bridges to, as people should see it ("Discord").
    pub name: String,
    pub host: Aci,
    pub created_by: Aci,
    /// The channels it carries, as it says itself: our apps put its mark
    /// on them. `None`: a bridge from before it said, whose channels we
    /// guess at (`engine/bridge.rs`); none at all is an empty list. Outside
    /// every snapshot's id, and never a reason to refuse an edit: an older
    /// app doesn't see it (see DESIGN.md, Bridges).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<BTreeSet<ChannelId>>,
    /// The sticker packs of emoji that aren't its Discord server's own
    /// (`guest_emoji.rs`), by id. Outside every snapshot's id too: an older
    /// app doesn't see it, and offers them with the server's.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub guests: BTreeSet<String>,
}

impl Bridge {
    /// Its posts are in Discord's markdown (`crate::discord`).
    pub fn is_discord(&self) -> bool {
        crate::discord::is_discord(&self.name)
    }
}

pub const MAX_BRIDGES: usize = 10;

/// An announcement channel of another server, followed into one of ours
/// (Discord's "Follow"). Its posts are passed on by `by`'s app, which is
/// in both, as `📢 {source} · {author}` and the post.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelFollow {
    pub id: String,
    /// The followed channel's Signal group, and how to name it.
    pub source_group: GroupId,
    pub source: String,
    /// Our channel the posts go to.
    pub target: ChannelId,
    /// Whose app passes them on.
    pub by: Aci,
    /// Only posts after this (ms).
    pub since: u64,
    /// Which of `by`'s devices passes posts on at once (a random id each
    /// install of our apps keeps). Their other devices wait, and pass a
    /// post on only if no copy has turned up, so a follower with the app on
    /// two devices doesn't post everything twice. None: follows from before
    /// this, where every device waits a random moment and checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

/// At most this many follows per server.
pub const MAX_CHANNEL_FOLLOWS: usize = 100;

/// An onboarding question.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardingQuestion {
    pub id: String,
    pub title: String,
    /// Pick any number, or at most one.
    #[serde(default, skip_serializing_if = "is_false")]
    pub multiple: bool,
    /// Must be answered before posting.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    pub options: Vec<OnboardingOption>,
}

/// An answer to pick: the roles it gives, the opt-in channels it follows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardingOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<RoleId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<ChannelId>,
}

/// Onboarding's limits (Discord's).
pub const ONBOARDING_MAX_QUESTIONS: usize = 15;
pub const ONBOARDING_MAX_OPTIONS: usize = 50;

/// Discord's invite expiry and max uses, for the one invite link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteLimits {
    /// When it stops working (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<u32>,
    /// People let in through it since these limits were set.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uses: u32,
}

impl InviteLimits {
    pub fn is_none(&self) -> bool {
        *self == InviteLimits::default()
    }
    pub fn expired(&self, now: u64) -> bool {
        self.expires_at.is_some_and(|t| now >= t)
    }
    pub fn used_up(&self) -> bool {
        self.max_uses.is_some_and(|n| self.uses >= n)
    }
    /// How many more it may let in (`u32::MAX` without a limit).
    pub fn left(&self) -> u32 {
        self.max_uses.map(|n| n.saturating_sub(self.uses)).unwrap_or(u32::MAX)
    }
}

/// One of Discord's invites, as a code carried by the server's Signal link.
/// Someone arriving through it with our app tells `by`'s app the code, and
/// that app lets them in (approval links) while the code is good, counting
/// a use. Official Signal users see the ordinary link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteCode {
    pub code: String,
    /// Who made it; their app lets people in with it.
    pub by: Aci,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "InviteLimits::is_none")]
    pub limits: InviteLimits,
}

impl InviteCode {
    pub fn live(&self, now: u64) -> bool {
        !self.limits.expired(now) && !self.limits.used_up()
    }
}

/// At most this many invite codes per server.
pub const MAX_INVITE_CODES: usize = 100;

/// Discord's invites, over the control group's Signal invite link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InviteMode {
    #[default]
    Off,
    /// Whoever has the link asks to join; someone who may invite lets them in.
    Approval,
    /// Whoever has the link joins (our apps let them in on sight).
    Open,
}

impl InviteMode {
    pub fn is_off(&self) -> bool {
        *self == InviteMode::Off
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            InviteMode::Off => "off",
            InviteMode::Approval => "approval",
            InviteMode::Open => "open",
        }
    }
}

/// AutoMod's keyword filter: our apps won't send a message with one of
/// these words, and flag ones that arrive anyway (from official apps).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoMod {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// Roles the filter doesn't apply to (nor does it to anyone who
    /// manages the server).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub exempt_roles: BTreeSet<RoleId>,
    /// Preset word lists turned on (see `automod::PRESETS`).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub presets: BTreeSet<String>,
    /// Words the presets shouldn't catch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow: Vec<String>,
    /// Spam heuristics (see `spam.rs`): flooding, the same message in
    /// several channels, links from brand-new members.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spam: bool,
    /// Mention spam: the most people and roles one message may mention
    /// (@everyone and @here count as one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mention_limit: Option<u32>,
    /// Where the responder posts an alert about a flagged message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_channel: Option<ChannelId>,
    /// Time out whoever sends a flagged message, for this long (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u32>,
    /// Whose app alerts and times out (default: the owner's). Our apps
    /// won't send a flagged message; this is for ones sent from Signal's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responder: Option<Aci>,
}

impl AutoMod {
    pub fn is_off(&self) -> bool {
        self.words.is_empty() && self.mention_limit.is_none() && self.presets.is_empty() && !self.spam
    }
}

impl Manifest {
    /// Why AutoMod blocks this message from `author`, if it does: the
    /// blocked word, or "N mentions".
    pub fn automod_violation(&self, author: &Aci, body: &str, ranges: &[crate::rich::BodyRange]) -> Option<String> {
        self.automod_reason(author, body, ranges).map(|r| r.to_string())
    }

    /// [`Self::automod_violation`], as what it is rather than in words.
    pub fn automod_reason(&self, author: &Aci, body: &str, ranges: &[crate::rich::BodyRange]) -> Option<crate::automod::Reason> {
        use crate::automod::Reason;
        if self.automod.is_off() || self.automod_exempt(author) {
            return None;
        }
        if let Some(w) = crate::automod::matches(body, &self.automod.words) {
            return Some(Reason::Word { word: w.to_string() });
        }
        for id in &self.automod.presets {
            let words = crate::automod::preset(id).unwrap_or(&[]);
            if let Some(w) = crate::automod::matches_any(body, words.iter().copied(), &self.automod.allow) {
                return Some(Reason::Word { word: w.to_string() });
            }
        }
        let limit = self.automod.mention_limit?;
        let people: BTreeSet<&Aci> =
            ranges.iter().filter_map(|r| if let crate::rich::RangeKind::Mention { aci } = &r.kind { Some(aci) } else { None }).collect();
        let g = self.group_mentions(body, ranges, author);
        let n = people.len() + g.roles.len() + usize::from(g.everyone);
        (n as u64 > u64::from(limit)).then_some(Reason::Mentions { count: n })
    }

    /// Whose app acts on AutoMod's flags.
    pub fn automod_responder(&self) -> &Aci {
        self.automod.responder.as_ref().filter(|a| self.is_member(a)).unwrap_or(&self.owner)
    }
}

/// Why a manifest snapshot was not accepted. Its own words (`Display`) are
/// the log's and the callers' of our API; a person who asked for the change
/// gets [`Rejection::user_text`].
// Not translated: for the log and for callers.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Rejection {
    #[error("snapshot is for a different server")]
    WrongServer,
    #[error("version {got} is not newer than {have}")]
    Stale { have: u64, got: u64 },
    #[error("sender is not a member of the server")]
    NotMember,
    #[error("sender lacks permission: {0}")]
    MissingPermission(&'static str),
    #[error("only the owner can change ownership or the control group, or delete the server")]
    OwnerOnly,
    #[error("cannot act on a member whose top role is at or above your own")]
    Hierarchy,
    #[error("snapshot claims a different author than its sender")]
    Forged,
    /// What no app of ours lets a person ask for: one that asks is
    /// broken, or another's.
    #[error("invalid manifest: {0}")]
    Invalid(String),
    /// What a person can ask for (a count our apps don't check first):
    /// the log's words, and theirs.
    #[error("invalid manifest: {0}")]
    Refused(&'static str, Word),
    #[error("invalid manifest: onboarding: role {0} doesn't exist or carries permissions")]
    OnboardingRole(RoleId),
}

impl Rejection {
    /// What a person who asked for the change is told, in their language:
    /// whole sentences, where `Display` is a line of the log.
    pub fn user_text(&self) -> String {
        match self {
            Rejection::NotMember => tr!("You're not in this server.").into(),
            Rejection::MissingPermission(key) => match Permissions::label(key) {
                Some(permission) => tr!("You need the {permission} permission for that."),
                None => tr!("You don't have permission for that.").into(),
            },
            Rejection::OwnerOnly => tr!("Only the server's owner can do that.").into(),
            Rejection::Hierarchy => tr!("You can only do that to people and roles below your highest role, and only give permissions you have.").into(),
            Rejection::Refused(_, why) => why.text().into(),
            Rejection::OnboardingRole(_) => tr!("An onboarding answer gives a role that's gone, or one with permissions. Pick another role for it.").into(),
            Rejection::Stale { .. } => tr!("Someone else changed this server at the same moment. Try again.").into(),
            // Ours to mend, not theirs: why is as the log has it.
            Rejection::WrongServer | Rejection::Forged | Rejection::Invalid(_) => tr!("sigcord can't make that change ({why}).", in "a change to a server; why is a few technical words, in English", why = self),
        }
    }
}

impl Manifest {
    pub fn new(name: impl Into<String>, owner: Aci, control_group: GroupRef) -> Manifest {
        let mut members = BTreeMap::new();
        members.insert(
            owner.clone(),
            Member { sync: true, joined_at: now_ms(), ..Default::default() },
        );
        Manifest {
            server_id: ServerId::random(),
            version: 1,
            updated_by: owner.clone(),
            updated_at: now_ms(),
            name: name.into(),
            description: String::new(),
            icon_emoji: None,
            owner,
            control_group,
            parent: None,
            id: String::new(),
            everyone_permissions: Permissions::DEFAULT_EVERYONE,
            categories: vec![],
            channels: imbl::Vector::new(),
            roles: vec![],
            members: members.into(),
            bans: imbl::OrdSet::new(),
            removed: imbl::OrdSet::new(),
            emoji: vec![],
            sticker_packs: vec![],
            events: vec![],
            threads: imbl::OrdMap::new(),
            automod: AutoMod::default(),
            rules: vec![],
            rules_rev: 0,
            invites: InviteMode::Off,
            invite_limits: InviteLimits::default(),
            onboarding: vec![],
            channel_follows: vec![],
            invite_codes: vec![],
            webhooks: vec![],
            bridges: vec![],
            commands: vec![],
            vanity: None,
            listing: None,
            directories: BTreeSet::new(),
            stages: BTreeMap::new(),
            deleted: false,
            reason: Default::default(),
        }
    }

    /// Whether a role may be picked in onboarding: it gives nothing beyond
    /// what @everyone has but sending and reacting (otherwise anyone could
    /// give themselves moderation powers by answering a question).
    pub fn self_assignable(&self, r: &RoleId) -> bool {
        self.role(r).is_some_and(|role| {
            Permissions::CHANNEL_SCOPED.contains(role.permissions.difference(self.everyone_permissions))
        })
    }

    /// The roles and channels onboarding answers can give.
    pub fn onboarding_roles(&self) -> BTreeSet<&RoleId> {
        self.onboarding.iter().flat_map(|q| &q.options).flat_map(|o| &o.roles).collect()
    }

    /// The roles and follows these answers give.
    pub fn answers_give(&self, answers: &BTreeMap<String, BTreeSet<String>>) -> (BTreeSet<RoleId>, BTreeSet<ChannelId>) {
        let (mut roles, mut chans) = (BTreeSet::new(), BTreeSet::new());
        for q in &self.onboarding {
            let Some(picked) = answers.get(&q.id) else { continue };
            for o in q.options.iter().filter(|o| picked.contains(&o.id)) {
                roles.extend(o.roles.iter().cloned());
                chans.extend(o.channels.iter().cloned());
            }
        }
        (roles, chans)
    }

    /// Whether they still have to answer onboarding before posting.
    pub fn must_onboard(&self, who: &Aci) -> bool {
        self.onboarding.iter().any(|q| q.required)
            && !self.permissions_of(who).contains(Permissions::MANAGE_SERVER)
            && !self.members.get(who).is_some_and(|m| m.onboarded)
    }

    /// Check onboarding questions: unique ids, within limits, pointing at
    /// roles that may be picked and at channels that exist.
    // Not translated: the log's words; people get the `word!` beside them.
    pub fn check_onboarding(&self) -> Result<(), Rejection> {
        let bad = |log, why| Err(Rejection::Refused(log, why));
        if self.onboarding.len() > ONBOARDING_MAX_QUESTIONS {
            return bad("onboarding: too many questions", word!("Onboarding can ask 15 questions at most."));
        }
        let mut ids = BTreeSet::new();
        for q in &self.onboarding {
            if q.id.is_empty() || !ids.insert(&q.id) || q.title.trim().is_empty() {
                return bad("onboarding: each question needs its own id and a title", word!("Each onboarding question needs a title."));
            }
            if q.options.is_empty() || q.options.len() > ONBOARDING_MAX_OPTIONS {
                return bad("onboarding: 1 to 50 options per question", word!("Each onboarding question needs 1 to 50 answers."));
            }
            let mut opts = BTreeSet::new();
            for o in &q.options {
                if o.id.is_empty() || !opts.insert(&o.id) || o.label.trim().is_empty() {
                    return bad("onboarding: each option needs its own id and a label", word!("Each answer to an onboarding question needs a name."));
                }
                if let Some(r) = o.roles.iter().find(|r| !self.self_assignable(r)) {
                    return Err(Rejection::OnboardingRole(r.clone()));
                }
                if o.channels.iter().any(|c| self.channel(c).is_none()) {
                    return bad("onboarding: no such channel", word!("An onboarding answer leads to a channel that's gone."));
                }
            }
        }
        Ok(())
    }

    /// Does the invite link work just now: on, not expired, not used up?
    pub fn invite_live(&self, now: u64) -> bool {
        !self.invites.is_off() && !self.invite_limits.expired(now) && !self.invite_limits.used_up()
    }

    pub fn is_member(&self, who: &Aci) -> bool {
        self.members.contains_key(who) && !self.bans.contains(who)
    }

    pub fn role(&self, id: &RoleId) -> Option<&Role> {
        self.roles.iter().find(|r| &r.id == id)
    }

    pub fn channel(&self, id: &ChannelId) -> Option<&Channel> {
        self.channels.iter().find(|c| &c.id == id)
    }

    pub fn channel_by_group(&self, g: &GroupId) -> Option<&Channel> {
        self.channels.iter().find(|c| &c.group.id == g)
    }

    pub fn emoji_named(&self, name: &str) -> Option<&CustomEmoji> {
        self.emoji.iter().find(|e| e.name == name)
    }

    /// Whether `who` may use `cmd` in `channel`: Discord's per-command
    /// permissions (roles and channels).
    pub fn may_use(&self, cmd: &SlashCommand, who: &Aci, channel: &ChannelId) -> bool {
        (cmd.channels.is_empty() || cmd.channels.contains(channel))
            && (cmd.roles.is_empty()
                || self.permissions_of(who).contains(Permissions::MANAGE_WEBHOOKS)
                || self.members.get(who).is_some_and(|m| m.roles.iter().any(|r| cmd.roles.contains(r))))
    }

    /// Effective server-wide permissions.
    pub fn permissions_of(&self, who: &Aci) -> Permissions {
        if who == &self.owner {
            return Permissions::ALL;
        }
        let Some(m) = self.members.get(who) else { return Permissions::NONE };
        if self.bans.contains(who) {
            return Permissions::NONE;
        }
        m.roles
            .iter()
            .filter_map(|r| self.role(r))
            .fold(self.everyone_permissions, |acc, r| acc.union(r.permissions))
    }

    /// Position of the member's highest role; the owner outranks everything.
    pub fn top_position(&self, who: &Aci) -> i64 {
        if who == &self.owner {
            return i64::MAX;
        }
        self.members
            .get(who)
            .map(|m| {
                m.roles
                    .iter()
                    .filter_map(|r| self.role(r))
                    .map(|r| r.position as i64)
                    .max()
                    .unwrap_or(i64::MIN + 1)
            })
            .unwrap_or(i64::MIN)
    }

    /// The highest hoisted (or any) role, for name colour and member labels.
    pub fn top_role(&self, who: &Aci) -> Option<&Role> {
        let m = self.members.get(who)?;
        m.roles
            .iter()
            .filter_map(|r| self.role(r))
            .max_by_key(|r| r.position)
    }

    pub fn display_color(&self, who: &Aci) -> Option<u32> {
        let m = self.members.get(who)?;
        m.roles
            .iter()
            .filter_map(|r| self.role(r))
            .filter(|r| r.color != 0)
            .max_by_key(|r| r.position)
            .map(|r| r.color)
    }

    /// Can this member see (and therefore be in the Signal group of) a channel?
    /// Whether the member should be in this channel's Signal group.
    pub fn in_channel(&self, who: &Aci, ch: &Channel) -> bool {
        self.can_view(who, ch) && (!ch.opt_in || self.members.get(who).map(|m| m.follows.contains(&ch.id)).unwrap_or(false))
    }

    /// Follow is offered: an opt-in channel they can see and don't follow
    /// yet. Following never grants access, so it goes by `can_view`, not
    /// by whether the channel is role-gated: someone with its role follows
    /// it, and a channel manager who sees it without the role can't
    /// (`Client::follow_channel` refuses).
    pub fn can_follow(&self, who: &Aci, ch: &Channel) -> bool {
        ch.opt_in && self.can_view(who, ch) && !self.members.get(who).is_some_and(|m| m.follows.contains(&ch.id))
    }

    /// @everyone, @here and @Role in a message (`body` and its `ranges`),
    /// as `author` may use them (Discord's rules: mentionable roles for
    /// anyone, the rest with mention_everyone). Typed text, which official
    /// Signal apps send too; not in code. Exactly what the apps highlight
    /// ([`Self::group_mention_ranges`]).
    pub fn group_mentions(&self, body: &str, ranges: &[crate::rich::BodyRange], author: &Aci) -> GroupMentions {
        if !body.contains('@') {
            return GroupMentions::default();
        }
        let found = self.group_mention_ranges(&crate::rich::outside_code(body, ranges), author);
        GroupMentions {
            everyone: found.iter().any(|(_, t)| *t == GroupTarget::Everyone),
            roles: self.roles.iter().filter(|r| found.iter().any(|(_, t)| *t == GroupTarget::Role(r.id.clone()))).map(|r| r.id.clone()).collect(),
        }
    }

    /// Where `text` (a message's, its code blanked: see
    /// [`crate::rich::outside_code`]) mentions a group `author` may
    /// mention, as byte ranges with whom. An "@" not straight after a
    /// letter or digit, then the longest name there, in any case, ending
    /// where a word does: "@Night Shift" is the Night Shift role, not
    /// Night. One matcher for who is notified and what's highlighted.
    ///
    /// A bridge's account posts for others, who haven't its rights: theirs
    /// reach only the roles anyone may mention.
    pub fn group_mention_ranges(&self, text: &str, author: &Aci) -> Vec<(std::ops::Range<usize>, GroupTarget)> {
        if !text.contains('@') {
            return vec![];
        }
        let may_all = self.permissions_of(author).contains(Permissions::MENTION_EVERYONE) && !self.bridges.iter().any(|b| &b.host == author);
        let mut names: Vec<(&str, GroupTarget)> = vec![];
        if may_all {
            names.extend([("everyone", GroupTarget::Everyone), ("here", GroupTarget::Everyone)]);
        }
        names.extend(self.roles.iter().filter(|r| (r.mentionable || may_all) && !r.name.is_empty()).map(|r| (r.name.as_str(), GroupTarget::Role(r.id.clone()))));
        if names.is_empty() {
            return vec![];
        }
        names.sort_by_key(|(n, _)| std::cmp::Reverse(n.chars().count()));
        let mut out = vec![];
        for (i, _) in text.match_indices('@') {
            if text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric()) {
                continue;
            }
            let rest = &text[i + 1..];
            let hit = names.iter().find_map(|(n, t)| {
                let len = caseless_prefix(rest, n)?;
                (!rest[len..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_')).then(|| (len, t.clone()))
            });
            if let Some((len, t)) = hit {
                out.push((i..i + 1 + len, t));
            }
        }
        out
    }

    /// Whether a message's group mentions reach `who`.
    pub fn group_mentioned(&self, body: &str, ranges: &[crate::rich::BodyRange], author: &Aci, who: &Aci) -> bool {
        if author == who {
            return false;
        }
        let g = self.group_mentions(body, ranges, author);
        let Some(m) = self.members.get(who) else { return false };
        g.everyone || g.roles.iter().any(|r| m.roles.contains(r))
    }

    /// Someone's permissions in one channel: the server's, then the
    /// channel's overrides (Discord's order). Owners and administrators
    /// aren't overridden.
    pub fn permissions_in(&self, who: &Aci, ch: &Channel) -> Permissions {
        let base = self.permissions_of(who);
        if ch.overrides.is_empty() || base.contains(Permissions::ADMINISTRATOR) {
            return base;
        }
        let apply = |p: Permissions, o: (Permissions, Permissions)| {
            p.difference(o.1.intersection(Permissions::CHANNEL_SCOPED)).union(o.0.intersection(Permissions::CHANNEL_SCOPED))
        };
        let find = |t: &OverrideTarget| ch.overrides.iter().find(|o| &o.target == t).map(|o| (o.allow, o.deny));
        let mut p = base;
        if let Some(o) = find(&OverrideTarget::Everyone) {
            p = apply(p, o);
        }
        let roles = self.members.get(who).map(|m| &m.roles);
        let both = ch
            .overrides
            .iter()
            .filter(|o| matches!(&o.target, OverrideTarget::Role(r) if roles.is_some_and(|rs| rs.contains(r))))
            .fold((Permissions::NONE, Permissions::NONE), |(a, d), o| (a.union(o.allow), d.union(o.deny)));
        p = apply(p, both);
        if let Some(o) = find(&OverrideTarget::Member(who.clone())) {
            p = apply(p, o);
        }
        p
    }

    pub fn can_view(&self, who: &Aci, ch: &Channel) -> bool {
        if !self.is_member(who) {
            return false;
        }
        match &ch.visibility {
            Visibility::Everyone => true,
            Visibility::Roles(rs) => {
                // Like Discord: administrators see everything; managing
                // channels does not by itself let you read them.
                if self.permissions_of(who).contains(Permissions::ADMINISTRATOR) {
                    return true;
                }
                self.members
                    .get(who)
                    .map(|m| m.roles.iter().any(|r| rs.contains(r)))
                    .unwrap_or(false)
            }
        }
    }

    /// Should this member be a Signal admin of the server's groups? Admin
    /// rights in Signal are what let a client add and remove people.
    pub fn wants_signal_admin(&self, who: &Aci) -> bool {
        self.is_member(who) && self.permissions_of(who).intersects(Permissions::NEEDS_SIGNAL_ADMIN)
    }

    /// Take these roles out of the server, and from its members and channels.
    pub fn drop_roles(&mut self, roles: &BTreeSet<RoleId>) {
        self.clear_roles(roles, |_| true);
        self.roles.retain(|r| !roles.contains(&r.id));
    }

    /// Nobody of those `of` says has these roles any more, and they open no
    /// channel.
    pub fn clear_roles(&mut self, roles: &BTreeSet<RoleId>, of: impl Fn(&Aci) -> bool) {
        let held: Vec<Aci> = self.members.iter().filter(|(a, m)| !m.roles.is_disjoint(roles) && of(a)).map(|(a, _)| a.clone()).collect();
        for a in held {
            if let Some(m) = self.members.get_mut(&a) {
                m.roles.retain(|r| !roles.contains(r));
            }
        }
        for ch in self.channels.iter_mut() {
            if let Visibility::Roles(rs) = &mut ch.visibility {
                rs.retain(|r| !roles.contains(r));
            }
        }
    }

    pub fn sorted_roles(&self) -> Vec<&Role> {
        let mut r: Vec<&Role> = self.roles.iter().collect();
        r.sort_by(|a, b| b.position.cmp(&a.position).then(a.name.cmp(&b.name)));
        r
    }

    /// Channels grouped by category in display order. Uncategorised first.
    pub fn channel_tree(&self) -> Vec<(Option<&Category>, Vec<&Channel>)> {
        let mut cats: Vec<&Category> = self.categories.iter().collect();
        cats.sort_by_key(|c| (c.position, c.name.clone()));
        let mut out = vec![];
        let mut loose: Vec<&Channel> = self
            .channels
            .iter()
            .filter(|c| c.category.as_ref().map(|id| !self.categories.iter().any(|k| &k.id == id)).unwrap_or(true))
            .collect();
        loose.sort_by_key(|c| (c.position, c.name.clone()));
        if !loose.is_empty() {
            out.push((None, loose));
        }
        for cat in cats {
            let mut chans: Vec<&Channel> =
                self.channels.iter().filter(|c| c.category.as_ref() == Some(&cat.id)).collect();
            chans.sort_by_key(|c| (c.position, c.name.clone()));
            out.push((Some(cat), chans));
        }
        out
    }

    /// Structural checks that do not depend on who sent the snapshot.
    // Not translated: our apps ask for none of these.
    pub fn check_well_formed(&self) -> Result<(), Rejection> {
        let mut seen = BTreeSet::new();
        for c in &self.channels {
            if !seen.insert(c.group.id) || c.group.id == self.control_group.id {
                return Err(Rejection::Invalid(format!("group of #{} used twice", c.name)));
            }
            if let Some(cat) = &c.category {
                if !self.categories.iter().any(|k| &k.id == cat) {
                    return Err(Rejection::Invalid(format!("#{} has unknown category", c.name)));
                }
            }
        }
        let mut names = BTreeSet::new();
        for e in &self.emoji {
            if !names.insert(&e.name) {
                return Err(Rejection::Invalid(format!(":{}: defined twice", e.name)));
            }
            if !crate::emoji::is_valid_emoji_name(&e.name) {
                return Err(Rejection::Invalid(format!(":{}: is not a valid emoji name", e.name)));
            }
            if !crate::emoji::is_signal_reaction_emoji(&e.fallback) {
                return Err(Rejection::Invalid(format!(":{}: fallback is not a real emoji", e.name)));
            }
        }
        for m in self.members.values() {
            for r in &m.roles {
                if self.role(r).is_none() {
                    return Err(Rejection::Invalid(format!("member has unknown role {r}")));
                }
            }
        }
        if !self.members.contains_key(&self.owner) {
            return Err(Rejection::Invalid("owner is not a member".into()));
        }
        let mut roots = BTreeSet::new();
        for (id, t) in self.threads.iter() {
            if id != &t.id || t.name.trim().is_empty() || self.channel(&t.channel).is_none() || !roots.insert((&t.channel, &t.root_author, t.root_sent_at)) {
                return Err(Rejection::Invalid(format!("bad thread {id}")));
            }
        }
        let mut ids = BTreeSet::new();
        for e in &self.events {
            if !ids.insert(&e.id) || e.name.trim().is_empty() || e.end.is_some_and(|end| end < e.start) {
                return Err(Rejection::Invalid(format!("bad event {}", e.id)));
            }
        }
        Ok(())
    }

    /// Decide whether `next`, sent by `sender`, may replace `self`.
    ///
    /// Every change is checked against the sender's permissions in the
    /// *current* manifest, so a member cannot grant themselves a role and use
    /// it in the same snapshot.
    // Not translated: what's `Invalid`, no app of ours asks for. What a
    // person can ask for is `Refused`, a `word!`.
    pub fn validate_update(&self, next: &Manifest, sender: &Aci) -> Result<(), Rejection> {
        if next.server_id != self.server_id {
            return Err(Rejection::WrongServer);
        }
        if let Some(p) = &next.parent {
            if p.version != self.version || p.author != self.updated_by || (!self.id.is_empty() && p.id != self.id) {
                return Err(Rejection::Invalid("validated against the wrong parent".into()));
            }
        }
        if &next.updated_by != sender {
            return Err(Rejection::Forged);
        }
        if next.version <= self.version {
            return Err(Rejection::Stale { have: self.version, got: next.version });
        }
        if !self.is_member(sender) {
            return Err(Rejection::NotMember);
        }
        // Deleting is the owner's alone, changes nothing else, and is the
        // last change a server has (see DESIGN.md, Deleting a server).
        if self.deleted {
            return Err(Rejection::Invalid("the server was deleted".into()));
        }
        if next.deleted {
            if sender != &self.owner {
                return Err(Rejection::OwnerOnly);
            }
            let mut bare = next.clone();
            bare.deleted = false;
            (bare.version, bare.updated_by, bare.updated_at, bare.parent, bare.id, bare.reason) =
                (self.version, self.updated_by.clone(), self.updated_at, self.parent.clone(), self.id.clone(), self.reason.clone());
            if &bare != self {
                return Err(Rejection::Invalid("deleting the server changes nothing else".into()));
            }
            return Ok(());
        }
        next.check_well_formed()?;
        let p = self.permissions_of(sender);
        let need = |perm: Permissions, name: &'static str| {
            if p.contains(perm) {
                Ok(())
            } else {
                Err(Rejection::MissingPermission(name))
            }
        };

        if next.owner != self.owner || next.control_group != self.control_group {
            if sender != &self.owner {
                return Err(Rejection::OwnerOnly);
            }
        }
        if next.name != self.name
            || next.description != self.description
            || next.icon_emoji != self.icon_emoji
            || next.automod != self.automod
            || next.rules != self.rules
            || next.rules_rev != self.rules_rev
        {
            need(Permissions::MANAGE_SERVER, "manage_server")?;
        }
        // Following: channel managers set up follows their own apps pass
        // on, and may stop anyone's; anyone may stop their own.
        if next.channel_follows != self.channel_follows {
            if next.channel_follows.len() > MAX_CHANNEL_FOLLOWS {
                return Err(Rejection::Refused("too many follows", word!("This server follows as many channels as it can.")));
            }
            for f in next.channel_follows.iter().filter(|f| !self.channel_follows.contains(f)) {
                need(Permissions::MANAGE_CHANNELS, "manage_channels")?;
                if &f.by != sender || next.channel(&f.target).is_none() || self.channel_follows.iter().any(|o| o.id == f.id) {
                    return Err(Rejection::Invalid("a follow is added by whoever passes it on, into one of our channels".into()));
                }
            }
            for f in self.channel_follows.iter().filter(|f| !next.channel_follows.contains(f)) {
                if &f.by != sender {
                    need(Permissions::MANAGE_CHANNELS, "manage_channels")?;
                }
            }
        }
        if next.commands != self.commands {
            need(Permissions::MANAGE_WEBHOOKS, "manage_webhooks")?;
            if next.commands.len() > MAX_COMMANDS {
                return Err(Rejection::Invalid("too many commands".into()));
            }
            let mut names = BTreeSet::new();
            for c in &next.commands {
                if !valid_command_name(&c.name)
                    || !names.insert(&c.name)
                    || !next.is_member(&c.bot)
                    || c.description.chars().count() > 100
                    || c.usage.chars().count() > 100
                    || c.roles.len() > MAX_COMMAND_LIMITS
                    || c.channels.len() > MAX_COMMAND_LIMITS
                    || !crate::options::valid_options(&c.options)
                {
                    return Err(Rejection::Invalid("each command needs its own name (a-z, 0-9, -, _), a member's bot, and short text".into()));
                }
            }
        }
        if next.vanity != self.vanity {
            need(Permissions::MANAGE_SERVER, "manage_server")?;
            if let Some(v) = &next.vanity {
                if !valid_username(&v.name) || !next.is_member(&v.host) {
                    return Err(Rejection::Invalid("a vanity name is a member's Signal username, like nightowls.01".into()));
                }
            }
        }
        if next.listing != self.listing {
            need(Permissions::MANAGE_SERVER, "manage_server")?;
            if let Some(l) = &next.listing {
                let tags: BTreeSet<&String> = l.tags.iter().collect();
                if l.description.trim().is_empty()
                    || l.description.chars().count() > MAX_LISTING
                    || l.tags.len() > MAX_LISTING_TAGS
                    || tags.len() != l.tags.len()
                    || !l.tags.iter().all(|t| valid_listing_tag(t))
                {
                    return Err(Rejection::Refused("a listing needs a description (up to 300 characters) and up to 5 tags", word!("A server's listing needs a description of up to 300 characters, and has 5 tags at most.")));
                }
            }
        }
        // Stages: moderators bring people up and send them down; anyone
        // steps down by themselves.
        if next.stages != self.stages {
            let moderator = p.contains(Permissions::MANAGE_CHANNELS) || p.contains(Permissions::MODERATE_MEMBERS);
            let empty = BTreeSet::new();
            let ids: BTreeSet<&ChannelId> = next.stages.keys().chain(self.stages.keys()).collect();
            for id in ids {
                let (old, new) = (self.stages.get(id).unwrap_or(&empty), next.stages.get(id).unwrap_or(&empty));
                if old == new {
                    continue;
                }
                if next.stages.get(id).is_some_and(|s| s.is_empty()) {
                    return Err(Rejection::Invalid("an empty stage isn't kept".into()));
                }
                if new.difference(old).next().is_some() {
                    if !moderator {
                        return Err(Rejection::MissingPermission("moderate_members"));
                    }
                    let ok = next.channel(id).is_some_and(|c| c.kind == ChannelKind::Stage)
                        && new.len() <= MAX_STAGE_SPEAKERS
                        && new.difference(old).all(|a| next.is_member(a));
                    if !ok {
                        return Err(Rejection::Refused("speakers are up to 50 of a stage channel's members", word!("A stage has 50 speakers at most, all of them members of the server.")));
                    }
                }
                if !moderator && old.difference(new).any(|a| a != sender) {
                    return Err(Rejection::MissingPermission("moderate_members"));
                }
            }
        }
        if next.directories != self.directories {
            need(Permissions::MANAGE_CHANNELS, "manage_channels")?;
            // Channels deleted since stay listed harmlessly; new ones must
            // exist.
            if next.directories.len() > MAX_DIRECTORIES || next.directories.difference(&self.directories).any(|c| next.channel(c).is_none()) {
                return Err(Rejection::Refused("directories are up to 10 of this server's channels", word!("A server has 10 directories at most, each one of its own channels.")));
            }
        }
        if next.automod.presets != self.automod.presets || next.automod.allow != self.automod.allow {
            let log = "unknown AutoMod preset, or too many allowed words";
            if next.automod.presets.iter().any(|p| crate::automod::preset(p).is_none()) {
                return Err(Rejection::Invalid(log.into()));
            }
            if next.automod.allow.len() > 1000 {
                return Err(Rejection::Refused(log, word!("AutoMod can allow 1000 words at most.")));
            }
        }
        if next.webhooks != self.webhooks {
            need(Permissions::MANAGE_WEBHOOKS, "manage_webhooks")?;
            if next.webhooks.len() > MAX_WEBHOOKS {
                return Err(Rejection::Refused("too many webhooks", word!("This server has as many webhooks as it can.")));
            }
            let mut ids = BTreeSet::new();
            for w in &next.webhooks {
                let hex = w.token_sha256.len() == 64 && w.token_sha256.bytes().all(|b| b.is_ascii_hexdigit());
                let name = !w.name.trim().is_empty() && w.name.chars().count() <= crate::webhook::MAX_NAME;
                if !ids.insert(&w.id) || !hex || !name || next.channel(&w.channel).is_none() || !next.is_member(&w.host) {
                    return Err(Rejection::Invalid("a webhook needs its own id, a name, a channel, a member to host it and a token hash".into()));
                }
            }
        }
        if next.bridges != self.bridges {
            need(Permissions::MANAGE_WEBHOOKS, "manage_webhooks")?;
            if next.bridges.len() > MAX_BRIDGES {
                return Err(Rejection::Refused("too many bridges", word!("This server has as many bridges as it can.")));
            }
            let mut ids = BTreeSet::new();
            for b in &next.bridges {
                let name = !b.name.trim().is_empty() && b.name.chars().count() <= crate::webhook::MAX_NAME;
                if !ids.insert(&b.id) || !name || !next.is_member(&b.host) {
                    return Err(Rejection::Invalid("a bridge needs its own id, a name and a member to host it".into()));
                }
                // New ones are the sender's own, as webhooks' and events' are.
                if !self.bridges.iter().any(|o| o.id == b.id) && &b.created_by != sender {
                    return Err(Rejection::Forged);
                }
            }
        }
        if next.onboarding != self.onboarding {
            need(Permissions::MANAGE_SERVER, "manage_server")?;
            need(Permissions::MANAGE_ROLES, "manage_roles")?;
            next.check_onboarding()?;
        }
        if next.invites != self.invites || next.invite_limits != self.invite_limits {
            need(Permissions::INVITE_MEMBERS, "invite_members")?;
        }
        // Invite codes: whoever may invite makes their own; its maker or
        // someone who manages the server deletes it; only its use count
        // changes, upwards, by someone who may invite.
        if next.invite_codes != self.invite_codes {
            if next.invite_codes.len() > MAX_INVITE_CODES {
                return Err(Rejection::Refused("too many invites", word!("This server has as many invites as it can.")));
            }
            let mut seen = BTreeSet::new();
            for c in &next.invite_codes {
                if !crate::invite_code::valid_code(&c.code) || !seen.insert(c.code.as_str()) {
                    return Err(Rejection::Invalid("a bad or repeated invite code".into()));
                }
                match self.invite_codes.iter().find(|o| o.code == c.code) {
                    None => {
                        need(Permissions::INVITE_MEMBERS, "invite_members")?;
                        if &c.by != sender || c.limits.uses != 0 || c.limits.max_uses == Some(0) {
                            return Err(Rejection::Invalid("an invite is made by its maker, unused".into()));
                        }
                    }
                    Some(o) if o == c => {}
                    Some(o) => {
                        need(Permissions::INVITE_MEMBERS, "invite_members")?;
                        let same = InviteCode { limits: InviteLimits { uses: o.limits.uses, ..c.limits }, ..c.clone() };
                        if &same != o || c.limits.uses < o.limits.uses {
                            return Err(Rejection::Invalid("only an invite's use count changes, upwards".into()));
                        }
                    }
                }
            }
            for o in self.invite_codes.iter().filter(|o| !next.invite_codes.iter().any(|c| c.code == o.code)) {
                if &o.by != sender {
                    need(Permissions::MANAGE_SERVER, "manage_server")?;
                }
            }
        }
        // @everyone is a role: changing it needs manage_roles, and nobody can
        // hand everyone a permission they don't hold themselves.
        if next.everyone_permissions != self.everyone_permissions {
            need(Permissions::MANAGE_ROLES, "manage_roles")?;
            if !p.contains(next.everyone_permissions) {
                return Err(Rejection::Hierarchy);
            }
        }
        if next.channels != self.channels || next.categories != self.categories {
            need(Permissions::MANAGE_CHANNELS, "manage_channels")?;
            // Overrides are permissions: manage_roles, only channel bits,
            // and only bits the sender holds.
            for c in next.channels.iter() {
                let old = self.channel(&c.id).map(|o| o.overrides.as_slice()).unwrap_or(&[]);
                if c.overrides.as_slice() == old {
                    continue;
                }
                need(Permissions::MANAGE_ROLES, "manage_roles")?;
                for o in c.overrides.iter().filter(|o| !old.contains(o)) {
                    let bits = o.allow.union(o.deny);
                    if !Permissions::CHANNEL_SCOPED.contains(bits) {
                        return Err(Rejection::Invalid("a channel override only covers posting and reacting".into()));
                    }
                    if !p.contains(bits) {
                        return Err(Rejection::Hierarchy);
                    }
                }
                let mut targets: Vec<&OverrideTarget> = c.overrides.iter().map(|o| &o.target).collect();
                targets.sort();
                if targets.windows(2).any(|w| w[0] == w[1]) {
                    return Err(Rejection::Invalid("one override per role or member".into()));
                }
            }
        }
        if next.emoji != self.emoji || next.sticker_packs != self.sticker_packs {
            need(Permissions::MANAGE_EMOJI, "manage_emoji")?;
        }
        // Threads: anyone who can post in the channel starts one, in their
        // own name; its creator or a channel manager renames, archives or
        // deletes it. Where it hangs never changes.
        if !next.threads.ptr_eq(&self.threads) && next.threads != self.threads {
            let manager = p.contains(Permissions::MANAGE_CHANNELS);
            for (id, t) in next.threads.iter() {
                match self.threads.get(id) {
                    None => {
                        if &t.created_by != sender {
                            return Err(Rejection::Forged);
                        }
                        let ch = next.channel(&t.channel).ok_or_else(|| Rejection::Invalid("thread in no channel".into()))?;
                        if !self.can_view(sender, ch) {
                            return Err(Rejection::MissingPermission("view_channel"));
                        }
                        if !self.permissions_in(sender, ch).contains(Permissions::SEND_MESSAGES) {
                            return Err(Rejection::MissingPermission("send_messages"));
                        }
                        if !t.tags.iter().all(|x| ch.tags.contains(x)) {
                            return Err(Rejection::Invalid("a post's tags come from its forum".into()));
                        }
                    }
                    Some(o) if o != t => {
                        if (o.channel.clone(), o.root_author.clone(), o.root_sent_at, o.created_by.clone(), o.created_at)
                            != (t.channel.clone(), t.root_author.clone(), t.root_sent_at, t.created_by.clone(), t.created_at)
                        {
                            return Err(Rejection::Invalid("a thread's place and creator are fixed".into()));
                        }
                        if &o.created_by != sender && !manager {
                            return Err(Rejection::MissingPermission("manage_channels"));
                        }
                        let ch = next.channel(&t.channel).ok_or_else(|| Rejection::Invalid("thread in no channel".into()))?;
                        if t.tags != o.tags && !t.tags.iter().all(|x| ch.tags.contains(x)) {
                            return Err(Rejection::Invalid("a post's tags come from its forum".into()));
                        }
                    }
                    Some(_) => {}
                }
            }
            for (id, o) in self.threads.iter() {
                if !next.threads.contains_key(id) && &o.created_by != sender && !manager {
                    return Err(Rejection::MissingPermission("manage_channels"));
                }
            }
        }
        if next.events != self.events {
            need(Permissions::MANAGE_EVENTS, "manage_events")?;
            // New events are the sender's own; a creator is never rewritten.
            for e in &next.events {
                match self.events.iter().find(|o| o.id == e.id) {
                    None if &e.created_by != sender => return Err(Rejection::Forged),
                    Some(o) if o.created_by != e.created_by => return Err(Rejection::Forged),
                    _ => {}
                }
            }
        }
        if next.roles != self.roles {
            need(Permissions::MANAGE_ROLES, "manage_roles")?;
            // You can't create, edit or delete a role at or above your own
            // top role, or hand out permissions you don't have.
            let mine = self.top_position(sender);
            let before: BTreeMap<_, _> = self.roles.iter().map(|r| (&r.id, r)).collect();
            let after: BTreeMap<_, _> = next.roles.iter().map(|r| (&r.id, r)).collect();
            for (id, r) in after.iter() {
                if before.get(id) == Some(r) {
                    continue;
                }
                if r.position as i64 >= mine || !p.contains(r.permissions) {
                    return Err(Rejection::Hierarchy);
                }
                if let Some(old) = before.get(id) {
                    if old.position as i64 >= mine {
                        return Err(Rejection::Hierarchy);
                    }
                }
            }
            for (id, r) in before.iter() {
                if !after.contains_key(id) && r.position as i64 >= mine {
                    return Err(Rejection::Hierarchy);
                }
            }
        }
        if next.bans != self.bans {
            need(Permissions::BAN_MEMBERS, "ban_members")?;
            for who in next.bans.iter().filter(|a| !self.bans.contains(*a)).chain(self.bans.iter().filter(|a| !next.bans.contains(*a))) {
                if self.top_position(who) >= self.top_position(sender) {
                    return Err(Rejection::Hierarchy);
                }
            }
        }
        // `removed` may only gain people who are leaving the member list in
        // this same snapshot, and only lose people who are (re)joining it.
        for who in next.removed.iter().filter(|a| !self.removed.contains(*a)) {
            if !(self.members.contains_key(who) && !next.members.contains_key(who)) {
                return Err(Rejection::Invalid("removed list can only record departures".into()));
            }
        }
        for who in self.removed.iter().filter(|a| !next.removed.contains(*a)) {
            if !next.members.contains_key(who) {
                return Err(Rejection::Invalid("only re-invites clear the removed list".into()));
            }
        }
        // Member list changes: joins need invite rights, removals are kicks,
        // role changes need manage_roles and respect the hierarchy. Anyone
        // may change their own nickname, sync flag and follows.
        let all: BTreeSet<&Aci> = self.members.keys().chain(next.members.keys()).collect();
        for who in all {
            match (self.members.get(who), next.members.get(who)) {
                (None, Some(m)) => {
                    if who == sender {
                        return Err(Rejection::MissingPermission("invite_members"));
                    }
                    if !m.follows.is_empty() || !m.interested.is_empty() {
                        // Following is the member's own choice.
                        return Err(Rejection::Invalid("a new member's follows are theirs to set".into()));
                    }
                    need(Permissions::INVITE_MEMBERS, "invite_members")?;
                    if !m.roles.is_empty() {
                        need(Permissions::MANAGE_ROLES, "manage_roles")?;
                        check_role_grant(self, sender, &BTreeSet::new(), &m.roles)?;
                    }
                }
                (Some(_), None) => {
                    if who != sender {
                        need(Permissions::KICK_MEMBERS, "kick_members")?;
                        if self.top_position(who) >= self.top_position(sender) {
                            return Err(Rejection::Hierarchy);
                        }
                    } else if who == &self.owner {
                        return Err(Rejection::OwnerOnly);
                    }
                }
                (Some(a), Some(b)) => {
                    if (a.answers != b.answers || a.onboarded != b.onboarded) && who != sender {
                        return Err(Rejection::Invalid("onboarding answers are the member's own".into()));
                    }
                    // Answering onboarding: picked options' roles on,
                    // unpicked ones' off, and nothing else.
                    let onboarding_only = who == sender && {
                        let can = self.onboarding_roles();
                        let (given, _) = self.answers_give(&b.answers);
                        a.roles.symmetric_difference(&b.roles).all(|r| can.contains(r) && self.self_assignable(r))
                            && b.roles.difference(&a.roles).all(|r| given.contains(r))
                    };
                    if a.roles != b.roles && !onboarding_only {
                        need(Permissions::MANAGE_ROLES, "manage_roles")?;
                        if who != sender && self.top_position(who) >= self.top_position(sender) {
                            return Err(Rejection::Hierarchy);
                        }
                        check_role_grant(self, sender, &a.roles, &b.roles)?;
                    }
                    if a.interested != b.interested && who != sender {
                        return Err(Rejection::Invalid("interest in events is the member's own".into()));
                    }
                    if a.agreed_rules != b.agreed_rules && (who != sender || b.agreed_rules > next.rules_rev) {
                        return Err(Rejection::Invalid("agreeing to the rules is the member's own".into()));
                    }
                    if (a.nickname != b.nickname || a.sync != b.sync || a.follows != b.follows) && who != sender {
                        need(Permissions::MANAGE_ROLES, "manage_roles")?;
                        // As in Discord: only over people ranked below us.
                        if self.top_position(who) >= self.top_position(sender) {
                            return Err(Rejection::Hierarchy);
                        }
                    }
                    if a.joined_at != b.joined_at {
                        return Err(Rejection::Invalid("joined_at is immutable".into()));
                    }
                    // Timeouts: by moderators, over people ranked below
                    // them, never on administrators (as in Discord).
                    if a.timeout_until != b.timeout_until {
                        need(Permissions::MODERATE_MEMBERS, "moderate_members")?;
                        if who == sender || self.top_position(who) >= self.top_position(sender) {
                            return Err(Rejection::Hierarchy);
                        }
                        if b.timeout_until.is_some() && self.permissions_of(who).contains(Permissions::ADMINISTRATOR) {
                            return Err(Rejection::Hierarchy);
                        }
                    }
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    /// Total order on snapshots: higher version wins, then the lexically
    /// smaller author, then the smaller digest, so every client picks the
    /// same one.
    pub fn supersedes(&self, next: &Manifest) -> bool {
        use std::cmp::Ordering::*;
        // A deletion outranks every other snapshot: one that came first, or
        // a later version built on another branch, doesn't keep a deleted
        // server alive on some clients (see DESIGN.md, Deleting a server).
        if next.deleted != self.deleted {
            return next.deleted;
        }
        match next.version.cmp(&self.version) {
            Greater => true,
            Less => false,
            Equal => match next.updated_by.cmp(&self.updated_by) {
                Less => true,
                Greater => false,
                Equal => next.id != self.id && next.id < self.id,
            },
        }
    }

    /// Start an edit: bump version and stamp the author.
    /// This snapshot's id, computing the genesis id (O(manifest)) if it was
    /// never sealed.
    pub fn chain_id(&self) -> String {
        if self.id.is_empty() {
            crate::delta::genesis_id(self)
        } else {
            self.id.clone()
        }
    }

    pub fn as_parent(&self) -> ParentRef {
        ParentRef { version: self.version, author: self.updated_by.clone(), id: self.chain_id() }
    }

    /// Whether AutoMod skips this member.
    pub fn automod_exempt(&self, who: &Aci) -> bool {
        self.permissions_of(who).contains(Permissions::MANAGE_SERVER)
            || self.members.get(who).is_some_and(|m| m.roles.iter().any(|r| self.automod.exempt_roles.contains(r)))
    }

    /// Whether they still have to agree to the rules before posting.
    pub fn must_agree(&self, who: &Aci) -> bool {
        !self.rules.is_empty()
            && !self.permissions_of(who).contains(Permissions::MANAGE_SERVER)
            && self.members.get(who).map(|m| m.agreed_rules).unwrap_or(0) < self.rules_rev
    }

    /// Whether they're timed out at `now` (ms).
    pub fn timed_out(&self, who: &Aci, now: u64) -> Option<u64> {
        self.members.get(who)?.timeout_until.filter(|t| *t > now)
    }

    pub fn next_version(&self, author: &Aci) -> Manifest {
        let mut m = self.clone();
        m.parent = Some(self.as_parent());
        m.id = String::new();
        m.version += 1;
        m.updated_by = author.clone();
        m.updated_at = now_ms();
        m.reason = Default::default();
        m
    }
}

// Not translated: our apps grant only roles there are.
fn check_role_grant(
    m: &Manifest,
    sender: &Aci,
    before: &BTreeSet<RoleId>,
    after: &BTreeSet<RoleId>,
) -> Result<(), Rejection> {
    let mine = m.top_position(sender);
    let held = m.permissions_of(sender);
    for r in before.symmetric_difference(after) {
        let role = m.role(r).ok_or_else(|| Rejection::Invalid(format!("unknown role {r}")))?;
        if role.position as i64 >= mine {
            return Err(Rejection::Hierarchy);
        }
        // Stricter than Discord: a lower role that carries permissions you
        // lack can't be handed out (or you could hand it to yourself).
        if after.contains(r) && !held.contains(role.permissions) {
            return Err(Rejection::Hierarchy);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Manifest, Aci, Aci, Aci, RoleId, RoleId) {
        let owner = Aci::new("owner");
        let mod_ = Aci::new("mod");
        let user = Aci::new("user");
        let mut m = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        let r_mod = RoleId("mod".into());
        let r_vip = RoleId("vip".into());
        m.roles.push(Role { id: r_mod.clone(), name: "Mod".into(), color: 0, emoji: None, position: 10, permissions: Permissions(Permissions::MANAGE_ROLES.0 | Permissions::KICK_MEMBERS.0), hoist: true, mentionable: false });
        m.roles.push(Role { id: r_vip.clone(), name: "VIP".into(), color: 0, emoji: None, position: 5, permissions: Permissions::NONE, hoist: false, mentionable: false });
        m.members.insert(mod_.clone(), Member { roles: [r_mod.clone()].into(), ..Default::default() });
        m.members.insert(user.clone(), Member::default());
        (m, owner, mod_, user, r_mod, r_vip)
    }

    /// The log's words are English whoever reads the app; people get whole
    /// sentences, in their language.
    #[test]
    fn a_refusal_says_it_to_the_log_and_to_people() {
        let role = RoleId("r1".into());
        for (r, log, says) in [
            (Rejection::MissingPermission("manage_server"), "sender lacks permission: manage_server", "You need the Manage Server permission for that."),
            (Rejection::MissingPermission("view_channel"), "sender lacks permission: view_channel", "You don't have permission for that."),
            (Rejection::NotMember, "sender is not a member of the server", "You're not in this server."),
            (Rejection::OwnerOnly, "only the owner can change ownership or the control group, or delete the server", "Only the server's owner can do that."),
            (Rejection::Hierarchy, "cannot act on a member whose top role is at or above your own", "You can only do that to people and roles below your highest role, and only give permissions you have."),
            (Rejection::Refused("too many webhooks", word!("This server has as many webhooks as it can.")), "invalid manifest: too many webhooks", "This server has as many webhooks as it can."),
            (Rejection::OnboardingRole(role), "invalid manifest: onboarding: role r1 doesn't exist or carries permissions", "An onboarding answer gives a role that's gone, or one with permissions. Pick another role for it."),
            (Rejection::Stale { have: 4, got: 3 }, "version 3 is not newer than 4", "Someone else changed this server at the same moment. Try again."),
            (Rejection::Invalid("bad thread x".into()), "invalid manifest: bad thread x", "sigcord can't make that change (invalid manifest: bad thread x)."),
        ] {
            assert_eq!((r.to_string().as_str(), r.user_text().as_str()), (log, says));
            crate::lang::with(crate::lang::MADE_UP, || {
                assert_eq!(r.to_string(), log);
                assert!(r.user_text().starts_with('[') && r.user_text() != says, "{}", r.user_text());
            });
        }
    }

    #[test]
    fn threads_are_started_by_posters_and_kept_by_their_creators() {
        let (mut m, owner, mod_, user, _, _) = setup();
        m.channels.push_back(Channel {
            id: ChannelId("c".into()),
            group: GroupRef { id: GroupId([2; 32]), master_key: None },
            name: "c".into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility: Visibility::Everyone,
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        });
        m.everyone_permissions = Permissions::SEND_MESSAGES;
        let t = |by: &Aci, id: &str| Thread {
            id: id.into(),
            channel: ChannelId("c".into()),
            root_author: owner.clone(),
            root_sent_at: 5,
            name: "t".into(),
            created_by: by.clone(),
            created_at: 6,
            archived: false,
            tags: BTreeSet::new(),
        };
        let add = |m: &Manifest, by: &Aci, th: Thread| {
            let mut n = m.next_version(by);
            n.threads.insert(th.id.clone(), th);
            m.validate_update(&n, by)
        };
        assert_eq!(add(&m, &user, t(&user, "a")), Ok(()));
        assert_eq!(add(&m, &user, t(&mod_, "a")), Err(Rejection::Forged));
        let mut nowhere = t(&user, "a");
        nowhere.channel = ChannelId("gone".into());
        assert!(add(&m, &user, nowhere).is_err());
        m.threads.insert("a".into(), t(&user, "a"));
        // A second thread on the same message is malformed.
        assert!(matches!(add(&m, &mod_, t(&mod_, "b")), Err(Rejection::Invalid(_))));
        // Its creator renames it; others need manage_channels; nobody moves it.
        let mut renamed = t(&user, "a");
        renamed.name = "u".into();
        assert_eq!(add(&m, &user, renamed.clone()), Ok(()));
        assert_eq!(add(&m, &mod_, renamed), Err(Rejection::MissingPermission("manage_channels")));
        let mut moved = t(&user, "a");
        moved.root_sent_at = 9;
        assert!(matches!(add(&m, &user, moved), Err(Rejection::Invalid(_))));
        let mut n = m.next_version(&mod_);
        n.threads.remove("a");
        assert_eq!(m.validate_update(&n, &mod_), Err(Rejection::MissingPermission("manage_channels")));
        let mut n = m.next_version(&owner);
        n.threads.remove("a");
        assert_eq!(m.validate_update(&n, &owner), Ok(()));
    }

    #[test]
    fn onboarding_gives_only_what_it_offers() {
        let (mut m, owner, _, user, r_mod, r_vip) = setup();
        let opt = |id: &str, roles: Vec<RoleId>| OnboardingOption { id: id.into(), label: id.into(), roles, ..Default::default() };
        m.onboarding =
            vec![OnboardingQuestion { id: "q".into(), title: "Q".into(), options: vec![opt("vip", vec![r_vip.clone()]), opt("none", vec![])], ..Default::default() }];
        assert!(m.check_onboarding().is_ok());
        let answer = |m: &Manifest, pick: &str, roles: &[&RoleId]| {
            let mut n = m.next_version(&user);
            let mm = n.members.get_mut(&user).unwrap();
            mm.answers = [("q".to_string(), [pick.to_string()].into())].into();
            mm.onboarded = true;
            mm.roles = roles.iter().map(|r| (*r).clone()).collect();
            m.validate_update(&n, &user)
        };
        assert!(answer(&m, "vip", &[&r_vip]).is_ok());
        assert!(answer(&m, "none", &[&r_vip]).is_err(), "a role from an option not picked");
        assert!(answer(&m, "vip", &[&r_vip, &r_mod]).is_err(), "a role onboarding doesn't offer");
        // Someone else's answers aren't ours to give.
        let mut n = m.next_version(&owner);
        n.members.get_mut(&user).unwrap().onboarded = true;
        assert!(m.validate_update(&n, &owner).is_err());
        // A role that gained powers can't be picked any more, nor offered.
        m.roles.iter_mut().find(|r| r.id == r_vip).unwrap().permissions = Permissions::KICK_MEMBERS;
        assert!(answer(&m, "vip", &[&r_vip]).is_err());
        assert!(m.check_onboarding().is_err());
    }

    /// Follow is offered where following would get them in: opt-in, seen,
    /// not followed yet. A role-gated channel is followed by its role's
    /// members; a channel manager without the role isn't offered it.
    #[test]
    fn follow_goes_by_what_they_can_see() {
        let (mut m, owner, mod_, user, r_mod, r_vip) = setup();
        let chan = |id: &str, visibility, opt_in| Channel {
            id: ChannelId(id.into()),
            group: GroupRef { id: GroupId([id.len() as u8; 32]), master_key: None },
            name: id.into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility,
            opt_in,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        };
        let open = chan("lfg", Visibility::Everyone, true);
        let vips = chan("vip-lounge", Visibility::Roles([r_vip.clone()].into()), true);
        let plain = chan("general", Visibility::Everyone, false);
        assert!(m.can_follow(&user, &open));
        assert!(!m.can_follow(&user, &plain), "everyone's in it already");
        assert!(!m.can_follow(&user, &vips), "can't see it");
        m.members.get_mut(&user).unwrap().roles.insert(r_vip.clone());
        assert!(m.can_follow(&user, &vips), "role-gated, and they have the role");
        m.members.get_mut(&user).unwrap().follows.insert(vips.id.clone());
        assert!(!m.can_follow(&user, &vips), "followed already");
        assert!(m.in_channel(&user, &vips));

        // Managing channels lists it, but doesn't let them in.
        m.roles.iter_mut().find(|r| r.id == r_mod).unwrap().permissions = Permissions::MANAGE_CHANNELS;
        assert!(!m.can_view(&mod_, &vips) && !m.can_follow(&mod_, &vips));
        // The owner sees everything.
        assert!(m.can_follow(&owner, &vips));
    }

    #[test]
    fn channel_overrides_in_discords_order() {
        let (mut m, owner, mod_, user, r_mod, r_vip) = setup();
        let (send, react) = (Permissions::SEND_MESSAGES, Permissions::ADD_REACTIONS);
        m.everyone_permissions = send.union(react);
        let ov = |target, allow, deny| Override { target, allow, deny };
        m.channels.push_back(Channel {
            id: ChannelId("rules".into()),
            group: GroupRef { id: GroupId([2; 32]), master_key: None },
            name: "rules".into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility: Visibility::Everyone,
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![
                ov(OverrideTarget::Everyone, Permissions::NONE, send),
                ov(OverrideTarget::Role(r_mod.clone()), send, Permissions::NONE),
                ov(OverrideTarget::Role(r_vip.clone()), Permissions::NONE, send.union(react)),
                ov(OverrideTarget::Member(user.clone()), react, Permissions::NONE),
            ],
        });
        let ch = m.channels[0].clone();
        let can = |m: &Manifest, who: &Aci, p| m.permissions_in(who, &ch).contains(p);
        assert!(!can(&m, &user, send) && can(&m, &user, react));
        assert!(can(&m, &mod_, send) && can(&m, &mod_, react));
        assert!(can(&m, &owner, send));
        // A role's allow beats another role's deny; a member's own override
        // comes last.
        m.members.get_mut(&mod_).unwrap().roles.insert(r_vip.clone());
        assert!(can(&m, &mod_, send) && !can(&m, &mod_, react));
        m.members.get_mut(&user).unwrap().roles.insert(r_vip.clone());
        assert!(!can(&m, &user, send) && can(&m, &user, react));
        // Server-wide bits aren't touched.
        assert!(m.permissions_in(&mod_, &ch).contains(Permissions::KICK_MEMBERS));

        // Changing overrides needs manage_roles, channel bits only, and
        // only bits you hold; one override per target.
        let mut mgr = Role { id: RoleId("mgr".into()), name: "Mgr".into(), color: 0, emoji: None, position: 20, permissions: Permissions::MANAGE_CHANNELS, hoist: false, mentionable: false };
        m.roles.push(mgr.clone());
        let chief = Aci::new("chief");
        m.members.insert(chief.clone(), Member { roles: [mgr.id.clone()].into(), ..Default::default() });
        let with = |m: &Manifest, by: &Aci, o: Vec<Override>| {
            let mut n = m.next_version(by);
            let mut c = n.channels[0].clone();
            c.overrides = o;
            n.channels.set(0, c);
            m.validate_update(&n, by)
        };
        assert_eq!(with(&m, &chief, vec![]), Err(Rejection::MissingPermission("manage_roles")));
        mgr.permissions = Permissions(Permissions::MANAGE_CHANNELS.0 | Permissions::MANAGE_ROLES.0 | send.0);
        m.roles.retain(|r| r.id != mgr.id);
        m.roles.push(mgr);
        m.everyone_permissions = send; // so Chief can't react anywhere
        assert_eq!(with(&m, &chief, vec![]), Ok(()));
        let mine = vec![ov(OverrideTarget::Everyone, send, Permissions::NONE)];
        assert_eq!(with(&m, &chief, mine), Ok(()));
        let theirs = vec![ov(OverrideTarget::Everyone, Permissions::NONE, react)];
        assert_eq!(with(&m, &chief, theirs), Err(Rejection::Hierarchy));
        let wide = vec![ov(OverrideTarget::Everyone, Permissions::KICK_MEMBERS, Permissions::NONE)];
        assert!(matches!(with(&m, &owner, wide), Err(Rejection::Invalid(_))));
        let twice = vec![ov(OverrideTarget::Everyone, send, Permissions::NONE), ov(OverrideTarget::Everyone, Permissions::NONE, send)];
        assert!(matches!(with(&m, &owner, twice), Err(Rejection::Invalid(_))));
        assert_eq!(Permissions::from_names(&["send_messages", "nope", "add_reactions"]), send.union(react));
    }

    #[test]
    fn group_mentions_follow_discords_rules() {
        let (mut m, owner, mod_, user, r_mod, r_vip) = setup();
        m.roles.iter_mut().find(|r| r.id == r_vip).unwrap().mentionable = true;
        m.members.get_mut(&user).unwrap().roles.insert(r_vip.clone());
        let g = |by: &Aci, t: &str| m.group_mentions(t, &[], by);
        // Anyone: mentionable roles only.
        assert_eq!(g(&mod_, "hey @vip, @Mod and @everyone"), GroupMentions { everyone: false, roles: vec![r_vip.clone()] });
        // mention_everyone (the owner has everything): all of them.
        let all = g(&owner, "@here: @VIP and @mod!");
        assert!(all.everyone && all.roles.contains(&r_mod) && all.roles.contains(&r_vip));
        // Whole words only.
        assert_eq!(g(&owner, "mail me@vip.com or @vipers, @everyones"), GroupMentions::default());
        assert!(g(&owner, "_@everyone").everyone, "only a letter or digit before it hides it");
        assert!(m.group_mentioned("ping @VIP", &[], &mod_, &user));
        assert!(!m.group_mentioned("ping @VIP", &[], &user, &user), "not by yourself");
        assert!(!m.group_mentioned("ping @VIP", &[], &owner, &mod_), "mod isn't a VIP");
        // Not in code: what isn't highlighted doesn't notify.
        let (body, ranges) = crate::rich::compose("`@everyone` and `@VIP`");
        assert_eq!(m.group_mentions(&body, &ranges, &owner), GroupMentions::default());
    }

    #[test]
    fn group_mentions_are_found_where_they_are() {
        let (mut m, owner, mod_, _, r_mod, r_vip) = setup();
        m.roles.iter_mut().find(|r| r.id == r_vip).unwrap().name = "Night".into();
        m.roles.iter_mut().find(|r| r.id == r_mod).unwrap().name = "Night Shift".into();
        let at = |m: &Manifest, by: &Aci, t: &str| m.group_mention_ranges(t, by).into_iter().map(|(r, w)| (t[r].to_string(), w)).collect::<Vec<_>>();
        // The longest name that's there: Night Shift, not Night as well.
        assert_eq!(at(&m, &owner, "hey @night shift!"), [("@night shift".to_string(), GroupTarget::Role(r_mod.clone()))]);
        assert_eq!(at(&m, &owner, "@Night owls"), [("@Night".to_string(), GroupTarget::Role(r_vip.clone()))]);
        assert_eq!(at(&m, &owner, "@here@here @everyone"), [("@here".to_string(), GroupTarget::Everyone), ("@everyone".to_string(), GroupTarget::Everyone)]);
        // Any case, all of Unicode's.
        m.roles.iter_mut().find(|r| r.id == r_vip).unwrap().name = "Équipe".into();
        assert_eq!(at(&m, &owner, "salut @ÉQUIPE."), [("@ÉQUIPE".to_string(), GroupTarget::Role(r_vip.clone()))]);
        assert_eq!(m.group_mentions("salut @équipe", &[], &owner).roles, vec![r_vip.clone()]);
        // Only what the author may mention.
        assert!(at(&m, &mod_, "@everyone @Night Shift").is_empty());
        // A bridge posts for people without its rights, the owner's here.
        m.bridges.push(Bridge { id: "b".into(), name: "Discord".into(), host: owner.clone(), created_by: owner.clone(), channels: None, guests: Default::default() });
        assert!(at(&m, &owner, "@everyone @Night Shift").is_empty());
        m.roles.iter_mut().find(|r| r.id == r_mod).unwrap().mentionable = true;
        assert_eq!(at(&m, &owner, "@everyone @Night Shift"), [("@Night Shift".to_string(), GroupTarget::Role(r_mod.clone()))]);
    }

    #[test]
    fn events_are_managed_and_interest_is_your_own() {
        let (mut m, owner, mod_, user, r_mod, _) = setup();
        let ev = |by: &Aci| Event { id: "e".into(), name: "Movie night".into(), description: String::new(), start: 10, end: Some(20), channel: None, location: None, created_by: by.clone(), cancelled: false };
        let mut n = m.next_version(&mod_);
        n.events.push(ev(&mod_));
        assert_eq!(m.validate_update(&n, &mod_), Err(Rejection::MissingPermission("manage_events")));
        m.roles.iter_mut().find(|r| r.id == r_mod).unwrap().permissions = Permissions::MANAGE_EVENTS;
        let mut n = m.next_version(&mod_);
        n.events.push(ev(&mod_));
        assert_eq!(m.validate_update(&n, &mod_), Ok(()));
        // Not in someone else's name, and the creator stays.
        let mut n = m.next_version(&mod_);
        n.events.push(ev(&owner));
        assert_eq!(m.validate_update(&n, &mod_), Err(Rejection::Forged));
        m.events.push(ev(&owner));
        let mut n = m.next_version(&mod_);
        n.events[0].created_by = mod_.clone();
        assert_eq!(m.validate_update(&n, &mod_), Err(Rejection::Forged));
        // Ends before it starts: malformed.
        let mut n = m.next_version(&mod_);
        n.events[0].end = Some(5);
        assert!(matches!(m.validate_update(&n, &mod_), Err(Rejection::Invalid(_))));
        // Anyone may be interested; only in their own name.
        let mut n = m.next_version(&user);
        n.members.get_mut(&user).unwrap().interested.insert("e".into());
        assert_eq!(m.validate_update(&n, &user), Ok(()));
        let mut n = m.next_version(&mod_);
        n.members.get_mut(&user).unwrap().interested.insert("e".into());
        assert!(matches!(m.validate_update(&n, &mod_), Err(Rejection::Invalid(_))));
    }

    #[test]
    fn timeouts_need_moderators_and_rank() {
        let (mut m, owner, mod_, user, r_mod, _) = setup();
        let set = |m: &Manifest, by: &Aci, who: &Aci, until: Option<u64>| {
            let mut n = m.next_version(by);
            n.members.get_mut(who).unwrap().timeout_until = until;
            m.validate_update(&n, by)
        };
        // Without the permission, no.
        assert_eq!(set(&m, &mod_, &user, Some(9)), Err(Rejection::MissingPermission("moderate_members")));
        m.roles.iter_mut().find(|r| r.id == r_mod).unwrap().permissions = Permissions(Permissions::MODERATE_MEMBERS.0);
        assert_eq!(set(&m, &mod_, &user, Some(9)), Ok(()));
        // Not themselves, not the owner, and nobody lifts their own.
        assert_eq!(set(&m, &mod_, &mod_, Some(9)), Err(Rejection::Hierarchy));
        m.members.insert(owner.clone(), Member::default());
        assert_eq!(set(&m, &mod_, &owner, Some(9)), Err(Rejection::Hierarchy));
        m.members.get_mut(&user).unwrap().timeout_until = Some(9);
        assert!(set(&m, &user, &user, None).is_err());
        assert_eq!(set(&m, &mod_, &user, None), Ok(()));
        // Administrators can't be timed out, even by the owner.
        let admin = RoleId("admin".into());
        m.roles.push(Role { id: admin.clone(), name: "Admin".into(), color: 0, emoji: None, position: 1, permissions: Permissions::ADMINISTRATOR, hoist: false, mentionable: false });
        m.members.get_mut(&user).unwrap().roles.insert(admin);
        m.members.get_mut(&user).unwrap().timeout_until = None;
        assert_eq!(set(&m, &owner, &user, Some(9)), Err(Rejection::Hierarchy));
        assert_eq!(m.timed_out(&mod_, 0), None);
    }

    #[test]
    fn hierarchy_and_permissions() {
        let (m, owner, mod_, user, r_mod, r_vip) = setup();
        // Mod can grant VIP (below them)...
        let mut n = m.next_version(&mod_);
        n.members.get_mut(&user).unwrap().roles.insert(r_vip.clone());
        assert_eq!(m.validate_update(&n, &mod_), Ok(()));
        // ...but not Mod (their own rank), nor kick the owner.
        let mut n = m.next_version(&mod_);
        n.members.get_mut(&user).unwrap().roles.insert(r_mod.clone());
        assert_eq!(m.validate_update(&n, &mod_), Err(Rejection::Hierarchy));
        let mut n = m.next_version(&mod_);
        n.members.remove(&owner);
        assert!(m.validate_update(&n, &mod_).is_err());
        // A plain user can't rename the server or kick, but can set their own nickname.
        let mut n = m.next_version(&user);
        n.name = "X".into();
        assert_eq!(m.validate_update(&n, &user), Err(Rejection::MissingPermission("manage_server")));
        let mut n = m.next_version(&user);
        n.members.get_mut(&user).unwrap().nickname = Some("me".into());
        assert_eq!(m.validate_update(&n, &user), Ok(()));
        let mut n = m.next_version(&user);
        n.members.get_mut(&mod_).unwrap().nickname = Some("lol".into());
        assert!(m.validate_update(&n, &user).is_err());
        // A mod may rename those below them, not those above.
        let mut n = m.next_version(&mod_);
        n.members.get_mut(&user).unwrap().nickname = Some("newbie".into());
        assert_eq!(m.validate_update(&n, &mod_), Ok(()));
        let mut n = m.next_version(&mod_);
        n.members.get_mut(&owner).unwrap().nickname = Some("boss".into());
        assert_eq!(m.validate_update(&n, &mod_), Err(Rejection::Hierarchy));
        // Stale or forged snapshots are refused.
        let n = m.clone();
        assert!(matches!(m.validate_update(&n, &owner), Err(Rejection::Forged) | Err(Rejection::Stale { .. })));
        let n = m.next_version(&owner);
        assert_eq!(m.validate_update(&n, &user), Err(Rejection::Forged));
    }

    #[test]
    fn mod_cannot_escalate_via_new_role() {
        let (m, _owner, mod_, _user, _r_mod, _) = setup();
        let mut n = m.next_version(&mod_);
        n.roles.push(Role { id: RoleId("x".into()), name: "Admin".into(), color: 0, emoji: None, position: 1, permissions: Permissions::ADMINISTRATOR, hoist: false, mentionable: false });
        assert_eq!(m.validate_update(&n, &mod_), Err(Rejection::Hierarchy));
    }

    #[test]
    fn well_formedness() {
        let (mut m, ..) = setup();
        m.emoji.push(CustomEmoji { name: "Bad Name".into(), pack: PackRef { pack_id: "a".into(), pack_key: "b".into() }, sticker_id: 0, fallback: "🦜".into(), animated: false });
        assert!(m.check_well_formed().is_err());
        m.emoji[0].name = "ok_name".into();
        m.emoji[0].fallback = "nope".into();
        assert!(m.check_well_formed().is_err());
        m.emoji[0].fallback = "🦜".into();
        assert!(m.check_well_formed().is_ok());
    }
}
