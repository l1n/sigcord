//! What's around the map (`friend_map/extras.rs`), for the apps.

use super::*;
use fm::closeness::{ClosestView, DAYS};
use fm::explored::{Cells, ExploredView, Recap};
use fm::listening::{ListeningView, Playing};
use fm::widget::Widget;

/// Which days we had to do with each friend on the map, from the 1:1
/// chats, once in a while. Called from the map's clock, with the map
/// locked: the engine is only tried, as it's always locked first.
pub(super) fn days(c: &Client, m: &mut FriendMap, now: u64) {
    if !m.state.enabled || !m.closest_due(now) {
        return;
    }
    let Ok(e) = c.inner.engine.try_lock() else { return };
    let from = now.saturating_sub(DAYS * 86_400_000);
    let friends: BTreeSet<Aci> = m.state.heard.keys().chain(m.state.shares.keys()).cloned().collect();
    let all = friends
        .into_iter()
        .map(|a| {
            let d = e.days_with(&a, from);
            (a, d)
        })
        .collect();
    m.set_days(&all, now);
}

impl Client {
    /// `f` with the map and a name for everyone on it.
    fn map_with<T>(&self, f: impl FnOnce(&FriendMap, u64, &dyn Fn(&Aci) -> String) -> T) -> T {
        let e = self.inner.engine.lock().unwrap();
        let m = self.inner.map.map.lock().unwrap();
        f(&m, now_ms(), &|a| e.display_name(a, None))
    }

    /// Where we've been, and whom we compare it with.
    pub fn map_explored(&self) -> ExploredView {
        let mut v = self.map_with(|m, now, name| m.explored_view(now, name));
        v.compare.me = Some(self.me());
        v
    }

    /// Explored squares in a box of zoom-`z` tiles.
    pub fn map_explored_cells(&self, z: u8, x0: u32, y0: u32, x1: u32, y1: u32) -> Cells {
        self.inner.map.map.lock().unwrap().explored_cells(z, x0, y0, x1, y1)
    }

    /// A month to look back on.
    pub fn map_recap(&self, month: u32) -> Option<Recap> {
        self.inner.map.map.lock().unwrap().recap(month)
    }

    /// The phone's UTC offset (seconds), so that months are its own.
    pub fn map_set_offset(&self, offset: i32) {
        self.inner.map.map.lock().unwrap().set_offset(offset);
    }

    pub async fn map_compare(&self, friend: &Aci, on: bool) {
        let outs = self.inner.map.map.lock().unwrap().compare_with(friend, on, now_ms());
        self.map_run(outs).await;
        self.map_save_soon();
    }

    pub fn map_closest(&self) -> ClosestView {
        self.map_with(|m, _, name| m.closest_view(name))
    }

    pub fn map_set_closest(&self, on: bool) {
        self.inner.map.map.lock().unwrap().set_closest(on);
        let _ = self.inner.map.events.send(MapEvent::Changed);
    }

    pub fn map_listening(&self) -> ListeningView {
        self.map_with(|m, now, name| m.listening_view(now, name))
    }

    pub async fn map_listen_with(&self, friend: &Aci, on: bool) {
        let outs = self.inner.map.map.lock().unwrap().listen_with(friend, on, now_ms());
        self.map_run(outs).await;
        self.map_save_soon();
    }

    /// Whether to look at what the phone is playing at all.
    pub fn map_listening_wanted(&self) -> bool {
        self.inner.map.map.lock().unwrap().listening_wanted()
    }

    /// What the phone's music app says is playing (None: nothing).
    pub async fn map_playing(&self, p: Option<Playing>) {
        let outs = self.inner.map.map.lock().unwrap().playing(p, now_ms());
        self.map_run(outs).await;
    }

    /// The demo's past (`extras_demo.rs`).
    pub(crate) fn map_past(&self, f: impl FnOnce(&mut FriendMap)) {
        f(&mut self.inner.map.map.lock().unwrap());
    }

    /// What the home screen's widgets show.
    pub fn map_widget(&self) -> Widget {
        let v = self.map_view();
        self.inner.map.map.lock().unwrap().widget(&v, now_ms())
    }
}
