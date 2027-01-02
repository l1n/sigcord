//! Developer Mode (Discord's): "Copy … ID" in every menu, for whatever
//! the menu is about, and a message's Copy Text beside them (see
//! DESIGN.md, Developer Mode). Decided here once, so the desktop's
//! right-click menus and the phone's long-press sheets offer the same
//! items in the same words; the apps draw them and put the text on the
//! clipboard. Nothing is sent anywhere.
//!
//! What each thing is, as sigcord knows it:
//! - a server: our id for it, and its control group (the Signal group its
//!   manifest travels in);
//! - a category or a role: our id;
//! - a server's channel of any kind (text, announcement, voice, stage,
//!   forum, media): our id, and its Signal group. A plain Signal group
//!   has only the group; a 1:1 chat is the person it's with (the id we
//!   give the chat is ours alone, so it isn't offered);
//! - a thread or forum post: our id for it, and its channel's;
//! - a message: Signal names one by its author and the time it was sent
//!   (ms), so both, and the id Signal's server gave it on its way to us
//!   when we have it. A bridged or webhook post's author is the account
//!   that posted it, and says so;
//! - someone: their ACI, and their username where we know it (a server's
//!   vanity name is its host's username);
//! - a custom emoji: its name, its sticker pack and sticker;
//! - a sticker pack: its id (the key stays in the pack's link).
//!
//! Signal groups are in base64, as everywhere else in sigcord. A bridge's
//! Discord ids (a message's, channel's, author's) stay in its own store
//! (guild-admind): nothing brings them to members' apps, so there's no
//! "Discord …" item.

use super::*;

/// What a menu is about. The apps send what the thing they drew carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CopyTarget {
    Server { server: String },
    Category { server: String, category: String },
    /// A chat, by its Signal group (base64): a server's channel of any
    /// kind, a plain group, or a 1:1 chat.
    Channel { group: String },
    /// A thread or a forum post, by its id, in the channel of `group`.
    Thread { group: String, thread: String },
    Message { group: String, author: String, sent_at: u64 },
    /// Someone: a member, a chat's person, a profile.
    User { aci: String },
    Role { server: String, role: String },
    /// A custom emoji, as its segment carries it.
    Emoji { name: String, pack_id: String, sticker_id: u32 },
    StickerPack { pack_id: String },
}

/// One item of a menu: what it says, and what it puts on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyItem {
    /// What it copies, whatever it's called: "text", "channel", "group".
    #[serde(default)]
    pub key: String,
    pub label: String,
    pub text: String,
    /// One of Developer Mode's ids, not the thing's own text: the apps put
    /// these last, after a line.
    #[serde(default)]
    pub id: bool,
}

fn id(key: &str, label: &str, text: impl Into<String>) -> CopyItem {
    CopyItem { key: key.into(), label: label.into(), text: text.into(), id: true }
}

impl Engine {
    pub fn developer_mode(&self) -> bool {
        self.developer_mode
    }

    /// Developer Mode on or off: on this device only.
    pub fn set_developer_mode(&mut self, on: bool) {
        if self.developer_mode != on {
            self.developer_mode = on;
            self.state_dirty = true;
        }
    }

    /// What a menu about `t` offers to copy: a message's text, then, with
    /// Developer Mode on, the thing's ids. Empty when there's nothing.
    pub fn copy_items(&self, t: &CopyTarget) -> Vec<CopyItem> {
        let mut out = match t {
            CopyTarget::Message { group, author, sent_at } => self.copy_text(group, author, *sent_at).into_iter().collect(),
            _ => vec![],
        };
        if self.developer_mode {
            out.extend(self.ids_of(t));
        }
        out
    }

