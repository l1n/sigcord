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
//!
//! Some people share dozens of groups with us. A card shows a few, the
//! most recently active, then "Show all 71", which opens the whole list
//! with a search ([`InCommon::matching`]).

use super::*;
use crate::lang::Word;
use crate::{lang, tr, tr_n, word};

/// What we share with one person, servers first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InCommon {
    /// Most recently active first, then by name.
    pub servers: Vec<CommonServer>,
    /// Plain Signal groups (outside any server), in the same order.
    pub groups: Vec<CommonGroup>,
    /// How many of `servers`, from the top, a card shows; then of `groups`.
    #[serde(default)]
    pub few_servers: usize,
    #[serde(default)]
    pub few_groups: usize,
    /// The row under them, "Show all 71", opening the whole list; none when
    /// they're all shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_all: Option<String>,
    /// The whole list's search; none when there's nothing to list. Its
    /// title is `summary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<SearchWords>,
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
    /// How many of them a card shows, and what it says after those ("+9
    /// more", opening the whole list); none when that's all of them.
    #[serde(default)]
    pub few_channels: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_channels: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchWords {
    pub placeholder: String,
    /// A search that finds nothing.
    pub empty: String,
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

/// The rows a card takes at most, "Show all" among them.
const ROWS: usize = 5;
/// The channels a card shows under one server at most.
const CHANNELS: usize = 6;

/// Signal's caution under a stranger's request: see [`InCommon::caution`].
pub const REVIEW_REQUESTS: Word = word!("Review requests carefully.", in "somebody you share no group with wants to write to you");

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
        (request && self.count() == 0).then(|| REVIEW_REQUESTS.text())
    }

    /// Those a search of the whole list finds, by New Message's rule: a
    /// server by its name or their nickname there (with every channel), or
    /// by its channels (those alone), and a group by its name.
    pub fn matching(&self, query: &str) -> InCommon {
        let finds = |texts: &[&str]| crate::new_message::finds(query, texts);
        let servers = self.servers.iter().filter_map(|s| {
            if finds(&[&s.name, s.nickname.as_deref().unwrap_or("")]) {
                return Some(s.clone());
            }
            let channels: Vec<_> = s.channels.iter().filter(|c| finds(&[&c.name])).cloned().collect();
            (!channels.is_empty()).then(|| CommonServer { channels, ..s.clone() })
        });
        let groups = self.groups.iter().filter(|g| finds(&[&g.name])).cloned();
        InCommon { servers: servers.collect(), groups: groups.collect(), ..self.clone() }
    }

    fn new(mut servers: Vec<CommonServer>, groups: Vec<CommonGroup>) -> InCommon {
        let names: Vec<&str> = servers.iter().map(|s| s.name.as_str()).chain(groups.iter().map(|g| g.name.as_str())).collect();
        let summary = summary(servers.len(), groups.len());
        let member_of = member_of(&names);
        for s in &mut servers {
            let n = s.channels.len();
            s.few_channels = if n > CHANNELS { CHANNELS - 1 } else { n };
            s.more_channels = (n > s.few_channels).then(|| tr_n!(more = n - s.few_channels, "+{more} more", in "under a few channels: how many more there are"));
        }
        let count = servers.len() + groups.len();
        let few = if count > ROWS { ROWS - 1 } else { count };
        let few_servers = servers.len().min(few);
        InCommon {
            few_servers,
            few_groups: few - few_servers,
            show_all: (count > few).then(|| tr_n!(count, "Show all {count}", in "a row under a few servers and groups: shows them all")),
            search: (count > 0).then(|| SearchWords { placeholder: tr!("Search servers and groups", in "in an empty search box").into(), empty: tr!("Nothing in common by that name.", in "a search in the servers and groups you share with somebody").into() }),
            servers,
            groups,
            summary,
            member_of,
        }
    }
}

/// "1 server in common", "3 groups in common", "2 servers and 1 group in
/// common", "No servers or groups in common".
pub fn summary(servers: usize, groups: usize) -> String {
    match (servers, groups) {
        (0, 0) => tr!("No servers or groups in common").into(),
        (servers, 0) => tr_n!(servers, "1 server in common", "{servers} servers in common"),
        (0, groups) => tr_n!(groups, "1 group in common", "{groups} groups in common"),
        (servers, groups) => tr!(
            "{servers} and {groups} in common",
            in "with somebody: 2 servers and 1 group in common",
            servers = tr_n!(n = servers, "1 server", "{n} servers"),
            groups = tr_n!(n = groups, "1 group", "{n} groups")
        ),
    }
}

/// Signal's "Member of A, B and C": three names at most, then "and N
/// more".
pub fn member_of(names: &[&str]) -> Option<String> {
    (!names.is_empty()).then(|| tr!("Member of {groups}", in "the groups you and somebody are both in", groups = lang::list_some(names, 3, 3)))
}

