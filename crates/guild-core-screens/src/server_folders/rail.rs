//! The rail as the apps draw it, and a folder's menu, words and settings.

use super::*;
use std::collections::BTreeSet;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};

/// Discord's: a folder nobody gave a colour.
pub const DEFAULT_COLOR: u32 = 0x5865F2;

/// The colours to pick from: the roles'.
pub const COLORS: [u32; 9] = crate::manifest::ROLE_COLORS;

/// The rail, but for Home, which is always first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum RailItem {
    Server { id: String },
    Folder(FolderView),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderView {
    pub id: String,
    /// As its settings have it: "" for none given.
    pub name: String,
    /// What it's called: its name, or its servers'.
    pub title: String,
    pub color: u32,
    /// Open here: not shared with our other devices, as Discord's isn't.
    pub open: bool,
    /// In order; the first four's icons are its own while it's closed.
    pub servers: Vec<String>,
    /// Something unread in one that isn't muted.
    pub unread: bool,
    /// Its servers' added up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<crate::views::Badge>,
    /// How a screen reader says it ([`spoken`]).
    #[serde(default)]
    pub spoken: String,
}

/// "Owls, Cooks, Night Shift", as Discord calls one without a name.
pub fn title(name: &str, servers: &[&str]) -> String {
    if name.is_empty() {
        lang::commas(servers)
    } else {
        name.into()
    }
}

/// How a screen reader says one: "Work, folder, 3 servers, closed".
pub fn spoken(f: &FolderView) -> String {
    lang::said([
        f.title.clone(),
        tr!("folder", in "what a screen reader says of a folder of servers, after its name").into(),
        tr_n!(n = f.servers.len(), "1 server", "{n} servers"),
        if f.open { tr!("open", in "what a screen reader says of a folder of servers") } else { tr!("closed", in "what a screen reader says of a folder of servers") }.into(),
        match (&f.badge, f.unread) {
            (Some(b), _) => crate::spoken::badge(b),
            (None, true) => crate::spoken::UNREAD.to_string(),
            _ => String::new(),
        },
    ])
}

pub const FOLDER_SETTINGS: Word = word!("Folder Settings", in "a menu, and the title of what it opens: a folder of servers");
pub const FOLDER_NAME: Word = word!("Folder Name", in "over the box for the name of a folder of servers");
pub const FOLDER_COLOR: Word = word!("Folder Color", in "over the colors a folder of servers can have");
pub const MARK_READ: Word = word!("Mark Folder As Read", in "a menu: a folder of servers");
pub const REMOVE: Word = word!("Remove Folder", in "a menu: a folder of servers; the servers stay");
pub const ADD_TO: Word = word!("Add to Folder", in "a server's menu: a folder of servers");
pub const NEW: Word = word!("New Folder", in "a server's menu: makes a folder of servers");
pub const TAKE_OUT: Word = word!("Remove from Folder", in "a server's menu: a folder of servers");
pub const MOVE_UP: Word = word!("Move Up");
pub const MOVE_DOWN: Word = word!("Move Down");
pub const SAVE: Word = word!("Done", in "a button: keeps what was changed about a folder of servers");

/// A menu's row: an `op` to give back, or one of the kinds with something
/// of their own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuRow {
    pub kind: RowKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<Op>,
    /// Add to Folder's: which.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<MenuRow>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub danger: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Op,
    MarkRead,
    Settings,
    /// Opens `rows`.
    Into,
}

/// Folder Settings, as it opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub title: String,
    pub name_label: String,
    pub name: String,
    /// In the empty box: what it's called without a name.
    pub hint: String,
    pub max_name: usize,
    pub color_label: String,
    pub color: Option<u32>,
    /// To pick from: the first is what one without a colour has.
    pub colors: Vec<u32>,
    pub save: String,
}

pub fn settings(f: &Folder, servers: &[&str]) -> Settings {
    let own = f.color.is.filter(|c| *c != DEFAULT_COLOR && !COLORS.contains(c));
    Settings {
        title: FOLDER_SETTINGS.text().into(),
        name_label: FOLDER_NAME.text().into(),
        name: f.name.is.clone(),
        hint: title("", servers),
        max_name: MAX_NAME,
        color_label: FOLDER_COLOR.text().into(),
        color: f.color.is,
        colors: std::iter::once(DEFAULT_COLOR).chain(own).chain(COLORS.into_iter().filter(|c| *c != DEFAULT_COLOR)).collect(),
        save: SAVE.text().into(),
    }
}

