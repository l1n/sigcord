//! Property-based tests (proptest, Hypothesis-style: random inputs, shrunk
//! to a minimal failing case on failure).

use guild_core::backend::{GroupChange, GroupInfo};
use guild_core::control::{self, ControlEvent, ReactionEmoji, Reassembler};
use guild_core::emoji::{segment, Segment};
use guild_core::engine::{Command, Engine};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::planner;
use guild_core::reactions::fallback_for;
use proptest::prelude::*;
use std::collections::{BTreeSet, HashMap};

// ------------------------------------------------------------ generators

const PEOPLE: [&str; 6] = ["owner", "mod", "helper", "user", "other", "stranger"];

fn aci(i: usize) -> Aci {
    Aci::new(PEOPLE[i % PEOPLE.len()])
}

fn arb_aci() -> impl Strategy<Value = Aci> {
    (0..PEOPLE.len()).prop_map(aci)
}

fn gid(n: u8) -> GroupId {
    GroupId([n; 32])
}

fn arb_perms() -> impl Strategy<Value = Permissions> {
    prop_oneof![
        3 => (0u32..2048).prop_map(Permissions),
        1 => Just(Permissions::ADMINISTRATOR),
        1 => Just(Permissions::NONE),
    ]
}

fn emoji_pool() -> Vec<CustomEmoji> {
    let pack = PackRef { pack_id: "aa".into(), pack_key: "bb".into() };
    vec![
        CustomEmoji { name: "party_parrot".into(), pack: pack.clone(), sticker_id: 0, fallback: "🦜".into(), animated: false },
        CustomEmoji { name: "gold_star".into(), pack: pack.clone(), sticker_id: 1, fallback: "⭐".into(), animated: false },
        CustomEmoji { name: "owl".into(), pack, sticker_id: 2, fallback: "🦉".into(), animated: false },
    ]
}

/// A plausible starting server: owner, a few roles, members, channels.
fn arb_manifest() -> impl Strategy<Value = Manifest> {
    (
        prop::collection::vec((arb_perms(), -5i32..20, any::<bool>()), 0..4),
        prop::collection::vec((1usize..5, prop::collection::btree_set(0usize..4, 0..3), any::<bool>()), 0..5),
        prop::collection::vec((any::<bool>(), prop::collection::btree_set(0usize..4, 0..2), any::<bool>()), 0..4),
        arb_perms(),
    )
        .prop_map(|(roles, members, channels, everyone)| {
            let mut m = Manifest::new("S", aci(0), GroupRef { id: gid(200), master_key: None });
            m.everyone_permissions = everyone;
            for (i, (p, pos, hoist)) in roles.into_iter().enumerate() {
                m.roles.push(Role {
                    id: RoleId(format!("r{i}")),
                    name: format!("R{i}"),
                    color: 0x111111 * i as u32,
                    emoji: None,
                    position: pos,
                    permissions: p,
                    hoist,
                    mentionable: hoist,
                });
            }
            let nroles = m.roles.len();
            for (who, rs, sync) in members {
                let roles = rs.into_iter().filter(|r| *r < nroles).map(|r| RoleId(format!("r{r}"))).collect();
                m.members.insert(aci(who), Member { roles, sync, ..Default::default() });
            }
            for (i, (gated, rs, announce)) in channels.into_iter().enumerate() {
                let roles: BTreeSet<RoleId> = rs.into_iter().filter(|r| *r < nroles).map(|r| RoleId(format!("r{r}"))).collect();
                m.channels.push_back(Channel {
                    id: ChannelId(format!("c{i}")),
                    group: GroupRef { id: gid(i as u8), master_key: None },
                    name: format!("ch{i}"),
                    topic: String::new(),
                    category: None,
                    position: i as i32,
                    kind: if announce { ChannelKind::Announcement } else { ChannelKind::Text },
                    visibility: if gated { Visibility::Roles(roles) } else { Visibility::Everyone },
                    opt_in: i % 3 == 1,
                    slowmode: 0,
                    forum: false,
                    media: false,
                    age_restricted: false,
                    tags: vec![],
                    overrides: vec![],
                });
            }
            // Some members follow some opt-in channels.
            let ids: Vec<(usize, ChannelId)> = m.channels.iter().enumerate().filter(|(_, c)| c.opt_in).map(|(i, c)| (i, c.id.clone())).collect();
            let keys: Vec<Aci> = m.members.keys().cloned().collect();
            for (k, a) in keys.iter().enumerate() {
                let mm = m.members.get_mut(a).unwrap();
                for (i, id) in &ids {
                    if (k + i) % 2 == 0 {
                        mm.follows.insert(id.clone());
                    }
                }
            }
            m
        })
}

#[derive(Clone, Debug)]
enum Edit {
    Rename(String),
    Invite(usize),
    Kick(usize),
    Ban(usize),
    Grant(usize, usize),
    Revoke(usize, usize),
    NewRole(Permissions, i32),
    EditRolePerms(usize, Permissions),
    MoveRole(usize, i32),
    DeleteRole(usize),
    AddChannel(bool),
    DeleteChannel(usize),
    AddEmoji(usize),
    TransferOwner(usize),
    Nick(usize),
    SetEveryone(Permissions),
    Follow(usize, usize, bool),
    SetOptIn(usize, bool),
    AddEvent(usize),
    Interest(usize, bool),
    Timeout(usize, bool),
    Slowmode(usize, u32),
    /// Channel, target (0: everyone, 1..: roles, else members), allow, deny.
    Override(usize, usize, u32, u32),
    AddThread(usize, usize),
    DropThread,
}

fn arb_edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        "[a-z]{1,6}".prop_map(Edit::Rename),
        (0usize..6).prop_map(Edit::Invite),
        (0usize..6).prop_map(Edit::Kick),
        (0usize..6).prop_map(Edit::Ban),
        (0usize..6, 0usize..5).prop_map(|(a, r)| Edit::Grant(a, r)),
        (0usize..6, 0usize..5).prop_map(|(a, r)| Edit::Revoke(a, r)),
        (arb_perms(), -5i32..25).prop_map(|(p, pos)| Edit::NewRole(p, pos)),
        (0usize..5, arb_perms()).prop_map(|(r, p)| Edit::EditRolePerms(r, p)),
        (0usize..5, -5i32..25).prop_map(|(r, p)| Edit::MoveRole(r, p)),
        (0usize..5).prop_map(Edit::DeleteRole),
        any::<bool>().prop_map(Edit::AddChannel),
        (0usize..5).prop_map(Edit::DeleteChannel),
        (0usize..3).prop_map(Edit::AddEmoji),
        (0usize..6).prop_map(Edit::TransferOwner),
        (0usize..6).prop_map(Edit::Nick),
        arb_perms().prop_map(Edit::SetEveryone),
        (0usize..6, 0usize..6, any::<bool>()).prop_map(|(a, c, on)| Edit::Follow(a, c, on)),
        (0usize..6, any::<bool>()).prop_map(|(c, on)| Edit::SetOptIn(c, on)),
        (0usize..6).prop_map(Edit::AddEvent),
        (0usize..6, any::<bool>()).prop_map(|(a, on)| Edit::Interest(a, on)),
        (0usize..6, any::<bool>()).prop_map(|(a, on)| Edit::Timeout(a, on)),
        (0usize..6, 0u32..60).prop_map(|(c, s)| Edit::Slowmode(c, s)),
        (0usize..6, 0usize..12, 0u32..4, 0u32..4).prop_map(|(c, t, a, d)| Edit::Override(c, t, a, d)),
        (0usize..6, 0usize..6).prop_map(|(a, c)| Edit::AddThread(a, c)),
        Just(Edit::DropThread),
    ]
}

