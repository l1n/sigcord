//! What a bridge (to Discord) needs from the engine: copied history kept
//! as our own posts without sending them through Signal, holding it back
//! from history answers until the copy has reached the live messages, and
//! the pictures shown beside bridged and webhook posts.
//!
//! See `crate::bridge` and DESIGN.md "Bridges".

use super::*;
use crate::name_tag::{self, NameTag};

/// Pictures kept per server, newest first; older ones are dropped.
pub const MAX_PERSONAS: usize = 2000;
/// A persona's picture is a small image (Discord's avatars are ≤ 1 MB at
/// 4096 px; bridges send them at 128 px).
pub const MAX_PERSONA_BYTES: u64 = 1 << 20;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BridgeState {
    /// Per channel: copied history from before this (ms) isn't shared
    /// yet. A copy goes oldest first, so until it reaches the live
    /// messages there's a gap a member who got part of it would never fill.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub holds: BTreeMap<GroupId, u64>,
    /// As the bridge: channels that were there before it, where others may
    /// have a past that it hasn't.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub theirs: BTreeSet<GroupId>,
    /// Per server, `persona_key(host, name)` → the picture and when we
    /// learned it. (String keys: the snapshot is JSON.)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub personas: BTreeMap<ServerId, BTreeMap<String, (Attachment, u64)>>,
    /// Channels we have a post in that a bridge carried, and whose account:
    /// our guess at which are bridged, of a bridge that doesn't say
    /// (`Bridge::channels`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub carried: BTreeMap<GroupId, BTreeSet<Aci>>,
    /// Servers with a channel in there nobody's been told of.
    #[serde(skip)]
    fresh: BTreeSet<ServerId>,
}

/// Names can't hold a newline, so this tells (host, name) pairs apart.
fn persona_key(host: &Aci, name: &str) -> String {
    format!("{}\n{name}", host.0)
}

impl BridgeState {
    pub fn held(&self, g: &GroupId, sent_at: u64) -> bool {
        self.holds.get(g).is_some_and(|h| sent_at < *h)
    }
}

impl Engine {
    /// A bridge's copy of a channel's past: kept as our own posts, in
    /// their places and with their original times, without going through
    /// Signal (so nobody's phone gets a flood of old messages). Members get
    /// them as shared history. Already held ones (same time) are skipped,
    /// so a copy can be sent again after a restart. How many were new.
    pub fn bridge_import(&mut self, g: GroupId, items: Vec<crate::history::HistoryItem>) -> (usize, Vec<Change>) {
        if !matches!(self.locate(&g), Some((_, Some(_)))) {
            return (0, vec![]);
        }
        let me = self.me.clone();
        // Ours, and only what a live post of ours could be.
        let items = items.into_iter().map(|i| crate::history::HistoryItem {
            author: me.clone(),
            expires_in: None,
            expire_start: None,
            deleted: false,
            view_once: false,
            poll: None,
            call: None,
            reactions: vec![],
            special: None,
            pin: None,
            viewed_by: vec![],
            ..i
        });
        let n = self.add_old(g, items, None);
        if n == 0 {
            return (0, vec![]);
        }
        self.state_dirty = true;
        let mut changes = vec![Change::Messages { group: g }];
        changes.extend(self.bridge_news());
        (n, changes)
    }

    /// Hold copied history from before `at` back from history answers
    /// (`None` lets it go).
    pub fn set_history_hold(&mut self, g: GroupId, at: Option<u64>) {
        let changed = match at {
            Some(t) => self.bridge.holds.insert(g, t) != Some(t),
            None => self.bridge.holds.remove(&g).is_some(),
        };
        if changed {
            self.state_dirty = true;
        }
    }

    /// Which channels were there before us, the bridge.
    pub fn set_there_before(&mut self, groups: BTreeSet<GroupId>) {
        self.state_dirty |= self.bridge.theirs != groups;
        self.bridge.theirs = groups;
    }

