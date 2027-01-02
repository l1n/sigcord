//! The order of our servers, and the folders they're in (see DESIGN.md,
//! Server folders): a personal arrangement no other member sees, shared
//! among our own devices. Pure: `engine/server_folders.rs` keeps it, and
//! `client/server_folders.rs` sends it round.
//!
//! Two devices may change it at once, offline even, and must end up the
//! same whatever reaches whom first. So it's made of small facts (where a
//! server is; what a folder is called, its colour, where it is), each with
//! when and by which device it was said, and the last word on each wins
//! ([`Layout::merge`]). A place in an order is a string between its
//! neighbours' ([`between`]), so moving one thing says nothing of the rest.

use crate::lang::Word;
use crate::word;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;


/// When a fact was said, and by which of our devices. Later than any it
/// had seen, whatever the clock says, so a change made knowing another
/// always beats it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Stamp {
    pub at: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}

/// A fact: the last one said wins; said at once by the same device (which
/// doesn't happen), the greater, so that everyone picks the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Said<T> {
    #[serde(flatten)]
    pub stamp: Stamp,
    pub is: T,
}

impl<T: Ord + Clone> Said<T> {
    pub fn merge(&mut self, other: &Said<T>) {
        if other > self {
            *self = other.clone();
        }
    }
}

/// Where a server is: in a folder or not, and its place there. An empty
/// `pos` is no place yet: a new server, first of all.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Place {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pos: String,
}

/// A folder, whose servers say they're in it. One nobody's in shows
/// nowhere; it's kept all the same, as another device may just have put a
/// server in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    #[serde(default)]
    pub name: Said<String>,
    #[serde(default)]
    pub color: Said<Option<u32>>,
    #[serde(default)]
    pub pos: Said<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default)]
    pub servers: BTreeMap<String, Said<Place>>,
    #[serde(default)]
    pub folders: BTreeMap<String, Folder>,
}

/// A server or a folder on the rail.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    Server(String),
    Folder(String),
}

/// Where something dragged is dropped on another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Before,
    After,
    /// On it: a server on a server makes a folder of the two, on a folder
    /// goes in it.
    On,
}

/// Something done to the arrangement. The menus' rows carry these, so an
/// app gives back what it was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Op {
    Drop { item: Item, side: Side, target: Item },
    /// A folder of its own, where it is.
    NewFolder { server: String },
    /// Into a folder, last.
    Put { server: String, folder: String },
    /// Out of its folder, after it.
    TakeOut { server: String },
    /// One place up or down, among what it's among.
    Step { item: Item, up: bool },
    /// What it's called ("" for its servers' names) and its colour.
    Style { folder: String, name: String, color: Option<u32> },
    /// Its servers take its place.
    Remove { folder: String },
}

/// What's on the rail, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Server(String),
    Folder { id: String, name: String, color: Option<u32>, servers: Vec<String> },
}

impl Row {
    pub fn item(&self) -> Item {
        match self {
            Row::Server(s) => Item::Server(s.clone()),
            Row::Folder { id, .. } => Item::Folder(id.clone()),
        }
    }
}

/// The longest name a folder takes, as Discord's.
pub const MAX_NAME: usize = 32;

pub const NESTED: Word = word!("A folder can't go inside another.", in "a folder of servers");
pub const GONE: Word = word!("That server or folder isn't there any more.");

// ---------------------------------------------------------------- places

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// Places longer than this are made short again, all of a list's at once.
const LONG: usize = 40;

fn digit(b: u8) -> usize {
    DIGITS.iter().position(|d| *d == b).unwrap_or(0)
}

/// A place after `a` and before `b` (none: the very start, the very end),
/// where `a` is before `b`. As fractions: "V" is a half, and there's
/// always one between two, as none ends in a 0.
pub fn between(a: &str, b: Option<&str>) -> String {
    fn mid(a: &[u8], b: Option<&[u8]>, out: &mut Vec<u8>) {
        if let Some(b) = b {
            let same = b.iter().enumerate().take_while(|(i, d)| a.get(*i).unwrap_or(&b'0') == *d).count();
            if same > 0 && same < b.len() {
                out.extend_from_slice(&b[..same]);
                return mid(a.get(same..).unwrap_or(&[]), Some(&b[same..]), out);
            }
        }
        let (lo, hi) = (a.first().map_or(0, |d| digit(*d)), b.and_then(|b| b.first()).map_or(DIGITS.len(), |d| digit(*d)));
        if hi > lo + 1 {
            out.push(DIGITS[(lo + hi) / 2]);
        } else if let Some(b) = b.filter(|b| b.len() > 1 && hi > lo) {
            out.push(b[0]);
        } else {
            out.push(DIGITS[lo]);
            mid(a.get(1..).unwrap_or(&[]), None, out);
        }
    }
    let mut out = vec![];
    mid(a.as_bytes(), b.map(str::as_bytes), &mut out);
    String::from_utf8(out).unwrap_or_default()
}