    /// A message's text as shown (mentions as @Name, no formatting), or for
    /// a post from Discord its markdown, when it has some: not a sticker, a poll, view-once media or a deleted one.
    fn copy_text(&self, group: &str, author: &str, sent_at: u64) -> Option<CopyItem> {
        let r = MessageRef { group: GroupId::from_base64(group).ok()?, author: Aci(author.into()), sent_at };
        let msg = self.lookup(&r)?;
        let v = self.message_view(&r.group, &msg, self.server_of_group(&r.group));
        let has_text = !v.deleted && !v.view_once && v.poll.is_none() && v.sticker.is_none() && v.call.is_none() && !v.body.trim().is_empty();
        let text = || self.discord_source(&r.group, &msg).unwrap_or(v.body);
        has_text.then(|| CopyItem { key: "text".into(), label: tr!("Copy Text", in "an action on a message").into(), text: text(), id: false })
    }

    fn ids_of(&self, t: &CopyTarget) -> Vec<CopyItem> {
        let manifest = |s: &str| self.manifest(&ServerId(s.into()));
        match t {
            CopyTarget::Server { server } => manifest(server).map(server_ids).unwrap_or_default(),
            CopyTarget::Category { server, category } => manifest(server)
                .and_then(|m| m.categories.iter().find(|c| c.id.0 == *category))
                .map(|c| vec![id("category", tr!("Copy Category ID"), c.id.0.clone())])
                .unwrap_or_default(),
            CopyTarget::Channel { group } => {
                let Ok(g) = GroupId::from_base64(group) else { return vec![] };
                if let Some(peer) = dm_peer(&g) {
                    return self.user_ids(&peer);
                }
                match self.locate(&g) {
                    Some((_, Some(c))) => vec![id("channel", tr!("Copy Channel ID"), c.id.0.clone()), id("group", tr!("Copy Signal Group ID"), g.to_base64())],
                    Some((s, None)) => server_ids(&s.manifest),
                    None => vec![id("group", tr!("Copy Signal Group ID"), g.to_base64())],
                }
            }
            CopyTarget::Thread { group, thread } => {
                let Ok(g) = GroupId::from_base64(group) else { return vec![] };
                let Some((s, Some(c))) = self.locate(&g) else { return vec![] };
                let Some(t) = s.manifest.threads.get(thread).filter(|t| t.channel == c.id) else { return vec![] };
                let label = if c.forum || c.media { tr!("Copy Post ID") } else { tr!("Copy Thread ID") };
                vec![id("thread", label, t.id.clone()), id("channel", tr!("Copy Channel ID"), c.id.0.clone())]
            }
            CopyTarget::Message { group, author, sent_at } => self.message_ids(group, author, *sent_at),
            CopyTarget::User { aci } => self.user_ids(&Aci(aci.clone())),
            CopyTarget::Role { server, role } => manifest(server)
                .and_then(|m| m.role(&RoleId(role.clone())))
                .map(|r| vec![id("role", tr!("Copy Role ID"), r.id.0.clone())])
                .unwrap_or_default(),
            CopyTarget::Emoji { name, pack_id, sticker_id } => {
                vec![id("emoji", tr!("Copy Emoji Name"), name.clone()), id("pack", tr!("Copy Sticker Pack ID"), pack_id.clone()), id("sticker", tr!("Copy Sticker ID"), sticker_id.to_string())]
            }
            CopyTarget::StickerPack { pack_id } => vec![id("pack", tr!("Copy Sticker Pack ID"), pack_id.clone())],
        }
    }

    /// When it was sent and who sent it; for a bridged or webhook post,
    /// the account that posted it, named as that.
    fn message_ids(&self, group: &str, author: &str, sent_at: u64) -> Vec<CopyItem> {
        let mut out = vec![id("sent_at", tr!("Copy Message Timestamp"), sent_at.to_string())];
        let found = GroupId::from_base64(group).ok().and_then(|g| {
            let msg = self.lookup(&MessageRef { group: g, author: Aci(author.into()), sent_at })?;
            Some((self.message_view(&g, &msg, self.server_of_group(&g)), msg.server_guid))
        });
        let poster = match found.as_ref().map(|(v, _)| (&v.webhook, &v.bridged_from)) {
            Some((Some(_), Some(_))) => tr!("Copy Bridge Account ID"),
            Some((Some(_), None)) => tr!("Copy Webhook Host ID"),
            _ => tr!("Copy Author ID"),
        };
        out.push(id("author", poster, author));
        if let Some(guid) = found.and_then(|(_, g)| g) {
            out.push(id("guid", tr!("Copy Signal Server GUID"), guid));
        }
        out
    }

