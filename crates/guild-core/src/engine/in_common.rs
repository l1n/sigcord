//! What we share with someone: Discord's Mutual Servers and Signal's
//! "groups in common" (see DESIGN.md, Groups in common).
//!
//! Only from what we already hold: the Signal groups we're in, and who
//! they list as members. A group counts when it lists both of us as full
//! members: someone invited but not yet in (`pending`), asking to join
//! (`requesting`), gone, or banned from the server doesn't count. So
//! nothing here is new to us: it's what any of those groups' member lists
//! would show, as Signal's own "groups in common" is.
//!
//! A server counts once, however many of its groups we share, and lists
//! the channels we share that we can open: hidden channels and ones
//! behind the age gate stay out, as they do in the sidebar. Plain Signal
//! groups count unless "Hide and mute plain Signal chats" is on. 1:1
//! chats, control groups and ourselves give nothing.

use super::*;

/// What we share with one person, servers first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InCommon {
    /// By name.
    pub servers: Vec<CommonServer>,
    /// Plain Signal groups (outside any server), by name.
    pub groups: Vec<CommonGroup>,
    /// "2 servers and 1 group in common", "No servers or groups in
    /// common": the compact line (the friend map's card).
    pub summary: String,
    /// Signal's line at the top of a 1:1 chat: "Member of Night Owls,
    /// Family and Book Club"; none when there's nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_of: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommonServer {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_emoji: Option<String>,
    /// Their nickname in this server, if they have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    /// The channels we share that we can open, in the sidebar's order.
    pub channels: Vec<CommonChannel>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommonChannel {
    pub id: String,
    /// The channel's Signal group (base64), to open it.
    pub group: String,
    pub name: String,
    /// As the sidebar's: "text", "voice", "announcement", "forum"…
    pub kind: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommonGroup {
    /// The group (base64), to open it.
    pub group: String,
    pub name: String,
}

/// Signal's caution under a stranger's request: see [`InCommon::caution`].
pub const REVIEW_REQUESTS: &str = "Review requests carefully.";

impl InCommon {
    /// Servers and groups together.
    pub fn count(&self) -> usize {
        self.servers.len() + self.groups.len()
    }

    /// What Signal adds when the chat is a message request (`request`)
    /// from someone we share nothing with; none otherwise. Both apps showed
    /// it at the top of the chat only, and the phone's chat details never
    /// did, as it wasn't told the chat was a request.
    pub fn caution(&self, request: bool) -> Option<&'static str> {
        (request && self.count() == 0).then_some(REVIEW_REQUESTS)
    }

    fn new(servers: Vec<CommonServer>, groups: Vec<CommonGroup>) -> InCommon {
        let names: Vec<&str> = servers.iter().map(|s| s.name.as_str()).chain(groups.iter().map(|g| g.name.as_str())).collect();
        let summary = summary(servers.len(), groups.len());
        let member_of = member_of(&names);
        InCommon { servers, groups, summary, member_of }
    }
}

/// "1 server in common", "3 groups in common", "2 servers and 1 group in
/// common", "No servers or groups in common".
pub fn summary(servers: usize, groups: usize) -> String {
    let n = |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    match (servers, groups) {
        (0, 0) => "No servers or groups in common".into(),
        (s, 0) => format!("{} in common", n(s, "server", "servers")),
        (0, g) => format!("{} in common", n(g, "group", "groups")),
        (s, g) => format!("{} and {} in common", n(s, "server", "servers"), n(g, "group", "groups")),
    }
}

/// Signal's "Member of A, B and C": three names at most, then "and N
/// more".
pub fn member_of(names: &[&str]) -> Option<String> {
    let list = match names {
        [] => return None,
        [a] => a.to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, c, rest @ ..] => format!("{a}, {b}, {c} and {} more", rest.len()),
    };
    Some(format!("Member of {list}"))
}