/// `n` places between them, in order, as short as can be.
fn spread(a: &str, b: Option<&str>, n: usize) -> Vec<String> {
    if n == 0 {
        return vec![];
    }
    let m = between(a, b);
    let mut out = spread(a, Some(&m), n / 2);
    let after = spread(&m, b, n - 1 - n / 2);
    out.push(m);
    out.extend(after);
    out
}

// ---------------------------------------------------------------- layout

impl Layout {
    /// Take in what another of our devices has: the last word on
    /// everything. In any order, any number of times, all end the same.
    /// Whether that changed anything.
    pub fn merge(&mut self, other: &Layout) -> bool {
        let before = self.clone();
        for (id, p) in &other.servers {
            self.servers.entry(id.clone()).or_default().merge(p);
        }
        for (id, f) in &other.folders {
            let mine = self.folders.entry(id.clone()).or_default();
            mine.name.merge(&f.name);
            mine.color.merge(&f.color);
            mine.pos.merge(&f.pos);
        }
        *self != before
    }

    pub fn is_empty(&self) -> bool {
        self.servers.is_empty() && self.folders.is_empty()
    }

    fn place(&self, server: &str) -> Option<&Place> {
        self.servers.get(server).map(|s| &s.is).filter(|p| !p.pos.is_empty())
    }

    /// The folder it's in, if we know of one.
    pub fn folder_of(&self, server: &str) -> Option<&str> {
        self.place(server)?.folder.as_deref().filter(|f| self.folders.contains_key(*f))
    }

    /// The rail for the servers we're in (`here`, as they'd be with nothing
    /// arranged: by name). New ones come first, as on Discord. A server
    /// we're not in isn't there, nor a folder with none.
    pub fn rows(&self, here: &[String]) -> Vec<Row> {
        let mut inside: BTreeMap<&str, Vec<(&str, &String)>> = BTreeMap::new();
        let mut new = vec![];
        let mut placed: Vec<(&str, Row)> = vec![];
        for id in here {
            match (self.place(id), self.folder_of(id)) {
                (Some(p), Some(f)) => inside.entry(f).or_default().push((&p.pos, id)),
                // A folder nobody has told us of: beside the new ones.
                (Some(p), None) if p.folder.is_none() => placed.push((&p.pos, Row::Server(id.clone()))),
                _ => new.push(Row::Server(id.clone())),
            }
        }
        for (id, mut servers) in inside {
            servers.sort();
            let f = &self.folders[id];
            placed.push((&f.pos.is, Row::Folder { id: id.into(), name: f.name.is.clone(), color: f.color.is, servers: servers.into_iter().map(|(_, s)| s.clone()).collect() }));
        }
        placed.sort_by(|(a, x), (b, y)| (a, x.item()).cmp(&(b, y.item())));
        new.into_iter().chain(placed.into_iter().map(|(_, r)| r)).collect()
    }

    /// We're no longer in `server`: it's out of its folder, and would come
    /// back as a new one. Every device that hears says the very same, so
    /// they agree without another word.
    pub fn forget(&mut self, server: &str) -> bool {
        let Some(s) = self.servers.get_mut(server).filter(|s| s.is != Place::default()) else { return false };
        *s = Said { stamp: Stamp { at: s.stamp.at + 1, by: String::new() }, is: Place::default() };
        true
    }