    /// Someone's ACI, and their Signal username when a server we're in
    /// names it (its vanity name, hosted by them).
    fn user_ids(&self, who: &Aci) -> Vec<CopyItem> {
        let mut out = vec![id("user", tr!("Copy User ID"), who.0.clone())];
        let username = self.servers.values().filter_map(|s| s.manifest.vanity.as_ref()).find(|v| &v.host == who).map(|v| v.name.clone());
        out.extend(username.map(|u| id("username", tr!("Copy Username", in "an action: somebody's username on Signal"), u)));
        out
    }
}

fn server_ids(m: &Manifest) -> Vec<CopyItem> {
    vec![id("server", tr!("Copy Server ID"), m.server_id.0.clone()), id("control_group", tr!("Copy Control Group ID"), m.control_group.id.to_base64())]
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "00000000-0000-4000-8000-00000000000a";
    const ADA: &str = "00000000-0000-4000-8000-00000000000b";
    const BRIDGE: &str = "00000000-0000-4000-8000-00000000000c";

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    fn channel(id: &str, n: u8, kind: ChannelKind, forum: bool) -> Channel {
        Channel {
            id: ChannelId(id.into()),
            group: GroupRef { id: GroupId([n; 32]), master_key: None },
            name: id.into(),
            topic: String::new(),
            category: Some(CategoryId("cat".into())),
            position: 0,
            kind,
            visibility: Visibility::Everyone,
            opt_in: false,
            slowmode: 0,
            forum,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        }
    }

    fn joined(e: &mut Engine, g: GroupId, title: &str) {
        e.handle(BackendEvent::GroupUpdated {
            info: GroupInfo {
                group: GroupRef { id: g, master_key: None },
                title: title.into(),
                description: String::new(),
                members: [aci(ME), aci(ADA), aci(BRIDGE)].into(),
                admins: BTreeSet::new(),
                announcement_only: false,
                pending: BTreeSet::new(),
                requesting: BTreeSet::new(),
                invite_link: None,
                disappearing_timer: None,
                access: Default::default(),
                avatar: String::new(),
                ended: false,
            },
        });
    }

    fn say(e: &mut Engine, g: GroupId, who: &str, at: u64, body: &str, meta: MessageMeta, sticker: Option<Sticker>) {
        e.handle(BackendEvent::Message { group: g, author: aci(who), sent_at: at, body: body.into(), quote: None, sticker, attachments: vec![], edit_of: None, meta });
    }

    /// Night Owls (server "owls", control group 1): #general (2) and a
    /// thread on Ada's message, the Lounge voice channel (3), a stage (4),
    /// a forum (5) with a post, a role, a category, a bridge, and Ada's
    /// vanity name. And a plain group (6).
    fn world() -> Engine {
        let mut e = Engine::new(aci(ME));
        let mut m = Manifest::new("Night Owls", aci(ME), GroupRef { id: GroupId([1; 32]), master_key: None });
        m.server_id = ServerId("owls".into());
        m.categories.push(Category { id: CategoryId("cat".into()), name: "Text".into(), position: 0 });
        m.channels.push_back(channel("general", 2, ChannelKind::Text, false));
        m.channels.push_back(channel("lounge", 3, ChannelKind::Voice, false));
        m.channels.push_back(channel("stage", 4, ChannelKind::Stage, false));
        m.channels.push_back(channel("ideas", 5, ChannelKind::Text, true));
        m.roles.push(Role { id: RoleId("mods".into()), name: "Moderator".into(), color: 0, emoji: None, position: 1, permissions: Permissions::NONE, hoist: false, mentionable: false });
        for (tid, ch, at) in [("t1", "general", 100), ("p1", "ideas", 300)] {
            m.threads.insert(
                tid.into(),
                Thread { id: tid.into(), channel: ChannelId(ch.into()), root_author: aci(ADA), root_sent_at: at, name: tid.into(), created_by: aci(ADA), created_at: at, archived: false, tags: BTreeSet::new() },
            );
        }
        m.bridges.push(Bridge { id: "b".into(), name: "Discord".into(), host: aci(BRIDGE), created_by: aci(ME), channels: None, guests: Default::default() });
        m.vanity = Some(Vanity { name: "nightowls.01".into(), host: aci(ADA) });
        for a in [ADA, BRIDGE] {
            m.members.insert(aci(a), Member { sync: true, ..Default::default() });
        }
        e.servers.insert(m.server_id.clone(), ServerState::new(m));
        for n in 1..=6 {
            joined(&mut e, GroupId([n; 32]), if n == 6 { "Family" } else { "owls" });
        }
        let general = GroupId([2; 32]);
        say(&mut e, general, ADA, 100, "hello @owls", MessageMeta { server_guid: Some("guid-100".into()), ..Default::default() }, None);
        say(&mut e, general, BRIDGE, 200, "🪝 Dee\nfrom Discord", MessageMeta::default(), None);
        let sticker = Sticker { pack: PackRef { pack_id: "aa".into(), pack_key: "bb".into() }, sticker_id: 1, emoji: String::new() };
        say(&mut e, general, ADA, 250, "", MessageMeta::default(), Some(sticker));
        e.set_developer_mode(true);
        e
    }

    fn items(e: &Engine, t: CopyTarget) -> Vec<(String, String)> {
        e.copy_items(&t).into_iter().map(|i| (i.label, i.text)).collect()
    }

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(l, t)| (l.to_string(), t.to_string())).collect()
    }

    fn b64(n: u8) -> String {
        GroupId([n; 32]).to_base64()
    }

    #[test]
    fn a_server_its_category_and_role() {
        let e = world();
        assert_eq!(items(&e, CopyTarget::Server { server: "owls".into() }), pairs(&[("Copy Server ID", "owls"), ("Copy Control Group ID", &b64(1))]));
        assert_eq!(items(&e, CopyTarget::Category { server: "owls".into(), category: "cat".into() }), pairs(&[("Copy Category ID", "cat")]));
        assert_eq!(items(&e, CopyTarget::Role { server: "owls".into(), role: "mods".into() }), pairs(&[("Copy Role ID", "mods")]));
        // What's gone, or was never there, has nothing to copy.
        assert!(items(&e, CopyTarget::Server { server: "gone".into() }).is_empty());
        assert!(items(&e, CopyTarget::Role { server: "owls".into(), role: "gone".into() }).is_empty());
        // The control group, as a chat, is its server.
        assert_eq!(items(&e, CopyTarget::Channel { group: b64(1) })[0].1, "owls");
    }

    /// Every kind of channel has our id and its Signal group's; a plain
    /// group only the group; a 1:1 chat is its person.
    #[test]
    fn channels_of_every_kind_groups_and_chats() {
        let e = world();
        for (n, id) in [(2, "general"), (3, "lounge"), (4, "stage"), (5, "ideas")] {
            assert_eq!(items(&e, CopyTarget::Channel { group: b64(n) }), pairs(&[("Copy Channel ID", id), ("Copy Signal Group ID", &b64(n))]), "{id}");
        }
        assert_eq!(items(&e, CopyTarget::Channel { group: b64(6) }), pairs(&[("Copy Signal Group ID", &b64(6))]));
        let dm = dm_group(&aci(ADA)).unwrap();
        assert_eq!(items(&e, CopyTarget::Channel { group: dm.to_base64() }), pairs(&[("Copy User ID", ADA), ("Copy Username", "nightowls.01")]));
        let me = dm_group(&aci(ME)).unwrap();
        assert_eq!(items(&e, CopyTarget::Channel { group: me.to_base64() }), pairs(&[("Copy User ID", ME)]), "Note to Self: us");
        assert!(items(&e, CopyTarget::Channel { group: "not base64".into() }).is_empty());
    }

    #[test]
    fn threads_and_forum_posts() {
        let e = world();
        assert_eq!(items(&e, CopyTarget::Thread { group: b64(2), thread: "t1".into() }), pairs(&[("Copy Thread ID", "t1"), ("Copy Channel ID", "general")]));
        assert_eq!(items(&e, CopyTarget::Thread { group: b64(5), thread: "p1".into() }), pairs(&[("Copy Post ID", "p1"), ("Copy Channel ID", "ideas")]));
        assert!(items(&e, CopyTarget::Thread { group: b64(5), thread: "t1".into() }).is_empty(), "not that channel's");
    }

    /// A message: its text, when and by whom, and Signal's id for it when
    /// it came with one; a bridged post's poster is the bridge's account.
    #[test]
    fn messages() {
        let e = world();
        let msg = |who: &str, at| CopyTarget::Message { group: b64(2), author: who.into(), sent_at: at };
        assert_eq!(
            items(&e, msg(ADA, 100)),
            pairs(&[("Copy Text", "hello @owls"), ("Copy Message Timestamp", "100"), ("Copy Author ID", ADA), ("Copy Signal Server GUID", "guid-100")])
        );
        assert_eq!(items(&e, msg(BRIDGE, 200)), pairs(&[("Copy Text", "from Discord"), ("Copy Message Timestamp", "200"), ("Copy Bridge Account ID", BRIDGE)]));
        // A sticker has no text to copy.
        assert_eq!(items(&e, msg(ADA, 250)), pairs(&[("Copy Message Timestamp", "250"), ("Copy Author ID", ADA)]));
        // One we don't hold (a bot's answer for us alone): still its ids.
        assert_eq!(items(&e, msg(ADA, 999)), pairs(&[("Copy Message Timestamp", "999"), ("Copy Author ID", ADA)]));
    }

    #[test]
    fn people_emoji_and_packs() {
        let e = world();
        assert_eq!(items(&e, CopyTarget::User { aci: ADA.into() }), pairs(&[("Copy User ID", ADA), ("Copy Username", "nightowls.01")]));
        assert_eq!(items(&e, CopyTarget::User { aci: BRIDGE.into() }), pairs(&[("Copy User ID", BRIDGE)]), "no username we know");
        assert_eq!(
            items(&e, CopyTarget::Emoji { name: "owl".into(), pack_id: "ab".into(), sticker_id: 3 }),
            pairs(&[("Copy Emoji Name", "owl"), ("Copy Sticker Pack ID", "ab"), ("Copy Sticker ID", "3")])
        );
        assert_eq!(items(&e, CopyTarget::StickerPack { pack_id: "ab".into() }), pairs(&[("Copy Sticker Pack ID", "ab")]));
    }

    /// Off: no ids anywhere, a message's text still. Ids are marked as
    /// ids, the text isn't. The switch is kept with the rest of our state.
    #[test]
    fn off_by_default_and_kept() {
        let mut e = world();
        let all = |e: &Engine| e.copy_items(&CopyTarget::Message { group: b64(2), author: ADA.into(), sent_at: 100 });
        assert!(all(&e).iter().skip(1).all(|i| i.id) && !all(&e)[0].id);
        let saved = e.snapshot();
        assert!(saved.developer_mode);
        e.set_developer_mode(false);
        assert_eq!(all(&e).iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["Copy Text"]);
        assert!(e.copy_items(&CopyTarget::Server { server: "owls".into() }).is_empty());
        assert!(!Engine::new(aci(ME)).developer_mode(), "off until turned on");
        let mut back = Engine::new(aci(ME));
        back.restore(saved);
        assert!(back.developer_mode());
        // JSON, as the phone sends it.
        let t: CopyTarget = serde_json::from_str(r#"{"kind":"thread","group":"g","thread":"t1"}"#).unwrap();
        assert_eq!(t, CopyTarget::Thread { group: "g".into(), thread: "t1".into() });
        let t: CopyTarget = serde_json::from_str(r#"{"kind":"sticker_pack","pack_id":"ab"}"#).unwrap();
        assert_eq!(t, CopyTarget::StickerPack { pack_id: "ab".into() });
    }
}