fn apply_edit(m: &mut Manifest, e: &Edit, n: usize) {
    let role = |m: &Manifest, i: usize| m.roles.get(i % m.roles.len().max(1)).map(|r| r.id.clone());
    match e {
        Edit::Rename(s) => m.name = s.clone(),
        Edit::Invite(a) => {
            m.removed.remove(&aci(*a));
            m.members.entry(aci(*a)).or_default();
        }
        Edit::Kick(a) => {
            if m.members.remove(&aci(*a)).is_some() {
                m.removed.insert(aci(*a));
            }
        }
        Edit::Ban(a) => {
            if m.members.remove(&aci(*a)).is_some() {
                m.removed.insert(aci(*a));
            }
            m.bans.insert(aci(*a));
        }
        Edit::Grant(a, r) => {
            if let Some(r) = role(m, *r) {
                if let Some(mm) = m.members.get_mut(&aci(*a)) {
                    mm.roles.insert(r);
                }
            }
        }
        Edit::Revoke(a, r) => {
            if let Some(r) = role(m, *r) {
                if let Some(mm) = m.members.get_mut(&aci(*a)) {
                    mm.roles.remove(&r);
                }
            }
        }
        Edit::NewRole(p, pos) => m.roles.push(Role {
            id: RoleId(format!("n{n}")),
            name: "N".into(),
            color: 0,
            emoji: None,
            position: *pos,
            permissions: *p,
            hoist: false,
            mentionable: *pos % 2 == 0,
        }),
        Edit::EditRolePerms(r, p) => {
            let len = m.roles.len();
            if len > 0 {
                m.roles[r % len].permissions = *p;
            }
        }
        Edit::MoveRole(r, pos) => {
            let len = m.roles.len();
            if len > 0 {
                m.roles[r % len].position = *pos;
            }
        }
        Edit::DeleteRole(r) => {
            if let Some(id) = role(m, *r) {
                m.roles.retain(|x| x.id != id);
                m.members = m.members.iter().map(|(a, mm)| {
                    let mut mm = mm.clone();
                    mm.roles.remove(&id);
                    (a.clone(), mm)
                }).collect();
                for c in m.channels.iter_mut() {
                    if let Visibility::Roles(rs) = &mut c.visibility {
                        rs.remove(&id);
                    }
                }
            }
        }
        Edit::AddChannel(gated) => m.channels.push_back(Channel {
            id: ChannelId(format!("nc{n}")),
            group: GroupRef { id: gid(100 + (n % 90) as u8), master_key: None },
            name: "new".into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility: if *gated { Visibility::Roles(BTreeSet::new()) } else { Visibility::Everyone },
            opt_in: n % 2 == 0,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        }),
        Edit::DeleteChannel(c) => {
            let len = m.channels.len();
            if len > 0 {
                m.channels.remove(c % len);
            }
        }
        Edit::AddEmoji(i) => {
            let e = emoji_pool()[*i].clone();
            if m.emoji_named(&e.name).is_none() {
                m.emoji.push(e);
            }
        }
        Edit::TransferOwner(a) => {
            if m.members.contains_key(&aci(*a)) {
                m.owner = aci(*a);
            }
        }
        Edit::Nick(a) => {
            if let Some(mm) = m.members.get_mut(&aci(*a)) {
                mm.nickname = Some(format!("nick{n}"));
            }
        }
        Edit::AddEvent(a) => m.events.push(Event {
            id: format!("ev{n}"),
            name: "event".into(),
            description: String::new(),
            start: n as u64,
            end: None,
            channel: None,
            location: None,
            created_by: aci(*a),
            cancelled: false,
        }),
        Edit::Interest(a, on) => {
            let first = m.events.first().map(|e| e.id.clone());
            if let (Some(mm), Some(id)) = (m.members.get_mut(&aci(*a)), first) {
                if *on {
                    mm.interested.insert(id);
                } else {
                    mm.interested.remove(&id);
                }
            }
        }
        Edit::Timeout(a, on) => {
            if let Some(mm) = m.members.get_mut(&aci(*a)) {
                mm.timeout_until = on.then_some(1_000 + n as u64);
            }
        }
        Edit::AddThread(a, c) => {
            let len = m.channels.len();
            if len > 0 {
                let ch = m.channels[*c % len].id.clone();
                let id = format!("th{n}");
                m.threads.insert(
                    id.clone(),
                    Thread {
                        id,
                        channel: ch,
                        root_author: aci(*a),
                        root_sent_at: n as u64,
                        name: "thread".into(),
                        created_by: aci(*a),
                        created_at: n as u64,
                        archived: false,
                        tags: Default::default(),
                    },
                );
            }
        }
        Edit::DropThread => {
            if let Some(k) = m.threads.keys().next().cloned() {
                m.threads.remove(&k);
            }
        }
        Edit::Slowmode(c, s) => {
            let len = m.channels.len();
            if len > 0 {
                let mut ch = m.channels[*c % len].clone();
                ch.slowmode = *s;
                m.channels.set(*c % len, ch);
            }
        }
        Edit::Override(c, t, a, d) => {
            let len = m.channels.len();
            if len > 0 {
                let target = match *t {
                    0 => OverrideTarget::Everyone,
                    t if t < 6 => match role(m, t) {
                        Some(r) => OverrideTarget::Role(r),
                        None => OverrideTarget::Everyone,
                    },
                    t => match m.members.keys().nth(t % m.members.len().max(1)) {
                        Some(a) => OverrideTarget::Member(a.clone()),
                        None => OverrideTarget::Everyone,
                    },
                };
                let mut ch = m.channels[*c % len].clone();
                ch.overrides.retain(|o| o.target != target);
                if *a != 0 || *d != 0 {
                    ch.overrides.push(Override { target, allow: Permissions(*a), deny: Permissions(*d) });
                }
                m.channels.set(*c % len, ch);
            }
        }
        Edit::SetEveryone(p) => m.everyone_permissions = *p,
        Edit::Follow(a, c, on) => {
            let len = m.channels.len();
            if len > 0 {
                let id = m.channels[c % len].id.clone();
                if let Some(mm) = m.members.get_mut(&aci(*a)) {
                    if *on {
                        mm.follows.insert(id);
                    } else {
                        mm.follows.remove(&id);
                    }
                }
            }
        }
        Edit::SetOptIn(c, on) => {
            let len = m.channels.len();
            if len > 0 {
                m.channels[c % len].opt_in = *on;
            }
        }
    }
}

