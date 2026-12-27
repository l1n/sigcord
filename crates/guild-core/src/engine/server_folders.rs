//! Our servers' order and folders (see DESIGN.md, Server folders): kept
//! with the rest of our state, so in backups too, each fact with its own
//! stamp ([`Layout`]). The client sends it to our other devices.

use super::*;
use crate::server_folders::{self as folders, FolderView, Item, Layout, MenuRow, Op, RailItem, Row, Settings, Side};

/// How long till a device with something arranged asks the others again,
/// though it has had no reason to: a message one of them never got (Signal
/// drops them after a month and a half) is made up for within a week.
const ASK_AGAIN_MS: u64 = 7 * 24 * 3600 * 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Arranged {
    #[serde(default)]
    layout: Layout,
    /// Folders open here. Each device has its own, as Discord's do.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    open: BTreeSet<String>,
    /// Our other devices haven't been told what we know.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    untold: bool,
    /// The install that last told them, and when. Another (a restored
    /// backup), or none (just linked): it asks, by telling them what it has.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    told_by: String,
    #[serde(default)]
    told_at: u64,
}

impl Arranged {
    pub fn is_empty(&self) -> bool {
        *self == Arranged::default()
    }
}

impl Engine {
    /// The servers we're in, as they'd be with nothing arranged.
    fn servers_by_name(&self) -> Vec<String> {
        let mut v: Vec<(String, String)> = self.servers.values().filter(|s| s.manifest.is_member(&self.me)).map(|s| (s.manifest.name.to_lowercase(), s.manifest.server_id.0.clone())).collect();
        v.sort();
        v.into_iter().map(|(_, id)| id).collect()
    }

    /// `v` (by name) in our order: a folder's servers where it is.
    pub(super) fn arrange_views(&self, v: &mut [ServerView]) {
        if self.arranged.layout.is_empty() {
            return;
        }
        let rows = self.arranged.layout.rows(&v.iter().map(|s| s.id.clone()).collect::<Vec<_>>());
        let at: HashMap<&String, usize> = folders::flat(&rows).into_iter().enumerate().map(|(i, s)| (s, i)).collect();
        v.sort_by_key(|s| at.get(&s.id).copied());
    }

    /// The rail below Home, folders and all.
    pub fn rail(&self) -> Vec<RailItem> {
        let views: HashMap<String, ServerView> = self.servers_view().into_iter().map(|s| (s.id.clone(), s)).collect();
        let rows = self.arranged.layout.rows(&self.servers_by_name());
        rows.into_iter()
            .map(|r| match r {
                Row::Server(id) => RailItem::Server { id },
                Row::Folder { id, name, color, servers } => {
                    let of: Vec<&ServerView> = servers.iter().filter_map(|s| views.get(s)).collect();
                    let title = folders::title(&name, &of.iter().map(|s| s.name.as_str()).collect::<Vec<_>>());
                    let mut f = FolderView {
                        open: self.arranged.open.contains(&id),
                        unread: of.iter().any(|s| s.unread > 0),
                        badge: Badge::for_server(false, 0, of.iter().map(|s| s.mentions).sum()),
                        color: color.unwrap_or(folders::DEFAULT_COLOR),
                        id,
                        name,
                        title,
                        servers,
                        spoken: String::new(),
                    };
                    f.spoken = folders::spoken(&f);
                    RailItem::Folder(f)
                }
            })
            .collect()
    }

    pub fn rail_menu(&self, item: &Item) -> Vec<MenuRow> {
        folders::menu(&self.rail(), item)
    }

    /// See [`folders::side`].
    pub fn drop_side(&self, item: &Item, target: &Item, y: f32) -> Option<Side> {
        folders::side(&self.rail(), item, target, y)
    }

    pub fn folder_settings(&self, id: &str) -> Option<Settings> {
        let f = self.arranged.layout.folders.get(id)?;
        self.arranged.layout.rows(&self.servers_by_name()).iter().find_map(|r| match r {
            Row::Folder { id: i, servers, .. } if i == id => {
                let names: Vec<&str> = servers.iter().filter_map(|s| self.servers.get(&ServerId(s.clone()))).map(|s| s.manifest.name.as_str()).collect();
                Some(folders::settings(f, &names))
            }
            _ => None,
        })
    }

    /// The servers in a folder.
    pub fn folder_servers(&self, id: &str) -> Vec<String> {
        let rows = self.arranged.layout.rows(&self.servers_by_name());
        rows.into_iter().find_map(|r| match r { Row::Folder { id: i, servers, .. } if i == id => Some(servers), _ => None }).unwrap_or_default()
    }

    /// Do `op`: the folder it made, if it did, and whether anything moved.
    pub(crate) fn arrange(&mut self, op: &Op) -> Result<(Option<String>, bool), &'static str> {
        let here = self.servers_by_name();
        let mut l = self.arranged.layout.clone();
        let before = l.rows(&here);
        let made = l.apply(op, &here, self.wall(), self.device.as_deref().unwrap_or_default())?;
        let after = l.rows(&here);
        // Dropped where it was: nothing to say, here or to anyone.
        if after == before {
            return Ok((None, false));
        }
        self.arranged.open = folders::still_open(&self.arranged.open, &after);
        self.arranged.layout = l;
        self.arranged.untold = true;
        self.state_dirty = true;
        Ok((made, true))
    }

    /// Open or close a folder, here. Whether that changed it.
    pub fn open_folder(&mut self, id: &str, open: bool) -> bool {
        let changed = if open { !self.folder_servers(id).is_empty() && self.arranged.open.insert(id.into()) } else { self.arranged.open.remove(id) };
        self.state_dirty |= changed;
        changed
    }

    /// We're out of `sid`, or it's deleted.
    pub(super) fn forget_place(&mut self, sid: &ServerId) {
        self.state_dirty |= self.arranged.layout.forget(&sid.0);
    }

    pub(super) fn forget_place_if_out(&mut self, sid: &ServerId) {
        if self.servers.get(sid).is_some_and(|s| !s.manifest.is_member(&self.me)) {
            self.forget_place(sid);
        }
    }

    // ------------------------------------------------ our other devices

    /// What to tell our other devices now, if anything.
    pub(crate) fn folders_to_tell(&self) -> Option<Layout> {
        let a = &self.arranged;
        let ask = a.told_by != self.device.as_deref().unwrap_or_default() || (!a.layout.is_empty() && self.wall().saturating_sub(a.told_at) > ASK_AGAIN_MS);
        (a.untold || ask).then(|| a.layout.clone())
    }

    /// They've been told `told`, or can't be. What changed meanwhile waits.
    pub(crate) fn folders_told(&mut self, told: &Layout) {
        let (by, at) = (self.device.clone().unwrap_or_default(), self.wall());
        let a = &mut self.arranged;
        a.untold &= a.layout != *told;
        (a.told_by, a.told_at) = (by, at);
        self.state_dirty = true;
    }

    /// Linked again: what they said meanwhile never came.
    pub(crate) fn ask_folders(&mut self) {
        self.arranged.told_by.clear();
        self.state_dirty = true;
    }

    /// What another of our devices knows. It hears back whatever it
    /// didn't: ours is then the more, so that ends.
    pub(crate) fn folders_heard(&mut self, theirs: &Layout) -> Vec<Change> {
        let changed = self.arranged.layout.merge(theirs);
        if self.arranged.layout != *theirs {
            self.arranged.untold = true;
            self.state_dirty = true;
        } else {
            // It knows all we do.
            self.state_dirty |= changed || self.arranged.untold;
            self.arranged.untold = false;
        }
        if changed { vec![Change::Servers] } else { vec![] }
    }
}
