//! Where something shared in from another app can go (the phones' share
//! picker: docs/design/scale-and-storage.md, Sharing in from other apps),
//! and whom its search finds, once for every app: each chat we're in that
//! takes a plain message from us, Signal's own first, then each server's in
//! the rail's order. The apps draw the rows.

use crate::ids::{dm_peer, GroupId};
use crate::views::{ChannelTree, ServerView};
use crate::HOME;
use serde::{Deserialize, Serialize};

/// A chat to share to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareTarget {
    /// Its Signal group (base64), which opens it.
    pub group: String,
    pub name: String,
    /// Its server; None for Signal's own chats.
    #[serde(default)]
    pub server: Option<String>,
    /// Its server's name, which the search looks in too: "Signal" for
    /// Signal's own chats.
    pub server_name: String,
    /// "text", "announcement", "dm" or "group", for its icon.
    pub kind: String,
    /// Note to Self: drawn with its note, as Home draws it.
    #[serde(default)]
    pub note_to_self: bool,
    /// A 1:1 chat's other person, for their photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,
}

/// What Signal's own chats are listed under.
pub const SIGNAL: &str = "Signal";

/// Kinds whose chat is a plain list of messages to post in (not a call, a
/// forum or a media channel).
const POSTABLE: [&str; 4] = ["text", "announcement", "dm", "group"];

/// From the rail's `servers` (Home first, as `Client::servers` lists
/// them) and each one's tree: the chats we're in that take a plain
/// message, and where we may post now (`can_send`: not an announcement
/// channel we don't run, say, where the share would only be refused), in
/// that order.
pub fn targets(servers: &[ServerView], tree_of: impl Fn(&str) -> ChannelTree) -> Vec<ShareTarget> {
    let mut order: Vec<&ServerView> = servers.iter().collect();
    // Signal's own chats first, whatever the rail does.
    order.sort_by_key(|s| s.id != HOME);
    let mut out = Vec::new();
    for s in order {
        let home = s.id == HOME;
        let tree = tree_of(&s.id);
        for c in tree.categories.iter().flat_map(|c| &c.channels).filter(|c| c.joined && c.can_send && POSTABLE.contains(&c.kind.as_str())) {
            out.push(ShareTarget {
                group: c.group.clone(),
                name: c.name.clone(),
                server: (!home).then(|| s.id.clone()),
                server_name: if home { SIGNAL.into() } else { s.name.clone() },
                kind: c.kind.clone(),
                note_to_self: c.note_to_self,
                peer: GroupId::from_base64(&c.group).ok().and_then(|g| dm_peer(&g)).map(|a| a.0),
            });
        }
    }
    out
}

/// Those a search for `query` finds, in the list's order: New Message's
/// rule ([`crate::new_message::finds`]) on a chat's name and its server's.
/// Everything for an empty one.
pub fn matching(targets: &[ShareTarget], query: &str) -> Vec<ShareTarget> {
    targets.iter().filter(|t| crate::new_message::finds(query, &[&t.name, &t.server_name])).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{CategoryView, ChannelView};

    fn server(id: &str, name: &str) -> ServerView {
        ServerView { id: id.into(), name: name.into(), ..Default::default() }
    }

    fn chan(group: &str, name: &str, kind: &str, joined: bool) -> ChannelView {
        ChannelView { group: group.into(), name: name.into(), kind: kind.into(), joined, can_send: joined, ..Default::default() }
    }

    fn tree(chans: Vec<ChannelView>) -> ChannelTree {
        ChannelTree { categories: vec![CategoryView { channels: chans, ..Default::default() }], ..Default::default() }
    }

    fn list() -> Vec<ShareTarget> {
        // The rail as a test might give it, Home not first.
        let servers = [server("s1", "Book club"), server(HOME, "Signal")];
        targets(&servers, |id| match id {
            HOME => tree(vec![chan("g-ada", "Ada", "dm", true), ChannelView { note_to_self: true, ..chan("g-me", "Note to Self", "dm", true) }, chan("g-fam", "Family", "group", true)]),
            _ => tree(vec![
                chan("g-general", "general", "text", true),
                chan("g-news", "news", "announcement", true),
                chan("g-voice", "Lounge", "voice", true),
                chan("g-forum", "ideas", "forum", true),
                chan("g-left", "left-behind", "text", false),
                ChannelView { can_send: false, ..chan("g-rules", "rules", "announcement", true) },
            ]),
        })
    }

    #[test]
    fn signals_chats_first_then_each_servers_postable_ones() {
        let l = list();
        let names: Vec<&str> = l.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Ada", "Note to Self", "Family", "general", "news"], "no calls, forums, channels we're not in or can't post in");
        assert_eq!((l[0].server.as_deref(), l[0].server_name.as_str()), (None, "Signal"));
        assert_eq!((l[3].server.as_deref(), l[3].server_name.as_str(), l[3].kind.as_str()), (Some("s1"), "Book club", "text"));
        assert!(l[1].note_to_self && !l[0].note_to_self);
    }

    #[test]
    fn a_search_looks_in_the_name_and_the_servers() {
        let l = list();
        let found = |q: &str| matching(&l, q).into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(found("").len(), 5);
        assert_eq!(found(" GEN"), ["general"]);
        assert_eq!(found("book"), ["general", "news"], "its server's name");
        assert_eq!(found("signal"), ["Ada", "Note to Self", "Family"]);
        assert!(found("zz").is_empty());
    }
}
