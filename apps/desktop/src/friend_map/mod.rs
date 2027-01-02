//! The friend map: friends who chose to share where they are, on an
//! OpenFreeMap map painted with GPUI paths. It takes the whole window right
//! of the server rail, with a panel over its left side (panel.rs). Off until
//! turned on; nothing is fetched or sent before. Core (guild_core::friend_map)
//! decides what goes to whom, and guild_core::map_stage where everything
//! stands; this draws it and feeds it this computer's location: the Mac's
//! from CoreLocation, Linux's from GeoClue, Windows' from its location
//! service, each only a position or the reason there's none.

mod around;
#[cfg(any(target_os = "linux", windows))]
mod battery;
mod bursts;
mod camera;
mod card;
mod cells;
mod explored;
mod favourites;
mod gates;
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
mod names;
mod paint;
mod panel;
mod pins;
mod player;
mod recap;
mod seen_as;
mod stickers;

use crate::app::{message_box, people_picker, GuildApp};
use crate::bridge::Rt;
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use crate::twemoji as tw;
use bursts::Bursts;
use camera::Track;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use crate::pictures::img;
use gpui_kit::*;
use guild_core::friend_map::no_location::NoLocation;
use guild_core::friend_map::person::{Pick, TickFor};
use guild_core::friend_map::places::PlaceKind;
use guild_core::friend_map::shape::StoryView;
use guild_core::friend_map::stickers::At;
use guild_core::friend_map::trip::TripDest;
use guild_core::friend_map::words::{self, distance, eta};
use guild_core::friend_map::{FriendView, MapEvent, MapView, Share, ShareMode, ShareView};
use guild_core::map_stage::look::{self, WORDS};
use guild_core::map_stage::{Act, Camera, Frame, Pin, Stage, View, ME};
use guild_core::{Aci, Client};
use guild_map::palette;
use guild_map::{DrawList, Tiles};
use pins::lifted;
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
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
/// Tiles kept drawn up: many windows' worth.
const MOST_SLOTS: usize = 400;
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
            // On the map, being looked at, these show as themselves.
            let shown = shows_itself(&e);
            if weak.update(cx, |a, cx| if !(shown && a.looking_at_map()) { a.map_toast(title, body, cx) }).is_err() {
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

/// The open map shows it without words: something thrown, or an ask's row.
fn shows_itself(e: &MapEvent) -> bool {
    matches!(e, MapEvent::Burst { .. } | MapEvent::Ask { .. })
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

/// Open the map in the window, over whatever chat is there (it's still
/// there after), or bring back the one that's open.
pub fn open(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) -> Entity<MapScreen> {
    if let Some(map) = app.read(cx).map.clone() {
        return map;
    }
    let (client, rt, can_call) = (app.read(cx).client.clone(), app.read(cx).rt.clone(), app.read(cx).can_call());
    let weak = app.downgrade();
    let view = cx.new(|cx| MapScreen::new(client, rt, can_call, weak, window, cx));
    let map = view.clone();
    app.update(cx, |a, cx| {
        a.map = Some(map);
        cx.notify();
    });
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

/// What a key does on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Out of what's open, then out of the map.
    Back,
    /// To the next friend, or the one before.
    Step(i32),
}

/// `k` on the map, `in_field` typing somewhere on it.
pub fn key(k: &Keystroke, in_field: bool) -> Option<Key> {
    let m = &k.modifiers;
    if m.control || m.alt || m.platform || m.function || m.shift {
        return None;
    }
    match k.key.as_str() {
        "escape" => Some(Key::Back),
        "left" if !in_field => Some(Key::Step(-1)),
        "right" if !in_field => Some(Key::Step(1)),
        _ => None,
    }
}

enum Slot {
    Loading,
    Ready(Arc<DrawList>),
    Failed(Instant),
}

/// What the panel shows while nobody's card is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Friends,
    Sharing,
    Places,
    Footprint,
    Settings,
    Explored,
    /// A month of it (recap.rs).
    Recap,
    Closest,
    Listening,
    /// How a friend sees us.
    SeenAs,
    /// What's offered to throw.
    Favourites,
    /// Our rules by place and closeness.
    Gates,
}

/// The pointer's down on the map itself.
struct Drag {
    last: Point<Pixels>,
    moved: f64,
    track: Track,
    /// With Shift it turns the map: from where across.
    turns: Option<Pixels>,
}

/// The strip along the bottom that says whose map it is.
const CREDITS: f64 = 18.0;
/// A drag this far across turns the map half round.
const HALF_TURN: f64 = 360.0;

pub struct MapScreen {
    client: Client,
    rt: Rt,
    view: MapView,
    /// Where the map looks and how it moves, who gathers, who's off its
    /// edge: core's. What was done to it since the last frame is in `acts`.
    stage: Stage,
    acts: Vec<Act>,
    pins: Vec<Pin>,
    /// The last frame, for what's asked between two.
    frame: Option<Frame>,
    /// It has a size, so it knows where to open.
    opened: bool,
    /// The person asked for less motion.
    still: bool,
    /// The next frame, when it isn't at once.
    wake: Option<Task<()>>,
    /// The canvas's place in the window, from its last layout.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<Drag>,
    started: Instant,
    slots: HashMap<(u8, u32, u32), Slot>,
    names: names::Names,
    cells: cells::Cells,
    bursts: Bursts,
    selected: Option<Aci>,
    /// A point right-clicked: save it, or set off there.
    picked: Option<(f64, f64)>,
    /// On My Way being set up: where to, and who to tell.
    trip_pick: Option<(TripDest, BTreeSet<Aci>)>,
    /// What our rules make of that trip, being asked; for that one only.
    trip_ask: Option<((TripDest, BTreeSet<Aci>), guild_core::friend_map::gates::TripAsk)>,
    /// Close friends being ticked.
    close_pick: Option<BTreeSet<Aci>>,
    tab: Tab,
    /// Whose share settings are open.
    editing: Option<Pick>,
    /// They were just picked, not opened from the list: at its top.
    fresh: bool,
    panel_scroll: ScrollHandle,
    /// The people picker is open, and whom its search finds: to share with,
    /// or (`asking`) to ask where they are.
    picks: Option<Vec<Pick>>,
    asking: bool,
    /// Whom the open form that ticks people offers; None while none's open.
    ticks: Option<(TickFor, Vec<Pick>)>,
    find_person: Entity<InputState>,
    /// The search over friends and places.
    find: Entity<InputState>,
    /// The box on a friend's card, whose it is now, and what was left half
    /// written to others.
    message: Entity<message_box::MessageBox>,
    message_to: Option<Aci>,
    drafts: HashMap<Aci, String>,
    /// A friend's last 24 hours, open on their card.
    story: Option<StoryView>,
    /// Somebody's, played on the map.
    player: Option<player::Player>,
    /// Where the map was before one thing had it to itself ([`Self::quiet`]):
    /// a spot and the zoom.
    before: Option<(f64, f64, f64)>,
    explored: Option<explored::Explored>,
    /// Comparing with the friend whose card is open, and its title.
    compare: Option<(&'static str, guild_core::friend_map::explored::CompareRow)>,
    /// How a friend sees us, that page being open.
    seen: Option<guild_core::friend_map::shape::SeenAs>,
    /// The favourite being changed.
    slot: Option<usize>,
    can_call: bool,
    fog: bool,
    /// The palette chosen (guild_map::palette), on this device.
    colours: String,
    /// Over the map for a few seconds: the answer to something done here.
    banner: Option<(String, Instant)>,
    /// A moment that came by itself, there once no answer is.
    moment: Option<(String, Instant)>,
    /// How many times Buzz was pressed.
    #[cfg(test)]
    buzzes: usize,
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

/// The palette's file. The demo and the tests keep theirs in memory.
fn colours_file() -> Option<std::path::PathBuf> {
    (!DEMO.load(Ordering::SeqCst) && !cfg!(target_arch = "wasm32")).then(|| crate::places::data_root().join("map-colours"))
}

/// Everyone with a place, for the stage.
fn pins_of(v: &MapView, now: u64) -> Vec<Pin> {
    let me = v.me.as_ref().map(|m| Pin { key: ME.into(), lat: m.lat, lon: m.lon, name: WORDS.you.text().into(), ..Default::default() });
    let friends = v.friends.iter().filter_map(|f| {
        let l = look::friend(f, now);
        Some(Pin { key: f.aci.0.clone(), lat: f.lat?, lon: f.lon?, heading: l.heading.map(f64::from), name: f.name.clone(), line: l.pin.unwrap_or_default() })
    });
    me.into_iter().chain(friends).collect()
}

impl MapScreen {
    fn new(client: Client, rt: Rt, can_call: bool, app: WeakEntity<GuildApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |hint: &'static str, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let place_name = field("Name this place", cx);
        let find_sticker = field(guild_core::friend_map::stickers::editor(None).search, cx);
        cx.on_release(|s, cx| s.drop_pictures(cx)).detach();
        let find_person = field(guild_core::friend_map::person::PICK_WORDS.search.text(), cx);
        let find = field(WORDS.search.text(), cx);
        let message = message_box::new(WORDS.message.text(), window, cx);
        cx.subscribe(&find_sticker, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.load_shelves(cx);
            }
        })
        .detach();
        cx.subscribe(&find_person, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                if s.ticks.is_some() {
                    s.find_ticks(cx);
                } else if s.picks.is_some() {
                    s.find_people(cx);
                }
            }
        })
        .detach();
        cx.subscribe(&find, |s, _, e: &InputEvent, cx| match e {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => s.go_first(cx),
            _ => {}
        })
        .detach();
        cx.subscribe_in(&message, window, |s, field, e: &InputEvent, window, cx| {
            if message_box::sends(field, e, cx) {
                s.send_message(window, cx);
            }
        })
        .detach();
        OPEN.store(true, Ordering::SeqCst);
        let view = client.map_view();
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
                let banner = moment(&c, &e).filter(|_| !shows_itself(&e)).map(|(t, b)| guild_core::lang::facts([t, b]));
                if this
                    .update(cx, |s, cx| {
                        if let Some(b) = banner {
                            s.moment = Some((b, Instant::now()));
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
        let pins = pins_of(&view, guild_core::ids::now_ms());
        MapScreen {
            bursts: Bursts::new(client.clone(), &rt, cx),
            client,
            rt,
            view,
            stage: Stage::new(Camera::new(20.0, 0.0, 2.0)),
            acts: vec![],
            pins,
            frame: None,
            opened: false,
            still: cx.reduce_motion(),
            wake: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            started: Instant::now(),
            slots: HashMap::new(),
            names: Default::default(),
            cells: Default::default(),
            selected: None,
            picked: None,
            trip_pick: None,
            trip_ask: None,
            close_pick: None,
            tab: Tab::Friends,
            editing: None,
            fresh: false,
            panel_scroll: ScrollHandle::new(),
            picks: None,
            asking: false,
            ticks: None,
            find_person,
            find,
            message,
            message_to: None,
            drafts: HashMap::new(),
            story: None,
            player: None,
            before: None,
            explored: None,
            compare: None,
            seen: None,
            slot: None,
            can_call,
            fog: false,
            colours: colours_file().map_or(palette::AUTO.into(), |f| palette::load(&f)),
            banner: None,
            moment: None,
            #[cfg(test)]
            buzzes: 0,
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
        self.pins = pins_of(&self.view, guild_core::ids::now_ms());
        self.explored_again();
        self.cells.changed += 1;
        if let Some(who) = self.seen.as_ref().map(|s| s.aci.clone()) {
            self.seen = Some(self.client.map_seen_as(&who, None));
        }
        self.rain();
        self.clear_banner();
        cx.notify();
    }

    fn run<T: Send + 'static>(&mut self, cx: &mut Context<Self>, f: impl std::future::Future<Output = Result<T, guild_core::ClientError>> + Send + 'static, ok: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        let h = self.rt.spawn(f);
        cx.spawn(async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |s, cx| {
                match r {
                    Ok(Ok(v)) => ok(s, v, cx),
                    Ok(Err(e)) => s.said = Some((e.to_string(), true)),
                    Err(_) => {}
                }
                s.reload(cx);
            });
        })
        .detach();
    }

    /// Milliseconds since it opened: the stage's clock.
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// Over the map for a few seconds.
    fn say(&mut self, text: String) {
        self.banner = Some((text, Instant::now()));
    }

    /// What's over the map now. A moment doesn't take the place of an
    /// answer: "You're with Ada" came 2 ms after "Buzzed Sam" and nobody
    /// could have read that.
    fn over_the_map(&self) -> Option<&str> {
        self.banner.as_ref().or(self.moment.as_ref()).map(|(text, _)| text.as_str())
    }

    /// What has been there long enough goes. A moment that waited for an
    /// answer has its own few seconds after it.
    fn clear_banner(&mut self) {
        let over = |b: &Option<(String, Instant)>| b.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(6));
        if over(&self.banner) {
            self.banner = None;
            if let Some((_, at)) = &mut self.moment {
                *at = Instant::now();
            }
        } else if self.banner.is_none() && over(&self.moment) {
            self.moment = None;
        }
    }

    // ------------------------------------------------------------ actions

    /// The map is all one thing's (a story, where we've been, how we're
    /// seen): nobody else is on it.
    fn quiet(&self) -> bool {
        self.player.is_some() || (self.selected.is_none() && matches!(self.tab, Tab::Explored | Tab::Recap | Tab::SeenAs))
    }

    /// To be back here once it's everyone's again.
    fn come_back_here(&mut self) {
        let ((w, h), cam) = (self.size(), self.stage.camera);
        if self.before.is_none() && w > 0.0 {
            // The middle of what the panel and the credits leave.
            let (lat, lon) = cam.from_screen((w + panel::width(w) + panel::GAP) / 2.0, (h - CREDITS) / 2.0, w, h);
            self.before = Some((lat, lon, cam.zoom));
        }
    }

    /// Something for the stage to do at the next frame.
    fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        self.acts.push(act);
        cx.notify();
    }

    fn go(&mut self, lat: f64, lon: f64, cx: &mut Context<Self>) {
        self.act(Act::Go { lat, lon, zoom: None }, cx);
    }

    /// Leave the map: the chat's under it.
    fn leave(&mut self, cx: &mut Context<Self>) {
        let app = self.app.clone();
        // After this lets go: the map goes with it.
        cx.defer(move |cx| {
            let _ = app.update(cx, |a, cx| a.leave_map(cx));
        });
    }

    /// Escape and back: close what's open. False: there's nothing but the
    /// map.
    fn back(&mut self, cx: &mut Context<Self>) -> bool {
        let spread = self.frame.as_ref().is_some_and(|f| f.spots.iter().any(|s| s.from.is_some()));
        if !self.view.enabled || self.onboarding {
            return false;
        } else if self.stop_playing(cx) {
            return true;
        } else if self.picked.is_some() {
            self.picked = None;
        } else if self.stickers.stop_putting() || self.trip_pick.take().is_some() || self.stickers.close() {
        } else if self.selected.is_some() {
            self.select(None, cx);
        } else if self.picks.take().is_some() || self.close_pick.take().is_some() {
        } else if self.tab == Tab::Recap {
            self.tab = Tab::Explored;
            if let Some(e) = self.explored.as_mut() {
                e.recap = None;
            }
        } else if let Some(s) = self.seen.take() {
            // To the card it was opened from.
            self.to_page(Tab::Friends, cx);
            self.select(Some(s.aci), cx);
        } else if self.tab != Tab::Friends {
            self.to_page(Tab::Friends, cx);
        } else if spread {
            self.acts.push(Act::Close);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// A key [`key`] gave. False: leave the map.
    pub fn press_key(&mut self, k: Key, in_field: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match k {
            Key::Step(by) if self.player.is_some() => self.play_step(by, cx),
            Key::Step(by) => self.step(by, cx),
            Key::Back if in_field => {
                window.blur(cx);
                self.find.update(cx, |i, cx| i.set_value("", window, cx));
                cx.notify();
            }
            Key::Back => return self.back(cx),
        }
        true
    }

    /// Into the search box, the friends' list with it.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.view.enabled || self.onboarding {
            return;
        }
        self.stickers.stop_putting();
        self.stickers.close();
        self.trip_pick = None;
        self.to_page(Tab::Friends, cx);
        self.find.update(cx, |i, cx| i.focus(window, cx));
    }

    /// To the next friend in the list, or the one before; none's card open,
    /// to the first or the last.
    fn step(&mut self, by: i32, cx: &mut Context<Self>) {
        let n = self.view.friends.len() as i32;
        if n == 0 {
            return;
        }
        let i = self.selected.as_ref().and_then(|s| self.view.friends.iter().position(|f| &f.aci == s));
        let next = match i {
            Some(i) => (i as i32 + by).rem_euclid(n),
            None if by > 0 => 0,
            None => n - 1,
        };
        let who = self.view.friends[next as usize].aci.clone();
        self.select(Some(who), cx);
    }

    fn enable(&mut self, on: bool, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.onboarding = false;
        self.run(cx, async move { c.map_enable(on).await; Ok(()) }, |_, _, _| {});
    }

    /// Send our location from this Mac (the phone stops), or stop.
    fn set_source(&mut self, on: bool, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_set_source(on).await; Ok(()) }, |_, _, _| {});
    }

    /// Fly to a friend and stay with them, their card open; None: let go.
    fn select(&mut self, who: Option<Aci>, cx: &mut Context<Self>) {
        (self.picked, self.player) = (None, None);
        self.stickers.close();
        if who.is_some() {
            // Over whatever the panel had.
            self.stickers.stop_putting();
            self.trip_pick = None;
        }
        if self.selected == who {
            if let Some(w) = who {
                self.act(Act::Follow { key: Some(w.0) }, cx);
            }
            cx.notify();
            return;
        }
        self.bursts.end();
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
        self.act(Act::Follow { key: who.as_ref().map(|w| w.0.clone()) }, cx);
        self.selected = who.clone();
        (self.in_common_open, self.story, self.compare) = (false, None, None);
        if let Some(w) = who {
            self.load_compare(&w, cx);
        }
        self.panel_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn set_share(&mut self, who: Aci, share: Share, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_share(&who, share).await }, |s, _, _| s.said = None);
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
        #[cfg(test)]
        {
            self.buzzes += 1;
        }
        self.run(cx, async move { c.map_buzz(&who).await }, |s, said, _| s.say(said));
    }

    /// Whom core finds for what's typed in the people picker.
    fn find_people(&mut self, cx: &mut Context<Self>) {
        let query = self.find_person.read(cx).value().to_string();
        self.picks = Some(if self.asking { self.client.map_ask_pick(&query) } else { self.client.map_pick(&query) });
        cx.notify();
    }

    /// The form open that ticks people, and whom it has.
    fn ticking(&mut self) -> Option<(TickFor, &mut BTreeSet<Aci>)> {
        match (self.stickers.ticked(), self.trip_pick.as_mut()) {
            (Some(to), _) => Some((TickFor::Sticker, to)),
            (None, Some((_, to))) => Some((TickFor::Trip, to)),
            (None, None) => self.close_pick.as_mut().map(|to| (TickFor::Close, to)),
        }
    }

    /// Whom core offers it for what's typed.
    fn find_ticks(&mut self, cx: &mut Context<Self>) {
        let query = self.find_person.read(cx).value().to_string();
        let form = self.ticking().map(|(f, to)| (f, to.clone()));
        self.ticks = form.map(|(f, to)| (f, self.client.map_tick(&query, f, &to)));
        cx.notify();
    }

    /// Before the panel draws: a form that ticks people starts with an
    /// empty search, however it was opened.
    fn open_ticks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = self.ticking().map(|(f, _)| f);
        if form == self.ticks.as_ref().map(|t| t.0) {
            return;
        }
        if form.is_some() {
            self.find_person.update(cx, |i, cx| i.set_value("", window, cx));
        }
        self.find_ticks(cx);
    }

    /// The app's people picker, ticking those the open form is for.
    fn render_ticks(&mut self, cx: &mut Context<Self>) -> Div {
        let to = self.ticking().map(|(_, to)| to.clone()).unwrap_or_default();
        let picks = self.ticks.clone().map(|t| t.1).unwrap_or_default();
        let empty = picks.is_empty().then_some(self.view.pick_words.empty.text());
        let mut rows = vec![];
        for (i, p) in picks.into_iter().enumerate() {
            let face = self.face(&p.aci, &p.name, 28.0, cx);
            let name = p.name.clone();
            rows.push(
                people_picker::person_row(("map-tick", i), face, &p.name, p.line.as_deref())
                    .debug_selector(move || format!("map-tick-{name}"))
                    .child(people_picker::tick(to.contains(&p.aci)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some((_, to)) = s.ticking() {
                            if !to.remove(&p.aci) {
                                to.insert(p.aci.clone());
                            }
                        }
                        s.close_ticked(&p.aci, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        people_picker::picker("map-ticks", &self.find_person, rows, empty)
    }

    /// Open `who`'s share settings, whether or not we share with them.
    fn share_with(&mut self, who: &Aci, cx: &mut Context<Self>) {
        let known = self.client.map_pick("").into_iter().find(|p| &p.aci == who);
        let p = known.unwrap_or_else(|| Pick { aci: who.clone(), name: self.client.display_name(who), detail: None, line: None });
        self.stickers.stop_putting();
        self.trip_pick = None;
        self.to_page(Tab::Sharing, cx);
        (self.editing, self.fresh) = (Some(p), true);
        cx.notify();
    }

    fn choose_colours(&mut self, id: &str, cx: &mut Context<Self>) {
        self.colours = id.to_string();
        if let Some(f) = colours_file() {
            if let Err(e) = palette::save(&f, id) {
                tracing::warn!("friend map: its colours weren't kept: {e}");
            }
        }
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
        let Some(trip) = self.trip_pick.clone() else { return };
        match self.client.map_trip_ask(&trip.0, &trip.1) {
            Some(ask) => self.trip_ask = Some((trip, ask)),
            None => self.set_off(false, cx),
        }
        cx.notify();
    }

    /// `open`: shown the whole way, whatever our rules.
    fn set_off(&mut self, open: bool, cx: &mut Context<Self>) {
        self.trip_ask = None;
        let Some((dest, to)) = self.trip_pick.take() else { return };
        let c = self.client.clone();
        self.run(cx, async move { c.map_start_trip_as(dest, to, open).await }, |_, _, _| {});
    }

    fn end_trip(&mut self, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_end_trip().await; Ok(()) }, |_, _, _| {});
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
                s.names.tiles += 1;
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

    /// Ask for those of the view that aren't here, and then for the wider
    /// ones round them: zoomed out or flung, the map has something to show.
    fn want(&mut self, frame: &Frame, cx: &mut Context<Self>) {
        let mut all: Vec<(u8, u32, u32)> = frame.tiles.iter().map(|p| (p.z, p.x, p.y)).collect();
        for up in [2, 4] {
            for p in frame.tiles.iter().filter(|p| p.z >= up) {
                let wider = (p.z - up, p.x >> up, p.y >> up);
                if !all.contains(&wider) {
                    all.push(wider);
                }
            }
        }
        // Far from here, or another zoom's: `Tiles` has them on the disk.
        if self.slots.len() > MOST_SLOTS {
            self.slots.retain(|k, s| matches!(s, Slot::Loading) || all.contains(k));
        }
        self.want_tiles(all, cx);
    }

    fn want_tiles(&mut self, all: Vec<(u8, u32, u32)>, cx: &mut Context<Self>) {
        for (z, x, y) in all {
            match self.slots.get(&(z, x, y)) {
                None => self.request(z, x, y, cx),
                // `Tiles` says when it's really asked for again.
                Some(Slot::Failed(at)) if at.elapsed() > Duration::from_secs(5) => self.request(z, x, y, cx),
                _ => {}
            }
        }
    }

    /// The app's, so one that comes late or changes shows here too.
    fn photo(&mut self, aci: &Aci, cx: &mut Context<Self>) -> Option<crate::pictures::Held> {
        self.app.update(cx, |a, cx| a.photo(&aci.0, cx)).ok().flatten()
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

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // From a message half written; and the arrow keys come to us.
        window.blur(cx);
        let (x, y) = self.local(e.position);
        if e.click_count == 2 {
            self.act(Act::Zoom { by: 1.0, x, y, glide: true }, cx);
            return;
        }
        let mut track = Track::default();
        track.push(x, y, self.now());
        self.drag = Some(Drag { last: e.position, moved: 0.0, track, turns: e.modifiers.shift.then_some(e.position.x) });
        self.act(Act::Hold, cx);
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.drag_sticker(e, cx) {
            return;
        }
        if self.drag.is_some() && e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            self.act(Act::Release { vx: 0.0, vy: 0.0, vz: 0.0, x: 0.0, y: 0.0 }, cx);
            return;
        }
        let ((x, y), (w, h), now) = (self.local(e.position), self.size(), self.now());
        let Some(d) = self.drag.as_mut() else { return };
        let (dx, dy) = (f64::from(e.position.x - d.last.x), f64::from(e.position.y - d.last.y));
        d.moved += dx.abs() + dy.abs();
        d.last = e.position;
        d.track.push(x, y, now);
        let act = match d.turns {
            Some(from) => Act::Pinch { scale: 1.0, turn: f64::from(e.position.x - from) / HALF_TURN * 180.0, x: w / 2.0, y: h / 2.0 },
            None => Act::Pan { dx, dy },
        };
        self.act(act, cx);
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.drop_sticker(cx) {
            return;
        }
        let Some(d) = self.drag.take() else { return };
        let (vx, vy) = if d.turns.is_some() || d.moved < 4.0 { (0.0, 0.0) } else { d.track.speed(self.now()) };
        let (x, y) = self.local(d.last);
        self.act(Act::Release { vx, vy, vz: 0.0, x, y }, cx);
        if d.moved < 4.0 && !self.quiet() {
            // A click on the map, not a drag: close what's open.
            self.acts.push(Act::Close);
            self.select(None, cx);
        }
    }

    fn right_click(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.quiet() {
            return;
        }
        let ((x, y), (w, h)) = (self.local(e.position), self.size());
        self.select(None, cx);
        self.picked = Some(self.stage.camera.from_screen(x, y, w, h));
        cx.notify();
    }

    fn scroll(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let (x, y) = self.local(e.position);
        let d = e.delta.pixel_delta(px(16.));
        let act = if e.delta.precise() && !e.modifiers.platform && !e.modifiers.control {
            // A trackpad's two fingers pan; pinching zooms (below).
            Act::Pan { dx: f64::from(d.x), dy: f64::from(d.y) }
        } else {
            Act::Zoom { by: f64::from(d.y) / 120.0, x, y, glide: false }
        };
        self.act(act, cx);
    }

    fn pinch(&mut self, e: &PinchEvent, cx: &mut Context<Self>) {
        let (x, y) = self.local(e.position);
        self.act(Act::Zoom { by: (1.0 + e.delta as f64).max(0.1).log2(), x, y, glide: false }, cx);
    }

    /// The buttons': about the middle of what isn't under the panel.
    fn zoom_by(&mut self, by: f64, cx: &mut Context<Self>) {
        let (w, h) = self.size();
        self.act(Act::Zoom { by, x: (w + panel::width(w) + panel::GAP) / 2.0, y: h / 2.0, glide: true }, cx);
    }
}

/// For the screenshots (`--screenshot`) and tests.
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
        self.onboarding = false;
        self.debug_tab(Tab::Sharing, false, cx);
    }

    pub fn debug_select(&mut self, name: &str, cx: &mut Context<Self>) {
        let who = self.view.friends.iter().find(|f| f.name == name).map(|f| f.aci.clone());
        if who.is_some() {
            self.select(who, cx);
        }
    }

    /// The selected friend's groups in common, listed.
    pub fn debug_in_common(&mut self, open: bool, cx: &mut Context<Self>) {
        self.in_common_open = open;
        cx.notify();
    }

    pub fn debug_tab(&mut self, tab: Tab, fog: bool, cx: &mut Context<Self>) {
        self.stickers.stop_putting();
        self.trip_pick = None;
        self.to_page(tab, cx);
        self.fog = fog;
    }

    pub fn debug_edit_share(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(p) = self.client.map_pick("").into_iter().find(|p| p.name == name) {
            self.share_with(&p.aci, cx);
        }
    }

    /// "Share with someone…", open.
    pub fn debug_share_picker(&mut self, cx: &mut Context<Self>) {
        self.debug_tab(Tab::Sharing, false, cx);
        self.asking = false;
        self.find_people(cx);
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

    /// How many times Buzz was pressed, and the moment that's up or waits.
    #[cfg(test)]
    pub fn debug_buzzes(&self) -> (usize, Option<String>) {
        (self.buzzes, self.moment.as_ref().map(|m| m.0.clone()))
    }

    /// The answer over the map, and what the panel says.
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
        self.debug_tab(Tab::Friends, false, cx);
        self.go(lat, lon, cx);
        self.picked = Some((lat, lon));
    }

    pub fn debug_colours(&mut self, id: &str, cx: &mut Context<Self>) {
        self.choose_colours(id, cx);
    }

    pub fn debug_go(&mut self, lat: f64, lon: f64, zoom: f64, cx: &mut Context<Self>) {
        self.debug_tab(Tab::Friends, false, cx);
        self.act(Act::Go { lat, lon, zoom: Some(zoom) }, cx);
    }

    /// "map-story", "map-seen", ...: the pages that open from another.
    pub fn debug_extra(&mut self, name: &str, cx: &mut Context<Self>) {
        let ada = self.view.friends.iter().find(|f| f.name == "Ada").map(|f| f.aci.clone()).unwrap_or_default();
        match name {
            "explored" => self.open_explored(cx),
            "recap" => {
                self.open_explored(cx);
                if let Some(m) = self.client.map_explored().months.first() {
                    self.open_recap(m.id, cx);
                }
            }
            "squares" => self.debug_squares(cx),
            "story" => {
                self.select(Some(ada.clone()), cx);
                self.play(self.client.map_story(Some(&ada)), Some(0), cx);
            }
            "seen" => self.see_as(&ada, cx),
            // Home protected, and a close friend.
            "gates" => {
                use guild_core::friend_map::gates::{Instead, Spot};
                let (c, home) = (self.client.clone(), self.view.places.first().map(|p| Spot::Place(p.id.clone())));
                self.debug_tab(Tab::Gates, false, cx);
                self.run(cx, async move {
                    c.map_close(&ada, true).await;
                    match home {
                        Some(h) => c.map_area(&h, None, Some(Instead::Approximate)).await,
                        None => Ok(()),
                    }
                }, |_, _, _| {});
            }
            _ => {}
        }
    }

    pub fn debug_zoom(&mut self, by: f64, cx: &mut Context<Self>) {
        let (w, h) = self.size();
        self.act(Act::Zoom { by, x: w / 2.0, y: h / 2.0, glide: false }, cx);
    }

    /// The ground with no pictures: drawn anew each frame.
    pub fn debug_anew(&mut self, on: bool, cx: &mut Context<Self>) {
        self.cells.off = on;
        cx.notify();
    }

    pub fn debug_bearing(&self) -> f64 {
        self.stage.camera.bearing
    }

    pub fn debug_pan(&mut self, dx: f64, dy: f64, cx: &mut Context<Self>) {
        self.act(Act::Pan { dx, dy }, cx);
    }

    /// Turned this far.
    pub fn debug_turn(&mut self, degrees: f64, cx: &mut Context<Self>) {
        self.stage.camera.bearing = degrees;
        cx.notify();
    }

    pub fn debug_loaded(&self) -> usize {
        self.slots.values().filter(|s| matches!(s, Slot::Ready(_))).count()
    }
}

