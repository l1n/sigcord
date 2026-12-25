//! The friend map: friends who chose to share where they are, on an
//! OpenFreeMap map painted with GPUI paths. Off until turned on; nothing is
//! fetched or sent before. Core (guild_core::friend_map) decides what goes
//! to whom; this draws it and feeds it this computer's location: the Mac's
//! from CoreLocation, Linux's from GeoClue, Windows' from its location
//! service, each only a position or the reason there's none.

#[cfg(any(target_os = "linux", windows))]
mod battery;
mod camera;
#[cfg(all(target_os = "macos", feature = "presage"))]
mod location;
#[cfg(target_os = "linux")]
mod location_linux;
#[cfg(target_os = "linux")]
use location_linux as location;
#[cfg(windows)]
mod location_windows;
#[cfg(windows)]
use location_windows as location;
mod paint;
mod stickers;

use crate::app::{people_picker, GuildApp};
use crate::bridge::Rt;
use crate::theme as t;
use crate::twemoji as tw;
use camera::{Camera, Fling, Placed, Track};
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::friend_map::no_location::NoLocation;
use guild_core::friend_map::person::Pick;
use guild_core::friend_map::places::PlaceKind;
use guild_core::friend_map::stickers::At;
use guild_core::friend_map::trip::TripDest;
use guild_core::friend_map::words::{self, distance, eta};
use guild_core::friend_map::{FriendView, MapEvent, MapView, Person, Share, ShareMode, ShareView};
use guild_core::{Aci, Client};
use guild_map::{DrawList, Tiles};
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// The map is on screen (so a map that shares with nobody may still
/// follow us for our own pin and footprint).
static OPEN: AtomicBool = AtomicBool::new(false);
/// Made-up positions and recorded tiles: never the network or the GPS.
static DEMO: AtomicBool = AtomicBool::new(true);
static TILES: OnceLock<Arc<Tiles>> = OnceLock::new();

/// Disk space map tiles may take.
const TILE_CACHE: u64 = 200 << 20;
/// Tiles fetched at once.
const LOADS: usize = 6;
/// Where the demo opens: its friends are around the Marina.
const DEMO_HOME: (f64, f64) = (37.8020, -122.4460);

fn tiles() -> Arc<Tiles> {
    TILES
        .get_or_init(|| {
            let dir = (!DEMO.load(Ordering::SeqCst)).then(|| crate::places::cache_root().join("map-tiles"));
            Arc::new(Tiles::new(dir, TILE_CACHE))
        })
        .clone()
}

fn tiles_trouble() -> Option<guild_map::Trouble> {
    tiles().trouble()
}

/// Why this computer gives no location, while we'd send it: said where the
/// map says it's sent (Linux and Windows; the Mac's says nothing).
static WHY: std::sync::Mutex<Option<NoLocation>> = std::sync::Mutex::new(None);

