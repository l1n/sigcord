//! Chat colours and wallpapers (docs/design/chat-colours.md): what's
//! chosen is kept with the rest of our state, so in backups too, and the
//! photos in the store. A photo goes when nothing uses it, and a choice
//! when its chat, channel or server does.

use super::*;
use crate::chat_style::ink::{self, Look, Theme};
use crate::chat_style::page::{Names, Page};
use crate::chat_style::photo::{About, Copies};
use crate::chat_style::{FromSignal, Place, Styles};

#[derive(Default)]
pub(super) struct Photos {
    /// Those not in the store: this session's, and all of them without one.
    held: HashMap<String, Arc<Copies>>,
    /// To write at the next flush, and to delete (`None`).
    changed: BTreeMap<String, Option<Arc<Copies>>>,
}

impl Photos {
    pub(super) fn ops(&mut self) -> Vec<StoreOp> {
        std::mem::take(&mut self.changed).into_iter().map(|(id, copies)| StoreOp::Wallpaper { id, copies }).collect()
    }
}

impl Engine {
    pub fn styles(&self) -> &Styles {
        &self.styles
    }

    /// A place and what's outside it, nearest first; all chats go without
    /// saying.
    pub(crate) fn style_chain(&self, place: &Place) -> Vec<Place> {
        let server = match place {
            Place::Chat(g) => self.locate(g).map(|(s, _)| Place::Server(s.manifest.server_id.clone())),
            _ => None,
        };
        std::iter::once(place.clone()).chain(server).collect()
    }

    pub fn chat_look(&self, place: &Place, theme: &Theme) -> Look {
        ink::look(&self.styles.worn(&self.style_chain(place)), theme)
    }

    pub fn style_page(&self, place: &Place, theme: &Theme) -> Page {
        let server = |s: &ServerId| self.servers.get(s).map(|s| s.manifest.name.clone()).unwrap_or_default();
        let chain = self.style_chain(place);
        let around = chain.iter().find_map(|p| if let Place::Server(s) = p { Some(server(s)) } else { None }).unwrap_or_default();
        let name = match place {
            Place::All => String::new(),
            Place::Server(_) => around.clone(),
            Place::Chat(g) => match self.locate(g) {
                Some((_, Some(c))) => format!("#{}", c.name),
                _ => self.place_title(g),
            },
        };
        let me = self.display_name(&self.me, None);
        self.styles.page(&chain, theme, &Names { me: &me, place: &name, server: &around })
    }

    /// Change what's chosen; `f` gets the chain outside `place`. The change
    /// to tell, if there was one.
    pub fn restyle<T>(&mut self, place: &Place, f: impl FnOnce(&mut Styles, &[Place]) -> T) -> (T, Vec<Change>) {
        let was = self.styles.clone();
        let outer = self.style_chain(place).split_off(1);
        let out = f(&mut self.styles, &outer);
        let changed = self.styles != was;
        self.styles_changed(changed);
        (out, if changed { vec![Change::ChatStyle] } else { vec![] })
    }

    /// A photo for `place`, made ready (chat_style/photo.rs).
    pub fn set_wallpaper_photo(&mut self, place: &Place, copies: Copies, about: About, blur: bool) -> Vec<Change> {
        let (id, copies) = (uuid::Uuid::new_v4().simple().to_string(), Arc::new(copies));
        self.photos.held.insert(id.clone(), copies.clone());
        self.photos.changed.insert(id.clone(), Some(copies));
        self.restyle(place, |s, _| s.set_photo(place, id, about, blur)).1
    }

    /// A photo's bytes while they aren't in the store.
    pub(crate) fn held_wallpaper(&self, id: &str) -> Option<Arc<Copies>> {
        self.photos.held.get(id).cloned()
    }

    fn styles_changed(&mut self, changed: bool) {
        for id in self.styles.take_unused() {
            self.photos.held.remove(&id);
            self.photos.changed.insert(id, None);
        }
        self.state_dirty |= changed;
    }

    /// These are gone from here.
    pub(super) fn forget_styles(&mut self, gone: &[Place]) {
        let changed = self.styles.forget(gone);
        self.styles_changed(changed);
    }

    /// `sid`'s manifest changed from `old`: channels that are no more, or
    /// all of it if we're out.
    pub(super) fn styles_after(&mut self, sid: &ServerId, old: &Manifest) {
        let Some(now) = self.servers.get(sid).map(|s| &s.manifest) else { return };
        let out = !now.is_member(&self.me);
        let mut gone: Vec<Place> = old.channels.iter().map(|c| c.group.id).filter(|g| out || now.channel_by_group(g).is_none()).map(Place::Chat).collect();
        if out {
            gone.push(Place::Server(sid.clone()));
        }
        self.forget_styles(&gone);
    }