// ------------------------------------------------------------ properties

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, max_global_rejects: 1_000_000, ..ProptestConfig::default() })]

    /// Accepted manifest updates never let the author gain permissions they
    /// didn't have, never let a non-owner change ownership, and always keep
    /// the manifest well formed.
    #[test]
    fn manifest_updates_never_escalate(start in arb_manifest(), steps in prop::collection::vec((arb_aci(), prop::collection::vec(arb_edit(), 1..4)), 1..25)) {
        prop_assume!(start.check_well_formed().is_ok());
        let mut cur = start;
        for (i, (author, edits)) in steps.into_iter().enumerate() {
            let mut next = cur.next_version(&author);
            for e in &edits {
                apply_edit(&mut next, e, i);
            }
            let before = cur.permissions_of(&author);
            if cur.validate_update(&next, &author).is_ok() {
                prop_assert!(next.check_well_formed().is_ok());
                if author != cur.owner {
                    prop_assert_eq!(&next.owner, &cur.owner, "non-owner changed ownership");
                    let after = next.permissions_of(&author);
                    prop_assert!(
                        before.contains(after),
                        "{:?} escalated from {:?} to {:?} via {:?}", author, before.names(), after.names(), edits
                    );
                    prop_assert!(next.members.contains_key(&next.owner));
                }
                cur = next;
            }
        }
    }

    /// Any event survives encoding, chunking and out-of-order reassembly.
    #[test]
    fn control_codec_roundtrip(m in arb_manifest(), extra in "\\PC{0,3000}", order_seed in any::<u64>(), v in any::<u64>()) {
        let mut m = m;
        m.description = extra.clone();
        for ev in [
            ControlEvent::Manifest { manifest: m.clone() },
            ControlEvent::SyncRequest { server_id: ServerId(extra.chars().take(20).collect()), have_version: v },
            ControlEvent::Reaction { target: MessageRef { group: gid(1), author: Aci::new(extra.clone()), sent_at: v }, emoji: ReactionEmoji::Unicode(extra.clone()), add: v % 2 == 0 },
        ] {
            let mut bodies = control::encode(&ev);
            for b in &bodies {
                prop_assert!(control::is_control_body(b));
                prop_assert!(b.chars().count() < control::CHUNK_CHARS + 40);
            }
            // Deterministic shuffle from the seed.
            let mut s = order_seed;
            for i in (1..bodies.len()).rev() {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                bodies.swap(i, (s >> 33) as usize % (i + 1));
            }
            let mut r = Reassembler::default();
            let mut out = None;
            for b in &bodies {
                if let Some(e) = r.push(&Aci::new("x"), b, 0).unwrap() {
                    prop_assert!(out.is_none(), "decoded twice");
                    out = Some(e);
                }
            }
            prop_assert_eq!(out, Some(ev));
        }
    }

    /// Junk never panics the reassembler.
    #[test]
    fn reassembler_never_panics(bodies in prop::collection::vec(prop_oneof![
        "\\PC*",
        "🛡sg1 [a-z0-9]{0,4} [0-9]{0,3}/[0-9]{0,3} [A-Za-z0-9_\\-]{0,40}",
        "🛡sg1 .{0,60}",
    ], 1..20)) {
        let mut r = Reassembler::default();
        for b in bodies {
            let _ = r.push(&Aci::new("a"), &b, 0);
        }
    }

    /// Splitting text into text and custom-emoji segments loses nothing, and
    /// only known names become emoji.
    #[test]
    fn segment_is_lossless(text in "(\\PC|:|party_parrot|gold_star|owl|:owl:|::|👍|❤️|👨‍👩‍👧|🏳️‍🌈|1️⃣|©|☺|🇸🇪|👋🏽){0,40}") {
        let mut m = Manifest::new("S", aci(0), GroupRef { id: gid(200), master_key: None });
        m.emoji = emoji_pool();
        let segs = segment(&text, Some(&m));
        let mut rebuilt = String::new();
        for s in &segs {
            match s {
                Segment::Text { text } => rebuilt.push_str(text),
                Segment::Emoji { text, files } => {
                    prop_assert!(guild_core::emoji::is_emoji_grapheme(text));
                    prop_assert!(!files.is_empty() && files.iter().all(|f| f.ends_with(".png")));
                    rebuilt.push_str(text);
                }
                Segment::Custom { name, .. } => {
                    prop_assert!(m.emoji_named(name).is_some());
                    rebuilt.push(':');
                    rebuilt.push_str(name);
                    rebuilt.push(':');
                }
            }
        }
        prop_assert_eq!(&rebuilt, &text);
        // No two adjacent text segments.
        for w in segs.windows(2) {
            let both_text = matches!((&w[0], &w[1]), (Segment::Text { .. }, Segment::Text { .. }));
            prop_assert!(!both_text, "adjacent text segments");
        }
    }

    /// Shortcode expansion only ever replaces `:name:` runs with emoji: the
    /// result with emoji removed is the input with expanded tokens removed,
    /// and plain text without colons passes through untouched.
    #[test]
    fn shortcodes_only_replace_tokens(text in "(\\PC|:|thumbsup|heart|fire|b|:\\+1:|::|10:30:00){0,30}") {
        let out = guild_core::emoji::expand_shortcodes(&text, None);
        if !text.contains(':') {
            prop_assert_eq!(&out, &text);
        }
        prop_assert!(out.matches(':').count() <= text.matches(':').count());
        // Never expands inside a word.
        prop_assert!(!guild_core::emoji::expand_shortcodes("a:thumbsup:", None).contains('👍'));
    }

    /// Model-based: reacting through the engine keeps our overlay equal to a
    /// simple set model, and our single Signal reaction (what official
    /// clients see) is always the fallback of the latest reaction we still
    /// have, or nothing.
    #[test]
    fn engine_reactions_match_model(ops in prop::collection::vec((0usize..7, any::<bool>()), 1..40)) {
        let pool: Vec<ReactionEmoji> = vec![
            ReactionEmoji::Unicode("👍".into()),
            ReactionEmoji::Unicode("❤️".into()),
            ReactionEmoji::Unicode("🦜".into()), // same as party_parrot's fallback
            ReactionEmoji::Custom("party_parrot".into()),
            ReactionEmoji::Custom("gold_star".into()),
            ReactionEmoji::Custom("missing".into()),
            ReactionEmoji::Unicode("not emoji".into()),
        ];
        let me = aci(0);
        let mut e = Engine::new(me.clone());
        let mut m = Manifest::new("S", me.clone(), GroupRef { id: gid(200), master_key: None });
        m.emoji = emoji_pool();
        m.channels.push_back(Channel { id: ChannelId("c".into()), group: GroupRef { id: gid(1), master_key: None }, name: "c".into(), topic: String::new(), category: None, position: 0, kind: ChannelKind::Text, visibility: Visibility::Everyone , opt_in: false, slowmode: 0, forum: false, media: false, age_restricted: false, tags: vec![], overrides: vec![] });
        e.publish(m.clone()).unwrap();
        let target = MessageRef { group: gid(1), author: aci(3), sent_at: 1 };
        let mut model: Vec<ReactionEmoji> = vec![];
        let mut network: Option<String> = None;
        for (i, add) in ops {
            let emoji = pool[i].clone();
            match e.react(&target, emoji.clone(), add) {
                Err(_) => {
                    prop_assert!(i >= 5, "valid reaction {:?} refused", emoji);
                    continue;
                }
                Ok((_, cmds)) => {
                    prop_assert!(i < 5);
                    for c in cmds {
                        if let Command::React { emoji: em, remove, .. } = c {
                            prop_assert!(guild_core::emoji::is_signal_reaction_emoji(&em));
                            if remove {
                                if network.as_deref() == Some(em.as_str()) { network = None; }
                            } else {
                                network = Some(em);
                            }
                        }
                    }
                }
            }
            if add {
                if !model.contains(&emoji) { model.push(emoji); }
            } else {
                model.retain(|x| x != &emoji);
            }
            prop_assert_eq!(network.clone(), model.last().map(|x| fallback_for(x, Some(&m))));
        }
    }

    /// Reconciliation reaches a fixpoint: applying the plan and planning
    /// again yields nothing, and the result honours the manifest.
    #[test]
    fn planner_converges(m in arb_manifest(), seeds in prop::collection::vec(prop::collection::btree_set(0usize..6, 0..6), 5), admins in prop::collection::vec(prop::collection::btree_set(0usize..6, 0..3), 5), bans in prop::collection::btree_set(1usize..6, 0..2)) {
        let mut m = m;
        for b in &bans {
            m.members.remove(&aci(*b));
            m.bans.insert(aci(*b));
        }
        prop_assume!(m.check_well_formed().is_ok());
        let me = m.owner.clone();
        let mut ids: Vec<GroupId> = vec![m.control_group.id];
        ids.extend(m.channels.iter().map(|c| c.group.id));
        let mut groups: HashMap<GroupId, GroupInfo> = HashMap::new();
        for (i, g) in ids.iter().enumerate() {
            let mut members: BTreeSet<Aci> = seeds[i % seeds.len()].iter().map(|x| aci(*x)).collect();
            members.insert(me.clone());
            let mut ad: BTreeSet<Aci> = admins[i % admins.len()].iter().map(|x| aci(*x)).filter(|a| members.contains(a)).collect();
            ad.insert(me.clone());
            groups.insert(*g, GroupInfo { group: GroupRef { id: *g, master_key: None }, title: String::new(), description: String::new(), members, admins: ad, announcement_only: false, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false });
        }
        let apply = |groups: &mut HashMap<GroupId, GroupInfo>, g: &GroupId, c: &GroupChange| {
            let info = groups.get_mut(g).unwrap();
            for a in &c.add_members { info.members.insert(a.clone()); }
            for a in &c.remove_members { info.members.remove(a); info.admins.remove(a); }
            for a in &c.make_admin { if info.members.contains(a) { info.admins.insert(a.clone()); } }
            for a in &c.revoke_admin { info.admins.remove(a); }
            if let Some(t) = &c.title { info.title = t.clone(); }
            if let Some(d) = &c.description { info.description = d.clone(); }
            if let Some(a) = c.announcement_only { info.announcement_only = a; }
        };
        let plan = planner::plan(&m, &groups, &me);
        for (g, c) in &plan.ops {
            prop_assert!(!c.remove_members.contains(&me));
            prop_assert!(!c.remove_members.contains(&m.owner));
            apply(&mut groups, g, c);
        }
        let again = planner::plan(&m, &groups, &me);
        prop_assert!(again.ops.is_empty(), "not a fixpoint: {:?}", again.ops);
        // Everyone who should be in each group is; nobody banned is.
        for ch in &m.channels {
            let info = &groups[&ch.group.id];
            for want in planner::desired_channel_members(&m, ch) {
                prop_assert!(info.members.contains(&want));
            }
            for b in &m.bans { prop_assert!(!info.members.contains(b)); }
            if !matches!(ch.visibility, Visibility::Everyone) {
                for a in &info.members {
                    prop_assert!(a == &me || m.can_view(a, ch), "{:?} in gated channel", a);
                }
            }
            prop_assert_eq!(info.announcement_only, ch.kind == ChannelKind::Announcement);
        }
        let control = &groups[&m.control_group.id];
        for a in &control.members {
            prop_assert!(a == &me || planner::desired_control_members(&m).contains(a));
        }
    }

    /// A delta reproduces its target exactly, and its id is stable.
    #[test]
    fn delta_roundtrip(start in arb_manifest(), edits in prop::collection::vec(arb_edit(), 0..8), who in arb_aci()) {
        let mut a = start;
        a.id = guild_core::delta::genesis_id(&a);
        let mut b = a.next_version(&who);
        for (i, e) in edits.iter().enumerate() {
            apply_edit(&mut b, e, i);
        }
        let d = guild_core::delta::diff(&a, &b);
        prop_assert_eq!(&d.id, &d.chain_id());
        let mut want = b.clone();
        want.id = d.id.clone();
        let got = guild_core::delta::apply(&a, &d);
        prop_assert_eq!(&got, &want);
        // Survives the wire.
        let json = serde_json::to_vec(&d).unwrap();
        let back: guild_core::delta::ManifestDelta = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(back.chain_id(), d.id.clone());
        // An edit that touches nothing big stays tiny.
        if edits.iter().all(|e| matches!(e, Edit::Rename(_) | Edit::SetEveryone(_))) {
            prop_assert_eq!(d.size(), 0);
        }
    }

    /// Incremental reconcile is sound: once groups match the old manifest,
    /// every group a full replan of the new one would touch is among
    /// `affected_groups(old, new)`.
    #[test]
    fn affected_groups_cover_every_change(start in arb_manifest(), edits in prop::collection::vec(arb_edit(), 1..6), who in arb_aci()) {
        prop_assume!(start.check_well_formed().is_ok());
        let me = start.owner.clone();
        let mut next = start.next_version(&who);
        for (i, e) in edits.iter().enumerate() {
            apply_edit(&mut next, e, i);
        }
        prop_assume!(next.check_well_formed().is_ok());
        // Groups converged to `start`.
        let mut groups: HashMap<GroupId, GroupInfo> = HashMap::new();
        let ids: Vec<GroupId> = std::iter::once(start.control_group.id).chain(start.channels.iter().map(|c| c.group.id)).chain(next.channels.iter().map(|c| c.group.id)).collect();
        for g in ids {
            groups.insert(g, GroupInfo { group: GroupRef { id: g, master_key: None }, title: String::new(), description: String::new(), members: [me.clone()].into(), admins: [me.clone()].into(), announcement_only: false, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false });
        }
        for _ in 0..3 {
            for (g, c) in planner::plan(&start, &groups, &me).ops {
                let info = groups.get_mut(&g).unwrap();
                for a in &c.add_members { info.members.insert(a.clone()); }
                for a in &c.remove_members { info.members.remove(a); info.admins.remove(a); }
                for a in &c.make_admin { if info.members.contains(a) { info.admins.insert(a.clone()); } }
                for a in &c.revoke_admin { info.admins.remove(a); }
                if let Some(t) = &c.title { info.title = t.clone(); }
                if let Some(d) = &c.description { info.description = d.clone(); }
                if let Some(a) = c.announcement_only { info.announcement_only = a; }
            }
        }
        prop_assert!(planner::plan(&start, &groups, &me).ops.is_empty());
        if let Some(affected) = planner::affected_groups(&start, &next) {
            for (g, c) in planner::plan(&next, &groups, &me).ops {
                prop_assert!(affected.contains(&g), "group {:?} needs {:?} but wasn't marked affected by {:?}", g, c, edits);
            }
        }
    }

    /// Two engines that see the same set of valid snapshots in different
    /// orders settle on the same manifest.
    #[test]
    fn snapshot_acceptance_is_order_independent(start in arb_manifest(), edits in prop::collection::vec((0usize..2, prop::collection::vec(arb_edit(), 1..3)), 1..6), seed in any::<u64>()) {
        prop_assume!(start.check_well_formed().is_ok());
        // Owner and one admin both edit, sometimes from the same base (a conflict).
        let admin = aci(1);
        let mut start = start;
        start.roles.push(Role { id: RoleId("adm".into()), name: "Admin".into(), color: 0, emoji: None, position: 1000, permissions: Permissions::ADMINISTRATOR, hoist: false, mentionable: false });
        start.members.insert(admin.clone(), Member { roles: [RoleId("adm".into())].into(), ..Default::default() });
        let authors = [start.owner.clone(), admin.clone()];
        let mut snapshots = vec![];
        let mut base = start.clone();
        for (i, (who, es)) in edits.into_iter().enumerate() {
            let author = &authors[who];
            let mut next = base.next_version(author);
            for e in &es { apply_edit(&mut next, e, i); }
            if base.validate_update(&next, author).is_ok() {
                snapshots.push((author.clone(), next.clone()));
                // Sometimes the next edit forks from the same base.
                if (seed >> i) & 1 == 0 { base = next; }
            }
        }
        let run = |order: &[usize]| -> Manifest {
            let mut e = Engine::new(aci(5));
            let control = start.control_group.id;
            let ev = |g: GroupInfo| guild_core::BackendEvent::GroupUpdated { info: g };
            let mut admins = BTreeSet::new();
            admins.insert(start.owner.clone());
            admins.insert(admin.clone());
            let _ = e.handle(ev(GroupInfo { group: start.control_group.clone(), title: String::new(), description: String::new(), members: admins.clone(), admins: admins.clone(), announcement_only: false, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false }));
            let feed = |e: &mut Engine, from: &Aci, m: &Manifest| {
                for body in control::encode(&ControlEvent::Manifest { manifest: m.clone() }) {
                    let _ = e.handle(guild_core::BackendEvent::Message { group: control, author: from.clone(), sent_at: 1, body, quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() });
                }
            };
            feed(&mut e, &start.owner, &start);
            for &i in order {
                let (a, m) = &snapshots[i];
                feed(&mut e, a, m);
            }
            e.manifest(&start.server_id).cloned().unwrap()
        };
        let forward: Vec<usize> = (0..snapshots.len()).collect();
        let mut backward = forward.clone();
        backward.reverse();
        let a = run(&forward);
        let b = run(&backward);
        prop_assert_eq!(a.version, b.version);
        prop_assert_eq!(&a.updated_by, &b.updated_by);
    }
}