/// Start with the main window: map moments as toasts (or notifications)
/// whether or not the map is open, and, with a real account, this
/// computer's location as the map asks for it.
pub fn start(app: Entity<GuildApp>, client: Client, rt: Rt, real: bool, cx: &mut App) {
    DEMO.store(!real, Ordering::SeqCst);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<MapEvent>();
    let mut sub = client.map_events();
    rt.spawn(async move {
        loop {
            match sub.recv().await {
                Ok(e) => {
                    if tx.send(e).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
    });
    let weak = app.downgrade();
    let c = client.clone();
    cx.spawn(async move |cx| {
        while let Some(e) = rx.recv().await {
            let Some((title, body)) = moment(&c, &e) else { continue };
            if weak.update(cx, |a, cx| a.map_toast(title, body, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    #[cfg(any(all(target_os = "macos", feature = "presage"), target_os = "linux", windows))]
    if real {
        follow(client, rt, cx);
    }
    #[cfg(not(any(all(target_os = "macos", feature = "presage"), target_os = "linux", windows)))]
    let _ = (client, rt, real);
}

/// A moment worth a toast, in core's words (the phone's notification's).
fn moment(c: &Client, e: &MapEvent) -> Option<(String, String)> {
    c.map_moment(e)
}

/// Feed the system's fixes to the map, capturing as much as it asks for.
#[cfg(any(all(target_os = "macos", feature = "presage"), target_os = "linux", windows))]
fn follow(client: Client, rt: Rt, cx: &mut App) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    // GeoClue is followed on the runtime.
    let _in_rt = rt.handle().enter();
    let Some(locator) = location::Locator::new(tx) else {
        tracing::info!("friend map: no CoreLocation on this Mac");
        return;
    };
    follow_with(client, &rt, locator, rx, cx);
}

#[cfg(any(all(target_os = "macos", feature = "presage"), target_os = "linux", windows))]
fn follow_with(client: Client, rt: &Rt, mut locator: location::Locator, mut fixes: tokio::sync::mpsc::UnboundedReceiver<guild_core::friend_map::Fix>, cx: &mut App) {
    let c = client.clone();
    rt.spawn(async move {
        while let Some(fix) = fixes.recv().await {
            c.map_fix(fix).await;
        }
    });
    cx.spawn(async move |cx| loop {
        let mut want = client.map_capture();
        if want == guild_core::friend_map::Capture::Foreground && !OPEN.load(Ordering::SeqCst) {
            want = guild_core::friend_map::Capture::Off;
        }
        locator.set(want);
        #[cfg(not(target_os = "macos"))]
        {
            *WHY.lock().unwrap_or_else(|e| e.into_inner()) = locator.why();
        }
        cx.background_executor().timer(Duration::from_secs(2)).await;
    })
    .detach();
}

pub fn open(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) -> Entity<MapScreen> {
    let client = app.read(cx).client.clone();
    let rt = app.read(cx).rt.clone();
    let place_name = cx.new(|cx| InputState::new(window, cx).placeholder("Name this place"));
    let weak = app.downgrade();
    let find_sticker = cx.new(|cx| InputState::new(window, cx).placeholder(guild_core::friend_map::stickers::editor(None).search));
    let find_person = cx.new(|cx| InputState::new(window, cx).placeholder(guild_core::friend_map::person::PICK_WORDS.search));
    let view = cx.new(|cx| MapScreen::new(client, rt, place_name, find_sticker, find_person, weak, cx));
    let v = view.clone();
    window.open_dialog(cx, move |d, _, _| d.title("Friend Map").w(px(1180.)).child(v.clone()));
    view
}

/// The map, at what we share with `who` (their menu's Share Location).
/// Off, it asks to be turned on first; sent from another of our devices, it
/// says so first.
pub fn open_share(app: Entity<GuildApp>, who: Aci, window: &mut Window, cx: &mut App) -> Entity<MapScreen> {
    let map = open(app, window, cx);
    map.update(cx, |s, cx| {
        s.share_with(&who, cx);
    });
    map
}

enum Slot {
    Loading,
    Ready(Arc<DrawList>),
    Failed(Instant),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Friends,
    Places,
    Footprint,
}

pub struct MapScreen {
    client: Client,
    rt: Rt,
    view: MapView,
    people: Vec<Person>,
    camera: Camera,
    /// The canvas's place in the window, from its last layout.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<Point<Pixels>>,
    moved: f64,
    track: Track,
    fling: Option<(Fling, Instant)>,
    started: Instant,
    slots: HashMap<(u8, u32, u32), Slot>,
    selected: Option<Aci>,
    /// A point right-clicked: save it, or set off there.
    picked: Option<(f64, f64)>,
    /// On My Way being set up: where to, and who to tell.
    trip_pick: Option<(TripDest, BTreeSet<Aci>)>,
    tab: Tab,
    /// Whose share settings are open.
    editing: Option<Pick>,
    /// They were just picked, not opened from the list: at its top.
    fresh: bool,
    /// Opened for sharing, or picking whom to: "You share with" comes
    /// first in the panel, scrolled to its top.
    share_first: bool,
    panel_scroll: ScrollHandle,
    /// "Share with someone…" is open, and whom its search finds.
    picks: Option<Vec<Pick>>,
    find_person: Entity<InputState>,
    fog: bool,
    centred: bool,
    photos: HashMap<String, Option<Arc<Image>>>,
    banner: Option<(String, Instant)>,
    place_name: Entity<InputState>,
    said: Option<(String, bool)>,
    /// The screenshots show the onboarding even though the demo is on.
    onboarding: bool,
    /// The app under the map: a group in common opens there.
    app: WeakEntity<GuildApp>,
    /// The selected friend's groups in common are listed, not just counted.
    in_common_open: bool,
    stickers: stickers::State,
}

impl MapScreen {
    fn new(client: Client, rt: Rt, place_name: Entity<InputState>, find_sticker: Entity<InputState>, find_person: Entity<InputState>, app: WeakEntity<GuildApp>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&find_sticker, |s, _, e: &gpui_kit::component::input::InputEvent, cx| {
            if matches!(e, gpui_kit::component::input::InputEvent::Change) {
                s.load_shelves(cx);
            }
        })
        .detach();
        cx.subscribe(&find_person, |s, _, e: &gpui_kit::component::input::InputEvent, cx| {
            if matches!(e, gpui_kit::component::input::InputEvent::Change) && s.picks.is_some() {
                s.find_people(cx);
            }
        })
        .detach();
        OPEN.store(true, Ordering::SeqCst);
        let view = client.map_view();
        let people = client.map_people();
        // Map changes reload the view; moments show as a banner here too.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<MapEvent>();
        let mut sub = client.map_events();
        rt.spawn(async move {
            loop {
                let e = match sub.recv().await {
                    Ok(e) => e,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => MapEvent::Changed,
                    Err(_) => break,
                };
                if tx.send(e).is_err() {
                    break;
                }
            }
        });
        let c = client.clone();
        cx.spawn(async move |this, cx| {
            while let Some(e) = rx.recv().await {
                let banner = moment(&c, &e).map(|(t, b)| format!("{t} · {b}"));
                if this
                    .update(cx, |s, cx| {
                        if let Some(b) = banner {
                            s.banner = Some((b, Instant::now()));
                        }
                        s.reload(cx)
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // Times ("2 min ago") and staleness move on by themselves.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if this.update(cx, |s, cx| s.reload(cx)).is_err() {
                break;
            }
        })
        .detach();
        let (lat, lon) = view
            .me
            .as_ref()
            .map(|m| (m.lat, m.lon))
            .or_else(|| view.friends.iter().find_map(|f| Some((f.lat?, f.lon?))))
            .unwrap_or(if DEMO.load(Ordering::SeqCst) { DEMO_HOME } else { (20.0, 0.0) });
        let zoom = if view.me.is_some() || DEMO.load(Ordering::SeqCst) { 15.0 } else { 2.0 };
        MapScreen {
            client,
            rt,
            view,
            people,
            camera: Camera { lat, lon, zoom },
            bounds: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            moved: 0.0,
            track: Track::default(),
            fling: None,
            started: Instant::now(),
            slots: HashMap::new(),
            selected: None,
            picked: None,
            trip_pick: None,
            tab: Tab::Friends,
            editing: None,
            fresh: false,
            share_first: false,
            panel_scroll: ScrollHandle::new(),
            picks: None,
            find_person,
            fog: false,
            centred: false,
            photos: HashMap::new(),
            banner: None,
            place_name,
            said: None,
            onboarding: false,
            app,
            in_common_open: false,
            stickers: stickers::State::new(find_sticker),
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.view = self.client.map_view();
        if self.banner.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(6)) {
            self.banner = None;
        }
        cx.notify();
    }

    fn run<T: Send + 'static>(&mut self, cx: &mut Context<Self>, f: impl std::future::Future<Output = Result<T, guild_core::ClientError>> + Send + 'static, ok: impl FnOnce(&mut Self, T) + 'static) {
        let h = self.rt.spawn(f);
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |s, cx| {
                match r {
                    Ok(Ok(v)) => ok(s, v),
                    Ok(Err(e)) => s.said = Some((e.to_string(), true)),
                    Err(_) => {}
                }
                s.reload(cx);
            });
        })
        .detach();
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    // ------------------------------------------------------------ actions

    fn enable(&mut self, on: bool, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.onboarding = false;
        self.run(cx, async move { c.map_enable(on).await; Ok(()) }, |_, _| {});
    }

    /// Send our location from this Mac (the phone stops), or stop.
    fn set_source(&mut self, on: bool, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_set_source(on).await; Ok(()) }, |_, _| {});
    }

    fn select(&mut self, who: Option<Aci>, cx: &mut Context<Self>) {
        if self.selected == who {
            return;
        }
        // Looking at a friend's pin makes them live while we look.
        let c = self.client.clone();
        let (old, new) = (self.selected.take(), who.clone());
        self.rt.spawn(async move {
            if let Some(o) = old {
                c.map_watch(&o, false).await;
            }
            if let Some(n) = new {
                c.map_watch(&n, true).await;
            }
        });
        self.selected = who;
        self.picked = None;
        self.stickers.close();
        self.in_common_open = false;
        cx.notify();
    }

    fn set_share(&mut self, who: Aci, share: Share, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_share(&who, share).await }, |s, _| s.said = None);
    }

    fn share_of(&self, who: &Aci) -> Share {
        self.view
            .shares
            .iter()
            .find(|s| &s.aci == who)
            .map(|s| Share { mode: ShareMode::parse(&s.mode), until: s.until, frozen: s.frozen, place_names: s.place_names, weather: s.weather })
            .unwrap_or_default()
    }

    fn buzz(&mut self, who: Aci, cx: &mut Context<Self>) {
        let c = self.client.clone();
        (self.said, self.banner) = (None, None);
        self.run(cx, async move { c.map_buzz(&who).await }, |s, said| s.banner = Some((said, Instant::now())));
    }

    /// Whom core finds for what's typed in "Share with someone…".
    fn find_people(&mut self, cx: &mut Context<Self>) {
        self.picks = Some(self.client.map_pick(self.find_person.read(cx).value().as_ref()));
        cx.notify();
    }

    fn sharing_first(&mut self) {
        self.share_first = true;
        self.panel_scroll.set_offset(point(px(0.), px(0.)));
    }

    /// Open `who`'s share settings, whether or not we share with them.
    fn share_with(&mut self, who: &Aci, cx: &mut Context<Self>) {
        let known = self.client.map_pick("").into_iter().find(|p| &p.aci == who);
        let p = known.unwrap_or_else(|| Pick { aci: who.clone(), name: self.client.display_name(who), detail: None, line: None });
        self.tab = Tab::Friends;
        (self.editing, self.fresh, self.picks) = (Some(p), true, None);
        self.sharing_first();
        cx.notify();
    }

    /// Buzz, beside someone we share with who has no card to have it on.
    fn buzz_beside(&self, i: usize, p: &ShareView, cx: &mut Context<Self>) -> Option<Div> {
        if !p.can_buzz {
            return None;
        }
        let (aci, name) = (p.aci.clone(), p.name.clone());
        let button = Button::new(("map-buzz-share", i)).xsmall().outline().label("Buzz").on_click(cx.listener(move |s, _, _, cx| {
            // Not the row under it, which opens the share's settings.
            cx.stop_propagation();
            s.buzz(aci.clone(), cx);
        }));
        Some(div().flex_none().debug_selector(move || format!("map-buzz-{name}")).child(button))
    }

    fn start_trip(&mut self, cx: &mut Context<Self>) {
        let Some((dest, to)) = self.trip_pick.take() else { return };
        let c = self.client.clone();
        self.run(cx, async move { c.map_start_trip(dest, to).await }, |_, _| {});
    }

    fn end_trip(&mut self, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_end_trip().await; Ok(()) }, |_, _| {});
    }

    fn save_place(&mut self, kind: PlaceKind, cx: &mut Context<Self>) {
        let Some((lat, lon)) = self.picked else { return };
        let typed = self.place_name.read(cx).value().trim().to_string();
        let name = match kind {
            PlaceKind::Home => "Home".to_string(),
            PlaceKind::Work => "Work".to_string(),
            PlaceKind::Custom if typed.is_empty() => {
                self.said = Some(("Give the place a name first.".into(), true));
                cx.notify();
                return;
            }
            PlaceKind::Custom => typed,
        };
        match self.client.map_add_place(&name, kind, lat, lon) {
            Ok(_) => {
                self.picked = None;
                self.said = Some((format!("Saved {name}."), false));
                self.tab = Tab::Places;
            }
            Err(e) => self.said = Some((e.to_string(), true)),
        }
        self.reload(cx);
    }

    // ------------------------------------------------------------ tiles

    fn request(&mut self, z: u8, x: u32, y: u32, cx: &mut Context<Self>) {
        if self.slots.values().filter(|s| matches!(s, Slot::Loading)).count() >= LOADS {
            return;
        }
        self.slots.insert((z, x, y), Slot::Loading);
        let (tiles, client, demo, h) = (tiles(), self.client.clone(), DEMO.load(Ordering::SeqCst), self.rt.handle().clone());
        let task = self.rt.handle().spawn_blocking(move || {
            if demo {
                tiles.draw_list(z, x, y, &guild_map::fixture_fetch)
            } else {
                #[cfg(target_arch = "wasm32")]
                let fetch = |_: &str, _: usize| -> Result<Vec<u8>, String> {
                    let _ = (&client, &h);
                    Err("not fetched in a browser yet".into())
                };
                #[cfg(not(target_arch = "wasm32"))]
                let fetch = |url: &str, max: usize| h.block_on(client.map_tile_get(url, max)).map_err(|e| e.to_string());
                tiles.draw_list(z, x, y, &fetch)
            }
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                let slot = match r {
                    Ok(Ok(d)) => Slot::Ready(Arc::new(d)),
                    _ => Slot::Failed(Instant::now()),
                };
                s.slots.insert((z, x, y), slot);
                if s.slots.len() > 400 {
                    s.slots.retain(|_, v| !matches!(v, Slot::Failed(_)));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ready(&self, z: u8, x: u32, y: u32) -> Option<Arc<DrawList>> {
        match self.slots.get(&(z, x, y)) {
            Some(Slot::Ready(d)) => Some(d.clone()),
            _ => None,
        }
    }

    /// What to paint for the view: each tile's list, or a stand-in (a
    /// loaded ancestor's part, or loaded children) until it arrives.
    fn scene_tiles(&mut self, w: f64, h: f64, cx: &mut Context<Self>) -> Vec<(Placed, Arc<DrawList>, Option<(f64, f64, f64)>)> {
        let mut out = vec![];
        for p in self.camera.tiles(w, h) {
            if let Some(d) = self.ready(p.z, p.x, p.y) {
                out.push((p, d, None));
                continue;
            }
            match self.slots.get(&(p.z, p.x, p.y)) {
                None => self.request(p.z, p.x, p.y, cx),
                // `Tiles` says when it's really asked for again.
                Some(Slot::Failed(at)) if at.elapsed() > Duration::from_secs(5) => self.request(p.z, p.x, p.y, cx),
                _ => {}
            }
            let ancestor = (1..=p.z.min(4)).find_map(|k| {
                let d = self.ready(p.z - k, p.x >> k, p.y >> k)?;
                let frac = 1.0 / (1u32 << k) as f64;
                let mask = (1u32 << k) - 1;
                Some((d, ((p.x & mask) as f64 * frac, (p.y & mask) as f64 * frac, frac)))
            });
            if let Some((d, part)) = ancestor {
                out.push((p, d, Some(part)));
            } else if p.z < guild_map::MAX_ZOOM {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    if let Some(d) = self.ready(p.z + 1, p.x * 2 + dx, p.y * 2 + dy) {
                        let s = p.size / 2.0;
                        out.push((Placed { z: p.z + 1, x: p.x * 2 + dx, y: p.y * 2 + dy, left: p.left + dx as f64 * s, top: p.top + dy as f64 * s, size: s }, d, None));
                    }
                }
            }
        }
        out
    }

    fn photo(&mut self, aci: &Aci, cx: &mut Context<Self>) -> Option<Arc<Image>> {
        if let Some(p) = self.photos.get(&aci.0) {
            return p.clone();
        }
        self.photos.insert(aci.0.clone(), None);
        let (c, who, key) = (self.client.clone(), aci.clone(), aci.0.clone());
        let h = self.rt.spawn(async move { c.avatar(&who).await });
        cx.spawn(async move |this, cx| {
            let bytes = h.await.ok().flatten();
            let image = bytes.and_then(|b| crate::media::image_format(&b).map(|f| Arc::new(Image::from_bytes(f, b.to_vec()))));
            if image.is_some() {
                let _ = this.update(cx, |s, cx| {
                    s.photos.insert(key, image);
                    cx.notify();
                });
            }
        })
        .detach();
        None
    }

    // ------------------------------------------------------------ input

    fn local(&self, p: Point<Pixels>) -> (f64, f64) {
        let b = self.bounds.get();
        (f64::from(p.x - b.origin.x), f64::from(p.y - b.origin.y))
    }

    fn size(&self) -> (f64, f64) {
        let b = self.bounds.get();
        (f64::from(b.size.width), f64::from(b.size.height))
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.fling = None;
        if e.click_count == 2 {
            let (x, y) = self.local(e.position);
            let (w, h) = self.size();
            self.camera.zoom_at(1.0, x, y, w, h);
            cx.notify();
            return;
        }
        self.drag = Some(e.position);
        self.moved = 0.0;
        self.track = Track::default();
        let (x, y) = self.local(e.position);
        self.track.push(x, y, self.now());
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.drag_sticker(e, cx) {
            return;
        }
        let Some(last) = self.drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let (dx, dy) = (f64::from(e.position.x - last.x), f64::from(e.position.y - last.y));
        self.camera.pan(dx, dy);
        self.moved += dx.abs() + dy.abs();
        self.drag = Some(e.position);
        let (x, y) = self.local(e.position);
        let now = self.now();
        self.track.push(x, y, now);
        cx.notify();
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.drop_sticker(cx) || self.drag.take().is_none() {
            return;
        }
        if self.moved < 4.0 {
            // A click on the map, not a drag: close what's open.
            self.select(None, cx);
            self.picked = None;
            self.stickers.close();
        } else {
            let f = self.track.fling(self.now());
            if f.vx.hypot(f.vy) > 50.0 {
                self.fling = Some((f, Instant::now()));
            }
        }
        cx.notify();
    }

    fn right_click(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let (x, y) = self.local(e.position);
        let (w, h) = self.size();
        self.picked = Some(self.camera.from_screen(x, y, w, h));
        self.select(None, cx);
        self.stickers.close();
        self.picked = Some(self.camera.from_screen(x, y, w, h));
        cx.notify();
    }

    fn scroll(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let (x, y) = self.local(e.position);
        let (w, h) = self.size();
        let d = e.delta.pixel_delta(px(16.));
        if e.delta.precise() && !e.modifiers.platform && !e.modifiers.control {
            // A trackpad's two fingers pan; pinching zooms (below).
            self.camera.pan(f64::from(d.x), f64::from(d.y));
        } else {
            self.camera.zoom_at(f64::from(d.y) / 120.0, x, y, w, h);
        }
        self.fling = None;
        cx.notify();
    }

    fn pinch(&mut self, e: &PinchEvent, cx: &mut Context<Self>) {
        let (x, y) = self.local(e.position);
        let (w, h) = self.size();
        self.camera.zoom_at((1.0 + e.delta as f64).max(0.1).log2(), x, y, w, h);
        cx.notify();
    }

    fn zoom_by(&mut self, dz: f64, cx: &mut Context<Self>) {
        let (w, h) = self.size();
        self.camera.zoom_at(dz, w / 2.0, h / 2.0, w, h);
        cx.notify();
    }

    fn centre_on(&mut self, lat: f64, lon: f64, cx: &mut Context<Self>) {
        self.camera.lat = lat;
        self.camera.lon = lon;
        self.camera.zoom = self.camera.zoom.max(14.0);
        self.fling = None;
        cx.notify();
    }

}

/// For the screenshots (`--screenshot`).
#[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
impl MapScreen {
    pub fn debug_onboarding(&mut self, on: bool, cx: &mut Context<Self>) {
        self.onboarding = on;
        cx.notify();
    }

    /// As if this computer's location service said `why`.
    #[allow(dead_code)]
    pub fn debug_no_location(&mut self, why: Option<NoLocation>, cx: &mut Context<Self>) {
        *WHY.lock().unwrap_or_else(|e| e.into_inner()) = why;
        (self.tab, self.onboarding, self.editing) = (Tab::Friends, false, None);
        self.select(None, cx);
        cx.notify();
    }

    pub fn debug_select(&mut self, name: &str, cx: &mut Context<Self>) {
        let who = self.view.friends.iter().find(|f| f.name == name).map(|f| (f.aci.clone(), f.lat, f.lon));
        if let Some((aci, Some(lat), Some(lon))) = who {
            self.centre_on(lat, lon, cx);
            self.select(Some(aci), cx);
        }
    }

    /// The selected friend's groups in common, listed.
    pub fn debug_in_common(&mut self, open: bool, cx: &mut Context<Self>) {
        self.in_common_open = open;
        cx.notify();
    }

    pub fn debug_tab(&mut self, tab: Tab, fog: bool, cx: &mut Context<Self>) {
        self.tab = tab;
        self.fog = fog;
        cx.notify();
    }

    pub fn debug_edit_share(&mut self, name: &str, cx: &mut Context<Self>) {
        self.tab = Tab::Friends;
        if let Some(p) = self.client.map_pick("").into_iter().find(|p| p.name == name) {
            self.share_with(&p.aci, cx);
        }
    }

    /// "Share with someone…", open.
    pub fn debug_share_picker(&mut self, cx: &mut Context<Self>) {
        self.find_people(cx);
        self.sharing_first();
    }

    /// Whom "Share with someone…" lists now, and whose settings are open.
    #[cfg(test)]
    pub fn debug_picking(&self) -> (Vec<Pick>, Option<Aci>) {
        (self.picks.clone().unwrap_or_default(), self.editing.as_ref().map(|e| e.aci.clone()))
    }

    /// Type in the picker's search.
    #[cfg(test)]
    pub fn debug_find(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find_person.update(cx, |i, cx| i.set_value(query.to_string(), window, cx));
        self.find_people(cx);
    }

    /// The banner, and what the panel says.
    #[cfg(test)]
    pub fn debug_said(&self) -> (Option<String>, Option<String>) {
        (self.banner.as_ref().map(|b| b.0.clone()), self.said.as_ref().map(|s| s.0.clone()))
    }

    /// Whether someone's share settings are open, and whether this device
    /// sends our location.
    #[cfg(test)]
    pub fn debug_sharing(&self) -> (bool, bool) {
        (self.editing.is_some(), self.view.source)
    }

    pub fn debug_pick(&mut self, lat: f64, lon: f64, cx: &mut Context<Self>) {
        self.select(None, cx);
        self.picked = Some((lat, lon));
        self.centre_on(lat, lon, cx);
    }

    pub fn debug_loaded(&self) -> usize {
        self.slots.values().filter(|s| matches!(s, Slot::Ready(_))).count()
    }
}

impl Drop for MapScreen {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::SeqCst);
        if let Some(who) = self.selected.take() {
            let c = self.client.clone();
            self.rt.spawn(async move { c.map_watch(&who, false).await });
        }
    }
}