    /// The store has these photos. One nothing uses (the app died between
    /// two writes) goes; a place whose photo isn't there has none.
    pub(super) fn settle_wallpapers(&mut self, have: BTreeSet<String>) {
        let held: Vec<String> = self.photos.held.keys().cloned().collect();
        let known = have.iter().cloned().chain(held).collect();
        self.state_dirty |= self.styles.only_photos(&known);
        for id in have.into_iter().filter(|id| !self.styles.photos().contains_key(id)) {
            self.photos.changed.insert(id, None);
        }
    }

    pub(super) fn signals_styles(&mut self, s: FromSignal) -> Vec<Change> {
        self.restyle(&Place::All, |ours, _| ours.take_signals(s)).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_style::{Color, Paper, Reset};
    use crate::ids::dm_group;
    use crate::store::Store;

    fn aci(n: u8) -> Aci {
        Aci(format!("a0000000-0000-4000-8000-0000000000{n:02x}"))
    }

    fn copies(n: u8) -> Copies {
        Copies { plain: vec![n; 40], blurred: vec![n; 4] }
    }

    fn stored() -> (Engine, Arc<Store>) {
        let mut e = Engine::new(aci(1));
        let s = Arc::new(Store::in_memory().unwrap());
        e.attach_store(s.clone(), Limits::default());
        (e, s)
    }

    fn flush(e: &mut Engine, s: &Store) {
        s.write(&e.take_outbox(), true).unwrap();
    }

    #[test]
    fn a_photo_is_written_and_goes_with_its_chat() {
        let (mut e, s) = stored();
        let dm = Place::Chat(dm_group(&aci(2)).unwrap());
        assert_eq!(e.set_wallpaper_photo(&dm, copies(7), About::default(), false), [Change::ChatStyle]);
        let id = e.styles().photos().keys().next().unwrap().clone();
        assert!(e.held_wallpaper(&id).is_some(), "before it's written");
        flush(&mut e, &s);
        assert_eq!((s.wallpaper(&id, false), s.wallpaper(&id, true)), (Some(vec![7; 40]), Some(vec![7; 4])));
        assert_eq!(s.usage().unwrap().loose, 44, "counted in Manage storage");

        // Delete Chat.
        e.delete_chat(&dm_group(&aci(2)).unwrap());
        flush(&mut e, &s);
        assert!(e.styles().is_empty() && s.wallpapers().unwrap().is_empty());
        assert!(e.held_wallpaper(&id).is_none());
    }

    #[test]
    fn one_nothing_uses_is_deleted_at_the_next_start_and_a_lost_one_is_forgotten() {
        let (mut e, s) = stored();
        e.set_wallpaper_photo(&Place::All, copies(1), About::default(), false);
        flush(&mut e, &s);
        // Never in the state: the app died before it was saved.
        s.write(&[StoreOp::Wallpaper { id: "stray".into(), copies: Some(Arc::new(copies(2))) }], true).unwrap();
        let mut again = Engine::new(aci(1));
        again.restore(e.snapshot());
        again.attach_store(s.clone(), Limits::default());
        flush(&mut again, &s);
        assert_eq!(s.wallpapers().unwrap().len(), 1);
        assert_eq!(again.styles(), e.styles());

        let mut lost = Engine::new(aci(1));
        lost.restore(e.snapshot());
        lost.attach_store(Arc::new(Store::in_memory().unwrap()), Limits::default());
        assert!(lost.styles().is_empty());
    }

    /// Without a store (the demo) it's in memory while it's used.
    #[test]
    fn without_a_store_its_held() {
        let mut e = Engine::new(aci(1));
        e.set_wallpaper_photo(&Place::All, copies(3), About::default(), true);
        let id = e.styles().photos().keys().next().unwrap().clone();
        assert_eq!(e.held_wallpaper(&id).unwrap().plain, [3; 40]);
        let (_, ch) = e.restyle(&Place::All, |s, outer| s.set_paper(&Place::All, outer, Paper::Preset { id: "sky".into() }));
        assert_eq!(ch, [Change::ChatStyle]);
        assert!(e.held_wallpaper(&id).is_none());
        let same = e.restyle(&Place::All, |s, _| s.set_color(&Place::All, Some(Color::Auto)));
        assert_eq!(same.1, [], "nothing changed");
        assert_eq!(e.restyle(&Place::All, |s, _| s.reset(&Place::All, Reset::AllWallpapers)).1.len(), 1);
        assert!(e.styles().is_empty());
    }

    /// Old saves have none, and a save has them.
    #[test]
    fn its_kept() {
        let mut e = Engine::new(aci(1));
        e.restyle(&Place::All, |s, _| s.set_color(&Place::All, Some(Color::Preset { id: "teal".into() })));
        assert!(e.take_state_dirty());
        let json = serde_json::to_value(e.snapshot()).unwrap();
        let mut back = Engine::new(aci(1));
        back.restore(serde_json::from_value(json.clone()).unwrap());
        assert_eq!(back.styles(), e.styles());
        let mut old = json;
        old.as_object_mut().unwrap().remove("styles").expect("saved by this name");
        back.restore(serde_json::from_value(old).unwrap());
        assert!(back.styles().is_empty());
    }
}
