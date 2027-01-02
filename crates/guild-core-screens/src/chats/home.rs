//! Home's list as it's drawn: its folder, its order, or its one line.

use super::*;
use crate::views::{ChannelView, FolderTab, HomeView};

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
        archived_label: crate::tr!("Archived chats ({count})", count = archived.len()),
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
        0 => crate::tr!("Plain Signal chats are hidden and muted.").into(),
        n => crate::tr_n!(n, "1 plain Signal chat is hidden and muted.", "{n} plain Signal chats are hidden and muted."),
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
}
