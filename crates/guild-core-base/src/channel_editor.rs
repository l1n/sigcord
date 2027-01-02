//! A channel's editor, once for both apps (see
//! docs/design/shared-logic.md): which kinds it offers and what each sets,
//! where the Directory switch shows, what a channel's Permissions page
//! can change, and which channels a webhook may post into. The apps
//! drifted: the computer offered Discord's six kinds, one at a time, and
//! the phone four kinds with Forum and Media as switches on top, so a
//! phone could make an announcement forum, a channel Discord doesn't have;
//! the phone showed Directory on a voice channel or a forum, where a
//! listing can't be posted; the Permissions page's words were cased two
//! ways; a webhook could be pointed at a forum from the phone only.

use crate::event_rules::ChannelPick;
use crate::lang::Word;
use crate::manifest::Permissions;
use crate::word;
use serde::Serialize;

/// One kind to pick: core's key, its name, and what it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KindChoice {
    pub key: String,
    pub label: String,
    pub help: String,
}

/// Discord's channel kinds, in its Create Channel order. Forum and media
/// are kinds of their own, as in Discord, never on top of another.
const KINDS: [(&str, Word, Word); 6] = [
    ("text", word!("Text", in "a kind of channel"), word!("Messages, pictures and files.", in "what a text channel is for")),
    ("voice", word!("Voice", in "a kind of channel"), word!("A room to talk in: join its call from the channel list, and leave whenever. It has a chat too.", in "what a voice channel is for")),
    ("forum", word!("Forum", in "a kind of channel"), word!("Posts have a title and tags, and each gets its own thread. Plain messages aren't posted here.", in "what a forum channel is for")),
    ("announcement", word!("Announcement", in "a kind of channel"), word!("Only admins post. Other servers can follow it.", in "what a announcement channel is for")),
    ("stage", word!("Stage", in "a kind of channel"), word!("For talks and events: only people on the stage speak. Everyone else listens and can raise a hand; moderators invite them up.", in "what a stage channel is for")),
    ("media", word!("Media", in "a kind of channel"), word!("Each post is a picture or video with a title and tags, shown as a grid, and gets its own thread.", in "what a media channel is for")),
];

/// The kinds to offer. A channel of a kind this app doesn't know (from a
/// newer one) keeps it as a choice, named by its key, so saving another
/// change leaves it as it is.
pub fn kind_choices(current: &str) -> Vec<KindChoice> {
    let mut out: Vec<KindChoice> = KINDS.iter().map(|(k, l, h)| KindChoice { key: (*k).into(), label: l.text().into(), help: h.text().into() }).collect();
    if !current.is_empty() && !out.iter().any(|c| c.key == current) {
        out.push(KindChoice { key: current.into(), label: current.into(), help: String::new() });
    }
    out
}

/// A channel's key among [`kind_choices`], from its settings: the kind
/// core stores ("text", "announcement", "voice", "stage", or a newer one)
/// and its forum and media flags. A forum or media channel is that,
/// whatever kind it was stored with.
pub fn kind_key(kind: &str, forum: bool, media: bool) -> String {
    if media {
        "media".into()
    } else if forum {
        "forum".into()
    } else {
        kind.into()
    }
}

/// A stored channel's key among [`kind_choices`].
pub fn key_of(c: &crate::manifest::Channel) -> String {
    use crate::manifest::ChannelKind as K;
    let kind = match c.kind {
        K::Text => "text",
        K::Announcement => "announcement",
        K::Voice => "voice",
        K::Stage => "stage",
    };
    kind_key(kind, c.forum, c.media)
}

/// What a picked key saves: the kind core stores, and the forum and
/// media flags.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KindParts {
    pub kind: String,
    pub forum: bool,
    pub media: bool,
}