// ------------------------------------------------------------------ words

/// The map's words are core's (guild_core::friend_map::words), as the
/// phone's.
fn ago(ms: u64) -> String {
    words::ago(ms, guild_core::ids::now_ms())
}

/// A card line's icon, for core's name for it (friend_map::words::Fact).
fn fact_icon(icon: &str) -> &'static str {
    match icon {
        "place" => "map-pin",
        "approximate" => "circle-dashed",
        "frozen" => "snowflake",
        "ghost" => "ghost",
        "distance" => "ruler",
        "updated" => "clock",
        "charging" => "battery-charging",
        "battery" => "battery-medium",
        "speed" => "gauge",
        "weather" => "thermometer",
        "trip" => "navigation",
        "together" => "users",
        _ => "info",
    }
}

/// A pin's ring: grey when stale, green when live, else by mode (plain,
/// the theme's strongest text colour, when precise).
fn ring_color(f: &FriendView) -> Rgba {
    if f.stale {
        t::faint()
    } else if f.live {
        t::green()
    } else {
        match f.mode.as_str() {
            "approximate" => t::warning(),
            "frozen" => t::link(),
            _ => t::text_strong(),
        }
    }
}

/// A token with its alpha replaced.
fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}

fn section(text: impl Into<SharedString>) -> Div {
    div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(text.into())
}