// ------------------------------------------------- acting reads the chat

proptest! {
    /// Model-based: messages from others and from our other devices, our
    /// own actions and opening the chat, in any order. The read position
    /// only moves forward: acting reads what the chat held when we acted,
    /// a message of ours from another device reads up to it, opening reads
    /// it all; the unread and mention counts are what's left after it, and
    /// acting reports exactly what it newly read (engine/acted.rs).
    #[test]
    fn acting_reads_up_to_what_the_chat_held(ops in prop::collection::vec((0u8..4, any::<bool>()), 1..40)) {
        use guild_core::backend::MessageMeta;
        use guild_core::rich::{BodyRange, RangeKind};
        let me = aci(0);
        let g = gid(9);
        let mut e = Engine::new(me.clone());
        let members: BTreeSet<Aci> = [me.clone(), aci(1)].into();
        let _ = e.handle(guild_core::BackendEvent::GroupUpdated { info: GroupInfo { group: GroupRef { id: g, master_key: None }, title: "Chat".into(), description: String::new(), members: members.clone(), admins: BTreeSet::new(), announcement_only: false, pending: BTreeSet::new(), requesting: BTreeSet::new(), invite_link: None, disappearing_timer: None, access: Default::default(), avatar: String::new(), ended: false } });
        // (time, ours, mentions us)
        let mut model: Vec<(u64, bool, bool)> = vec![];
        let mut read = 0u64;
        let mut t = 0u64;
        let mut acted = e.acted_in(&g);
        for (op, mention) in ops {
            match op {
                0 | 1 => {
                    t += 10;
                    let ours = op == 1;
                    let mention = mention && !ours;
                    let ranges = if mention { vec![BodyRange { start: 0, length: 1, kind: RangeKind::Mention { aci: me.clone() } }] } else { vec![] };
                    let author = if ours { me.clone() } else { aci(1) };
                    let _ = e.handle(guild_core::BackendEvent::Message { group: g, author, sent_at: t, body: "\u{FFFC} hi".into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta { ranges, ..Default::default() } });
                    model.push((t, ours, mention));
                    if ours {
                        read = read.max(t);
                        prop_assert!(e.acted_in(&g) > acted);
                        acted = e.acted_in(&g);
                    }
                }
                2 => {
                    let seen = e.newest_at(&g);
                    prop_assert_eq!(seen, t);
                    let newly: Vec<u64> = e.read_by_acting(&g, seen).iter().map(|r| r.sent_at).collect();
                    let want: Vec<u64> = model.iter().filter(|m| !m.1 && m.0 > read && m.0 <= seen).map(|m| m.0).collect();
                    prop_assert_eq!(newly, want);
                    read = read.max(seen);
                    prop_assert!(e.acted_in(&g) > acted);
                    acted = e.acted_in(&g);
                }
                _ => {
                    e.mark_read(&g);
                    read = read.max(t);
                }
            }
            let ch = e.channels_view(guild_core::HOME).categories.into_iter().flat_map(|c| c.channels).find(|c| c.name == "Chat").unwrap();
            let unread = model.iter().filter(|m| !m.1 && m.0 > read).count() as u32;
            let mentions = model.iter().filter(|m| !m.1 && m.2 && m.0 > read).count() as u32;
            prop_assert_eq!((ch.unread, ch.mentions), (unread, mentions));
        }
    }
}

