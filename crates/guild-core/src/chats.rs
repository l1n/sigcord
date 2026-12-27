//! Signal's own organisation of plain chats (1:1 chats and groups outside
//! servers), as the phone keeps it in Signal's storage service: chat
//! folders, pinned chats, the archive, mutes and "mark as unread". We only
//! read it (see [`crate::backend::Backend::chat_organisation`]); nothing
//! here is ever written back to Signal.
//!
//! Also our own "Hide and mute plain Signal chats" setting, which stays on
//! this device.
//!
//! Which chats a folder shows, and in what order, are pure functions here,
//! so both apps list the same chats.

use crate::ids::GroupId;
use crate::views::{ChannelView, FolderTab, HomeView};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One of Signal's chat folders (its `ChatFolderRecord`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFolder {
    /// The record's identifier (base64).
    pub id: String,
    pub name: String,
    /// Signal's order: lowest first.
    #[serde(default)]
    pub position: u32,
    /// Signal's "All chats" (type ALL): every chat, whatever else it says.
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub only_unread: bool,
    #[serde(default)]
    pub show_muted: bool,
    /// Every 1:1 chat, and every group, unless excluded.
    #[serde(default)]
    pub all_dms: bool,
    #[serde(default)]
    pub all_groups: bool,
    #[serde(default)]
    pub include: Vec<GroupId>,
    #[serde(default)]
    pub exclude: Vec<GroupId>,
}

/// A chat's state as Signal keeps it (on its contact or group record, or
/// for Note to Self, the account record).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMarks {
    #[serde(default)]
    pub archived: bool,
    /// Muted until then (ms); 0 is not muted.
    #[serde(default)]
    pub muted_until: u64,
    #[serde(default)]
    pub marked_unread: bool,
    /// While muted, mentions don't get through either (Signal's
    /// `dontNotifyForMentionsIfMuted`, groups only).
    #[serde(default)]
    pub mentions_muted: bool,
}

impl ChatMarks {
    pub fn is_default(&self) -> bool {
        *self == ChatMarks::default()
    }
}

/// Everything Signal says about how plain chats are organised.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatOrganisation {
    /// Folders that aren't deleted, in no particular order (see
    /// [`folder_tabs`]).
    #[serde(default)]
    pub folders: Vec<ChatFolder>,
    /// Pinned chats, top first.
    #[serde(default)]
    pub pinned: Vec<GroupId>,
    /// Chats with any mark set.
    #[serde(default)]
    pub chats: BTreeMap<GroupId, ChatMarks>,
    /// 1:1 chats with people Signal has as accepted (sharing our profile
    /// with them, not blocked): never message requests here either.
    #[serde(default)]
    pub accepted: Vec<GroupId>,
    /// Stories, as the account record has them (see DESIGN.md, Stories):
    /// "Turn off stories", and story view receipts (none: they follow read
    /// receipts, as Signal's apps do).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stories_off: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_view_receipts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_receipts: Option<bool>,
    /// People (their 1:1 chat) and groups whose stories are hidden
    /// (`hideStory` on their contact or group record).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_stories: Vec<GroupId>,
    /// Story distribution lists (`StoryDistributionListRecord`), My Story
    /// among them, not deleted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub story_lists: Vec<StoryList>,
    /// The account's quick reactions (`AccountRecord.preferredReactionEmoji`),
    /// empty if it never chose any. Not about chats, but on the same record
    /// and read with it (see DESIGN.md, Recent emoji and quick reactions).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preferred_reactions: Vec<String>,
    /// The timer new chats start with, in seconds ("Default timer for new
    /// chats", `AccountRecord.universalExpireTimer`), read with it too.
    /// New Group's (client/new_group.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_timer: Option<u32>,
    /// Our own username and its link (`AccountRecord.username` and
    /// `usernameLink`), read with it too. None until a build that reads it
    /// has; an empty one says the account has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<crate::own_username::OwnUsername>,
    /// Notification profiles, and what was turned on by hand
    /// (`NotificationProfile` and two of the account record's fields), read
    /// with the rest. Handed on at once to engine/notify_profiles.rs, which
    /// keeps them.
    #[serde(skip)]
    pub profiles: crate::notify_profiles::SignalProfiles,
    /// Call links our devices made (`CallLinkRecord`), read with the rest.
    /// Handed on at once to client/call_links.rs: passkeys don't belong in
    /// this, which is saved with the engine's state.
    #[serde(skip)]
    pub call_links: Vec<crate::backend::SyncedLink>,
}