/// Whose data we show, linked to them, as their licences ask.
fn credit(text: &'static str, url: &'static str) -> Stateful<Div> {
    div().id(text).text_color(t::muted()).cursor_pointer().hover(|s| s.underline()).child(text).on_click(move |_, _, cx| cx.open_url(url))
}

fn note(text: impl Into<SharedString>) -> Div {
    div().text_xs().text_color(t::faint()).child(text.into())
}

// ------------------------------------------------------------------ render

impl Render for MapScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.view.enabled || self.onboarding {
            return self.render_onboarding(cx).into_any_element();
        }
        // A flick glides on.
        if let Some((mut f, at)) = self.fling.take() {
            let dt = at.elapsed().as_secs_f64().min(0.05);
            if let Some((dx, dy)) = f.step(dt) {
                self.camera.pan(dx, dy);
                self.fling = Some((f, Instant::now()));
                window.request_animation_frame();
            }
        }
        if !self.centred {
            if let Some(m) = &self.view.me {
                self.camera.lat = m.lat;
                self.camera.lon = m.lon;
            }
            self.centred = true;
        }
        let panel = self.render_panel(window, cx);
        let map = self.render_map(window, cx);
        div().flex().flex_row().h(px(660.)).gap_3().child(panel).child(map).into_any_element()
    }
}