impl Drop for MapScreen {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::SeqCst);
        self.bursts.end();
        if let Some(who) = self.selected.take() {
            let c = self.client.clone();
            self.rt.spawn(async move { c.map_watch(&who, false).await });
        }
    }
}

// ------------------------------------------------------------------ words
// The map's words are core's (guild_core::friend_map::words and
// guild_core::map_stage::look), as the phone's.

/// A token with its alpha replaced.
fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}

#[track_caller]
fn section(text: impl Into<SharedString>) -> Div {
    div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text)
}

/// The same over words of core's, in capitals where the language has them.
#[track_caller]
fn heading(text: &str) -> Div {
    section(guild_core::lang::capitals(text).into_owned())
}

/// A saved place's icon.
fn place_icon(kind: PlaceKind) -> &'static str {
    match kind {
        PlaceKind::Home => "house",
        PlaceKind::Work => "briefcase",
        PlaceKind::Custom => "map-pin",
    }
}

/// Whose data we show, linked to them, as their licences ask.
fn credit(text: &'static str, url: &'static str) -> Stateful<Div> {
    div().id(url).text_color(t::muted()).cursor_pointer().hover(|s| s.underline()).child(text).says_row(Role::Link, text).on_click(move |_, _, cx| cx.open_url(url))
}