/// One of Signal's story distribution lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryList {
    /// Its UUID; My Story's is [`crate::stories::MY_STORY`].
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The people it names: those it goes to, or with `block_list`, those
    /// it leaves out of all our connections (My Story's "All Signal
    /// connections" is an empty block list).
    #[serde(default)]
    pub members: Vec<crate::ids::Aci>,
    #[serde(default)]
    pub block_list: bool,
    #[serde(default)]
    pub allows_replies: bool,
}

impl ChatOrganisation {
    pub fn marks(&self, g: &GroupId) -> ChatMarks {
        self.chats.get(g).copied().unwrap_or_default()
    }

    /// Muted in Signal at `now` (ms).
    pub fn muted(&self, g: &GroupId, now: u64) -> bool {
        self.chats.get(g).is_some_and(|m| m.muted_until > now)
    }
}

/// What the engine keeps: Signal's organisation as last read, our own
/// setting, and chats Signal marked unread that we've read here since.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChatsState {
    #[serde(default)]
    pub org: ChatOrganisation,
    /// "Hide and mute plain Signal chats". Ours alone: Signal never hears
    /// of it, and it never changes a mute in Signal.
    #[serde(default)]
    pub hide_plain: bool,
    /// We can't clear Signal's "marked unread" (we never write to Signal),
    /// so a chat read here stops showing it until Signal's mark goes away.
    #[serde(default)]
    pub unmarked: BTreeSet<GroupId>,
    /// Chats marked unread here (Mark Unread), ours alone like
    /// `hide_plain`: see `mark_unread.rs`.
    #[serde(default, skip_serializing_if = "crate::mark_unread::MarkedUnread::is_empty")]
    pub marked: crate::mark_unread::MarkedUnread,
}

impl ChatsState {
    /// Take a new reading. Returns whether anything changed.
    pub fn set_org(&mut self, org: ChatOrganisation) -> bool {
        // Once Signal drops a mark, a new one later shows again.
        let before = self.unmarked.len();
        self.unmarked.retain(|g| org.marks(g).marked_unread);
        let changed = org != self.org || before != self.unmarked.len();
        self.org = org;
        changed
    }

    /// Show this chat as marked unread: Signal says so (until read here),
    /// or we marked it here.
    pub fn marked_unread(&self, g: &GroupId) -> bool {
        (self.org.marks(g).marked_unread && !self.unmarked.contains(g)) || self.marked.chat(g)
    }

    /// The chat was read here. Returns whether that hid a mark.
    pub fn read_here(&mut self, g: &GroupId) -> bool {
        self.org.marks(g).marked_unread && self.unmarked.insert(*g)
    }
}

/// What folder rules look at, for one chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatFacts {
    /// A 1:1 chat (Note to Self included); otherwise a group.
    pub dm: bool,
    /// Unread messages, or marked unread.
    pub unread: bool,
    /// Muted (in Signal or here).
    pub muted: bool,
}