/// What dropping `item` here would do, `y` of the way down `target` (0 its
/// top, 1 its bottom): None where it can't go. The middle of a server or a
/// folder is on it, for a server from outside; its edges are beside it. An
/// open folder has its servers under its tile, so what's let go low on the
/// tile goes in, and the apps have a place for "after the folder" below
/// them all: there `y` is over 1.
pub fn side(rail: &[RailItem], item: &Item, target: &Item, y: f32) -> Option<Side> {
    let around = |s: &Item| {
        rail.iter().find_map(|r| match (r, s) {
            (RailItem::Folder(f), Item::Server(s)) if f.servers.contains(s) => Some(&f.id),
            _ => None,
        })
    };
    let open = |t: &Item| rail.iter().any(|r| matches!((r, t), (RailItem::Folder(f), Item::Folder(t)) if f.id == *t && f.open));
    let half = if y < 0.5 { Side::Before } else { Side::After };
    match (item, target) {
        (a, b) if a == b => None,
        _ if y > 1. => Some(Side::After),
        (Item::Server(_), t) if open(t) => Some(if y < 0.25 { Side::Before } else { Side::On }),
        (Item::Folder(_), t) if open(t) => Some(half).filter(|h| *h == Side::Before),
        // Into a folder, at that place in it.
        (Item::Server(_), Item::Server(_)) if around(target).is_some() => Some(half),
        (Item::Folder(_), Item::Server(_)) if around(target).is_some() => None,
        (Item::Server(_), _) if (0.25..0.75).contains(&y) => Some(Side::On),
        _ => Some(half),
    }
}

fn does(label: &str, op: Op) -> MenuRow {
    MenuRow { kind: RowKind::Op, label: label.into(), op: Some(op), rows: vec![], danger: false }
}

/// The part of `item`'s menu that arranges it: all that dragging does, for
/// whoever doesn't drag. `rail` with every folder's title in it.
pub fn menu(rail: &[RailItem], item: &Item) -> Vec<MenuRow> {
    let tops: Vec<Item> = rail.iter().map(|r| match r { RailItem::Server { id } => Item::Server(id.clone()), RailItem::Folder(f) => Item::Folder(f.id.clone()) }).collect();
    let folders: Vec<&FolderView> = rail.iter().filter_map(|r| match r { RailItem::Folder(f) => Some(f), _ => None }).collect();
    let around = match item {
        Item::Server(s) => folders.iter().find(|f| f.servers.contains(s)).copied(),
        Item::Folder(_) => None,
    };
    let list = match around {
        Some(f) => f.servers.iter().cloned().map(Item::Server).collect(),
        None => tops,
    };
    let Some(at) = list.iter().position(|i| i == item) else { return vec![] };
    let mut out = vec![];
    match item {
        Item::Folder(id) => {
            if folders.iter().any(|f| f.id == *id && (f.unread || f.badge.is_some())) {
                out.push(MenuRow { kind: RowKind::MarkRead, label: MARK_READ.text().into(), op: None, rows: vec![], danger: false });
            }
            out.push(MenuRow { kind: RowKind::Settings, label: FOLDER_SETTINGS.text().into(), op: None, rows: vec![], danger: false });
        }
        Item::Server(s) => {
            let into = folders.iter().filter(|f| around.is_none_or(|a| a.id != f.id)).map(|f| does(&f.title, Op::Put { server: s.clone(), folder: f.id.clone() }));
            let rows = std::iter::once(does(NEW.text(), Op::NewFolder { server: s.clone() })).chain(into).collect();
            out.push(MenuRow { kind: RowKind::Into, label: ADD_TO.text().into(), op: None, rows, danger: false });
            if around.is_some() {
                out.push(does(TAKE_OUT.text(), Op::TakeOut { server: s.clone() }));
            }
        }
    }
    if at > 0 {
        out.push(does(MOVE_UP.text(), Op::Step { item: item.clone(), up: true }));
    }
    if at + 1 < list.len() {
        out.push(does(MOVE_DOWN.text(), Op::Step { item: item.clone(), up: false }));
    }
    if let Item::Folder(id) = item {
        out.push(MenuRow { danger: true, ..does(REMOVE.text(), Op::Remove { folder: id.clone() }) });
    }
    out
}

/// The servers a set of rows holds, top to bottom.
pub fn flat(rows: &[Row]) -> Vec<&String> {
    rows.iter()
        .flat_map(|r| match r {
            Row::Server(s) => std::slice::from_ref(s),
            Row::Folder { servers, .. } => servers.as_slice(),
        })
        .collect()
}