// ------------------------------------------------ a bridged guild's emoji

/// A Discord emoji name: mostly Discord's `[A-Za-z0-9_]{2,32}`, a few
/// anything, so clashes (`Pog`, `pog`) come up often.
fn arb_discord_name() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[Pp][Oo][Gg]|[a-c]{2}|[A-Za-z0-9_]{2,32}",
        1 => ".{0,40}",
    ]
}

proptest! {
    /// Our names for a guild's emoji are each a valid name of ours, none
    /// the same and none the server's own; given again what they gave,
    /// they give the same (what was said with them keeps its emoji).
    #[test]
    fn bridged_emoji_names_are_ours_unique_and_stable(
        items in prop::collection::vec((0u64..60, arb_discord_name()), 0..40),
        taken in prop::collection::btree_set("[a-c]{2}|pog(_[2-4])?", 0..6),
    ) {
        use guild_core::bridge_emoji::assign_names;
        let none = std::collections::BTreeMap::new();
        let names = assign_names(&items, &none, &taken);
        let ids: BTreeSet<u64> = items.iter().map(|(i, _)| *i).collect();
        prop_assert_eq!(names.keys().copied().collect::<BTreeSet<_>>(), ids);
        let values: BTreeSet<&String> = names.values().collect();
        prop_assert_eq!(values.len(), names.len(), "unique");
        for n in names.values() {
            prop_assert!(guild_core::emoji::is_valid_emoji_name(n), "{n}");
            prop_assert!(!taken.contains(n), "{n} is the server's");
        }
        // The Discord name each id ended up with (the first given, as
        // assign_names keeps the first of a repeated id).
        let mut first: std::collections::BTreeMap<u64, String> = std::collections::BTreeMap::new();
        for (i, n) in &items {
            first.entry(*i).or_insert_with(|| n.clone());
        }
        let previous = names.iter().map(|(i, ours)| (*i, (first[i].clone(), ours.clone()))).collect();
        prop_assert_eq!(assign_names(&items, &previous, &taken), names);
    }

    /// Text crosses and comes back as it was: Discord's markup for the
    /// guild's emoji becomes ours and ours becomes Discord's.
    #[test]
    fn bridged_emoji_text_round_trips(parts in prop::collection::vec(prop_oneof![
        2 => "[^:<]{0,12}".prop_map(Err),
        1 => (0usize..4).prop_map(Ok),
    ], 0..12)) {
        use guild_core::bridge_emoji::{to_discord_text, to_signal_text, DiscordEmoji};
        let table = [
            (DiscordEmoji { id: 501, name: "PogChamp".into(), animated: false }, "pogchamp"),
            (DiscordEmoji { id: 502, name: "dance".into(), animated: true }, "dance"),
            (DiscordEmoji { id: 1234567890123456789, name: "a_b".into(), animated: false }, "a_b"),
            (DiscordEmoji { id: 7, name: "Owl".into(), animated: true }, "owl_2"),
        ];
        let (mut discord, mut ours) = (String::new(), String::new());
        for p in &parts {
            match p {
                Err(t) => {
                    discord.push_str(t);
                    ours.push_str(t);
                }
                Ok(k) => {
                    discord.push_str(&table[*k].0.markup());
                    ours.push_str(&format!(":{}:", table[*k].1));
                }
            }
        }
        let by_id = |id: u64| table.iter().find(|(d, _)| d.id == id).map(|(_, o)| o.to_string());
        let by_name = |n: &str| table.iter().find(|(_, o)| *o == n).map(|(d, _)| d.clone());
        prop_assert_eq!(to_signal_text(&discord, by_id), ours.clone());
        prop_assert_eq!(to_discord_text(&ours, by_name), discord);
    }

    /// Packs hold each wanted emoji once, at most `max` each; a kept pack
    /// is exactly what it was; never more than one pack over the fewest;
    /// fresh, the fewest; and laying out the same set again uploads
    /// nothing.
    #[test]
    fn bridged_emoji_packs(
        existing in prop::collection::vec(prop::collection::vec(0u64..80, 0..12), 0..8),
        wanted in prop::collection::btree_set(0u64..80, 0..70),
        max in 1usize..15,
    ) {
        use guild_core::bridge_emoji::plan_packs;
        let wanted: Vec<u64> = wanted.into_iter().collect();
        let fewest = wanted.len().div_ceil(max);
        let check = |plan: &[guild_core::bridge_emoji::PlannedPack], existing: &[Vec<u64>]| -> Result<(), TestCaseError> {
            let mut all: Vec<u64> = plan.iter().flat_map(|p| p.items.clone()).collect();
            all.sort_unstable();
            prop_assert_eq!(&all, &wanted);
            for p in plan {
                prop_assert!(!p.items.is_empty() && p.items.len() <= max);
                if let Some(i) = p.reuse {
                    prop_assert_eq!(&p.items, &existing[i]);
                }
            }
            prop_assert!(plan.len() <= fewest + 1);
            Ok(())
        };
        let plan = plan_packs(&existing, &wanted, max);
        check(&plan, &existing)?;
        let fresh = plan_packs(&[], &wanted, max);
        check(&fresh, &[])?;
        prop_assert_eq!(fresh.len(), fewest);
        let made: Vec<Vec<u64>> = plan.iter().map(|p| p.items.clone()).collect();
        let again = plan_packs(&made, &wanted, max);
        prop_assert!(again.iter().enumerate().all(|(i, p)| p.reuse == Some(i)), "{again:?}");
    }
}