    pub fn history_hold(&self, g: &GroupId) -> Option<u64> {
        self.bridge.holds.get(g).copied()
    }

    /// The files of a message that's shared as history, as we have them. None
    /// if it isn't there, or is deleted, disappearing or view-once.
    pub fn bridged_files(&self, target: &MessageRef) -> Option<Vec<Attachment>> {
        self.lookup(target).filter(|m| !m.deleted && m.expires_in.is_none() && !m.view_once).map(|m| m.attachments)
    }

    /// That message's files are these, which whoever gets it as history can
    /// open.
    pub fn set_bridged_files(&mut self, target: &MessageRef, files: Vec<Attachment>) -> Vec<Change> {
        if self.bridged_files(target).is_none() || !self.patch_message(target, Patch::Files(files)) {
            return vec![];
        }
        vec![Change::Messages { group: target.group }]
    }

    /// A channel admin says these channels' history grew below what we
    /// have: ask again for those we're in, within a minute.
    pub(super) fn history_ready(&mut self, control: GroupId, sender: &Aci, groups: Vec<GroupId>) -> Vec<Command> {
        if sender == &self.me {
            return vec![];
        }
        let Some((s, None)) = self.locate(&control) else { return vec![] };
        let (sid, owner, max) = (s.manifest.server_id.clone(), s.manifest.owner == *sender, s.manifest.channels.len());
        let groups: Vec<GroupId> = groups
            .into_iter()
            .take(max)
            .filter(|g| matches!(self.locate(g), Some((s, Some(_))) if s.manifest.server_id == sid))
            .filter(|g| self.groups.get(g).is_some_and(|i| i.members.contains(&self.me) && (owner || i.admins.contains(sender))))
            .collect();
        if groups.is_empty() {
            return vec![];
        }
        for g in &groups {
            self.history_last_ask.remove(g);
            self.history_awaited.remove(g);
            self.past_grew(g);
        }
        self.ask_history_soon(groups)
    }

    /// What a channel is bridged with, if it is: as its bridge says, or,
    /// while that's one from before they said, if we have a post it carried
    /// here. Not by an account that has left.
    pub(super) fn channel_bridged(&self, m: &Manifest, c: &Channel) -> Option<NameTag> {
        self.bridge_carrying(m, c).map(|b| name_tag::of_channel(&b.name))
    }

    /// Whether `who` is the bridge that carries this channel.
    pub(super) fn carries(&self, who: &Aci, g: &GroupId) -> bool {
        matches!(self.locate(g), Some((s, Some(c))) if self.bridge_carrying(&s.manifest, c).is_some_and(|b| &b.host == who))
    }

