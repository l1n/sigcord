//! Discord's quick switcher (Ctrl/⌘+K): everything you can jump to, and how
//! a query ranks it. Both apps rank with [`rank`]: the desktop through
//! [`crate::Client::quick_switch`], Flutter through the FFI's
//! `quick_switch`, so they agree on what comes first.
//!
//! Discord's prefixes narrow the list: `#` channels (and threads), `@`
//! people (and plain group chats, Discord's group DMs), `*` servers and `!`
//! voice channels. With no words, what you had open lately comes first,
//! then what's unread; with words, how well the name matches decides, and
//! being recent or unread only orders names that match equally well.

pub use crate::matching::score;
use serde::{Deserialize, Serialize};


#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchKind {
    Server,
    /// A text, announcement, forum or media channel.
    Channel,
    /// A voice or stage channel.
    Voice,
    Thread,
    /// A plain Signal group under Home (Discord's group DMs).
    Group,
    /// Someone: their 1:1 chat if there is one, or one to start.
    Person,
}

/// Something to jump to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwitchItem {
    pub kind: SwitchKind,
    /// A server's id, a channel's or chat's group (base64), a thread's id,
    /// or a person's ACI.
    pub id: String,
    pub name: String,
    /// The server a channel or thread is in.
    pub server: Option<String>,
    /// The chat it opens: a channel's group, a thread's channel, a chat's
    /// group. None for a server, and for someone we've no 1:1 chat with yet
    /// (the app starts one).
    pub group: Option<String>,
    /// Shown dimmed beside the name: the server, or a thread's channel.
    pub context: String,
    /// The channel's kind ("text", "announcement", "forum", "media",
    /// "voice", "stage", "group", "dm"), for its icon. Empty for a server,
    /// a thread, and someone without a chat.
    pub channel_kind: String,
    /// A server's icon emoji.
    pub icon: Option<String>,
    pub unread: u32,
    pub mentions: u32,
    pub muted: bool,
    pub last_activity: u64,
    /// Note to Self: drawn with its note, as Home's chat is
    /// (`ChannelView::note_to_self`).
    #[serde(default)]
    pub note_to_self: bool,
    /// How a screen reader says it (`spoken::switch_item`).
    #[serde(default)]
    pub spoken: String,
}

impl SwitchItem {
    /// What [`rank`]'s `recent` lists for it: a thread's or server's id,
    /// else the chat it opens.
    pub fn key(&self) -> &str {
        match self.kind {
            SwitchKind::Server | SwitchKind::Thread => &self.id,
            _ => self.group.as_deref().unwrap_or(&self.id),
        }
    }

    /// Unread mentions, or unread messages somewhere not muted.
    fn wants_attention(&self) -> bool {
        self.mentions > 0 || (self.unread > 0 && !self.muted)
    }
}

/// Which kinds a query looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    /// `#`: text channels and threads.
    Channels,
    /// `@`: people and group chats.
    People,
    /// `*`: servers.
    Servers,
    /// `!`: voice and stage channels.
    Voice,
}

impl Scope {
    pub fn admits(self, kind: SwitchKind) -> bool {
        use SwitchKind as K;
        match self {
            Scope::All => true,
            Scope::Channels => matches!(kind, K::Channel | K::Thread),
            Scope::People => matches!(kind, K::Person | K::Group),
            Scope::Servers => kind == K::Server,
            Scope::Voice => kind == K::Voice,
        }
    }
}

/// The scope a query's prefix asks for, and the words after it.
pub fn parse(query: &str) -> (Scope, &str) {
    let q = query.trim_start();
    let scope = match q.chars().next() {
        Some('#') => Scope::Channels,
        Some('@') => Scope::People,
        Some('*') => Scope::Servers,
        Some('!') => Scope::Voice,
        _ => return (Scope::All, q.trim()),
    };
    (scope, q[1..].trim())
}

/// How many results both apps' switchers list.
pub const SHOWN: usize = 30;
/// How many places opened lately are kept.
pub const REMEMBERED: usize = 30;

/// What was open lately, newest first (Discord's previous channels), by
/// [`SwitchItem::key`]: chats' groups and threads' ids. The client keeps it
/// ([`crate::Client::note_visit`]), so a thread opened from anywhere counts
/// the same on every app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recent(Vec<String>);

impl Recent {
    pub fn visit(&mut self, key: &str) {
        if key.is_empty() {
            return;
        }
        self.0.retain(|k| k != key);
        self.0.insert(0, key.to_string());
        self.0.truncate(REMEMBERED);
    }