impl MapScreen {
    fn render_onboarding(&mut self, cx: &mut Context<Self>) -> Div {
        let point = |icon: &'static str, title: &'static str, body: &'static str| {
            div()
                .flex()
                .gap_3()
                .py_2()
                .child(div().pt_0p5().child(tw::icon(icon, px(20.)).text_color(t::green())))
                .child(div().flex().flex_col().gap_0p5().child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_sm().text_color(t::muted()).child(body)))
        };
        div()
            .flex()
            .flex_col()
            .max_w(px(640.))
            .mx_auto()
            .py_4()
            .child(div().text_xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child("See where your friends are"))
            .child(div().pt_1().pb_3().text_color(t::muted()).child("A map of the friends who choose to share with you, and you with them. It's off until you turn it on, and even then nobody sees anything until you pick them, one at a time."))
            .child(point("users", "Only the friends you pick", "Share with each friend separately: precisely, roughly (a few kilometres), frozen in one place, or as a ghost who's on the map but nowhere. For an hour, until tomorrow, or until you stop."))
            .child(point("lock", "End-to-end encrypted through Signal", "Locations travel inside Signal messages only your friend's devices can open. Signal's own apps receive them silently and show nothing; no other server is involved."))
            .child(point("map-pin", "What a friend sees", "Where you are (as you chose), how accurate, when, your battery, speed and heading; the weather and your place's name only if you turn those on for them. Frozen, only the spot and since when; as a ghost, only that you're on the map."))
            .child(point("smartphone", "What stays on this device", "Your places, the visits worked out from them, and your footprint (the streets you've explored) are never sent."))
            .child(point("globe", "Map tiles and weather", "Once it's on, map tiles come from OpenFreeMap, which sees your IP address and the area you look at, as with any web map. Weather, if you share it, comes from Open-Meteo for a spot rounded to about 10 km."))
            .child(
                div()
                    .pt_4()
                    .flex()
                    .gap_2()
                    .when(!self.view.enabled, |d| d.child(Button::new("map-turn-on").primary().label("Turn On the Friend Map").on_click(cx.listener(|s, _, _, cx| s.enable(true, cx)))))
                    .when(self.view.enabled, |d| d.child(Button::new("map-continue").primary().label("Continue").on_click(cx.listener(|s, _, _, cx| {
                        s.onboarding = false;
                        cx.notify();
                    })))),
            )
    }

    fn render_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let tab = |id: &'static str, label: &'static str, which: Tab, now: Tab, cx: &mut Context<Self>| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded(px(4.))
                .cursor_pointer()
                .text_sm()
                .when(which == now, |d| d.bg(t::hover_strong()).text_color(t::text_strong()))
                .when(which != now, |d| d.text_color(t::muted()))
                .hover(|s| s.bg(t::hover_strong()))
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.tab = which;
                    s.editing = None;
                    cx.notify();
                }))
        };
        let now = self.tab;
        let tabs = div().flex().gap_1().child(tab("map-tab-friends", "Friends", Tab::Friends, now, cx)).child(tab("map-tab-places", "Places", Tab::Places, now, cx)).child(tab("map-tab-footprint", "Footprint", Tab::Footprint, now, cx));
        let body = match self.tab {
            Tab::Friends => self.render_friends(cx),
            Tab::Places => self.render_places(cx),
            Tab::Footprint => self.render_footprint(cx),
        };
        let said = self.said.as_ref().map(|(text, err)| div().pt_2().text_sm().text_color(if *err { t::danger_text() } else { t::green() }).child(SharedString::from(text.clone())));
        let _ = window;
        div()
            .id("map-panel")
            .debug_selector(|| "map-panel".into())
            .w(px(300.))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.panel_scroll)
            .flex()
            .flex_col()
            .child(tabs)
            .children(said)
            .child(body)
    }

    fn render_friends(&mut self, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col();
        // On my way, under way.
        if let Some(trip) = self.view.trip.clone() {
            let mut line = format!("On my way to {}", trip.name);
            if let Some(d) = trip.distance_m {
                line += &format!(" · {} as the crow flies", distance(d));
            }
            let to: Vec<String> = trip.to.iter().map(|p| p.name.clone()).collect();
            col = col.child(
                div()
                    .mt_2()
                    .p_3()
                    .rounded(px(8.))
                    .bg(t::accent_tint())
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().flex().items_center().gap_2().child(tw::icon("navigation", px(16.)).text_color(t::link())).child(div().text_color(t::text_strong()).child(SharedString::from(line))))
                    .children(trip.eta_s.map(|s| note(format!("{}, at your recent pace", eta(s)))))
                    .child(note(format!("{} can follow you precisely until you arrive.", to.join(", "))))
                    .child(div().pt_1().child(Button::new("map-end-trip").small().outline().label("End On My Way").on_click(cx.listener(|s, _, _, cx| s.end_trip(cx))))),
            );
        }
        if let Some((dest, to)) = self.trip_pick.clone() {
            col = col.child(self.render_trip_pick(dest, to, cx));
        }
        col = col.children(self.render_putting(cx));
        if self.share_first {
            col = col.child(self.render_sharing(cx));
        }
        for w in self.view.watchers.clone() {
            col = col.child(div().pt_2().flex().items_center().gap_2().child(tw::icon("eye", px(14.)).text_color(t::green())).child(note(format!("{} is looking at your location now", w.name))));
        }
        col = col.child(section("ON THE MAP"));
        let friends: Vec<FriendView> = self.view.friends.clone();
        if friends.is_empty() {
            col = col.child(note("Nobody is sharing with you yet."));
        }
        for (i, f) in friends.into_iter().enumerate() {
            let face = self.face(&f.aci, &f.name, 32.0, cx);
            let mut sub = vec![];
            match (&f.place, f.lat) {
                (Some(p), _) => sub.push(p.clone()),
                (None, None) if f.mode == "ghost" => sub.push("Ghost".into()),
                _ => {}
            }
            if let Some(d) = f.distance_m {
                sub.push(distance(d));
            }
            if f.lat.is_some() {
                sub.push(ago(f.at));
            }
            let pos = f.lat.zip(f.lon);
            let aci = f.aci.clone();
            col = col.child(
                div()
                    .id(("map-friend", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .px_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .when(self.selected.as_ref() == Some(&f.aci), |d| d.bg(t::selected()))
                    .child(div().p(px(2.)).rounded_full().bg(ring_color(&f)).child(face))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().text_color(t::text_strong()).truncate().child(SharedString::from(f.name.clone()))).child(note(sub.join(" · "))))
                    .when(f.together, |d| d.child(div().text_xs().text_color(t::green()).child("With you")))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some((lat, lon)) = pos {
                            s.centre_on(lat, lon, cx);
                        }
                        s.select(Some(aci.clone()), cx);
                    })),
            );
        }
        col = col.children(self.render_sticker_list(cx));
        if !self.share_first {
            col = col.child(self.render_sharing(cx));
        }
        let off = Button::new("map-turn-off").ghost().small().label("Turn Off the Friend Map").on_click(cx.listener(|s, _, _, cx| s.enable(false, cx)));
        col.child(div().pt_4().child(off)).when(self.view.source, |d| d.child(note("Turning it off stops all sharing and tells your friends' maps.")))
    }

    /// Whom we share with, and what; and choosing someone else to.
    fn render_sharing(&mut self, cx: &mut Context<Self>) -> Div {
        let pick_words = self.view.pick_words.clone();
        let mut col = div().flex().flex_col().child(section(pick_words.section.to_uppercase()));
        // Only one of our devices sends our location: a phone, unless this
        // Mac is chosen.
        if !self.view.source {
            // A build that can't look up where it is says so in core's
            // words, instead of a button that would send nothing. The demo
            // makes its location up, so it keeps the button everywhere.
            let os = guild_core::desktop_os::DesktopOs::current();
            let gap = if DEMO.load(Ordering::SeqCst) { None } else { os.missing(guild_core::desktop_os::Feature::Location) };
            let this = os.this_one();
            let this_cap = format!("{}{}", this[..1].to_uppercase(), &this[1..]);
            // Whom this device knows we share with may still be buzzed.
            let mut rows = vec![];
            for (i, p) in self.view.shares.clone().into_iter().enumerate() {
                if let Some(buzz) = self.buzz_beside(i, &p, cx) {
                    let face = self.face(&p.aci, &p.name, 24.0, cx);
                    rows.push(div().flex().items_center().gap_2().py_1().px_1().child(face).child(div().flex_1().min_w_0().truncate().text_color(t::text_strong()).child(SharedString::from(p.name.clone()))).child(buzz));
                }
            }
            return col
                .child(
                    div()
                        .p_3()
                        .rounded(px(8.))
                        .bg(t::chip())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().flex().items_center().gap_2().child(tw::icon("smartphone", px(16.)).text_color(t::muted())).child(div().text_color(t::text_strong()).child("Shared from another of your devices")))
                        .child(note(format!("Your phone sends your location, and who sees it is chosen there. {this_cap} sends nothing and doesn't look up where it is.")))
                        .when_some(gap.clone(), |d, gap| d.child(note(gap)))
                        .when(gap.is_none(), |d| {
                            let label = if cfg!(target_os = "macos") { "Share My Location from This Mac" } else { "Share My Location from This Computer" };
                            d.child(Button::new("map-source-here").small().primary().label(label).on_click(cx.listener(|s, _, _, cx| s.set_source(true, cx))))
                                .child(note(format!("Your phone then stops, and {this} carries on with the same friends.")))
                        }),
                )
                .children(rows);
        }
        // Why nothing's sent, if so: our phone has stopped, so it must be
        // said. (The demo's location is made up; only its shot has one.)
        let why = *WHY.lock().unwrap_or_else(|e| e.into_inner());
        if !DEMO.load(Ordering::SeqCst) || why.is_some() {
            let os = guild_core::desktop_os::DesktopOs::current();
            let says = match why {
                None => note(format!("Sent from {} (your phone doesn't send it).", os.this_one())),
                Some(w) => note(w.words(os)).flex_1().min_w_0().text_color(t::text()).debug_selector(move || format!("map-no-location-{w:?}")),
            };
            col = col.child(
                div()
                    .pb_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(says)
                    .child(Button::new("map-source-off").small().ghost().label("Stop").on_click(cx.listener(|s, _, _, cx| s.set_source(false, cx)))),
            );
        }
        // Someone else: the people picker, in this panel, in the place
        // of the list while it's open.
        let toggle = Button::new("map-share-someone").small().outline().label(pick_words.open).on_click(cx.listener(|s, _, window, cx| {
            if s.picks.take().is_none() {
                s.find_person.update(cx, |i, cx| {
                    i.set_value("", window, cx);
                    i.focus(window, cx);
                });
                s.find_people(cx);
                s.sharing_first();
            }
            cx.notify();
        }));
        let someone = div().debug_selector(|| "map-share-someone".into()).child(toggle);
        if let Some(picks) = self.picks.clone() {
            let empty = picks.is_empty().then_some(pick_words.empty);
            let mut rows = vec![];
            for (i, p) in picks.into_iter().enumerate() {
                let face = self.face(&p.aci, &p.name, 28.0, cx);
                rows.push(
                    people_picker::person_row(("map-pick", i), face, &p.name, p.line.as_deref())
                        .debug_selector(move || format!("map-pick-{i}"))
                        .on_click(cx.listener(move |s, _, _, cx| s.share_with(&p.aci, cx)))
                        .into_any_element(),
                );
            }
            return col.child(div().flex().child(someone)).child(people_picker::picker("map-picks", &self.find_person, rows, empty).pt_2());
        }
        // Those they get something from now, and whose settings are open.
        let mut rows: Vec<(Pick, Option<ShareView>)> = self.view.shares.iter().filter(|s| s.on).map(|s| (Pick { aci: s.aci.clone(), name: s.name.clone(), detail: s.detail.clone(), line: None }, Some(s.clone()))).collect();
        if let Some(p) = &self.editing {
            let listed = rows.iter().position(|(r, _)| r.aci == p.aci);
            if self.fresh || listed.is_none() {
                let row = listed.map(|i| rows.remove(i)).unwrap_or_else(|| (p.clone(), None));
                let name = row.0.name.to_lowercase();
                let at = if self.fresh { 0 } else { rows.iter().position(|(r, _)| r.name.to_lowercase() > name).unwrap_or(rows.len()) };
                rows.insert(at, row);
            }
        }
        if rows.is_empty() {
            col = col.child(note(pick_words.nobody));
        }
        for (i, (p, share)) in rows.into_iter().enumerate() {
            let on = share.is_some();
            let label = match &share {
                Some(s) => words::share_label(&s.mode, s.until, guild_core::ids::now_ms()),
                None => words::share_label("off", None, 0),
            };
            let open = self.editing.as_ref().is_some_and(|e| e.aci == p.aci);
            let who = p.clone();
            let face = self.face(&p.aci, &p.name, 24.0, cx);
            let buzz = share.as_ref().and_then(|s| self.buzz_beside(i, s, cx));
            let name = p.name.clone();
            col = col.child(
                div()
                    .id(("map-share", i))
                    .debug_selector(move || format!("map-share-{name}"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .px_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .when(open, |d| d.bg(t::selected()))
                    .child(face)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_color(t::text_strong()).child(SharedString::from(p.name.clone())))
                            .children(p.detail.clone().map(|d| note(d).truncate()))
                            .children(share.as_ref().and_then(|s| s.went.clone()).map(|w| div().debug_selector(|| "map-share-went".into()).child(note(w)))),
                    )
                    .child(div().text_xs().text_color(if on { t::green() } else { t::faint() }).child(SharedString::from(label)))
                    .children(buzz)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let shut = s.editing.as_ref().is_some_and(|e| e.aci == who.aci);
                        (s.editing, s.fresh) = ((!shut).then(|| who.clone()), false);
                        cx.notify();
                    })),
            );
            if open {
                col = col.child(self.render_share_editor(&p.aci, cx));
            }
        }
        col.child(div().pt_2().flex().child(someone))
    }

    fn render_share_editor(&mut self, who: &Aci, cx: &mut Context<Self>) -> Div {
        let share = self.share_of(who);
        let mode = share.mode;
        let me = self.view.me.as_ref().map(|m| (m.lat, m.lon));
        // Core's editor: the modes, what each shows, how long, the extras
        // each allows (the phone's too).
        let now = crate::local_time::local(guild_core::ids::now_ms());
        let probes = guild_core::when::midnight_probes(now).map(crate::local_time::local);
        let e = guild_core::friend_map::share_editor::editor(mode.map_or("off", |m| m.as_str()), share.until, now, me.is_some(), &probes);
        let mut modes = div().flex().flex_wrap().gap_1();
        for (i, choice) in e.modes.iter().enumerate() {
            let (aci, base) = (who.clone(), share.clone());
            let m = match choice.mode.as_str() {
                "precise" => Some(ShareMode::Precise),
                "approximate" => Some(ShareMode::Approximate),
                "frozen" => Some(ShareMode::Frozen),
                "ghost" => Some(ShareMode::Ghost),
                _ => None,
            };
            modes = modes.child(
                Button::new(("map-mode", i))
                    .small()
                    .label(SharedString::from(choice.label.clone()))
                    .when(choice.chosen, |b| b.primary())
                    .when(!choice.chosen, |b| b.outline())
                    .disabled(!choice.enabled)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        // Frozen: where we are now, until changed.
                        let next = Share { mode: m, frozen: if m == Some(ShareMode::Frozen) { me } else { None }, ..base.clone() };
                        s.set_share(aci.clone(), next, cx);
                    })),
            );
        }
        let mut col = div().ml_8().mb_2().p_2().rounded(px(6.)).bg(t::sidebar()).flex().flex_col().gap_2().child(modes).child(note(e.explain.clone()));
        if !e.how_long.is_empty() {
            let mut how_long = div().flex().gap_1();
            for (i, h) in e.how_long.iter().enumerate() {
                let (aci, base, until) = (who.clone(), share.clone(), h.until);
                how_long = how_long.child(
                    Button::new(("map-until", i))
                        .small()
                        .label(SharedString::from(h.label.clone()))
                        .when(h.chosen, |b| b.primary())
                        .when(!h.chosen, |b| b.ghost())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.set_share(aci.clone(), Share { until, ..base.clone() }, cx);
                        })),
                );
            }
            col = col.child(how_long);
            let (a1, a2) = (who.clone(), who.clone());
            let (s1, s2) = (share.clone(), share.clone());
            col = col
                .child(
                    gpui_kit::component::checkbox::Checkbox::new("map-place-names")
                        .label(SharedString::from(e.place_names.label.clone()))
                        .checked(share.place_names)
                        .disabled(!e.place_names.enabled)
                        .on_click(cx.listener(move |s, v: &bool, _, cx| {
                            let mut n = s1.clone();
                            n.place_names = *v;
                            s.set_share(a1.clone(), n, cx);
                        })),
                )
                .child(
                    gpui_kit::component::checkbox::Checkbox::new("map-weather")
                        .label(SharedString::from(e.weather.label.clone()))
                        .checked(share.weather)
                        .disabled(!e.weather.enabled)
                        .on_click(cx.listener(move |s, v: &bool, _, cx| {
                            let mut n = s2.clone();
                            n.weather = *v;
                            s.set_share(a2.clone(), n, cx);
                        })),
                );
        }
        col
    }

    fn render_trip_pick(&mut self, dest: TripDest, to: BTreeSet<Aci>, cx: &mut Context<Self>) -> Div {
        let name = match &dest {
            TripDest::Place { name, .. } => name.clone(),
            TripDest::Friend { name, .. } => name.clone(),
        };
        let mut col = div().mt_2().p_3().rounded(px(8.)).bg(t::sidebar()).flex().flex_col().gap_1().child(div().text_color(t::text_strong()).child(SharedString::from(format!("On my way to {name}")))).child(note("Who should know? They'll see you precisely until you arrive or stop."));
        for (i, p) in self.people.clone().into_iter().enumerate() {
            let on = to.contains(&p.aci);
            let aci = p.aci.clone();
            col = col.child(gpui_kit::component::checkbox::Checkbox::new(("map-trip-to", i)).label(p.name.clone()).checked(on).on_click(cx.listener(move |s, v: &bool, _, cx| {
                if let Some((_, to)) = s.trip_pick.as_mut() {
                    if *v {
                        to.insert(aci.clone());
                    } else {
                        to.remove(&aci);
                    }
                }
                cx.notify();
            })));
        }
        col.child(
            div()
                .pt_1()
                .flex()
                .gap_2()
                .child(Button::new("map-trip-go").small().primary().label("Start").disabled(to.is_empty()).on_click(cx.listener(|s, _, _, cx| s.start_trip(cx))))
                .child(Button::new("map-trip-cancel").small().ghost().label("Cancel").on_click(cx.listener(|s, _, _, cx| {
                    s.trip_pick = None;
                    cx.notify();
                }))),
        )
    }

    fn render_places(&mut self, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().child(section("YOUR PLACES")).child(note("Right-click the map to save a place. Friends see a place's name only if you allow it for them."));
        for (i, p) in self.view.places.clone().into_iter().enumerate() {
            let icon = match p.kind {
                PlaceKind::Home => "house",
                PlaceKind::Work => "briefcase",
                PlaceKind::Custom => "map-pin",
            };
            let (id, lat, lon) = (p.id.clone(), p.lat, p.lon);
            col = col.child(
                div()
                    .id(("map-place", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .px_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon(icon, px(16.)).text_color(t::muted()))
                    .child(div().flex_1().text_color(t::text_strong()).child(SharedString::from(p.name.clone())))
                    .child(Button::new(("map-place-go", i)).xsmall().ghost().label("On my way").on_click(cx.listener({
                        let name = p.name.clone();
                        move |s, _, _, cx| {
                            s.trip_pick = Some((TripDest::Place { name: name.clone(), lat, lon }, BTreeSet::new()));
                            s.tab = Tab::Friends;
                            cx.notify();
                        }
                    })))
                    .child(Button::new(("map-place-rm", i)).xsmall().ghost().label("Remove").on_click(cx.listener(move |s, _, _, cx| {
                        s.client.map_remove_place(&id);
                        s.reload(cx);
                    })))
                    .on_click(cx.listener(move |s, _, _, cx| s.centre_on(lat, lon, cx))),
            );
        }
        col = col.child(section("RECENT VISITS")).child(note("Worked out on this device from where you stay ten minutes or more. Never sent."));
        let visits = self.client.map_visits(20);
        if visits.is_empty() {
            col = col.child(note("None yet."));
        }
        for v in visits {
            let when = match v.end {
                Some(e) => format!("{} · {} min", crate::app::fmt_when_pub(v.start), (e.saturating_sub(v.start)) / 60_000),
                None => format!("Since {}", crate::app::fmt_when_pub(v.start)),
            };
            col = col.child(div().py_1().flex().flex_col().child(div().text_color(t::text()).child(SharedString::from(v.place.unwrap_or_else(|| "Unnamed spot".into())))).child(note(when)));
        }
        col.child(div().pt_3().child(Button::new("map-clear-visits").small().ghost().label("Clear Visits").on_click(cx.listener(|s, _, _, cx| {
            s.client.map_clear_visits(None);
            s.reload(cx);
        }))))
    }

    fn render_footprint(&mut self, cx: &mut Context<Self>) -> Div {
        let f = self.view.footprint.clone();
        let around = match (f.around_explored, f.around_total) {
            (Some(e), Some(t)) if t > 0 => Some(format!("{:.1}% of the area around you explored", e as f64 * 100.0 / t as f64)),
            _ => None,
        };
        let fog = self.fog;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(section("FOOTPRINT"))
            .child(note("The streets you've been to, kept on this device only. Never sent."))
            .child(div().pt_2().text_2xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(format!("{:.2} km²", f.km2))))
            .child(note(format!("{} squares of about 1 ha explored", f.cells)))
            .children(around.map(|a| div().text_sm().text_color(t::green()).child(SharedString::from(a))))
            .child(
                div()
                    .pt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(gpui_kit::component::switch::Switch::new("map-fog").checked(fog).on_click(cx.listener(|s, on: &bool, _, cx| {
                        s.fog = *on;
                        cx.notify();
                    })))
                    .child(div().text_sm().child("Show on the map")),
            )
            .child(div().pt_3().child(Button::new("map-clear-footprint").small().ghost().label("Clear Footprint").on_click(cx.listener(|s, _, _, cx| {
                s.client.map_clear_footprint();
                s.reload(cx);
            }))))
    }

    fn face(&mut self, aci: &Aci, name: &str, size: f32, cx: &mut Context<Self>) -> Div {
        match self.photo(aci, cx) {
            Some(image) => div().size(px(size)).flex_none().rounded_full().child(img(image).size(px(size)).rounded_full().object_fit(ObjectFit::Cover)),
            None => div()
                .size(px(size))
                .flex_none()
                .rounded_full()
                .bg(t::accent())
                .flex()
                .items_center()
                .justify_center()
                .text_color(t::text_strong())
                .text_size(px(size * 0.4))
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(guild_core::fmt::initials(name))),
        }
    }

    fn render_map(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let (w, h) = self.size();
        let tiles = if w > 0.0 { self.scene_tiles(w, h, cx) } else { vec![] };
        let cam = self.camera;
        // Dark themes get the map's night colours.
        let night = t::is_dark();
        let fog = (self.fog && w > 0.0).then(|| {
            let z = guild_core::friend_map::footprint::ZOOM;
            let (x0, y0, x1, y1) = cam.tile_box(z, w, h);
            if (x1 - x0) as u64 * (y1 - y0) as u64 > 400_000 {
                return vec![];
            }
            self.client.map_footprint(x0, y0, x1, y1)
        });
        let mut circles = vec![];
        if let Some(m) = &self.view.me {
            circles.push((m.lat, m.lon, m.acc as f64, alpha(t::accent(), 0.15)));
        }
        for f in &self.view.friends {
            if let (Some(lat), Some(lon)) = (f.lat, f.lon) {
                if f.acc > 60 {
                    let c = if f.mode == "approximate" { alpha(t::warning(), 0.18) } else { alpha(t::accent(), 0.12) };
                    circles.push((lat, lon, f.acc as f64, c));
                }
            }
        }
        let route = self.view.trip.as_ref().and_then(|t| Some(((self.view.me.as_ref()?.lat, self.view.me.as_ref()?.lon), (t.lat?, t.lon?))));
        // Labels, laid out over the paths, the more important first.
        let mut labels: Vec<AnyElement> = vec![];
        let mut taken: Vec<(f64, f64, f64, f64)> = vec![];
        let mut wanted: Vec<_> = tiles
            .iter()
            .filter(|(p, _, part)| part.is_none() && p.z + 1 >= cam.zoom.round() as u8)
            .flat_map(|(p, list, _)| list.labels.iter().map(move |l| (p, l)))
            .collect();
        wanted.sort_by_key(|(_, l)| l.rank);
        let font = Font { weight: FontWeight::MEDIUM, ..window.text_style().font() };
        for (p, l) in wanted {
            let x = p.left + l.x as f64 / guild_map::draw::EXTENT as f64 * p.size;
            let y = p.top + l.y as f64 / guild_map::draw::EXTENT as f64 * p.size;
            if x < 0.0 || y < 0.0 || x > w || y > h {
                continue;
            }
            let text = SharedString::from(l.text.clone());
            let run = TextRun { len: text.len(), font: font.clone(), color: t::text().into(), background_color: None, underline: None, strikethrough: None };
            let tw = f64::from(window.text_system().shape_line(text.clone(), px(l.size as f32), &[run], None).width).ceil();
            let r = (x - tw / 2.0, y - l.size as f64 / 2.0, x + tw / 2.0, y + l.size as f64 / 2.0);
            if r.0 < 0.0 || r.1 < 0.0 || r.2 > w || r.3 > h || taken.iter().any(|q| r.0 < q.2 + 8.0 && q.0 < r.2 + 8.0 && r.1 < q.3 + 4.0 && q.1 < r.3 + 4.0) || labels.len() >= 50 {
                continue;
            }
            taken.push(r);
            labels.push(
                div()
                    .absolute()
                    .left(px(r.0 as f32))
                    .top(px(r.1 as f32))
                    .w(px(tw as f32))
                    .whitespace_nowrap()
                    .text_size(px(l.size as f32))
                    .line_height(px(l.size as f32))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(paint::map_color(l.color, night))
                    .child(text)
                    .into_any_element(),
            );
        }
        let scene = paint::Scene { camera: cam, tiles, fog, circles, route, night, fog_color: alpha(t::rail(), 0.7), route_color: t::accent() };
        let bounds = self.bounds.clone();
        let canvas = canvas(
            move |b, window, _| {
                if bounds.get() != b {
                    bounds.set(b);
                    window.refresh();
                }
            },
            move |b, _, window, _| paint::paint(b, &scene, window),
        )
        .absolute()
        .size_full();

        let stickers = self.render_stickers(w, h, cx);
        let pins = self.render_pins(w, h, cx);
        let card = self.render_card(cx).or_else(|| self.render_sticker_card(cx));
        let picked = self.render_picked(window, cx);
        let banner = self.banner.as_ref().map(|(text, _)| {
            div().absolute().top_3().left_0().right_0().flex().justify_center().child(div().px_4().py_2().rounded(px(18.)).bg(alpha(t::menu(), 0.95)).text_color(t::text_strong()).text_sm().child(SharedString::from(text.clone())))
        });
        let control = |id: &'static str, icon: &'static str| {
            div().id(id).size(px(32.)).flex().items_center().justify_center().rounded(px(6.)).bg(alpha(t::menu(), 0.92)).cursor_pointer().hover(|s| s.bg(t::hover_strong())).occlude().child(tw::icon(icon, px(16.)).text_color(t::text_strong()))
        };
        let me = self.view.me.as_ref().map(|m| (m.lat, m.lon));
        let controls = div()
            .absolute()
            .top_3()
            .right_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(control("map-zoom-in", "plus").on_click(cx.listener(|s, _, _, cx| s.zoom_by(1.0, cx))))
            .child(control("map-zoom-out", "minus").on_click(cx.listener(|s, _, _, cx| s.zoom_by(-1.0, cx))))
            .when_some(me, |d, (lat, lon)| d.child(control("map-locate", "locate-fixed").on_click(cx.listener(move |s, _, _, cx| s.centre_on(lat, lon, cx)))))
            .child(control("map-fog-toggle", "footprints").when(self.fog, |d| d.bg(t::accent()).text_color(t::on_accent())).on_click(cx.listener(|s, _, _, cx| {
                s.fog = !s.fog;
                cx.notify();
            })));
        let attribution = div()
            .absolute()
            .bottom_0()
            .right_0()
            .px_1p5()
            .py_0p5()
            .rounded_tl(px(4.))
            .bg(alpha(t::chat(), 0.8))
            .text_size(px(10.))
            .flex()
            .gap_1p5()
            .occlude()
            .children(guild_map::CREDITS.map(|(text, url)| credit(text, url)));
        let trouble = tiles_trouble().map(|t| {
            div().absolute().bottom_6().left_0().right_0().flex().justify_center().child(
                div().max_w(px(420.)).mx_3().px_3().py_1p5().rounded(px(8.)).bg(alpha(t::menu(), 0.95)).text_xs().text_center().text_color(t::text()).child(t.words()),
            )
        });
        let capture_note = match self.view.capture {
            guild_core::friend_map::Capture::Live => Some("Live: sharing every few seconds"),
            _ => None,
        }
        .map(|t| div().absolute().bottom_0().left_0().px_2().py_0p5().rounded_tr(px(4.)).bg(t::green()).text_xs().text_color(t::on_fill()).child(t));

        div()
            .id("map-area")
            .debug_selector(|| "map-area".into())
            .relative()
            .flex_1()
            .h_full()
            .rounded(px(8.))
            .overflow_hidden()
            .cursor(if self.drag.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_mouse_down(MouseButton::Left, cx.listener(|s, e: &MouseDownEvent, _, cx| s.mouse_down(e, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|s, e: &MouseDownEvent, _, cx| s.right_click(e, cx)))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| s.mouse_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _: &MouseUpEvent, _, cx| s.mouse_up(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|s, _: &MouseUpEvent, _, cx| s.mouse_up(cx)))
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| s.scroll(e, cx)))
            .on_pinch(cx.listener(|s, e: &PinchEvent, _, cx| s.pinch(e, cx)))
            .child(canvas)
            .children(labels)
            .children(stickers)
            .children(pins)
            .children(banner)
            .child(controls)
            .children(trouble)
            .children(card)
            .children(picked)
            .children(capture_note)
            .child(attribution)
    }

    fn render_pins(&mut self, w: f64, h: f64, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        if w <= 0.0 {
            return out;
        }
        let cam = self.camera;
        if let Some(m) = &self.view.me {
            let (x, y) = cam.to_screen(m.lat, m.lon, w, h);
            if (-20.0..w + 20.0).contains(&x) && (-20.0..h + 20.0).contains(&y) {
                out.push(div().absolute().left(px(x as f32 - 9.)).top(px(y as f32 - 9.)).size(px(18.)).rounded_full().bg(t::accent()).border_3().border_color(t::on_accent()).into_any_element());
            }
        }
        for (i, f) in self.view.friends.clone().into_iter().enumerate() {
            let (Some(lat), Some(lon)) = (f.lat, f.lon) else { continue };
            let (x, y) = cam.to_screen(lat, lon, w, h);
            if !(-40.0..w + 40.0).contains(&x) || !(-60.0..h + 40.0).contains(&y) {
                continue;
            }
            let selected = self.selected.as_ref() == Some(&f.aci);
            let size = if selected { 44.0 } else { 36.0 };
            let face = self.face(&f.aci, &f.name, size, cx);
            let battery = f.battery.map(|b| {
                let low = b <= 15 && !f.charging;
                div()
                    .mt(px(-6.))
                    .px_1()
                    .rounded(px(6.))
                    .bg(if low { t::danger() } else { t::menu() })
                    .text_size(px(10.))
                    .text_color(if low { t::on_fill() } else { t::text_strong() })
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .when(f.charging, |d| d.child(tw::icon("zap", px(9.)).text_color(t::warning())))
                    .child(SharedString::from(format!("{b}%")))
            });
            let aci = f.aci.clone();
            let ring = ring_color(&f);
            out.push(
                div()
                    .id(("map-pin", i))
                    .absolute()
                    .left(px((x - size as f64 / 2.0 - 3.0) as f32))
                    .top(px((y - size as f64 - 10.0) as f32))
                    .flex()
                    .flex_col()
                    .items_center()
                    .cursor_pointer()
                    .occlude()
                    .child(div().p(px(3.)).rounded_full().bg(ring).when(f.together, |d| d.border_2().border_color(t::green())).child(face))
                    .children(battery)
                    .child(div().w(px(2.)).h(px(6.)).bg(ring))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, _, _, cx| s.select(Some(aci.clone()), cx)))
                    .into_any_element(),
            );
        }
        out
    }

    fn render_card(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let who = self.selected.clone()?;
        let f = self.view.friends.iter().find(|f| f.aci == who)?.clone();
        let face = self.face(&f.aci, &f.name, 40.0, cx);
        // Core's lines for the card; the icons are ours.
        let mut list = div().flex().flex_col().gap_1();
        for x in &f.facts {
            list = list.child(div().flex().items_center().gap_2().child(tw::icon(fact_icon(x.icon), px(14.)).text_color(t::muted())).child(div().text_sm().child(SharedString::from(x.text.clone()))));
            if let Some((text, url)) = x.credit {
                list = list.child(credit(text, url).pl(px(22.)).text_xs());
            }
        }
        let common = self.render_in_common(&f.aci, cx);
        let (a1, a2, name) = (f.aci.clone(), f.aci.clone(), f.name.clone());
        let (a3, name3) = (f.aci.clone(), f.name.clone());
        Some(
            div()
                .id("map-card")
                .absolute()
                .bottom_6()
                .left_3()
                .w(px(300.))
                .p_3()
                .rounded(px(10.))
                .bg(alpha(t::modal(), 0.97))
                .occlude()
                .flex()
                .flex_col()
                .gap_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().p(px(2.)).rounded_full().bg(ring_color(&f)).child(face))
                        .child(div().flex().flex_col().child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(f.name.clone()))).child(note(format!("{} sharing", words::mode_name(&f.mode))))),
                )
                .child(list)
                .child(common)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Button::new("map-buzz").small().primary().label("Buzz").on_click(cx.listener(move |s, _, _, cx| s.buzz(a1.clone(), cx))))
                        .child(Button::new("map-omw-friend").small().outline().label("On My Way").on_click(cx.listener(move |s, _, _, cx| {
                            let mut to = BTreeSet::new();
                            to.insert(a2.clone());
                            s.trip_pick = Some((TripDest::Friend { aci: a2.clone(), name: name.clone() }, to));
                            s.tab = Tab::Friends;
                            cx.notify();
                        })))
                        .child(Button::new("map-sticker-friend").small().outline().label(self.view.sticker_words.friend).on_click(cx.listener(move |s, _, _, cx| s.put_sticker(At::Friend(a3.clone()), Some(name3.clone()), cx)))),
                ),
        )
    }

    /// "2 servers in common" on the card; a click lists them, and a click
    /// on one closes the map and opens it in the app (DESIGN.md, Groups in
    /// common).
    fn render_in_common(&mut self, who: &Aci, cx: &mut Context<Self>) -> Div {
        use crate::app::in_common;
        let ic = self.client.groups_in_common(who);
        let open = self.in_common_open && ic.count() > 0;
        let app = self.app.clone();
        let all = in_common::show_all(app.clone(), self.client.clone(), who.clone());
        let opener: in_common::Open = Rc::new(move |server, group, window, cx| {
            window.close_dialog(cx);
            let _ = app.update(cx, |a, cx| a.open_in_common(server.clone(), group.clone(), cx));
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(in_common::summary("map-in-common", &ic, open).on_click(cx.listener(|s, _, _, cx| {
                s.in_common_open = !s.in_common_open;
                cx.notify();
            })))
            .when(open, |d| d.child(div().max_h(px(220.)).child(in_common::list(&ic, opener, Some(all)))))
    }

    fn render_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (lat, lon) = self.picked?;
        let (w, h) = self.size();
        let (x, y) = self.camera.to_screen(lat, lon, w, h);
        let has_home = self.view.places.iter().any(|p| p.kind == PlaceKind::Home);
        let has_work = self.view.places.iter().any(|p| p.kind == PlaceKind::Work);
        let _ = window;
        Some(
            div()
                .id("map-picked")
                .absolute()
                .left(px((x as f32 - 130.).max(8.)))
                .top(px((y as f32 + 12.).min(h as f32 - 206.).max(8.)))
                .w(px(260.))
                .p_3()
                .rounded(px(10.))
                .bg(alpha(t::modal(), 0.97))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .gap_2()
                .child(note(format!("{lat:.5}, {lon:.5}")))
                .child(Button::new("map-picked-omw").small().primary().label("On My Way Here").on_click(cx.listener(move |s, _, _, cx| {
                    s.trip_pick = Some((TripDest::Place { name: "a spot on the map".into(), lat, lon }, BTreeSet::new()));
                    s.picked = None;
                    s.tab = Tab::Friends;
                    cx.notify();
                })))
                .child(div().debug_selector(|| "map-picked-sticker".into()).child(Button::new("map-picked-sticker").w_full().small().outline().label(self.view.sticker_words.here).on_click(cx.listener(move |s, _, _, cx| s.put_sticker(At::Spot(lat, lon), None, cx)))))
                .child(Input::new(&self.place_name).small())
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(Button::new("map-save-place").small().outline().label("Save").on_click(cx.listener(|s, _, _, cx| s.save_place(PlaceKind::Custom, cx))))
                        .when(!has_home, |d| d.child(Button::new("map-save-home").small().ghost().label("Home").on_click(cx.listener(|s, _, _, cx| s.save_place(PlaceKind::Home, cx)))))
                        .when(!has_work, |d| d.child(Button::new("map-save-work").small().ghost().label("Work").on_click(cx.listener(|s, _, _, cx| s.save_place(PlaceKind::Work, cx))))),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::fact_icon;
    use core::prelude::v1::test;

    #[test]
    fn words() {
        // Every line core gives a card has an icon here.
        for icon in ["place", "approximate", "frozen", "ghost", "distance", "updated", "charging", "battery", "speed", "weather", "trip", "together"] {
            assert_ne!(fact_icon(icon), "info", "{icon}");
        }
    }
}