#[track_caller]
/// One of a row to choose from. The chosen one has the others' border, in
/// its own colour: 2 px narrower without, it moved those after it.
fn one_of(b: Button, chosen: bool) -> Button {
    if chosen { b.primary().border_1() } else { b.outline() }
}

fn note(text: impl Into<SharedString>) -> Div {
    div().text_xs().text_color(t::faint()).words(text)
}

// ------------------------------------------------------------------ render

impl Render for MapScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.view.enabled || self.onboarding {
            return self.render_onboarding(cx).into_any_element();
        }
        self.still = cx.reduce_motion();
        self.render_map(window, cx).into_any_element()
    }
}

impl MapScreen {
    fn render_onboarding(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        // Core's introduction first: who sees what, and that looking shows.
        let intro = self.view.intro.clone();
        let point = |icon: &'static str, title: &'static str, body: &'static str| -> Div {
            div()
                .flex()
                .gap_3()
                .py_2()
                .child(div().pt_0p5().child(tw::icon(icon, px(20.)).text_color(t::green())))
                .child(div().flex_1().min_w_0().flex().flex_col().gap_0p5().child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).words(title)).child(div().text_sm().text_color(t::muted()).words(body)))
        };
        let close = div()
            .id("map-onboarding-close")
            .p_1p5()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(tw::icon("x", px(18.)).text_color(t::muted()))
            .says_tip(WORDS.back.text())
            .on_click(cx.listener(|s, _, _, cx| s.leave(cx)));
        let page = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(640.))
            .mx_auto()
            .px_4()
            .py_4()
            .child(div().flex().justify_end().child(close))
            .child(div().text_xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words("See where your friends are"))
            .child(div().pt_1().pb_3().text_color(t::muted()).words("A map of the friends who choose to share with you, and you with them. It's off until you turn it on, and even then nobody sees anything until you pick them, one at a time."))
            .children(intro.iter().map(|l| {
                let icon = match l.icon {
                    "pick" => "users",
                    "looking" => "eye",
                    "story" => "clock",
                    _ => "hand",
                };
                point(icon, l.title.text(), l.text.text())
            }))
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
            );
        div().id("map-onboarding").size_full().overflow_y_scroll().bg(t::chat()).child(page)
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
                .text_color(t::on_accent())
                .text_size(px(size * 0.4))
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(guild_core::fmt::initials(name))),
        }
    }

    /// Come back for another frame: at once, or in a while.
    fn come_back(&mut self, next: Option<f64>, window: &mut Window, cx: &mut Context<Self>) {
        self.wake = None;
        match next {
            Some(ms) if ms < 1.0 => window.request_animation_frame(),
            Some(ms) => {
                self.wake = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(ms.ceil() as u64)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }));
            }
            None => {}
        }
    }

    /// The next frame, what was done since the last one in it.
    fn step_stage(&mut self, w: f64, h: f64, now: f64) -> Frame {
        let left = panel::width(w) + panel::GAP;
        // The buttons in the lower right (render_controls): 36 each, 6
        // between, and room for half a marker; the credits under them all.
        let buttons = 2.0 + self.view.me.is_some() as u8 as f64 + (self.stage.camera.bearing != 0.0) as u8 as f64;
        let v = View { w, h, left, bottom: if self.player.is_some() { player::TALL + 28.0 } else { CREDITS }, corner: 10.0 + 42.0 * buttons + 26.0, corner_right: 90.0, corner_left_up: Some(0.0), now, still: self.still, ..Default::default() };
        if !self.opened {
            self.opened = true;
            self.stage = Stage::opening(&self.pins, &v);
            if self.pins.is_empty() && DEMO.load(Ordering::SeqCst) {
                self.stage = Stage::new(Camera::putting(DEMO_HOME.0, DEMO_HOME.1, 15.0, 0.0, ((w + left) / 2.0, h / 2.0), w, h));
            }
        }
        let acts = std::mem::take(&mut self.acts);
        self.stage.frame(&acts, if self.quiet() { &[] } else { &self.pins }, &v)
    }

    fn render_map(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let bounds = self.bounds.clone();
        let (w, h) = self.size();
        let measure = canvas(
            move |b, window, _| {
                if bounds.get() != b {
                    bounds.set(b);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let map = div()
            .id("map-area")
            .debug_selector(|| "map-area".into())
            .relative()
            .size_full()
            .overflow_hidden()
            .child(measure);
        if w <= 0.0 || h <= 0.0 {
            return map;
        }
        let now = self.now();
        let playing = self.play_on(now, window, cx);
        let quiet = self.quiet();
        if let Some((lat, lon, zoom)) = self.before.take_if(|_| !quiet) {
            // With someone's card open, it's them the map goes to.
            if self.selected.is_none() {
                self.acts.push(Act::Go { lat, lon, zoom: Some(zoom) });
            }
        }
        let mut frame = self.step_stage(w, h, now);
        self.want(&frame, cx);
        // The map's own names keep clear of the panel too.
        let panel = self.panel_scroll.bounds();
        if panel.size.width > px(0.) {
            let ((x0, y0), (x1, y1)) = (self.local(panel.origin), self.local(panel.bottom_right()));
            frame.covered.push([x0, y0, x1, y1]);
        }
        let more_names = self.name_the_map(&frame, w, h, now, self.still, cx);
        let flying = self.bursts.busy(now).then_some(0.0);
        let next = [frame.next, more_names, flying, playing].into_iter().flatten().min_by(f64::total_cmp);
        self.come_back(next, window, cx);

        let cam = frame.camera;
        let palette = Arc::new(palette::chosen(&self.colours, t::is_dark()));
        let fog_color = alpha(t::rail(), 0.7);
        let (pictures, part) = self.ground_pictures(&cam, w, h, &palette, fog_color, window, cx);
        let mut circles = vec![];
        if let Some(m) = self.view.me.as_ref().filter(|_| !quiet) {
            circles.push((m.lat, m.lon, m.acc as f64, alpha(t::accent(), 0.15)));
        }
        // Alone on the map, only our own as they see it.
        let seen = self.seen.as_ref().and_then(|s| s.pin.as_ref()).filter(|_| quiet && self.player.is_none());
        for f in self.view.friends.iter().filter(|_| !quiet).chain(seen) {
            if let (Some(lat), Some(lon)) = (f.lat, f.lon) {
                if f.acc > 60 {
                    let c = if f.mode == "approximate" { alpha(t::warning(), 0.18) } else { alpha(t::accent(), 0.12) };
                    circles.push((lat, lon, f.acc as f64, c));
                }
            }
        }
        let route = self.view.trip.as_ref().filter(|_| !quiet).and_then(|t| Some(((self.view.me.as_ref()?.lat, self.view.me.as_ref()?.lon), (t.lat?, t.lon?))));
        let live = part.map(|part| {
            let ground = paint::ground(&frame.tiles, |z, x, y| self.ready(z, x, y));
            paint::Live { part, ground, fog: self.fog_over(cells::covers(&paint::Flat::of(&cam, w, h)), cam.zoom) }
        });
        let scene = paint::Scene { camera: cam, live, pictures, circles, route, palette: palette.clone(), fog_color, route_color: t::accent() };
        let ground = canvas(|_, _, _| {}, move |b, _, window, _| paint::paint(b, &scene, window)).absolute().size_full();
        let names = self.render_names(cam, palette, now);
        let stickers = if quiet { vec![] } else { self.render_stickers(w, h, cx) };
        let (way, moment) = self.render_moment(&cam, w, h, now, cx);
        let way = canvas(|_, _, _| {}, move |b, _, window, _| paint::paint_way(b, &way, window)).absolute().size_full();
        let alone = if quiet && self.player.is_none() { self.render_seen_pin(&cam, w, h, cx) } else { None };
        let unseen = if quiet && self.player.is_none() { self.render_unseen(w) } else { None };
        let card = self.render_recap_card(w, h).filter(|_| quiet);
        let player = self.render_player(w, now, window, cx);
        let marks = self.marks(&frame.spots, &frame.edges);
        let thread = alpha(t::text_strong(), 0.6);
        let marks = canvas(|_, _, _| {}, move |b, _, window, _| paint::paint_marks(b, &marks, thread, window)).absolute().size_full();
        let pins = self.render_spots(&frame.spots, now, cx);
        let edges = self.render_edges(&frame.edges, cx);
        let thrown = self.render_flying(&frame, w, h, now, cx);
        let picked = self.render_picked(cx);
        let notices = self.render_notices(w, cx);
        let panel = self.render_panel(w, h, window, cx);
        let controls = self.render_controls(cam.bearing, cx);
        self.frame = Some(frame);
        map.cursor(if self.drag.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_mouse_down(MouseButton::Left, cx.listener(|s, e: &MouseDownEvent, window, cx| s.mouse_down(e, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|s, e: &MouseDownEvent, _, cx| s.right_click(e, cx)))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| s.mouse_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _: &MouseUpEvent, _, cx| s.mouse_up(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|s, _: &MouseUpEvent, _, cx| s.mouse_up(cx)))
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| s.scroll(e, cx)))
            .on_pinch(cx.listener(|s, e: &PinchEvent, _, cx| s.pinch(e, cx)))
            .child(ground)
            .child(names)
            .children(stickers)
            .child(marks)
            .children(edges)
            .children(pins)
            .child(way)
            .children(moment)
            .children(alone)
            .children(unseen)
            .children(card)
            .children(picked)
            .child(controls)
            .children(player)
            .child(panel)
            .child(notices)
            .children(thrown)
    }

    /// Over the top of the map: what friends send, what just happened, who's
    /// looking, that we're live, and why parts of the map are missing.
    fn render_notices(&mut self, w: f64, cx: &mut Context<Self>) -> Div {
        let incoming = self.render_incoming(cx);
        let pill = |text: String| lifted(div().max_w_full().px_4().py_1p5().rounded(px(18.)).bg(alpha(t::menu(), 0.96)), 8.).text_sm().text_color(t::text_strong()).words(text);
        let banner = self.over_the_map().map(|text| pill(text.to_string()).debug_selector(|| "map-banner".into()));
        let looking = self.view.looking.clone().map(|text| {
            div().flex().items_center().gap_1p5().px_3().py_1().rounded(px(14.)).bg(alpha(t::menu(), 0.96)).text_xs().text_color(t::text()).child(tw::icon("eye", px(13.)).text_color(t::green())).words(text)
        });
        let live = (self.view.capture == guild_core::friend_map::Capture::Live).then(|| div().px_3().py_1().rounded(px(14.)).bg(t::green()).text_xs().text_color(t::on_fill()).words("Live: sharing every few seconds"));
        let trouble = tiles_trouble().map(|t| pill(t.words().to_string()).text_xs());
        div()
            .absolute()
            .top_3()
            .left(px((panel::width(w) + 2.0 * panel::GAP) as f32))
            .right(px(panel::GAP as f32))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .children(incoming)
            .children(banner)
            .children(trouble)
            .children(looking)
            .children(live)
    }

    /// The buttons in the lower right, and whose map it is.
    fn render_controls(&mut self, bearing: f64, cx: &mut Context<Self>) -> Div {
        let control = |id: &'static str, icon: &'static str, tip: &'static str| {
            lifted(div().size(px(36.)).rounded(px(10.)).bg(t::menu()), 6.)
                .id(id)
                .debug_selector(move || id.into())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .says_tip(tip)
                .child(tw::icon(icon, px(17.)).text_color(t::text_strong()))
        };
        let me = self.view.me.as_ref().map(|m| (m.lat, m.lon));
        let buttons = div()
            .absolute()
            .bottom(px(28.))
            .right_3()
            .flex()
            .flex_col()
            .gap_1p5()
            .when(bearing != 0.0, |d| d.child(control("map-north", "compass", WORDS.north.text()).on_click(cx.listener(|s, _, _, cx| s.act(Act::North, cx)))))
            .child(control("map-zoom-in", "plus", WORDS.zoom_in.text()).on_click(cx.listener(|s, _, _, cx| s.zoom_by(1.0, cx))))
            .child(control("map-zoom-out", "minus", WORDS.zoom_out.text()).on_click(cx.listener(|s, _, _, cx| s.zoom_by(-1.0, cx))))
            .when_some(me, |d, (lat, lon)| d.child(control("map-locate", "locate-fixed", WORDS.locate.text()).on_click(cx.listener(move |s, _, _, cx| {
                s.select(None, cx);
                s.go(lat, lon, cx);
            }))));
        let credits = div()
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
        div().absolute().size_full().child(buttons).child(credits)
    }

    fn render_picked(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (lat, lon) = self.picked?;
        let (w, h) = self.size();
        let (x, y) = self.stage.camera.to_screen(lat, lon, w, h);
        let has_home = self.view.places.iter().any(|p| p.kind == PlaceKind::Home);
        let has_work = self.view.places.iter().any(|p| p.kind == PlaceKind::Work);
        Some(
            div()
                .id("map-picked")
                .debug_selector(|| "map-picked".into())
                .absolute()
                // By the point, and beside the panel.
                .left(px((x as f32 - 130.).max((panel::width(w) + 2.0 * panel::GAP) as f32).min((w as f32 - 268.).max(8.))))
                .top(px((y as f32 + 12.).min(h as f32 - 206.).max(8.)))
                .w(px(260.))
                .p_3()
                .rounded(px(10.))
                .bg(alpha(t::modal(), 1.0))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .gap_2()
                .child(note(format!("{lat:.5}, {lon:.5}")))
                .child(Button::new("map-picked-omw").small().primary().label("On My Way Here").on_click(cx.listener(move |s, _, _, cx| {
                    s.trip_pick = Some((TripDest::Place { name: guild_core::friend_map::places::PICKED.into(), lat, lon }, BTreeSet::new()));
                    s.picked = None;
                    cx.notify();
                })))
                .child(div().debug_selector(|| "map-picked-sticker".into()).child(Button::new("map-picked-sticker").w_full().small().outline().label(self.view.sticker_words.here.text()).on_click(cx.listener(move |s, _, _, cx| s.put_sticker(At::Spot(lat, lon), None, cx)))))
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
    use super::*;
    use core::prelude::v1::test;

    fn stroke(key: &str) -> Keystroke {
        Keystroke { key: key.into(), ..Default::default() }
    }

    #[test]
    fn the_maps_keys() {
        assert_eq!((key(&stroke("escape"), false), key(&stroke("escape"), true)), (Some(Key::Back), Some(Key::Back)));
        assert_eq!((key(&stroke("left"), false), key(&stroke("right"), false)), (Some(Key::Step(-1)), Some(Key::Step(1))));
        assert_eq!((key(&stroke("left"), true), key(&stroke("a"), false)), (None, None), "a field's own");
        let mut k = stroke("left");
        k.modifiers.platform = true;
        assert_eq!(key(&k, false), None);
    }
}

#[cfg(test)]
mod ui_tests;
#[cfg(test)]
mod extras_tests;