    /// Without what's open now, so the top of an empty switcher is where
    /// we were before and Enter goes back there.
    pub fn without(&self, open: &[&str]) -> Vec<String> {
        self.0.iter().filter(|k| !open.contains(&k.as_str())).cloned().collect()
    }
}

/// What an empty list says.
pub fn empty_words(query: &str) -> &'static str {
    match parse(query) {
        (Scope::All, "") => crate::tr!("Nothing recent or unread yet. Type a name to search."),
        _ => crate::tr!("Nothing by that name. Try another, or a different prefix."),
    }
}

/// Up to `limit` items for `query`, best first, as indices into `items`.
/// `recent` holds [`SwitchItem::key`]s of what was open lately, most recent
/// first (the apps leave out what's open now, so Enter on an empty query
/// goes back, as in Discord).
pub fn rank(items: &[SwitchItem], query: &str, recent: &[String], limit: usize) -> Vec<usize> {
    let (scope, words) = parse(query);
    let words = words.to_lowercase();
    let mut scored: Vec<(i64, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| scope.admits(it.kind))
        .filter_map(|(i, it)| {
            let recency = recent.iter().position(|k| k == it.key());
            let base = if words.is_empty() {
                // Nothing typed: what was open lately and what's unread.
                // After a prefix, everything of that kind.
                if scope == Scope::All && recency.is_none() && !it.wants_attention() {
                    return None;
                }
                0
            } else {
                score(&words, &it.name)?
            };
            Some((base + boost(it, recency), i))
        })
        .collect();
    scored.sort_by(|a, b| {
        let (x, y) = (&items[a.1], &items[b.1]);
        b.0.cmp(&a.0).then(y.last_activity.cmp(&x.last_activity)).then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase()))
    });
    scored.truncate(limit);
    scored.into_iter().map(|(_, i)| i).collect()
}

