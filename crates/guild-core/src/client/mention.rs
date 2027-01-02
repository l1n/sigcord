//! The composer's @mention list from what this client knows (the rule
//! itself is crate::mention's, the same for every app).

use super::*;
use crate::mention::{self, MentionCandidate, MentionKind};

impl Client {
    /// Whom `@query` offers in this chat, best first, at most `limit`. In
    /// a server's channel: its members who are in the channel's Signal
    /// group (a private channel offers no one who couldn't read it), then
    /// @everyone, @here and the roles we may mention. In a 1:1 chat: the
    /// other person (as Discord's DMs offer them; Note to Self, no one).
    /// Elsewhere: the group's members. Never us.
    pub fn mention_candidates(&self, group: &GroupId, query: &str, limit: usize) -> Vec<MentionCandidate> {
        // Before the engine's lock: this takes it too.
        let groups = match self.server_of_group(group) {
            Some(sid) => self.group_mentions_offered(&sid),
            None => vec![],
        };
        let e = self.inner.engine.lock().unwrap();
        let me = e.me().clone();
        // A 1:1 chat's group lists no one: it's the person it's with.
        let members = match crate::ids::dm_peer(group) {
            Some(peer) => Some([peer].into_iter().collect()),
            None => e.group(group).map(|g| g.members.clone()),
        };
        let in_group = |a: &Aci| members.as_ref().is_none_or(|m| m.contains(a));
        let people: Vec<MentionCandidate> = match e.locate(group) {
            Some((s, _)) => {
                let m = &s.manifest;
                m.members
                    .keys()
                    .filter(|a| **a != me && m.is_member(a) && in_group(a))
                    .map(|a| MentionCandidate {
                        kind: MentionKind::Person,
                        aci: a.0.clone(),
                        name: e.display_name(a, Some(m)),
                        color: m.display_color(a),
                        // As the member list labels them.
                        detail: m.top_role(a).map(|r| format!("{}{}", r.emoji.clone().map(|e| e + " ").unwrap_or_default(), r.name)).unwrap_or_default(),
                    })
                    .collect()
            }
            None => members
                .iter()
                .flatten()
                .filter(|a| **a != me)
                .map(|a| MentionCandidate { kind: MentionKind::Person, aci: a.0.clone(), name: e.display_name(a, None), color: None, detail: String::new() })
                .collect(),
        };
        mention::choose(people, groups, query, limit)
    }

    /// @everyone, @here and roles we may mention in this server, in
    /// [`Client::group_mention_names`]' order.
    fn group_mentions_offered(&self, server: &ServerId) -> Vec<MentionCandidate> {
        let names = self.group_mention_names(server);
        let Some(m) = self.manifest(server) else { return vec![] };
        names
            .into_iter()
            .map(|name| {
                let (kind, color, detail) = match name.as_str() {
                    "everyone" => (MentionKind::Everyone, None, tr!("Notify everyone in this channel", in "beside @everyone in the list of whom to mention")),
                    "here" => (MentionKind::Here, None, tr!("Notify everyone here", in "beside @here in the list of whom to mention")),
                    _ => (MentionKind::Role, m.roles.iter().find(|r| r.name == name).map(|r| r.color).filter(|c| *c != 0), tr!("Notify this role", in "beside a role in the list of whom to mention")),
                };
                MentionCandidate { kind, aci: String::new(), name, color, detail: detail.into() }
            })
            .collect()
    }
}