proptest! {
    /// A scheduled message, looked at by a clock that jumps about as it
    /// likes (a flight, daylight saving, one put right) on a connection
    /// that comes and goes: it goes at most once, never before its time
    /// nor an hour after it by the clock then, and if it doesn't it's
    /// either still waiting or known to be late (scheduled.rs).
    #[test]
    fn a_scheduled_message_goes_once_and_in_its_hour(
        due in 10u64..1_000,
        looks in prop::collection::vec((0u64..2_000, any::<bool>()), 1..60),
    ) {
        use guild_core::scheduled::{step, Step, GRACE_MS};
        let minute = 60_000;
        let due = due * minute;
        let mut went = vec![];
        let mut late = false;
        for (at, ready) in looks {
            let now = at * minute;
            match step(due, now, ready) {
                Step::Go => {
                    prop_assert!(ready && now >= due && now < due + GRACE_MS);
                    went.push(now);
                    // It's the outbox's now.
                    break;
                }
                Step::Late => {
                    prop_assert!(now >= due + GRACE_MS);
                    late = true;
                    // The person's, from here.
                    break;
                }
                Step::Wait(ms) => {
                    prop_assert!(now < due || (!ready && now < due + GRACE_MS));
                    // Looked at again then, something else is to be done.
                    prop_assert!(ms > 0 && !matches!(step(due, now + ms, true), Step::Wait(_)));
                }
            }
        }
        prop_assert!(went.len() <= 1 && !(late && !went.is_empty()));
    }

    /// The times on offer are all to come, in order, on the hour by the
    /// clock there then, whatever the zone and wherever its clocks change.
    #[test]
    fn times_on_offer_are_to_come_and_on_the_hour(
        now in 1_600_000_000_000u64..2_000_000_000_000,
        zone in -48i32..=56,
        change in 0u64..96,
        shift in prop_oneof![Just(-3600), Just(0), Just(3600)],
    ) {
        use guild_core::scheduled::{offers, probes};
        use guild_core::when::Local;
        // Clocks change at most at 3 in the night, as they do.
        let before = zone * 900;
        let at = {
            let day = (now as i64 / 1000 + i64::from(before)).div_euclid(86_400) + (change / 24) as i64;
            ((day * 86_400 + 2 * 3600 - i64::from(before)) * 1000) as u64
        };
        let local = |ms: u64| Local::new(ms, if ms < at { before } else { before + shift });
        let here = local(now);
        let probed: Vec<Local> = probes(here).into_iter().map(local).collect();
        let got = offers(here, &probed, true);
        prop_assert!(got.len() == 3 || got.len() == 4);
        let mut last = now;
        for o in &got {
            prop_assert!(o.at > last, "{} after {last}", o.at);
            last = o.at;
            let secs = o.at as i64 / 1000 + i64::from(local(o.at).offset);
            prop_assert!([8, 12, 18, 21].map(|h| h * 3600).contains(&secs.rem_euclid(86_400)), "{}", o.label);
            prop_assert_eq!(o.night, secs.rem_euclid(86_400) >= 18 * 3600);
        }
    }
}