/// Whether a folder shows this chat. Signal's rules: the chat is included
/// (by name, or as one of all 1:1 chats or all groups) and not excluded;
/// an unread-only folder needs it unread, and a folder that hides muted
/// chats needs it unmuted. "All chats" shows everything.
pub fn in_folder(f: &ChatFolder, chat: &GroupId, facts: ChatFacts) -> bool {
    if f.all {
        return true;
    }
    let included = f.include.contains(chat) || (facts.dm && f.all_dms) || (!facts.dm && f.all_groups);
    included && !f.exclude.contains(chat) && (!f.only_unread || facts.unread) && (f.show_muted || !facts.muted)
}

/// The tab for every chat. Signal's own "All chats" record, if it has one,
/// only says where it goes.
pub const ALL: &str = "";

/// The folders to offer, in Signal's order: All (where Signal puts it, else
/// first) and the custom ones. Nothing without a custom folder: Signal
/// shows no folder bar then.
pub fn folder_tabs(org: &ChatOrganisation) -> Vec<(String, String)> {
    let mut custom: Vec<&ChatFolder> = org.folders.iter().filter(|f| !f.all).collect();
    if custom.is_empty() {
        return vec![];
    }
    custom.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.name.cmp(&b.name)));
    let all_at = org.folders.iter().find(|f| f.all).map(|a| custom.iter().take_while(|f| f.position < a.position).count()).unwrap_or(0);
    let mut tabs: Vec<(String, String)> = custom.iter().map(|f| (f.id.clone(), f.name.clone())).collect();
    tabs.insert(all_at, (ALL.to_string(), "All".to_string()));
    tabs
}

/// Where a chat goes among the pinned ones (None: not pinned).
pub fn pin_rank(pinned: &[GroupId], chat: &GroupId) -> Option<usize> {
    pinned.iter().position(|p| p == chat)
}

/// Put pinned chats first, in Signal's order, then the rest newest first.
pub fn order(chats: &mut [ChannelView], pinned: &[GroupId]) {
    let rank = |c: &ChannelView| GroupId::from_base64(&c.group).ok().and_then(|g| pin_rank(pinned, &g)).unwrap_or(usize::MAX);
    chats.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then(b.last_activity.cmp(&a.last_activity)).then_with(|| a.name.cmp(&b.name))
    });
}

/// Home's list: `chats` are every plain chat (as `channels(HOME)` has
/// them, flags filled in). `muted` says whether a chat is muted apart from
/// "Hide and mute plain Signal chats", for the folders' rules; `open` is
/// the chat on screen, which stays in an unread-only folder while it's
/// read. With the setting on, the chats show only when `reveal`ed.
pub fn home_view(
    state: &ChatsState,
    chats: Vec<ChannelView>,
    folder: &str,
    reveal: bool,
    open: Option<&GroupId>,
    muted: impl Fn(&GroupId) -> bool,
) -> HomeView {
    let hidden = state.hide_plain && !reveal;
    if hidden {
        let n = chats.len() as u32;
        return HomeView { hide_plain: true, hidden: true, hidden_count: n, hidden_line: hidden_line(n), folder: ALL.into(), ..Default::default() };
    }
    let org = &state.org;
    let tabs = folder_tabs(org);
    let chosen = org.folders.iter().find(|f| !f.all && folder != ALL && f.id == folder && tabs.iter().any(|(id, _)| id == folder));
    let facts = |c: &ChannelView, g: &GroupId| ChatFacts {
        dm: c.kind == "dm",
        unread: c.unread > 0 || c.marked_unread || open == Some(g),
        muted: muted(g),
    };
    let mut shown = vec![];
    let mut archived = vec![];
    let mut tab_unread: BTreeMap<String, u32> = BTreeMap::new();
    for c in chats {
        let Ok(g) = GroupId::from_base64(&c.group) else { continue };
        if c.archived {
            archived.push(c);
            continue;
        }
        let f = facts(&c, &g);
        // Folder tabs count chats with something new (as Signal's do).
        if (c.unread > 0 || c.marked_unread) && !c.muted {
            *tab_unread.entry(ALL.into()).or_default() += 1;
            for folder in org.folders.iter().filter(|x| !x.all && in_folder(x, &g, f)) {
                *tab_unread.entry(folder.id.clone()).or_default() += 1;
            }
        }
        if chosen.is_none_or(|x| in_folder(x, &g, f)) {
            shown.push(c);
        }
    }
    order(&mut shown, &org.pinned);
    order(&mut archived, &[]);
    let archived_unread = archived.iter().filter(|c| !c.muted).map(|c| c.unread).sum();
    HomeView {
        folders: tabs
            .into_iter()
            .map(|(id, name)| FolderTab { unread: tab_unread.get(&id).copied().unwrap_or(0), id, name })
            .collect(),
        folder: chosen.map(|f| f.id.clone()).unwrap_or_default(),
        chats: shown,
        archived,
        archived_unread,
        hide_plain: state.hide_plain,
        hidden: false,
        hidden_count: 0,
        hidden_line: String::new(),
        unfinished: None,
        scheduled: None,
    }
}