    /// Do `op`, as device `by` at `now`, with the servers we're in as for
    /// [`Self::rows`]. The folder it made, if it did. A refusal changes
    /// nothing.
    pub fn apply(&mut self, op: &Op, here: &[String], now: u64, by: &str) -> Result<Option<String>, &'static str> {
        let newest = self.servers.values().map(|s| s.stamp.at).chain(self.folders.values().flat_map(|f| [f.name.stamp.at, f.color.stamp.at, f.pos.stamp.at])).max().unwrap_or(0);
        let mut hand = Hand { l: self.clone(), here, stamp: Stamp { at: now.max(newest + 1), by: by.into() } };
        let made = hand.run(op)?;
        *self = hand.l;
        Ok(made)
    }

    /// Whether what came over the wire is something we could have made:
    /// nothing else is taken in (our own devices' only, but a newer
    /// version's may hold what we don't know).
    fn sane(&self) -> bool {
        let short = |s: &str| s.len() <= 100;
        // Room to come after it, whatever its clock said.
        let when = |s: &Stamp| s.at < 1 << 60 && short(&s.by);
        let pos = |s: &str| s.len() <= 4 * LONG && s.bytes().all(|b| DIGITS.contains(&b)) && !s.ends_with('0');
        self.servers.iter().all(|(id, s)| short(id) && when(&s.stamp) && pos(&s.is.pos) && s.is.folder.as_deref().is_none_or(short))
            && self.folders.iter().all(|(id, f)| short(id) && [&f.name.stamp, &f.color.stamp, &f.pos.stamp].into_iter().all(when) && pos(&f.pos.is) && f.name.is.chars().count() <= MAX_NAME)
    }
}

/// The layout while something's done to it.
struct Hand<'a> {
    l: Layout,
    here: &'a [String],
    stamp: Stamp,
}