/// What three of someone's devices do to their servers' order and folders,
/// by turns, and which hears from which on the way.
#[derive(Clone, Debug)]
enum Arranging {
    Do(usize, u8, u8, u8),
    Hears(usize, usize),
    Out(usize, u8),
}

proptest! {
    /// Whatever each of three devices did, in whatever order they heard of
    /// it (some twice, some of it late, clocks apart), once each has heard
    /// all of it they show the same; and at every moment each of them shows
    /// every server once and no empty folder (server_folders.rs).
    #[test]
    fn our_devices_settle_on_the_same_folders(
        steps in proptest::collection::vec(prop_oneof![
            6 => (0usize..3, any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(d, a, b, c)| Arranging::Do(d, a, b, c)),
            2 => (0usize..3, 0usize..3).prop_map(|(a, b)| Arranging::Hears(a, b)),
            1 => (0usize..3, any::<u8>()).prop_map(|(d, s)| Arranging::Out(d, s)),
        ], 1..60),
        skew in proptest::collection::vec(0u64..100, 3),
        last in Just(vec![(0usize, 1usize), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)]).prop_shuffle(),
    ) {
        use guild_core::server_folders::{decode, encode, flat, Item, Layout, Op, Row, Side};
        let here: Vec<String> = (0..7).map(|i| format!("s{i}")).collect();
        let mut l = vec![Layout::default(); 3];
        let check = |l: &Layout| {
            let rows = l.rows(&here);
            let mut all: Vec<&String> = flat(&rows);
            all.sort();
            prop_assert_eq!(all, here.iter().collect::<Vec<_>>());
            let empty = rows.iter().any(|r| matches!(r, Row::Folder { servers, .. } if servers.is_empty()));
            prop_assert!(!empty);
            Ok(())
        };
        for (t, step) in steps.iter().enumerate() {
            match step {
                Arranging::Do(d, a, b, c) => {
                    let rows = l[*d].rows(&here);
                    let folders: Vec<String> = rows.iter().filter_map(|r| match r { Row::Folder { id, .. } => Some(id.clone()), _ => None }).collect();
                    let server = |n: u8| here[n as usize % here.len()].clone();
                    let folder = |n: u8| folders.get(n as usize % folders.len().max(1)).cloned();
                    let item = |n: u8| folder(n / 2).filter(|_| n % 2 == 0).map_or_else(|| Item::Server(server(n / 2)), Item::Folder);
                    let side = [Side::Before, Side::After, Side::On][*c as usize % 3];
                    let op = match (c / 3 % 8, folder(*b)) {
                        (0, _) => Op::NewFolder { server: server(*a) },
                        (1, Some(folder)) => Op::Put { server: server(*a), folder },
                        (2, _) => Op::TakeOut { server: server(*a) },
                        (3, _) => Op::Step { item: item(*a), up: b % 2 == 0 },
                        (4, Some(folder)) => Op::Style { folder, name: format!("n{a}"), color: (c % 2 == 0).then_some(*a as u32) },
                        (5, Some(folder)) => Op::Remove { folder },
                        _ => Op::Drop { item: item(*a), side, target: item(*b) },
                    };
                    let before = l[*d].clone();
                    let done = l[*d].apply(&op, &here, t as u64 + skew[*d], &format!("d{d}"));
                    if done.is_err() {
                        prop_assert_eq!(&l[*d], &before);
                    }
                    // Dropped beside something: it's right there.
                    if let (Op::Drop { item: Item::Server(s), side: Side::Before, target: Item::Server(t) }, Ok(_)) = (&op, &done) {
                        let rows = l[*d].rows(&here);
                        let order = flat(&rows);
                        let at = |x: &String| order.iter().position(|y| *y == x).unwrap();
                        prop_assert!(s == t || at(s) + 1 == at(t), "{op:?} gave {rows:?}");
                    }
                }
                Arranging::Hears(a, b) => {
                    let said = decode(&encode(&l[*b])).expect("what we made is taken");
                    l[*a].merge(&said);
                    prop_assert!(!l[*a].merge(&said), "a second time changes nothing");
                }
                Arranging::Out(d, s) => {
                    l[*d].forget(&here[*s as usize % here.len()]);
                }
            }
            for x in &l {
                check(x)?;
            }
        }
        // Everyone hears from everyone, twice round: what each had, then
        // what they made of it.
        for (a, b) in last.iter().chain(&last) {
            let said = l[*b].clone();
            l[*a].merge(&said);
        }
        prop_assert_eq!(&l[0], &l[1]);
        prop_assert_eq!(&l[1], &l[2]);
        prop_assert_eq!(l[0].rows(&here), l[2].rows(&here));
    }
}

/// What three of our devices do to our notification profiles by turns, what
/// our phone says in Signal's storage, and which hears of it when.
#[derive(Clone, Debug)]
enum Profiling {
    Do(usize, u8, u8, u8),
    /// The phone turns one on or off, or its app clears that.
    Phone(u8, u8),
    /// A device reads the storage.
    Reads(usize),
    Hears(usize, usize),
    Later(u16),
}

