//! Bridging a guild into a sigcord server that's already there (`mirror`
//! with `attach`), rather than one the bridge makes.
//!
//! The bridge's account has to be in that server already, put there by its
//! admins, with Manage webhooks (to post as Discord's members) and, to make
//! the channels the server hasn't got, Manage channels. One account bridges
//! every guild Fletcher is in, so a guild's admins alone can't send it into
//! someone's server: someone who manages that server confirms it, by sending
//! the bridge's account a code 1:1 ([`Codes`]).
//!
//! An attached server stays its admins'. The bridge never renames it, never
//! changes its channels or categories (names, places, who sees them), never
//! deletes one, and leaves its invite link as they set it. A Discord channel
//! goes to the server's channel of the same name (any case), or the one
//! named for it, if the bridge can post there; one it hasn't got is made, in
//! the category of the same name (made too if need be). What the bridge
//! made is remembered apart from what it found (`ChannelState::attached`).
//! A channel only some can read on Discord is closed here but for the
//! server's administrators and the bridge's account, which needn't be one of
//! them: it has a role of its own for that (roles.rs).

use super::proto;
use guild_core::backend::GroupInfo;
use guild_core::client::channel_name;
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Manifest, Permissions, Visibility};
use std::collections::HashMap;

/// How long a confirmation code works.
pub const CODE_FOR_MS: u64 = 30 * 60_000;