impl Hand<'_> {
    /// What's in `folder`, or on the rail itself.
    fn list(&self, folder: Option<&str>) -> Vec<Item> {
        let rows = self.l.rows(self.here);
        match folder {
            None => rows.iter().map(Row::item).collect(),
            Some(f) => rows
                .into_iter()
                .find_map(|r| match r {
                    Row::Folder { id, servers, .. } if id == f => Some(servers),
                    _ => None,
                })
                .unwrap_or_default()
                .into_iter()
                .map(Item::Server)
                .collect(),
        }
    }

    fn pos(&self, i: &Item) -> &str {
        match i {
            Item::Server(s) => self.l.servers.get(s).map_or("", |s| &s.is.pos),
            Item::Folder(f) => self.l.folders.get(f).map_or("", |f| &f.pos.is),
        }
    }

    fn put(&mut self, i: &Item, folder: Option<&str>, pos: String, stamp: Stamp) {
        match i {
            Item::Server(s) => {
                self.l.servers.insert(s.clone(), Said { stamp, is: Place { folder: folder.map(Into::into), pos } });
            }
            Item::Folder(f) => self.l.folders.entry(f.clone()).or_default().pos = Said { stamp, is: pos },
        }
    }

    /// The rail's new servers get the places they have, or what's put
    /// between them would have none to go by. Said as weakly as can be: a
    /// device that moved one meanwhile knows better.
    fn settle(&mut self) {
        let list = self.list(None);
        let new: Vec<Item> = list.iter().take_while(|i| self.unplaced(i)).cloned().collect();
        let first = list.get(new.len()).map(|i| self.pos(i).to_string());
        for (i, pos) in new.iter().zip(spread("", first.as_deref(), new.len())) {
            let at = match i {
                Item::Server(s) => self.l.servers.get(s).map_or(1, |s| s.stamp.at + 1),
                Item::Folder(_) => 1,
            };
            self.put(i, None, pos, Stamp { at, by: String::new() });
        }
    }

    fn unplaced(&self, i: &Item) -> bool {
        match i {
            Item::Server(s) => self.l.place(s).is_none_or(|p| p.folder.is_some()),
            Item::Folder(_) => self.pos(i).is_empty(),
        }
    }

    /// Put `i` at `index` of `folder`'s list (or the rail's), counted
    /// without it.
    fn insert(&mut self, i: &Item, folder: Option<&str>, index: usize) {
        let others: Vec<Item> = self.list(folder).into_iter().filter(|x| x != i).collect();
        let index = index.min(others.len());
        for again in [false, true] {
            if again {
                // Two landed in one place (two devices at once), or it got
                // crowded: everyone here gets a new one.
                for (x, pos) in others.iter().zip(spread("", None, others.len())) {
                    self.put(x, folder, pos, self.stamp.clone());
                }
            }
            let before = index.checked_sub(1).map_or("", |n| self.pos(&others[n]));
            let after = others.get(index).map(|x| self.pos(x));
            if after.is_some_and(|b| before >= b) {
                continue;
            }
            let pos = between(before, after);
            if pos.len() <= LONG || again {
                self.put(i, folder, pos, self.stamp.clone());
                return;
            }
        }
    }

    fn index(&self, i: &Item, folder: Option<&str>) -> Option<usize> {
        self.list(folder).iter().position(|x| x == i)
    }

    fn there(&self, i: &Item) -> Result<(), &'static str> {
        let known = match i {
            Item::Server(s) => self.here.contains(s),
            Item::Folder(_) => self.index(i, None).is_some(),
        };
        known.then_some(()).ok_or(GONE.text())
    }

    /// The folder `i` is in.
    fn around(&self, i: &Item) -> Option<String> {
        match i {
            Item::Server(s) => self.l.folder_of(s).map(Into::into),
            Item::Folder(_) => None,
        }
    }

    /// A new folder where `at` (on the rail) is, with it in.
    fn folder(&mut self, at: &str) -> String {
        // Named by what makes it, so nothing here is left to chance (the
        // stamp is ours alone).
        let id = format!("{:x}-{}", self.stamp.at, self.stamp.by);
        let pos = self.pos(&Item::Server(at.into())).to_string();
        let f = Folder { name: Said { stamp: self.stamp.clone(), is: String::new() }, color: Said { stamp: self.stamp.clone(), is: None }, pos: Said { stamp: self.stamp.clone(), is: pos } };
        self.l.folders.insert(id.clone(), f);
        self.put(&Item::Server(at.into()), Some(&id), between("", None), self.stamp.clone());
        id
    }

    fn run(&mut self, op: &Op) -> Result<Option<String>, &'static str> {
        self.settle();
        match op {
            Op::Drop { item, side, target } => {
                self.there(item)?;
                self.there(target)?;
                if item == target {
                    return Ok(None);
                }
                let into = match (target, side) {
                    (Item::Folder(f), Side::On) => Some((f.clone(), usize::MAX)),
                    (Item::Server(_), _) => match self.around(target) {
                        Some(f) => {
                            let at = self.list(Some(&f)).into_iter().filter(|x| x != item).position(|x| x == *target).ok_or(GONE.text())?;
                            Some((f, at + usize::from(*side != Side::Before)))
                        }
                        None => None,
                    },
                    _ => None,
                };
                if let Some((f, at)) = into {
                    if !matches!(item, Item::Server(_)) {
                        // On itself, or beside what it holds.
                        return if *item == Item::Folder(f) { Ok(None) } else { Err(NESTED.text()) };
                    }
                    self.insert(item, Some(&f), at);
                    return Ok(None);
                }
                if *side == Side::On {
                    let (Item::Server(s), Item::Server(_)) = (target, item) else { return Err(NESTED.text()) };
                    let id = self.folder(s);
                    self.insert(item, Some(&id), 1);
                    return Ok(Some(id));
                }
                let at = self.list(None).into_iter().filter(|x| x != item).position(|x| x == *target).ok_or(GONE.text())?;
                self.insert(item, None, at + usize::from(*side == Side::After));
            }
            Op::NewFolder { server } => {
                let i = Item::Server(server.clone());
                self.there(&i)?;
                if self.around(&i).is_some() {
                    self.run(&Op::TakeOut { server: server.clone() })?;
                }
                return Ok(Some(self.folder(server)));
            }
            Op::Put { server, folder } => {
                self.there(&Item::Server(server.clone()))?;
                self.there(&Item::Folder(folder.clone()))?;
                self.insert(&Item::Server(server.clone()), Some(folder), usize::MAX);
            }
            Op::TakeOut { server } => {
                let i = Item::Server(server.clone());
                self.there(&i)?;
                let Some(f) = self.around(&i) else { return Ok(None) };
                let after = self.index(&Item::Folder(f), None).ok_or(GONE.text())?;
                self.insert(&i, None, after + 1);
            }
            Op::Step { item, up } => {
                self.there(item)?;
                let folder = self.around(item);
                let at = self.index(item, folder.as_deref()).ok_or(GONE.text())?;
                let last = self.list(folder.as_deref()).len() - 1;
                if (*up && at == 0) || (!*up && at == last) {
                    return Ok(None);
                }
                self.insert(item, folder.as_deref(), if *up { at - 1 } else { at + 1 });
            }
            Op::Style { folder, name, color } => {
                self.there(&Item::Folder(folder.clone()))?;
                let name: String = name.trim().chars().take(MAX_NAME).collect();
                let f = self.l.folders.get_mut(folder).ok_or(GONE.text())?;
                if f.name.is != name {
                    f.name = Said { stamp: self.stamp.clone(), is: name };
                }
                if f.color.is != *color {
                    f.color = Said { stamp: self.stamp.clone(), is: *color };
                }
            }
            Op::Remove { folder } => {
                let i = Item::Folder(folder.clone());
                self.there(&i)?;
                let servers = self.list(Some(folder));
                // Each goes just before the folder, which is gone once
                // it's empty.
                for s in &servers {
                    let at = self.index(&i, None).unwrap_or(usize::MAX);
                    self.insert(s, None, at);
                }
            }
        }
        Ok(None)
    }
}