proptest! {
    /// Whatever was done on whichever of our devices and in Signal, and
    /// whoever heard of it first or missed some of it: once each has heard
    /// it all they have the same profiles, and the same one on (or none),
    /// at any moment (notify_profiles.rs).
    #[test]
    fn our_devices_have_the_same_profile_on(
        steps in proptest::collection::vec(prop_oneof![
            6 => (0usize..3, any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(d, a, b, c)| Profiling::Do(d, a, b, c)),
            2 => (any::<u8>(), any::<u8>()).prop_map(|(a, b)| Profiling::Phone(a, b)),
            2 => (0usize..3).prop_map(Profiling::Reads),
            2 => (0usize..3, 0usize..3).prop_map(|(a, b)| Profiling::Hears(a, b)),
            2 => any::<u16>().prop_map(Profiling::Later),
        ], 1..60),
        skew in proptest::collection::vec(0u64..100_000, 3),
        last in Just(vec![(0usize, 1usize), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)]).prop_shuffle(),
        looks in proptest::collection::vec(any::<u32>(), 8),
    ) {
        use guild_core::local_clock::Zone;
        use guild_core::notify_profiles::{active, decode, encode, Hand, How, Op, Profile, Schedule, Shared, SignalProfiles, Target};
        let zone = Zone::fixed(3600);
        let schedule = |a: u8, b: u8, c: u8| Schedule { on: a % 4 != 0, start: u32::from(a) * 5, end: u32::from(b) * 5, days: c & 127 };
        let signals = |i: u8| Profile { id: format!("signal:{i}"), name: format!("s{i}"), created: u64::from(i) * 1000, schedule: schedule(i.wrapping_mul(91) | 1, i.wrapping_mul(37), 127), ..Default::default() };
        let mut phone = SignalProfiles { version: 1, list: (0..2).map(signals).collect(), ..Default::default() };
        let mut now = 1_767_000_000_000u64;
        let mut s = vec![Shared::default(); 3];
        let mut read = vec![phone.clone(); 3];
        for step in &steps {
            match step {
                Profiling::Do(d, a, b, c) => {
                    let ours = s[*d].list();
                    let mut ids: Vec<String> = ours.iter().chain(&read[*d].list).map(|p| p.id.clone()).collect();
                    ids.sort();
                    let id = ids[*a as usize % ids.len()].clone();
                    let on = b % 2 == 0;
                    let op = match c % 10 {
                        0 | 1 => Op::Look { id: None, name: format!("p{a}"), emoji: String::new(), color: None },
                        2 => Op::Look { id: Some(id), name: format!("p{b}"), emoji: "x".into(), color: Some(u32::from(*c)) },
                        3 => Op::Calls { id, on },
                        4 => Op::Allow { id, who: vec![Target::Server(format!("v{}", b / 2 % 4))], on },
                        5 => Op::Schedule { id, schedule: schedule(*a, *b, *c) },
                        6 => Op::Delete { id },
                        7 => Op::Off,
                        _ => Op::On { id, how: [How::Open, How::Hour, How::Until { at: now + 200_000_000 }][*b as usize % 3] },
                    };
                    let before = s[*d].clone();
                    let clock = now + skew[*d];
                    match s[*d].apply(&op, &read[*d], &zone, clock, &format!("d{d}")) {
                        Err(_) => prop_assert_eq!(&s[*d], &before),
                        Ok(_) => {
                            let got = active(&s[*d], &read[*d], &zone, clock);
                            match &op {
                                Op::On { id, .. } => prop_assert_eq!(Some(id), got.as_ref().map(|a| &a.profile.id), "what was turned on is on"),
                                Op::Off => prop_assert!(got.is_none(), "off is off"),
                                _ => {}
                            }
                        }
                    }
                }
                Profiling::Phone(a, b) => {
                    phone.version += 1;
                    phone.hand = match a % 4 {
                        0 => Hand::Nothing,
                        1 => Hand::Off { at: now },
                        _ => Hand::On { id: format!("signal:{}", b % 3), until: (a % 4 == 2).then_some(now + u64::from(*b) * 60_000) },
                    };
                }
                Profiling::Reads(d) => {
                    read[*d] = phone.clone();
                    s[*d].settle(&phone);
                }
                Profiling::Hears(a, b) => {
                    let said = decode(&encode(&s[*b])).expect("what we made is taken");
                    s[*a].merge(&said);
                    prop_assert!(!s[*a].merge(&said), "a second time changes nothing");
                    let mine = read[*a].clone();
                    s[*a].settle(&mine);
                    prop_assert!(!s[*a].settle(&mine), "nor does settling it");
                }
                Profiling::Later(m) => now += u64::from(*m) * 60_000,
            }
            for d in 0..3 {
                if let Some(a) = active(&s[d], &read[d], &zone, now) {
                    prop_assert!(a.until.is_none_or(|u| u > now), "not one that's over");
                    let there = s[d].list().contains(&a.profile) || read[d].list.contains(&a.profile);
                    prop_assert!(there, "one there is");
                }
            }
        }
        // Everyone reads the storage and hears the others, till no one has
        // anything new to say: the apps go on for as long.
        for round in 0.. {
            prop_assert!(round < 6, "they never settle");
            let before = s.clone();
            for x in s.iter_mut() {
                x.settle(&phone);
            }
            for (a, b) in &last {
                let said = s[*b].clone();
                s[*a].merge(&said);
            }
            if s == before {
                break;
            }
        }
        prop_assert_eq!(&s[0], &s[1]);
        prop_assert_eq!(&s[1], &s[2]);
        for l in looks {
            let then = now + u64::from(l) / 8;
            prop_assert_eq!(active(&s[0], &phone, &zone, then), active(&s[2], &phone, &zone, then));
        }
    }

    /// A schedule's runs, in a place whose clocks change: each moment is in
    /// one run or none, and a run is the same whenever in it one looks.
    #[test]
    fn a_schedules_runs_are_whole(
        (start, end, days) in (0u32..1440, 0u32..1440, 1u8..128),
        (before, after) in (-48i32..56, prop_oneof![Just(-4i32), Just(-2), Just(0), Just(2), Just(4)]),
        change in 0u64..(9 * 1440),
        looks in proptest::collection::vec(0u64..(9 * 1440), 30),
    ) {
        use guild_core::local_clock::Zone;
        use guild_core::notify_profiles::Schedule;
        const BASE: u64 = 1_767_000_000_000;
        let changes = BASE + change * 60_000;
        let (a, b) = (before * 900, (before + after) * 900);
        let zone = Zone::new(move |t| if t < changes { a } else { b });
        let s = Schedule { on: true, start, end, days };
        for l in looks {
            let now = BASE + l * 60_000;
            let Some((from, to)) = s.running(&zone, now) else { continue };
            prop_assert!(from <= now && now < to);
            prop_assert!(to - from <= 26 * 3_600_000, "a day and an hour more at most");
            prop_assert_eq!(s.running(&zone, from), Some((from, to)));
            prop_assert_eq!(s.running(&zone, to - 1), Some((from, to)));
            prop_assert_ne!(s.running(&zone, to), Some((from, to)));
            prop_assert_ne!(s.running(&zone, from - 1), Some((from, to)));
        }
    }

    /// Words on a photo, whatever's in it: at every spot of our copies of
    /// it, as they're drawn, a message's own text has AAA's contrast and a
    /// name in any role's colour has AA's.
    #[test]
    fn words_are_readable_on_any_photo(
        pixels in proptest::collection::vec(any::<u32>(), 144),
        (dark, high, dim) in any::<(bool, bool, bool)>(),
        role in 0u32..0x100_0000,
    ) {
        use guild_core::chat_style::ink::{contrast, look, readable, Paper, Theme, Worn, WornPaper};
        use guild_core::chat_style::{photo, skin::over};
        let rgba: Vec<u8> = pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
        let (copies, about) = photo::make(&guild_core::png::encode_rgba(12, 12, &rgba), (100, 100)).unwrap();
        // Ash and Light.
        let t = match dark {
            true => Theme { dark, high, chat: 0x323338, text: 0xF3F3F4, text_strong: 0xFFFFFF, muted: 0xB0B1B5, ..Theme::default() },
            false => Theme { dark, high, chat: 0xFBFBFB, text: 0x2F3035, text_strong: 0x202124, muted: 0x56575E, ..Theme::default() },
        };
        for (jpeg, blur, reach) in [(&copies.plain, false, about.plain), (&copies.blurred, true, about.blurred)] {
            let l = look(&Worn { color: None, paper: Some(WornPaper::Photo { id: "p".into(), blur, reach, tint: reach.mean }), dim }, &t);
            let (Some(Paper::Photo { scrim, depth, .. }), Some(i), Some(ground), Some(skin)) = (l.paper, l.inks, l.ground, l.skin) else { panic!("a photo") };
            let role = readable(role, ground);
            let deep = depth.map(|d| photo::deep_copy(jpeg, d).unwrap());
            for p in image::load_from_memory(deep.as_ref().unwrap_or(jpeg)).unwrap().to_rgb8().pixels() {
                // On a card, where it's as it is.
                let on = over(skin.card.unwrap_or(0), over(scrim, u32::from_be_bytes([0, p[0], p[1], p[2]])));
                prop_assert!(contrast(i.text, on) >= if high { 10.0 } else { 7.0 }, "text {:06x} on {on:06x}", i.text);
                for ink in [i.muted, role] {
                    prop_assert!(contrast(ink, on) >= if high { 7.0 } else { 4.5 }, "{ink:06x} on {on:06x}");
                }
            }
        }
    }
}