fn kind_name(c: &Channel) -> &'static str {
    match c.kind {
        _ if c.media => "media",
        _ if c.forum => "forum",
        ChannelKind::Text => "text",
        ChannelKind::Announcement => "announcement",
        ChannelKind::Voice => "voice",
        ChannelKind::Stage => "stage",
    }
}

impl Engine {
    /// Both of us full members of this group, as far as we know.
    fn both_in(&self, g: &GroupId, who: &Aci) -> bool {
        self.groups.get(g).is_some_and(|i| i.members.contains(&self.me) && i.members.contains(who))
    }

    /// The servers and plain groups we share with `who` (see the module's
    /// notes). Empty for ourselves.
    pub fn groups_in_common(&self, who: &Aci) -> InCommon {
        if who == &self.me {
            return InCommon::new(vec![], vec![]);
        }
        let mut servers = vec![];
        for s in self.servers.values() {
            let m = &s.manifest;
            if !m.is_member(&self.me) || !m.is_member(who) {
                continue;
            }
            let manage = m.permissions_of(&self.me).contains(Permissions::MANAGE_CHANNELS);
            let channels: Vec<CommonChannel> = m
                .channel_tree()
                .into_iter()
                .flat_map(|(_, chans)| chans)
                .filter(|c| (m.can_view(&self.me, c) || manage) && !self.age_gated(&c.group.id) && self.both_in(&c.group.id, who))
                .map(|c| CommonChannel { id: c.id.0.clone(), group: c.group.id.to_base64(), name: c.name.clone(), kind: kind_name(c).into() })
                .collect();
            if channels.is_empty() && !self.both_in(&m.control_group.id, who) {
                continue;
            }
            servers.push(CommonServer {
                id: m.server_id.0.clone(),
                name: m.name.clone(),
                icon_emoji: m.icon_emoji.clone(),
                nickname: m.members.get(who).and_then(|x| x.nickname.clone()).filter(|n| !n.trim().is_empty()),
                channels,
            });
        }
        servers.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
        let mut groups: Vec<CommonGroup> = self
            .groups
            .values()
            .filter(|i| dm_peer(&i.group.id).is_none() && self.is_plain(&i.group.id) && !self.plain_hidden(&i.group.id) && !self.app_group(&i.group.id))
            .filter(|i| self.both_in(&i.group.id, who))
            .map(|i| CommonGroup { group: i.group.id.to_base64(), name: i.title.clone() })
            .collect();
        groups.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.group.cmp(&b.group)));
        InCommon::new(servers, groups)
    }
}

#[cfg(test)]
mod tests {
    use super::{member_of, summary};

    #[test]
    fn words() {
        assert_eq!(summary(0, 0), "No servers or groups in common");
        assert_eq!(summary(1, 0), "1 server in common");
        assert_eq!(summary(3, 0), "3 servers in common");
        assert_eq!(summary(0, 1), "1 group in common");
        assert_eq!(summary(2, 1), "2 servers and 1 group in common");
        assert_eq!(member_of(&[]), None);
        assert_eq!(member_of(&["Night Owls"]).unwrap(), "Member of Night Owls");
        assert_eq!(member_of(&["A", "B"]).unwrap(), "Member of A and B");
        assert_eq!(member_of(&["A", "B", "C"]).unwrap(), "Member of A, B and C");
        assert_eq!(member_of(&["A", "B", "C", "D", "E"]).unwrap(), "Member of A, B, C and 2 more");
    }

    /// Signal's caution: a request, and nothing in common. Not for a chat
    /// we've accepted, nor for a request from someone we share a group with.
    #[test]
    fn a_strangers_request_gets_the_caution() {
        use super::{CommonGroup, InCommon};
        let none = InCommon::new(vec![], vec![]);
        assert_eq!(none.caution(true), Some("Review requests carefully."));
        assert_eq!(none.caution(false), None);
        let shared = InCommon::new(vec![], vec![CommonGroup { group: "g".into(), name: "Book Club".into() }]);
        assert_eq!(shared.caution(true), None);
    }
}