/// The server `query` names, among `servers` (id, name) the bridge's
/// account is in: its id, or its name in any case. Two of that name is a
/// question, not a guess.
pub fn find_server(servers: &[(ServerId, String)], query: &str) -> Result<ServerId, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("name the sigcord server to bridge into".into());
    }
    if let Some((id, _)) = servers.iter().find(|(id, _)| id.0 == q) {
        return Ok(id.clone());
    }
    let named: Vec<&(ServerId, String)> = servers.iter().filter(|(_, n)| n.trim().to_lowercase() == q.to_lowercase()).collect();
    match named.as_slice() {
        [(id, _)] => Ok(id.clone()),
        [] => Err(format!("The bridge's account isn't in a sigcord server called “{q}”. Someone who runs that server adds it there first.")),
        many => Err(format!(
            "The bridge's account is in {} sigcord servers called “{q}”; name one by its id instead: {}",
            many.len(),
            many.iter().map(|(id, _)| id.0.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// What the bridge's account may do in a server.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rights {
    /// Its bridge is in the manifest already (so it may post as others).
    pub has_bridge: bool,
    pub webhooks: bool,
    pub channels: bool,
    pub emoji: bool,
    /// Manage roles, and a place in the order for its own to go below.
    pub roles: bool,
    pub posts: bool,
    pub reacts: bool,
}

impl Rights {
    pub fn of(m: &Manifest, me: &Aci) -> Rights {
        let p = m.permissions_of(me);
        Rights {
            has_bridge: m.bridges.iter().any(|b| &b.host == me),
            webhooks: p.contains(Permissions::MANAGE_WEBHOOKS),
            channels: p.contains(Permissions::MANAGE_CHANNELS),
            emoji: p.contains(Permissions::MANAGE_EMOJI),
            roles: p.contains(Permissions::MANAGE_ROLES) && (&m.owner == me || m.members.get(me).is_some_and(|x| x.roles.iter().any(|r| m.role(r).is_some()))),
            posts: p.contains(Permissions::SEND_MESSAGES),
            reacts: p.contains(Permissions::ADD_REACTIONS),
        }
    }

    /// Why it can't bridge here at all, if it can't.
    pub fn blocking(&self, server: &str) -> Option<String> {
        (!self.has_bridge && !self.webhooks).then(|| {
            format!("The bridge's account needs Manage webhooks in {server} to post as Discord's members: give it a role that has it, and run this again.")
        })
    }

    /// Of all it uses, what it hasn't got: permission names. What it's told
    /// it lacks and what it needs in Administrator's place both come from
    /// here. Nothing else it does takes a permission: people are put out of
    /// Signal groups by whoever may manage channels or roles, an attached
    /// server's invites and members' messages are left alone.
    pub fn missing(&self) -> Vec<&'static str> {
        [
            // Its entry among the server's bridges, and its mark on each
            // channel it takes on.
            (self.webhooks, "manage_webhooks"),
            // Channels, categories, and closing one.
            (self.channels, "manage_channels"),
            // Discord's roles, and who has them.
            (self.roles, "manage_roles"),
            (self.emoji, "manage_emoji"),
            // Posts and threads; @everyone's, mostly.
            (self.posts, "send_messages"),
            (self.reacts, "add_reactions"),
        ]
        .into_iter()
        .filter(|(has, _)| !has)
        .map(|(_, name)| name)
        .collect()
    }
}

/// Where a Discord channel goes in an attached server.
#[derive(Clone, Debug, PartialEq)]
pub enum Placement {
    /// One of the server's own.
    Existing(ChannelId),
    /// A new one, made by the bridge, by this name.
    New(String),
    /// Not bridged, and why (for the admin who asked).
    Skip(String),
    /// Not bridged for want of this permission, and the same in words: many
    /// channels can want it, and Fletcher says it once.
    Needs(&'static str, String),
}

/// What [`place`] needs to know about the server.
pub struct Server<'a> {
    pub m: &'a Manifest,
    pub me: &'a Aci,
    /// Signal groups as the bridge's account sees them.
    pub groups: &'a dyn Fn(&GroupId) -> Option<GroupInfo>,
    /// Groups already bridged to some other Discord channel.
    pub taken: &'a dyn Fn(&GroupId) -> bool,
    /// Make the channels it hasn't got (asked to), and may (Manage channels).
    pub create: bool,
    pub may_make: bool,
    /// The bridge's account could read one that isn't for everyone.
    pub reads_closed: bool,
}

/// Where `c` (of `kind`, a forum or not) goes. `known`: where it went
/// before, if it was bridged here already.
pub fn place(s: &Server, c: &proto::Channel, kind: ChannelKind, forum: bool, known: Option<&ChannelId>) -> Placement {
    let m = s.m;
    if let Some(ch) = known.and_then(|id| m.channel(id)) {
        if (s.taken)(&ch.group.id) {
            return Placement::Skip(format!("#{} is bridged to another Discord channel", ch.name));
        }
        return Placement::Existing(ch.id.clone());
    }
    let wanted = c.target.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let name = channel_name(wanted.unwrap_or(&c.name), kind);
    if name.is_empty() {
        return Placement::Skip("it has no name sigcord takes".into());
    }
    let by_id = wanted.and_then(|t| m.channel(&ChannelId(t.to_string())));
    let found: Vec<_> = match by_id {
        Some(ch) => vec![ch],
        None => m.channels.iter().filter(|ch| ch.name.to_lowercase() == name.to_lowercase()).collect(),
    };
    let fits = |ch: &guild_core::manifest::Channel| matches!(ch.kind, ChannelKind::Text | ChannelKind::Announcement) && ch.forum == forum;
    let ch = match found.iter().copied().filter(|ch| fits(ch)).collect::<Vec<_>>().as_slice() {
        [ch] => *ch,
        [] if !found.is_empty() => {
            let what = if forum { "a forum" } else { "a text or announcement channel" };
            return Placement::Skip(format!("#{} in {} isn't {what}", found[0].name, m.name));
        }
        [] => {
            return match (s.create, s.may_make) {
                // Closed but for administrators and the bridge, which
                // couldn't post in it otherwise. (A Fletcher from before
                // `needs` goes by these words.)
                (true, true) if c.private && !s.reads_closed => Placement::Needs(
                    "manage_roles",
                    format!("#{} is private on Discord: in {} make it a channel only the right people and the bridge's account can read, and name it for this one", c.name, m.name),
                ),
                (true, true) => Placement::New(name),
                (true, false) => Placement::Needs("manage_channels", format!("{} has no #{name}, and the bridge's account can't make one (it needs Manage channels)", m.name)),
                (false, _) => Placement::Skip(format!("{} has no #{name}", m.name)),
            };
        }
        _ => return Placement::Skip(format!("{} has more than one #{name}: name one by its id", m.name)),
    };
    if (s.taken)(&ch.group.id) {
        return Placement::Skip(format!("#{} is bridged to another Discord channel", ch.name));
    }
    // A channel only some can read on Discord mustn't go where everyone
    // can read it.
    if c.private && ch.visibility == Visibility::Everyone {
        return Placement::Skip(format!("#{} is private on Discord, but everyone in {} can read #{}", c.name, m.name, ch.name));
    }
    if !m.can_view(s.me, ch) || !m.permissions_in(s.me, ch).contains(Permissions::SEND_MESSAGES) {
        return Placement::Skip(format!("the bridge's account can't post in #{}", ch.name));
    }
    match (s.groups)(&ch.group.id) {
        Some(g) if !g.members.contains(s.me) => Placement::Skip(format!("the bridge's account isn't in #{}'s Signal group yet: try again in a minute", ch.name)),
        Some(g) if g.announcement_only && !g.admins.contains(s.me) => {
            Placement::Skip(format!("#{} is for announcements, which only its Signal admins post: the bridge's account needs Manage channels", ch.name))
        }
        Some(_) => Placement::Existing(ch.id.clone()),
        None => Placement::Skip(format!("the bridge's account isn't in #{}'s Signal group yet: try again in a minute", ch.name)),
    }
}

/// A Discord category's category in an attached server: the one it had,
/// or the server's own of that name (any case). `None`: make one.
pub fn category_for(m: &Manifest, name: &str, known: Option<&CategoryId>) -> Option<CategoryId> {
    if let Some(id) = known.filter(|id| m.categories.iter().any(|c| &c.id == *id)) {
        return Some(id.clone());
    }
    let name = name.trim().to_lowercase();
    m.categories.iter().find(|c| c.name.trim().to_lowercase() == name).map(|c| c.id.clone())
}

/// A guild waiting for a server's admins to agree.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub guild: u64,
    pub guild_name: String,
    pub server: ServerId,
    pub expires: u64,
}

/// Confirmation codes: `ABCD-EFGH`, one per guild and server at a time,
/// kept in memory (a restart asks for a new one).
#[derive(Debug, Default)]
pub struct Codes {
    pending: HashMap<String, Pending>,
}

/// Letters and digits nobody misreads.
pub(super) const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTVWXYZ23456789";

pub(super) fn new_code() -> String {
    let mut n = uuid::Uuid::new_v4().as_u128();
    let mut out = String::new();
    for i in 0..8 {
        if i == 4 {
            out.push('-');
        }
        out.push(ALPHABET[(n % ALPHABET.len() as u128) as usize] as char);
        n /= ALPHABET.len() as u128;
    }
    out
}

/// Only its letters and digits, upper case: how a code is compared.
pub(super) fn squash(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

impl Codes {
    /// The code for this guild and server: the one already out, if it's
    /// still good, else a new one.
    pub fn issue(&mut self, guild: u64, guild_name: &str, server: &ServerId, now: u64) -> (String, u64) {
        // Run-out ones are kept a day, to say so if they're sent.
        self.pending.retain(|_, p| now < p.expires + 86_400_000);
        if let Some((code, p)) = self.pending.iter().find(|(_, p)| p.guild == guild && &p.server == server && now < p.expires) {
            return (code.clone(), p.expires);
        }
        // One out per guild: asking for another server drops the first.
        self.pending.retain(|_, p| p.guild != guild);
        let code = new_code();
        let expires = now + CODE_FOR_MS;
        self.pending.insert(code.clone(), Pending { guild, guild_name: guild_name.to_string(), server: server.clone(), expires });
        (code, expires)
    }

    /// The code a message holds, and what it's for (it may have run out).
    pub fn find(&self, text: &str) -> Option<(String, Pending)> {
        let text = squash(text);
        if text.len() < 8 {
            return None;
        }
        self.pending.iter().find(|(code, _)| text.contains(&squash(code))).map(|(c, p)| (c.clone(), p.clone()))
    }

    pub fn take(&mut self, code: &str) {
        self.pending.remove(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::manifest::{Category, Channel as SgChannel, Member, Role};
    use std::collections::{BTreeSet, HashSet};

    #[test]
    fn servers_by_id_or_name() {
        let s = |id: &str, n: &str| (ServerId(id.into()), n.to_string());
        let list = [s("a1", "Lantern Hall"), s("b2", "Night Owls"), s("c3", "night owls"), s("d4", "b2")];
        assert_eq!(find_server(&list, "lantern hall").unwrap(), ServerId("a1".into()), "any case");
        assert_eq!(find_server(&list, "  Lantern Hall ").unwrap(), ServerId("a1".into()));
        assert_eq!(find_server(&list, "c3").unwrap(), ServerId("c3".into()), "by id");
        assert_eq!(find_server(&list, "b2").unwrap(), ServerId("b2".into()), "an id before a name");
        let two = find_server(&list, "NIGHT OWLS").unwrap_err();
        assert!(two.contains("b2") && two.contains("c3"), "two of a name: which, by id ({two})");
        assert!(find_server(&list, "Elsewhere").unwrap_err().contains("isn't in"));
        assert!(find_server(&list, " ").is_err());
    }

    fn me() -> Aci {
        Aci::new("bridge")
    }

    fn channel(name: &str, kind: ChannelKind, n: u8) -> SgChannel {
        SgChannel {
            id: ChannelId(format!("c-{name}")),
            group: GroupRef { id: GroupId([n; 32]), master_key: None },
            name: name.into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind,
            visibility: Visibility::Everyone,
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        }
    }

    /// Lantern Hall: owned by Owen; the bridge has a role with `perms`.
    fn hall(perms: Permissions) -> Manifest {
        let owen = Aci::new("owen");
        let mut m = Manifest::new("Lantern Hall", owen.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        m.members.insert(owen, Member::default());
        m.roles.push(Role { id: RoleId("bots".into()), name: "Bots".into(), color: 0, emoji: None, position: 1, permissions: perms, hoist: false, mentionable: false });
        m.members.insert(me(), Member { roles: [RoleId("bots".into())].into(), ..Default::default() });
        m.categories.push(Category { id: CategoryId("k-chat".into()), name: "Chat".into(), position: 0 });
        m.channels.push_back(channel("town-square", ChannelKind::Text, 10));
        m.channels.push_back(channel("news", ChannelKind::Announcement, 11));
        m.channels.push_back(channel("Lounge", ChannelKind::Voice, 12));
        let mut mods = channel("mods", ChannelKind::Text, 13);
        mods.visibility = Visibility::Roles(BTreeSet::new());
        m.channels.push_back(mods);
        let mut ideas = channel("ideas", ChannelKind::Text, 14);
        ideas.forum = true;
        m.channels.push_back(ideas);
        m
    }

    fn info(members: &[Aci], admins: &[Aci], announce: bool) -> GroupInfo {
        GroupInfo {
            group: GroupRef { id: GroupId([0; 32]), master_key: None },
            title: String::new(),
            description: String::new(),
            members: members.iter().cloned().collect(),
            admins: admins.iter().cloned().collect(),
            announcement_only: announce,
            pending: BTreeSet::new(),
            requesting: BTreeSet::new(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        }
    }

    fn discord(name: &str) -> proto::Channel {
        proto::Channel { id: 1, name: name.into(), kind: "text".into(), ..Default::default() }
    }

    #[test]
    fn channels_go_where_they_fit() {
        let m = hall(Permissions(Permissions::MANAGE_WEBHOOKS.0 | Permissions::MANAGE_CHANNELS.0));
        let me = me();
        let groups = |g: &GroupId| -> Option<GroupInfo> {
            match g.0[0] {
                10 | 14 => Some(info(std::slice::from_ref(&me), &[], false)),
                11 => Some(info(std::slice::from_ref(&me), &[], true)),
                _ => None,
            }
        };
        let taken_set: HashSet<GroupId> = HashSet::new();
        let taken = |g: &GroupId| taken_set.contains(g);
        let s = Server { m: &m, me: &me, groups: &groups, taken: &taken, create: true, may_make: true, reads_closed: false };
        let text = |c: &proto::Channel| place(&s, c, ChannelKind::Text, false, None);
        assert_eq!(text(&discord("Town Square")), Placement::Existing(ChannelId("c-town-square".into())), "by name, any case");
        assert_eq!(text(&discord("TOWN_SQUARE")), Placement::Existing(ChannelId("c-town-square".into())), "as sigcord names it");
        assert_eq!(text(&discord("general")), Placement::New("general".into()), "one it hasn't got is made");
        let mut aimed = discord("lobby");
        aimed.target = Some("Town-Square".into());
        assert_eq!(text(&aimed), Placement::Existing(ChannelId("c-town-square".into())), "or the one named for it");
        aimed.target = Some("c-town-square".into());
        assert_eq!(text(&aimed), Placement::Existing(ChannelId("c-town-square".into())), "by id too");
        aimed.target = Some("Front Desk".into());
        assert_eq!(text(&aimed), Placement::New("front-desk".into()), "a named one it hasn't got is made by that name");
        assert!(matches!(text(&discord("lounge")), Placement::Skip(w) if w.contains("isn't a text")), "never a voice channel");
        assert!(matches!(place(&s, &discord("town-square"), ChannelKind::Text, true, None), Placement::Skip(w) if w.contains("forum")), "a forum goes to a forum");
        assert_eq!(place(&s, &discord("ideas"), ChannelKind::Text, true, None), Placement::Existing(ChannelId("c-ideas".into())));
        assert!(matches!(text(&discord("news")), Placement::Skip(w) if w.contains("announcements")), "an announcement channel needs Signal admin");
        let mut private = discord("town-square");
        private.private = true;
        assert!(matches!(text(&private), Placement::Skip(w) if w.contains("everyone in")), "a private one never goes where everyone reads");
        private.name = "staff".into();
        assert!(matches!(text(&private), Placement::Needs("manage_roles", w) if w.contains("only the right people")), "nor is it made where the bridge couldn't read it");
        assert!(matches!(text(&discord("mods")), Placement::Skip(w) if w.contains("can't post")), "one the bridge can't see");
        // Bridged before: it stays where it went.
        assert_eq!(place(&s, &discord("renamed on discord"), ChannelKind::Text, false, Some(&ChannelId("c-town-square".into()))), Placement::Existing(ChannelId("c-town-square".into())));

        // Already another Discord channel's; and making none.
        let taken_set: HashSet<GroupId> = [GroupId([10; 32])].into();
        let taken = |g: &GroupId| taken_set.contains(g);
        let s = Server { m: &m, me: &me, groups: &groups, taken: &taken, create: false, may_make: true, reads_closed: false };
        assert!(matches!(place(&s, &discord("town-square"), ChannelKind::Text, false, None), Placement::Skip(w) if w.contains("another Discord channel")));
        assert!(matches!(place(&s, &discord("general"), ChannelKind::Text, false, None), Placement::Skip(w) if w.ends_with("has no #general")));
        let s = Server { m: &m, me: &me, groups: &groups, taken: &taken, create: true, may_make: false, reads_closed: true };
        assert!(matches!(place(&s, &discord("general"), ChannelKind::Text, false, None), Placement::Needs("manage_channels", w) if w.contains("needs Manage channels")), "says why it made none");

        // Made where the bridge can read one that isn't for everyone.
        let s = Server { m: &m, me: &me, groups: &groups, taken: &taken, create: true, may_make: true, reads_closed: true };
        assert_eq!(place(&s, &private, ChannelKind::Text, false, None), Placement::New("staff".into()));

        // Not in the group yet (the server's admins' apps add it).
        let nowhere = |_: &GroupId| -> Option<GroupInfo> { Some(info(&[], &[], false)) };
        let none = |_: &GroupId| false;
        let s = Server { m: &m, me: &me, groups: &nowhere, taken: &none, create: true, may_make: true, reads_closed: true };
        assert!(matches!(place(&s, &discord("town-square"), ChannelKind::Text, false, None), Placement::Skip(w) if w.contains("yet")));
    }

    #[test]
    fn rights_and_categories() {
        let none = hall(Permissions::NONE);
        let r = Rights::of(&none, &me());
        assert!(r.blocking("Lantern Hall").unwrap().contains("Manage webhooks"));
        assert_eq!(r.missing(), ["manage_webhooks", "manage_channels", "manage_roles", "manage_emoji"]);
        let mut quiet = none.clone();
        quiet.everyone_permissions = Permissions::NONE;
        assert_eq!(Rights::of(&quiet, &me()).missing()[4..], ["send_messages", "add_reactions"], "where @everyone may not write");
        let admin = Rights::of(&hall(Permissions::ADMINISTRATOR), &me());
        assert!(admin.blocking("Lantern Hall").is_none() && admin.missing().is_empty());
        let mut hosted = hall(Permissions::NONE);
        hosted.bridges.push(guild_core::manifest::Bridge { id: "b".into(), name: "Discord".into(), host: me(), created_by: me(), channels: None, guests: Default::default() });
        assert!(Rights::of(&hosted, &me()).blocking("x").is_none(), "its bridge is there already");

        let m = hall(Permissions::NONE);
        assert_eq!(category_for(&m, "CHAT", None), Some(CategoryId("k-chat".into())));
        assert_eq!(category_for(&m, "Voice", None), None);
        assert_eq!(category_for(&m, "Voice", Some(&CategoryId("k-chat".into()))), Some(CategoryId("k-chat".into())), "the one it had");
        assert_eq!(category_for(&m, "Voice", Some(&CategoryId("gone".into()))), None);
    }

    #[test]
    fn codes() {
        let mut c = Codes::default();
        let hall = ServerId("s".into());
        let (code, expires) = c.issue(1, "Guild", &hall, 1000);
        assert_eq!((code.len(), &code[4..5], expires), (9, "-", 1000 + CODE_FOR_MS));
        assert!(code.bytes().all(|b| b == b'-' || ALPHABET.contains(&b)));
        assert_eq!(c.issue(1, "Guild", &hall, 2000).0, code, "the same one while it's good");
        let found = c.find(&format!("sigcord attach {}", code.to_lowercase().replace('-', " "))).unwrap();
        assert_eq!((found.0.as_str(), found.1.guild, &found.1.server), (code.as_str(), 1, &hall), "found however it's typed");
        assert!(c.find("hello").is_none() && c.find("").is_none());
        let other = c.issue(2, "Other", &hall, 2000).0;
        assert_ne!(other, code, "each guild its own");
        let (later, _) = c.issue(1, "Guild", &hall, 1000 + CODE_FOR_MS);
        assert_ne!(later, code, "a new one once it ran out");
        assert!(c.find(&code).is_none(), "and the old one's gone: one out per guild");
        let (elsewhere, _) = c.issue(1, "Guild", &ServerId("t".into()), 1000 + CODE_FOR_MS);
        assert!(c.find(&later).is_none() && c.find(&elsewhere).is_some(), "asking about another server drops the first");
        c.take(&elsewhere);
        assert!(c.find(&elsewhere).is_none());
    }
}