/// `open` without folders that are gone.
pub fn still_open(open: &BTreeSet<String>, rows: &[Row]) -> BTreeSet<String> {
    rows.iter().filter_map(|r| match r { Row::Folder { id, .. } if open.contains(id) => Some(id.clone()), _ => None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    fn s(id: &str) -> Item {
        Item::Server(id.into())
    }

    #[test]
    fn menus_do_what_dragging_does() {
        let folder = |id: &str, servers: &[&str], unread| RailItem::Folder(FolderView { id: id.into(), title: id.to_uppercase(), servers: here(servers), unread, ..Default::default() });
        let rail = [RailItem::Server { id: "a".into() }, folder("f", &["b", "c"], true), folder("g", &["d"], false)];
        let labels = |i: Item| menu(&rail, &i).iter().map(|r| r.label.clone()).collect::<Vec<_>>();
        assert_eq!(labels(s("a")), [ADD_TO.text(), MOVE_DOWN.text()]);
        assert_eq!(labels(s("b")), [ADD_TO.text(), TAKE_OUT.text(), MOVE_DOWN.text()]);
        assert_eq!(labels(s("d")), [ADD_TO.text(), TAKE_OUT.text()]);
        assert_eq!(labels(Item::Folder("f".into())), [MARK_READ.text(), FOLDER_SETTINGS.text(), MOVE_UP.text(), MOVE_DOWN.text(), REMOVE.text()]);
        assert_eq!(labels(Item::Folder("g".into())), [FOLDER_SETTINGS.text(), MOVE_UP.text(), REMOVE.text()]);
        assert!(menu(&rail, &s("gone")).is_empty());
        let into: Vec<_> = menu(&rail, &s("b"))[0].rows.iter().map(|r| r.label.clone()).collect();
        assert_eq!(into, [NEW.text(), "G"], "not the one it's in");
        let r = menu(&rail, &Item::Folder("f".into())).pop().unwrap();
        assert!(r.danger && r.op == Some(Op::Remove { folder: "f".into() }));
        assert_eq!(serde_json::to_value(Op::Step { item: s("a"), up: true }).unwrap(), serde_json::json!({"op": "step", "item": {"server": "a"}, "up": true}));
    }

    #[test]
    fn where_a_drop_lands() {
        let rail = [RailItem::Server { id: "a".into() }, RailItem::Folder(FolderView { id: "f".into(), servers: here(&["b", "c"]), ..Default::default() })];
        let f = || Item::Folder("f".into());
        let at = |i: Item, t: Item, y| side(&rail, &i, &t, y);
        assert_eq!([0.1, 0.5, 0.9].map(|y| at(s("b"), s("a"), y)), [Some(Side::Before), Some(Side::On), Some(Side::After)]);
        assert_eq!([0.1, 0.5, 0.9].map(|y| at(s("a"), f(), y)), [Some(Side::Before), Some(Side::On), Some(Side::After)]);
        assert_eq!([0.4, 0.6].map(|y| at(s("a"), s("b"), y)), [Some(Side::Before), Some(Side::After)]);
        assert_eq!([0.4, 0.6].map(|y| at(f(), s("a"), y)), [Some(Side::Before), Some(Side::After)]);
        assert_eq!((at(f(), s("b"), 0.5), at(f(), f(), 0.5), at(s("a"), s("a"), 0.1)), (None, None, None));

        // Open, what's under its tile is its own servers, and below them all
        // is after it, for one of its own too.
        let folder = |id: &str, open, servers: &[&str]| RailItem::Folder(FolderView { id: id.into(), open, servers: here(servers), ..Default::default() });
        let rail = [RailItem::Server { id: "a".into() }, folder("g", false, &["d"]), folder("f", true, &["b", "c"])];
        let g = || Item::Folder("g".into());
        let at = |i: Item, t: Item, y| side(&rail, &i, &t, y);
        assert_eq!([0.1, 0.5, 0.9, 2.].map(|y| at(s("a"), f(), y)), [Some(Side::Before), Some(Side::On), Some(Side::On), Some(Side::After)]);
        assert_eq!([0.1, 0.9, 2.].map(|y| at(g(), f(), y)), [Some(Side::Before), None, Some(Side::After)]);
        assert_eq!((at(s("c"), f(), 2.), at(f(), f(), 2.)), (Some(Side::After), None));
    }

    #[test]
    fn what_theyre_called() {
        assert_eq!(title("", &["Owls", "Cooks"]), "Owls, Cooks");
        assert_eq!(title("Work", &["Owls"]), "Work");
        let f = FolderView { title: "Work".into(), servers: here(&["a", "b"]), ..Default::default() };
        assert_eq!(spoken(&f), "Work, folder, 2 servers, closed");
        let f = FolderView { open: true, unread: true, servers: here(&["a"]), badge: crate::views::Badge::for_server(false, 0, 3), ..f };
        assert_eq!(spoken(&f), "Work, folder, 1 server, open, 3 mentions");
        let set = settings(&Folder { color: Said { is: Some(0x123456), ..Default::default() }, ..Default::default() }, &["Owls", "Cooks"]);
        assert_eq!((set.hint.as_str(), set.name.as_str(), &set.colors[..2]), ("Owls, Cooks", "", &[DEFAULT_COLOR, 0x123456][..]));
        assert_eq!(set.colors.len(), COLORS.len() + 1);
    }
}
