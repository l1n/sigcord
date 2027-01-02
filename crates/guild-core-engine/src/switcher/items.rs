//! What the switcher lists, read from the engine.

use super::{SwitchItem, SwitchKind};
use crate::engine::Engine;
use crate::ids::{dm_peer, Aci, GroupId, ServerId};
use crate::HOME;
use std::collections::BTreeMap;

/// Everything there is to jump to: servers, their channels and open
/// threads, Home's chats, and people (from 1:1 chats, servers we share
/// and contacts), each person once.
pub fn items(e: &Engine) -> Vec<SwitchItem> {
    let mut out = Vec::new();
    let me = e.me().clone();
    let mut people: BTreeMap<Aci, SwitchItem> = BTreeMap::new();
    let person = |aci: &Aci, name: String, context: String| SwitchItem {
        kind: SwitchKind::Person,
        id: aci.0.clone(),
        name,
        server: None,
        group: None,
        context,
        channel_kind: String::new(),
        icon: None,
        unread: 0,
        mentions: 0,
        muted: false,
        last_activity: 0,
        note_to_self: false,
        spoken: String::new(),
    };
    for s in e.servers_view() {
        if s.id == HOME {
            continue;
        }
        let tree = e.channels_view(&s.id);
        let mut active = 0;
        // Channel id → (name, group), for threads.
        let mut channels: BTreeMap<String, (String, String)> = BTreeMap::new();
        for ch in tree.categories.iter().flat_map(|c| &c.channels) {
            active = active.max(ch.last_activity);
            channels.insert(ch.id.clone(), (ch.name.clone(), ch.group.clone()));
            let voice = matches!(ch.kind.as_str(), "voice" | "stage");
            out.push(SwitchItem {
                kind: if voice { SwitchKind::Voice } else { SwitchKind::Channel },
                id: ch.group.clone(),
                name: ch.name.clone(),
                server: Some(s.id.clone()),
                group: Some(ch.group.clone()),
                context: s.name.clone(),
                channel_kind: ch.kind.clone(),
                icon: None,
                unread: ch.unread,
                mentions: ch.mentions,
                muted: ch.muted,
                last_activity: ch.last_activity,
                note_to_self: false,
                spoken: String::new(),
            });
        }
        out.push(SwitchItem {
            kind: SwitchKind::Server,
            id: s.id.clone(),
            name: s.name.clone(),
            server: Some(s.id.clone()),
            group: None,
            context: String::new(),
            channel_kind: String::new(),
            icon: s.icon_emoji.clone(),
            unread: s.unread,
            mentions: s.mentions,
            muted: s.muted,
            last_activity: active,
            note_to_self: false,
            spoken: String::new(),
        });
        let Some(m) = e.manifest(&ServerId(s.id.clone())) else { continue };
        // Open threads in channels we can see; archived ones stay in the
        // channel's thread list.
        for t in m.threads.values().filter(|t| !t.archived) {
            let Some((chan, group)) = channels.get(&t.channel.0) else { continue };
            out.push(SwitchItem {
                kind: SwitchKind::Thread,
                id: t.id.clone(),
                name: t.name.clone(),
                server: Some(s.id.clone()),
                group: Some(group.clone()),
                context: crate::lang::facts([format!("#{chan}"), s.name.clone()]),
                channel_kind: String::new(),
                icon: None,
                unread: 0,
                mentions: 0,
                muted: false,
                last_activity: t.created_at,
                note_to_self: false,
                spoken: String::new(),
            });
        }
        for aci in m.members.keys().filter(|a| **a != me) {
            people.entry(aci.clone()).or_insert_with(|| person(aci, e.display_name(aci, None), s.name.clone()));
        }
    }
    // Home's chats, as Home lists them: none while "Hide and mute plain
    // Signal chats" hides them.
    let home = e.home_view("", false, None);
    for ch in home.chats.iter().chain(&home.archived) {
        let peer = GroupId::from_base64(&ch.group).ok().and_then(|g| dm_peer(&g));
        let Some(peer) = peer else {
            out.push(SwitchItem {
                kind: SwitchKind::Group,
                id: ch.group.clone(),
                name: ch.name.clone(),
                server: None,
                group: Some(ch.group.clone()),
                context: String::new(),
                channel_kind: ch.kind.clone(),
                icon: None,
                unread: ch.unread,
                mentions: ch.mentions,
                muted: ch.muted,
                last_activity: ch.last_activity,
                note_to_self: false,
                spoken: String::new(),
            });
            continue;
        };
        let p = people.entry(peer.clone()).or_insert_with(|| person(&peer, String::new(), String::new()));
        // The chat's name is what Home calls them ("Note to Self" for us).
        p.name = ch.name.clone();
        p.group = Some(ch.group.clone());
        p.channel_kind = ch.kind.clone();
        p.unread = ch.unread;
        p.mentions = ch.mentions;
        p.muted = ch.muted;
        p.last_activity = ch.last_activity;
        p.note_to_self = ch.note_to_self;
    }
    // Contacts, as Discord lists friends: only those with a name.
    for c in e.contact_list().filter(|c| c.aci != me && !c.name.trim().is_empty()) {
        people.entry(c.aci.clone()).or_insert_with(|| person(&c.aci, c.name.clone(), String::new()));
    }
    out.extend(people.into_values());
    for it in &mut out {
        it.spoken = crate::spoken::switch_item(it);
    }
    out
}