pub(super) fn kind_name(c: &Channel) -> &'static str {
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
        let mut servers: Vec<(u64, CommonServer)> = vec![];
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
            let at = m.channels.iter().map(|c| self.last_activity(&c.group.id)).max().unwrap_or(0);
            let server = CommonServer {
                id: m.server_id.0.clone(),
                name: m.name.clone(),
                icon_emoji: m.icon_emoji.clone(),
                nickname: m.members.get(who).and_then(|x| x.nickname.clone()).filter(|n| !n.trim().is_empty()),
                channels,
                ..Default::default()
            };
            servers.push((at, server));
        }
        let groups: Vec<(u64, CommonGroup)> = self
            .groups
            .values()
            .filter(|i| dm_peer(&i.group.id).is_none() && self.is_plain(&i.group.id) && !self.plain_hidden(&i.group.id) && !self.app_group(&i.group.id))
            .filter(|i| self.both_in(&i.group.id, who))
            .map(|i| (self.last_activity(&i.group.id), CommonGroup { group: i.group.id.to_base64(), name: i.title.clone() }))
            .collect();
        InCommon::new(recent_first(servers, |s| (&s.name, &s.id)), recent_first(groups, |g| (&g.name, &g.group)))
    }
}

/// Most recently active first; those as old as each other by name, then id.
fn recent_first<T>(mut all: Vec<(u64, T)>, named: impl Fn(&T) -> (&String, &String)) -> Vec<T> {
    all.sort_by_cached_key(|(at, x)| {
        let (name, id) = named(x);
        (std::cmp::Reverse(*at), name.to_lowercase(), id.clone())
    });
    all.into_iter().map(|(_, x)| x).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let none = InCommon::new(vec![], vec![]);
        assert_eq!(none.caution(true), Some("Review requests carefully."));
        assert_eq!(none.caution(false), None);
        let shared = InCommon::new(vec![], vec![CommonGroup { group: "g".into(), name: "Book Club".into() }]);
        assert_eq!(shared.caution(true), None);
        assert_eq!(shared.matching("zz").groups.len(), 0);
    }

    fn many(servers: usize, groups: usize) -> InCommon {
        let server = |i| CommonServer { id: format!("s{i}"), name: format!("Server {i}"), ..Default::default() };
        let group = |i| CommonGroup { group: format!("g{i}"), name: format!("Group {i}") };
        InCommon::new((0..servers).map(server).collect(), (0..groups).map(group).collect())
    }

    /// Never more than five rows, and never "Show all" for what's shown.
    #[test]
    fn a_card_shows_a_few() {
        let card = |s, g| {
            let c = many(s, g);
            (c.few_servers, c.few_groups, c.show_all)
        };
        assert_eq!(card(0, 0), (0, 0, None));
        assert_eq!(card(1, 0), (1, 0, None));
        assert_eq!(card(1, 4), (1, 4, None));
        assert_eq!(card(1, 5), (1, 3, Some("Show all 6".into())));
        assert_eq!(card(0, 100), (0, 4, Some("Show all 100".into())));
        assert_eq!(card(31, 40), (4, 0, Some("Show all 71".into())));
        assert!(many(0, 0).search.is_none() && many(0, 1).search.is_some());
    }

    #[test]
    fn a_server_shows_a_few_channels() {
        let server = |n: usize| {
            let channels = (0..n).map(|i| CommonChannel { name: format!("c{i}"), ..Default::default() }).collect();
            let c = InCommon::new(vec![CommonServer { channels, ..Default::default() }], vec![]);
            (c.servers[0].few_channels, c.servers[0].more_channels.clone())
        };
        assert_eq!(server(0), (0, None));
        assert_eq!(server(6), (6, None));
        assert_eq!(server(30), (5, Some("+25 more".into())));
    }

    #[test]
    fn a_search_of_the_whole_list() {
        let chan = |name: &str| CommonChannel { name: name.into(), ..Default::default() };
        let owls = CommonServer { name: "Night Owls".into(), nickname: Some("Countess".into()), channels: vec![chan("general"), chan("books")], ..Default::default() };
        let all = InCommon::new(vec![owls], vec![CommonGroup { group: "b".into(), name: "Book Club".into() }, CommonGroup { group: "f".into(), name: "Family".into() }]);
        let found = |q: &str| {
            let c = all.matching(q);
            assert_eq!(c.summary, all.summary, "what's in common is still everything");
            let servers: Vec<_> = c.servers.iter().map(|s| (s.name.clone(), s.channels.len())).collect();
            (servers, c.groups.into_iter().map(|g| g.name).collect::<Vec<_>>())
        };
        let owls = |channels| vec![("Night Owls".to_string(), channels)];
        assert_eq!(found(" "), (owls(2), vec!["Book Club".into(), "Family".into()]));
        assert_eq!(found("OWLS "), (owls(2), vec![]));
        assert_eq!(found("countess"), (owls(2), vec![]));
        assert_eq!(found("book"), (owls(1), vec!["Book Club".into()]));
        assert_eq!(found("zz"), (vec![], vec![]));
    }
}