    pub(super) fn bridge_carrying<'a>(&self, m: &'a Manifest, c: &Channel) -> Option<&'a Bridge> {
        let guess = self.bridge.carried.get(&c.group.id);
        let carries = |b: &&Bridge| match &b.channels {
            Some(list) => list.contains(&c.id),
            None => guess.is_some_and(|hosts| hosts.contains(&b.host)),
        };
        m.bridges.iter().filter(|b| m.is_member(&b.host)).find(carries)
    }

    /// Posts that came, were loaded or were imported: the guess above goes
    /// by them, so no chat is read for it.
    pub(super) fn note_carried<'a>(&mut self, g: &GroupId, posts: impl IntoIterator<Item = &'a StoredMessage>) {
        let mut posts = posts.into_iter().filter(|p| crate::bridge::split(&p.body).is_some()).peekable();
        if posts.peek().is_none() {
            return;
        }
        let Some(m) = self.server_of_group(g) else { return };
        let known = self.bridge.carried.get(g);
        let unsure: Vec<&Aci> = m.bridges.iter().filter(|b| b.channels.is_none()).map(|b| &b.host).filter(|h| !known.is_some_and(|k| k.contains(h))).collect();
        if unsure.is_empty() {
            return;
        }
        let hosts: BTreeSet<Aci> = posts.map(|p| &p.author).filter(|a| unsure.contains(a)).cloned().collect();
        if hosts.is_empty() {
            return;
        }
        let server = m.server_id.clone();
        self.bridge.carried.entry(*g).or_default().extend(hosts);
        self.bridge.fresh.insert(server);
        self.state_dirty = true;
    }

    /// Channel lists that have a new mark since this was last asked.
    pub fn bridge_news(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.bridge.fresh).into_iter().map(|s| Change::Channels { server: s.0 }).collect()
    }

    /// A bridge or webhook host's picture for `name`.
    pub(super) fn persona_arrived(&mut self, control: GroupId, sender: &Aci, server_id: ServerId, name: String, attachments: &[Attachment]) -> Vec<Change> {
        let Some((s, None)) = self.locate(&control) else { return vec![] };
        let m = &s.manifest;
        let host = m.bridges.iter().any(|b| &b.host == sender) || m.webhooks.iter().any(|w| &w.host == sender);
        let Some(att) = attachments.first() else { return vec![] };
        let fits = !name.trim().is_empty() && name.chars().count() <= crate::webhook::MAX_NAME && !name.contains('\n');
        if m.server_id != server_id || !host || !fits || !att.content_type.starts_with("image/") || att.size > MAX_PERSONA_BYTES {
            return vec![];
        }
        let now = self.wall();
        let list = self.bridge.personas.entry(server_id.clone()).or_default();
        list.insert(persona_key(sender, &name), (att.clone(), now));
        if list.len() > MAX_PERSONAS {
            let mut by_age: Vec<(u64, String)> = list.iter().map(|(k, (_, at))| (*at, k.clone())).collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(list.len() - MAX_PERSONAS) {
                list.remove(&k);
            }
        }
        self.state_dirty = true;
        vec![Change::Channels { server: server_id.0 }]
    }

    /// The picture for a post `author` made as `name`, if they sent one.
    pub(super) fn persona_avatar(&self, m: &Manifest, author: &Aci, name: &str) -> Option<Attachment> {
        self.bridge.personas.get(&m.server_id)?.get(&persona_key(author, name)).map(|(a, _)| a.clone())
    }

    /// A post made through a webhook or a bridge notifies as it shows: under
    /// the name it was posted as, with the picture its host sent, and
    /// without its header line (not as "Host: 🪝 Name …").
    pub(super) fn webhook_note(&self, n: &mut Notification, m: Option<&Manifest>, g: &GroupId, msg: &StoredMessage) {
        let Some(m) = m else { return };
        let Some(name) = self.webhook_of(m, g, msg) else { return };
        let body = match Self::discord_post(m, g, &msg.author, &msg.body, &msg.ranges) {
            Some(d) => crate::discord::covered(&d),
            None => msg.body.split_once('\n').map(|x| x.1).unwrap_or("").to_string(),
        };
        let post = StoredMessage { body, ranges: vec![], ..msg.clone() };
        n.body = self.preview(&post, Some(m));
        n.webhook_avatar = self.persona_avatar(m, &msg.author, &name);
        n.author_name = name.clone();
        n.webhook = Some(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It's part of the engine's snapshot, which is JSON.
    #[test]
    fn saves_as_json() {
        let mut b = BridgeState::default();
        b.holds.insert(GroupId([1; 32]), 5);
        let att = Attachment { id: "a".into(), content_type: "image/png".into(), size: 3, ..Default::default() };
        b.personas.entry(ServerId("s".into())).or_default().insert(persona_key(&Aci::new("host"), "Dee"), (att, 9));
        b.carried.entry(GroupId([3; 32])).or_default().insert(Aci::new("host"));
        let json = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<BridgeState>(&json).unwrap(), b);
        assert!(b.held(&GroupId([1; 32]), 4) && !b.held(&GroupId([1; 32]), 5) && !b.held(&GroupId([2; 32]), 0));
    }
}