// ------------------------------------------------------ between our devices

/// How this payload begins (`backend::APP_PAYLOAD_MAGICS`).
pub const MAGIC: &[u8; 6] = b"sgfld1";

/// All we know each time, packed: a fact that didn't get through comes with
/// the next, a device that hears less than it knows answers with the rest,
/// and it's small (300 servers in 30 folders are well within
/// [`crate::backend::MAX_APP_PAYLOAD`]). Padded as the friend map's are, so that its size
/// doesn't tell the one from the other.
pub fn encode(l: &Layout) -> Vec<u8> {
    let mut packed = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
    let _ = serde_json::to_writer(&mut packed, l);
    let packed = packed.finish().unwrap_or_default();
    let mut out = [&MAGIC[..], &(packed.len() as u32).to_be_bytes(), &packed].concat();
    match crate::backend::PAYLOAD_SIZES.iter().find(|b| **b >= out.len()) {
        Some(b) => out.resize(*b, 0),
        None => tracing::warn!("server folders: too much to tell our other devices ({} bytes)", out.len()),
    }
    out
}

pub fn is_folders(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// None if it isn't one, or holds what we'd never have made.
pub fn decode(bytes: &[u8]) -> Option<Layout> {
    use std::io::Read;
    let (len, rest) = bytes.strip_prefix(MAGIC.as_slice())?.split_first_chunk::<4>()?;
    let packed = rest.get(..u32::from_be_bytes(*len) as usize)?;
    let mut json = vec![];
    flate2::read::DeflateDecoder::new(packed).take(4 << 20).read_to_end(&mut json).ok()?;
    serde_json::from_slice::<Layout>(&json).ok().filter(Layout::sane)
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

    /// "a [b c] d": a folder in brackets.
    fn drawn(l: &Layout, on: &[String]) -> String {
        l.rows(on)
            .iter()
            .map(|r| match r {
                Row::Server(s) => s.clone(),
                Row::Folder { servers, .. } => format!("[{}]", servers.join(" ")),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    struct Desk {
        l: Layout,
        on: Vec<String>,
        by: &'static str,
        now: u64,
    }

    impl Desk {
        fn new(on: &[&str], by: &'static str) -> Desk {
            Desk { l: Layout::default(), on: here(on), by, now: 1_000 }
        }

        fn does(&mut self, op: Op) -> Option<String> {
            self.now += 1;
            self.l.apply(&op, &self.on, self.now, self.by).unwrap()
        }

        fn drops(&mut self, item: &str, side: Side, target: &str) -> Option<String> {
            self.does(Op::Drop { item: s(item), side, target: s(target) })
        }

        fn is(&self, want: &str) {
            assert_eq!(drawn(&self.l, &self.on), want);
        }
    }

    #[test]
    fn a_place_between_any_two() {
        assert_eq!(between("", None), "V");
        for (a, b) in [("", "1"), ("", "01"), ("V", "W"), ("V", "V1"), ("Vz", "W"), ("z", "z1"), ("zz", "zzz"), ("1", "2"), ("", "0001"), ("A", "A01")] {
            let m = between(a, Some(b));
            assert!(a < m.as_str() && m.as_str() < b, "{a} < {m} < {b}");
            assert!(!m.ends_with('0'), "{m}");
        }
        let mut last = String::new();
        for _ in 0..500 {
            let next = between(&last, None);
            assert!(next > last && !next.ends_with('0'));
            last = next;
        }
        let many = spread("", Some("1"), 100);
        assert!(many.windows(2).all(|w| w[0] < w[1]) && many.iter().all(|p| p.len() < 5 && p.as_str() < "1"));
    }

    #[test]
    fn dragging_makes_folders_and_orders() {
        let mut d = Desk::new(&["a", "b", "c", "d", "e"], "mac");
        d.is("a b c d e");
        d.drops("d", Side::Before, "b");
        d.is("a d b c e");
        let f = d.drops("e", Side::On, "a").expect("a folder");
        d.is("[a e] d b c");
        // Onto the folder, and beside one that's in it.
        d.does(Op::Drop { item: s("c"), side: Side::On, target: Item::Folder(f.clone()) });
        d.is("[a e c] d b");
        d.drops("b", Side::Before, "e");
        d.is("[a b e c] d");
        d.drops("c", Side::Before, "a");
        d.is("[c a b e] d");
        // Out again, past the folder; and the folder itself moves.
        d.drops("a", Side::After, "d");
        d.is("[c b e] d a");
        d.does(Op::Drop { item: Item::Folder(f.clone()), side: Side::After, target: s("d") });
        d.is("d [c b e] a");
        d.does(Op::Drop { item: s("a"), side: Side::Before, target: Item::Folder(f.clone()) });
        d.is("d a [c b e]");
        // Not one in another.
        let g = d.drops("a", Side::On, "d").unwrap();
        d.is("[d a] [c b e]");
        let l = d.l.clone();
        for (item, target) in [(Item::Folder(g.clone()), Item::Folder(f.clone())), (Item::Folder(g.clone()), s("b"))] {
            assert_eq!(d.l.apply(&Op::Drop { item, side: Side::On, target }, &d.on, 9_999, "mac"), Err(NESTED.text()));
        }
        assert_eq!(d.l.apply(&Op::Drop { item: s("x"), side: Side::On, target: s("a") }, &d.on, 9_999, "mac"), Err(GONE.text()));
        assert_eq!(d.l, l, "a refusal changes nothing");
        // The last one out takes the folder along.
        d.does(Op::TakeOut { server: "a".into() });
        d.does(Op::TakeOut { server: "d".into() });
        d.is("d a [c b e]");
        assert_eq!(d.l.rows(&d.on).len(), 3);
    }

    #[test]
    fn without_dragging() {
        let mut d = Desk::new(&["a", "b", "c", "d"], "mac");
        let f = d.does(Op::NewFolder { server: "b".into() }).unwrap();
        d.is("a [b] c d");
        d.does(Op::Put { server: "d".into(), folder: f.clone() });
        d.is("a [b d] c");
        d.does(Op::Step { item: s("d"), up: true });
        d.is("a [d b] c");
        d.does(Op::Step { item: s("d"), up: true });
        d.is("a [d b] c");
        d.does(Op::Step { item: Item::Folder(f.clone()), up: false });
        d.is("a c [d b]");
        d.does(Op::Step { item: s("c"), up: true });
        d.is("c a [d b]");
        d.does(Op::NewFolder { server: "d".into() });
        d.is("c a [b] [d]");
        d.does(Op::Put { server: "d".into(), folder: f.clone() });
        d.does(Op::Step { item: Item::Folder(f.clone()), up: true });
        d.is("c [b d] a");
        d.does(Op::Remove { folder: f });
        d.is("c b d a");
    }

    #[test]
    fn new_servers_come_first_and_left_ones_go() {
        let mut d = Desk::new(&["b", "c", "d"], "mac");
        // Nothing arranged: by name, a new one too.
        d.on = here(&["a", "b", "c", "d"]);
        d.is("a b c d");
        let f = d.drops("c", Side::On, "b").unwrap();
        d.on = here(&["a", "b", "bb", "c", "d"]);
        d.is("bb a [b c] d");
        // Left: out of its folder, and in again it's new.
        assert!(d.l.forget("c") && !d.l.forget("c") && !d.l.forget("never"));
        d.is("bb c a [b] d");
        d.on = here(&["a", "d"]);
        assert!(d.l.forget("b"));
        d.is("a d");
        assert!(d.l.folders.contains_key(&f), "known still, as another device may be filling it");
        d.on = here(&["a", "b", "d"]);
        d.is("b a d");
    }

    #[test]
    fn two_devices_at_once() {
        let on = ["a", "b", "c", "d"];
        let (mut mac, mut phone) = (Desk::new(&on, "mac"), Desk::new(&on, "phone"));
        // Each arranges something the other hasn't heard of.
        let f = mac.drops("b", Side::On, "a").unwrap();
        phone.now = 5_000;
        phone.drops("d", Side::Before, "a");
        let (m, p) = (mac.l.clone(), phone.l.clone());
        assert!(mac.l.merge(&p) && phone.l.merge(&m));
        assert_eq!(mac.l, phone.l);
        mac.is("d [a b] c");
        // Its name from one, its colour from the other: both stay.
        mac.does(Op::Style { folder: f.clone(), name: " Work ".into(), color: None });
        phone.does(Op::Style { folder: f.clone(), name: String::new(), color: Some(0x2ECC71) });
        let (m, p) = (mac.l.clone(), phone.l.clone());
        mac.l.merge(&p);
        phone.l.merge(&m);
        assert_eq!(mac.l, phone.l);
        assert!(matches!(&mac.l.rows(&mac.on)[1], Row::Folder { name, color: Some(0x2ECC71), .. } if name == "Work"));
        // One removes it as the other puts a server in: it's there, with
        // that one in it.
        mac.does(Op::Remove { folder: f.clone() });
        phone.does(Op::Put { server: "c".into(), folder: f.clone() });
        let (m, p) = (mac.l.clone(), phone.l.clone());
        mac.l.merge(&p);
        phone.l.merge(&m);
        assert_eq!(mac.l, phone.l);
        assert_eq!(drawn(&mac.l, &mac.on).matches('[').count(), 1);
        assert!(drawn(&mac.l, &mac.on).contains("[c]"));
        // A change made knowing the other's wins, though our clock is behind.
        mac.now = 0;
        mac.drops("c", Side::Before, "d");
        let m = mac.l.clone();
        phone.l.merge(&m);
        assert_eq!(mac.l, phone.l);
        assert!(!phone.l.merge(&m), "nothing new");
    }

    #[test]
    fn it_goes_round_whole() {
        let mut d = Desk::new(&["a", "b"], "mac");
        let f = d.drops("b", Side::On, "a").unwrap();
        d.does(Op::Style { folder: f, name: "Été".into(), color: Some(1) });
        let bytes = encode(&d.l);
        assert_eq!(bytes.len(), 512);
        assert!(is_folders(&bytes) && crate::backend::is_app_payload(&bytes));
        assert_eq!(decode(&bytes), Some(d.l.clone()));
        assert_eq!(decode(b"sgfld1 what"), None);
        assert_eq!(decode(b"sgloc1"), None);
        assert_eq!(decode(&encode(&Layout::default())), Some(Layout::default()));
        let mut odd = d.l.clone();
        odd.servers.get_mut("a").unwrap().is.pos = "no spaces".into();
        assert_eq!(decode(&encode(&odd)), None);
        let mut odd = d.l;
        odd.servers.get_mut("a").unwrap().stamp.at = u64::MAX;
        assert_eq!(decode(&encode(&odd)), None);
        // Three hundred servers in thirty folders, and as many left.
        let ids: Vec<String> = (0..600).map(|i| format!("{:032x}", (i as u128 + 1).wrapping_mul(0x9E3779B97F4A7C15F39CC0605CEDC835))).collect();
        let mut big = Layout::default();
        for (i, id) in ids.iter().enumerate() {
            let op = if i % 10 == 0 { Op::NewFolder { server: id.clone() } } else { Op::Drop { item: Item::Server(id.clone()), side: Side::On, target: Item::Server(ids[i / 10 * 10].clone()) } };
            big.apply(&op, &ids[..=i], i as u64, "0123456789abcdef").unwrap();
        }
        assert_eq!(big.rows(&ids).len(), 60);
        let bytes = encode(&big);
        assert!(crate::backend::is_app_payload(&bytes) && decode(&bytes) == Some(big));
    }

}