/// Being open lately (most for the last one) and wanting attention lift an
/// item, but never past a better kind of match (those are 100+ apart).
fn boost(it: &SwitchItem, recency: Option<usize>) -> i64 {
    let recent = recency.map(|p| 150 - (p as i64 * 15).min(140)).unwrap_or(0);
    let attention = if it.mentions > 0 {
        60
    } else if it.unread > 0 && !it.muted {
        30
    } else {
        0
    };
    recent + attention
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: SwitchKind, name: &str) -> SwitchItem {
        SwitchItem {
            kind,
            id: format!("{kind:?}:{name}"),
            name: name.into(),
            server: None,
            group: Some(format!("g:{name}")),
            context: String::new(),
            channel_kind: String::new(),
            icon: None,
            unread: 0,
            mentions: 0,
            muted: false,
            last_activity: 0,
            note_to_self: false,
            spoken: String::new(),
        }
    }

    fn names(items: &[SwitchItem], query: &str, recent: &[&str]) -> Vec<String> {
        let recent: Vec<String> = recent.iter().map(|s| s.to_string()).collect();
        rank(items, query, &recent, 20).into_iter().map(|i| items[i].name.clone()).collect()
    }

    #[test]
    fn recents_keep_the_newest_first_once_each_and_leave_out_what_is_open() {
        let mut r = Recent::default();
        for k in ["a", "b", "a", ""] {
            r.visit(k);
        }
        assert_eq!(r.without(&[]), ["a", "b"]);
        assert_eq!(r.without(&["a"]), ["b"]);
        for i in 0..40 {
            r.visit(&i.to_string());
        }
        assert_eq!(r.without(&[]).len(), REMEMBERED);
        assert_eq!(r.without(&[])[0], "39");
        assert_eq!(empty_words(" "), "Nothing recent or unread yet. Type a name to search.");
        assert_eq!(empty_words("#"), "Nothing by that name. Try another, or a different prefix.");
        assert_eq!(empty_words("zz"), empty_words("#"));
    }

    #[test]
    fn prefixes_pick_the_scope_and_leave_the_words() {
        assert_eq!(parse("#gen"), (Scope::Channels, "gen"));
        assert_eq!(parse("  @ ada "), (Scope::People, "ada"));
        assert_eq!(parse("*night"), (Scope::Servers, "night"));
        assert_eq!(parse("!lounge"), (Scope::Voice, "lounge"));
        assert_eq!(parse("general"), (Scope::All, "general"));
        assert_eq!(parse(" "), (Scope::All, ""));
        assert_eq!(parse("#"), (Scope::Channels, ""));
        // Only a leading mark is a prefix.
        assert_eq!(parse("c#"), (Scope::All, "c#"));
    }

    #[test]
    fn each_prefix_lists_only_its_kinds() {
        use SwitchKind::*;
        let items = vec![
            item(Server, "lounge server"),
            item(Channel, "lounge"),
            item(Voice, "lounge voice"),
            item(Thread, "lounge thread"),
            item(Group, "lounge group"),
            item(Person, "lounge person"),
        ];
        assert_eq!(names(&items, "#lounge", &[]), ["lounge", "lounge thread"]);
        assert_eq!(names(&items, "@lounge", &[]), ["lounge group", "lounge person"]);
        assert_eq!(names(&items, "*lounge", &[]), ["lounge server"]);
        assert_eq!(names(&items, "!lounge", &[]), ["lounge voice"]);
        assert_eq!(names(&items, "lounge", &[]).len(), 6);
        // A prefix alone lists all of that kind.
        assert_eq!(names(&items, "*", &[]), ["lounge server"]);
    }

    #[test]
    fn whole_name_then_start_then_word_then_anywhere_then_letters() {
        assert!(score("general", "general") > score("gen", "general"));
        assert!(score("gen", "general") > score("chat", "general-chat"));
        assert!(score("chat", "general-chat") > score("era", "general"));
        assert!(score("era", "general") > score("gnrl", "general"));
        assert_eq!(score("xyz", "general"), None);
        assert_eq!(score("lareneg", "general"), None, "letters must come in order");
        // Case and spaces don't matter; emoji separators start words.
        assert!(score("news", "📢・News").unwrap() >= 600);
        assert!(score("gen chat", "general-chat").is_some());
        // Shorter names first within a kind of match.
        assert!(score("gen", "gen-2") > score("gen", "general"));
    }

    #[test]
    fn a_better_match_beats_being_recent_or_unread() {
        use SwitchKind::*;
        let mut busy = item(Channel, "off-topic-general");
        busy.mentions = 3;
        let items = vec![busy, item(Channel, "general")];
        let r = names(&items, "general", &["g:off-topic-general"]);
        assert_eq!(r, ["general", "off-topic-general"]);
    }

    #[test]
    fn among_equal_matches_recent_then_unread_then_activity() {
        use SwitchKind::*;
        let mut a = item(Channel, "dev-a");
        a.last_activity = 50;
        let mut b = item(Channel, "dev-b");
        b.unread = 4;
        let mut c = item(Channel, "dev-c");
        c.last_activity = 10;
        let d = item(Channel, "dev-d");
        let items = vec![a, b, c, d];
        assert_eq!(names(&items, "dev", &["g:dev-d"]), ["dev-d", "dev-b", "dev-a", "dev-c"]);
        // A muted channel's unread doesn't lift it; a mention does.
        let mut items = items;
        items[1].muted = true;
        assert_eq!(names(&items, "dev", &[]), ["dev-a", "dev-c", "dev-b", "dev-d"]);
        items[1].mentions = 1;
        assert_eq!(names(&items, "dev", &[])[0], "dev-b");
    }

    #[test]
    fn nothing_typed_lists_recent_then_unread_and_hides_the_rest() {
        use SwitchKind::*;
        let mut pinged = item(Channel, "pinged");
        pinged.mentions = 1;
        let mut unread = item(Channel, "unread");
        unread.unread = 2;
        let mut quiet_unread = item(Channel, "muted");
        quiet_unread.unread = 9;
        quiet_unread.muted = true;
        let items = vec![item(Channel, "idle"), pinged, unread, quiet_unread, item(Server, "Owls"), item(Channel, "last")];
        assert_eq!(names(&items, "", &["g:last"]), ["last", "pinged", "unread"]);
        // The most recent comes first among recents.
        assert_eq!(names(&items, "", &["g:idle", "g:last"])[..2], ["idle", "last"]);
        // Servers are recent by id.
        assert_eq!(names(&items, "", &["Server:Owls"])[0], "Owls");
    }

    #[test]
    fn people_are_recent_through_their_chat() {
        let mut ada = item(SwitchKind::Person, "Ada");
        ada.id = "aci-ada".into();
        ada.group = Some("dm-ada".into());
        assert_eq!(ada.key(), "dm-ada");
        let mut bo = item(SwitchKind::Person, "Bo");
        bo.id = "aci-bo".into();
        bo.group = None;
        assert_eq!(bo.key(), "aci-bo");
        let items = vec![bo, ada];
        assert_eq!(names(&items, "@", &["dm-ada"]), ["Ada", "Bo"]);
    }

    #[test]
    fn limit_keeps_the_best() {
        let items: Vec<SwitchItem> = (0..30).map(|i| item(SwitchKind::Channel, &format!("chan-{i:02}"))).collect();
        let r = rank(&items, "#chan", &[], 5);
        assert_eq!(r.len(), 5);
    }
}