/// Home's line while "Hide and mute plain Signal chats" hides `count`
/// chats, the same on every app.
pub fn hidden_line(count: u32) -> String {
    match count {
        0 => "Plain Signal chats are hidden and muted.".into(),
        1 => "1 plain Signal chat is hidden and muted.".into(),
        n => format!("{n} plain Signal chats are hidden and muted."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(n: u8) -> GroupId {
        GroupId([n; 32])
    }

    fn folder(id: &str) -> ChatFolder {
        ChatFolder { id: id.into(), name: id.into(), ..Default::default() }
    }

    const DM: ChatFacts = ChatFacts { dm: true, unread: false, muted: false };
    const GROUP: ChatFacts = ChatFacts { dm: false, unread: false, muted: false };

    #[test]
    fn folder_rules() {
        let all = ChatFolder { all: true, ..folder("all") };
        assert!(in_folder(&all, &g(1), ChatFacts { muted: true, ..DM }), "All shows everything");

        let people = ChatFolder { all_dms: true, ..folder("people") };
        assert!(in_folder(&people, &g(1), DM));
        assert!(!in_folder(&people, &g(2), GROUP));

        let groups = ChatFolder { all_groups: true, exclude: vec![g(3)], ..folder("groups") };
        assert!(in_folder(&groups, &g(2), GROUP));
        assert!(!in_folder(&groups, &g(3), GROUP), "excluded");
        assert!(!in_folder(&groups, &g(1), DM));

        let picked = ChatFolder { include: vec![g(1), g(2)], exclude: vec![g(2)], ..folder("picked") };
        assert!(in_folder(&picked, &g(1), DM));
        assert!(!in_folder(&picked, &g(2), GROUP), "excluding beats including");
        assert!(!in_folder(&picked, &g(4), DM));

        let unread = ChatFolder { all_dms: true, only_unread: true, ..folder("unread") };
        assert!(!in_folder(&unread, &g(1), DM));
        assert!(in_folder(&unread, &g(1), ChatFacts { unread: true, ..DM }));

        let quiet = ChatFolder { all_dms: true, ..folder("quiet") };
        assert!(!in_folder(&quiet, &g(1), ChatFacts { muted: true, ..DM }), "muted chats need show_muted");
        let noisy = ChatFolder { show_muted: true, ..quiet };
        assert!(in_folder(&noisy, &g(1), ChatFacts { muted: true, ..DM }));
    }

    #[test]
    fn tabs_follow_signals_order() {
        let mut org = ChatOrganisation::default();
        assert!(folder_tabs(&org).is_empty());
        org.folders.push(ChatFolder { all: true, position: 1, ..folder("a") });
        assert!(folder_tabs(&org).is_empty(), "no tabs with only All");
        org.folders.push(ChatFolder { position: 2, ..folder("work") });
        org.folders.push(ChatFolder { position: 0, ..folder("family") });
        let names: Vec<String> = folder_tabs(&org).into_iter().map(|t| t.1).collect();
        assert_eq!(names, ["family", "All", "work"], "All goes where Signal put it");
        org.folders.retain(|f| !f.all);
        let ids: Vec<String> = folder_tabs(&org).into_iter().map(|t| t.0).collect();
        assert_eq!(ids, [ALL, "family", "work"], "without Signal's record, All comes first");
    }

    fn chat(n: u8, kind: &str, last: u64) -> ChannelView {
        ChannelView { id: g(n).to_base64(), group: g(n).to_base64(), name: format!("c{n}"), kind: kind.into(), last_activity: last, ..Default::default() }
    }

    #[test]
    fn pinned_first_then_newest() {
        let mut v = vec![chat(1, "dm", 10), chat(2, "group", 30), chat(3, "dm", 20), chat(4, "dm", 5)];
        order(&mut v, &[g(4), g(1)]);
        let names: Vec<&str> = v.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["c4", "c1", "c2", "c3"]);
    }

    #[test]
    fn home_lists_folders_archive_and_hides_when_asked() {
        let mut state = ChatsState::default();
        state.set_org(ChatOrganisation {
            folders: vec![ChatFolder { all_groups: true, position: 1, ..folder("groups") }, ChatFolder { all: true, ..folder("x") }],
            pinned: vec![g(3)],
            chats: [(g(4), ChatMarks { archived: true, ..Default::default() })].into(),
            ..Default::default()
        });
        let mut chats = vec![chat(1, "dm", 50), chat(2, "group", 40), chat(3, "group", 10), chat(4, "dm", 60)];
        chats[3].archived = true;
        chats[1].unread = 2;
        let v = home_view(&state, chats.clone(), ALL, false, None, |_| false);
        assert_eq!(v.folders.iter().map(|f| (f.name.as_str(), f.unread)).collect::<Vec<_>>(), [("All", 1), ("groups", 1)]);
        assert_eq!(v.chats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["c3", "c1", "c2"], "pinned first");
        assert_eq!(v.archived.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["c4"]);

        let v = home_view(&state, chats.clone(), "groups", false, None, |_| false);
        assert_eq!(v.folder, "groups");
        assert_eq!(v.chats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["c3", "c2"]);
        let v = home_view(&state, chats.clone(), "gone", false, None, |_| false);
        assert_eq!((v.folder.as_str(), v.chats.len()), (ALL, 3), "a folder that's gone shows All");

        state.hide_plain = true;
        let v = home_view(&state, chats.clone(), ALL, false, None, |_| false);
        assert!(v.hidden && v.chats.is_empty() && v.archived.is_empty() && v.folders.is_empty());
        assert_eq!(v.hidden_count, 4);
        assert_eq!(v.hidden_line, "4 plain Signal chats are hidden and muted.");
        let v = home_view(&state, chats, ALL, true, None, |_| false);
        assert!(!v.hidden && v.hide_plain && v.chats.len() == 3, "shown when asked");
        assert_eq!(v.hidden_line, "", "nothing hidden");
    }

    #[test]
    fn marked_unread_until_read_here() {
        let mut s = ChatsState::default();
        let marked = ChatOrganisation { chats: [(g(1), ChatMarks { marked_unread: true, ..Default::default() })].into(), ..Default::default() };
        assert!(s.set_org(marked.clone()));
        assert!(s.marked_unread(&g(1)));
        assert!(s.read_here(&g(1)));
        assert!(!s.marked_unread(&g(1)), "read here: the mark stops showing");
        assert!(!s.set_org(marked.clone()), "Signal still says so; nothing new");
        assert!(!s.marked_unread(&g(1)));
        assert!(s.set_org(ChatOrganisation::default()));
        assert!(s.set_org(marked));
        assert!(s.marked_unread(&g(1)), "marked again in Signal: shows again");
        assert!(!s.read_here(&g(2)));
    }
}