pub fn kind_parts(key: &str) -> KindParts {
    match key {
        "forum" => KindParts { kind: "text".into(), forum: true, media: false },
        "media" => KindParts { kind: "text".into(), forum: true, media: true },
        k => KindParts { kind: k.into(), forum: false, media: false },
    }
}

/// Whether a channel of this key may be a directory, where servers post
/// their listings as messages: a text or announcement chat, not a call's
/// or a forum's. `Client::set_directory` refuses the rest.
pub fn directory_ok(key: &str) -> bool {
    matches!(key, "text" | "announcement")
}

/// A permission a channel's override can allow or deny.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OverrideChoice {
    pub key: String,
    pub label: String,
    pub help: String,
}

/// What a channel's Permissions page changes (`Permissions::CHANNEL_SCOPED`),
/// named as the role editor names them (`Permissions::LABELS`, Discord's
/// casing), with what each means in a channel.
pub fn override_choices() -> Vec<OverrideChoice> {
    const HELP: [(Permissions, Word); 2] = [
        (Permissions::SEND_MESSAGES, word!("Post in the channel (and reply in its threads).", in "what it is to be allowed: Send Messages")),
        (Permissions::ADD_REACTIONS, word!("Add new reactions. Anyone can still take theirs back.", in "what it is to be allowed: Add Reactions")),
    ];
    Permissions::LABELS
        .iter()
        .filter(|(p, _, _)| Permissions::CHANNEL_SCOPED.contains(*p))
        .filter_map(|(p, key, label)| HELP.iter().find(|(w, _)| w == p).map(|(_, h)| OverrideChoice { key: (*key).into(), label: label.text().into(), help: h.text().into() }))
        .collect()
}

/// The channels a webhook may post into: a server's channels with a chat,
/// not a forum or a media channel (a webhook's message isn't a post), and
/// not a Home chat. `Client::create_webhook` refuses the rest.
pub fn webhook_channels(all: &[ChannelPick]) -> Vec<ChannelPick> {
    all.iter().filter(|c| !matches!(c.kind.as_str(), "group" | "dm" | "forum" | "media")).cloned().map(ChannelPick::labeled).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_one_at_a_time() {
        let keys: Vec<String> = kind_choices("text").into_iter().map(|c| c.key).collect();
        assert_eq!(keys, ["text", "voice", "forum", "announcement", "stage", "media"]);
        let newer = kind_choices("thread_board");
        assert_eq!((newer.len(), newer[6].label.as_str()), (7, "thread_board"), "a newer kind stays a choice");
        assert_eq!(kind_key("text", true, false), "forum");
        assert_eq!(kind_key("announcement", true, false), "forum", "an announcement forum the phone made is a forum");
        assert_eq!(kind_key("text", true, true), "media");
        assert_eq!(kind_key("stage", false, false), "stage");
        for c in kind_choices("") {
            let p = kind_parts(&c.key);
            assert_eq!(kind_key(&p.kind, p.forum, p.media), c.key, "round trip");
        }
        assert_eq!(kind_parts("media"), KindParts { kind: "text".into(), forum: true, media: true });
    }

    #[test]
    fn directories_and_overrides() {
        assert!(directory_ok("text") && directory_ok("announcement"));
        assert!(!directory_ok("voice") && !directory_ok("stage") && !directory_ok("forum") && !directory_ok("media"));
        let o = override_choices();
        assert_eq!(o.iter().map(|c| (c.key.as_str(), c.label.as_str())).collect::<Vec<_>>(), [("send_messages", "Send Messages"), ("add_reactions", "Add Reactions")]);
    }

    #[test]
    fn webhooks_post_into_chats() {
        let c = |id: &str, kind: &str| ChannelPick { id: id.into(), name: id.into(), kind: kind.into(), ..Default::default() };
        let all = [c("a", "text"), c("b", "forum"), c("c", "media"), c("d", "voice"), c("e", "announcement"), c("f", "group")];
        let ids: Vec<_> = webhook_channels(&all).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["a", "d", "e"]);
    }
}
