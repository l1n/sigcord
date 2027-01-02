//! Friend map: a live map of friends who chose to share where they are
//! with each other, in the spirit of Zenly and Bump, with everything going
//! end to end through Signal.
//!
//! * Off by default. Nothing is captured, sent or shown until the person
//!   turns the map on ([`FriendMap::set_enabled`]), and nothing is sent to
//!   a friend until they choose a mode for that friend.
//! * Payloads ride in 1:1 Signal NullMessages, which every Signal app
//!   drops without showing (see [`wire`] and `Backend::send_app_payload`).
//! * Per friend: precise, approximate (the centre of a ~3 km grid cell,
//!   never jittered), frozen (a fixed spot) or ghost, until a time or for
//!   good, with or without place names and weather.
//! * Heartbeat: after a move of 100 m (at most every 30 s) or a change of
//!   settings, and every 10 minutes regardless. Live: every 5 s while a
//!   friend is looking at our pin; their "watching" lapses after 60 s
//!   unless renewed. All of it under hard caps ([`rate::Caps`]).
//! * One of our devices is the location source (by default a phone; a
//!   Mac opts in). Only it captures and sends our location. A device
//!   that becomes the source tells our other devices ([`Payload::Claim`],
//!   to ourselves), and the one that was hands over what it shared
//!   ([`Payload::Handoff`]), so two never send at once.
//! * Visits, named places, the footprint and our own track stay on this
//!   device. Friends see a place's name only if we named it and chose to
//!   share place names with them.
//! * Bursts, asks and shakes ([`burst`], [`ask`], [`shake`]) carry no location.
//! * What someone's doing and their last 24 hours ([`life`]) are worked out
//!   here from what was shared, and never sent.
//! * Stickers ([`stickers`]): put at a spot for chosen friends, or by a
//!   friend's pin for them alone, for a day. Never with our location.
//!
//! [`FriendMap`] is the synchronous state machine: time comes in as an
//! argument and what to send comes out as [`Out`], so it's tested without a
//! network. `Client` (client.rs, `friend_map/client.rs`) drives it.

pub mod atlas;
pub mod closeness;
pub mod ask;
pub mod burst;
pub mod days;
pub mod explored;
mod recap_art;
pub mod extras;
pub mod footprint;
mod forget;
pub mod gates;
pub mod geo;
mod leaving;
pub mod life;
pub mod listening;
pub mod looking;
pub mod no_location;
pub mod own_devices;
pub mod person;
pub mod places;
pub mod rate;
pub mod seen_as;
pub mod shape;
pub mod shake;
pub mod share_editor;
pub mod still;
pub mod status;
pub mod stickers;
pub mod story;
pub mod trip;
pub mod urgency;
pub mod weather;
pub mod waiting;
pub mod widget;
pub mod wire;
pub mod words;

use crate::ids::Aci;
use crate::{tr, tr_n};
use places::{Place, PlaceKind, Visit};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use trip::{Trip, TripDest};
use urgency::Carry;
use wire::{Loc, Payload, TripWire, WireMode};

/// How often things happen. Tests shorten these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timings {
    /// Renew a location at least this often, moved or not.
    pub heartbeat_ms: u64,
    /// A move this far is news...
    pub move_m: f64,
    /// ...sent at most this often (outside live sharing).
    pub move_min_ms: u64,
    /// Approximate locations go out at most this often, on their own
    /// schedule, so the moment we cross into a new cell isn't given away.
    pub approx_every_ms: u64,
    /// While a friend watches: one location this often.
    pub live_ms: u64,
    pub watch_lapse_ms: u64,
    pub watch_renew_ms: u64,
    /// A trip's arrival time is refreshed this often.
    pub trip_every_ms: u64,
    /// Two friends within this many metres...
    pub bump_m: f64,
    /// ...for this long are together, until they're this far apart.
    pub bump_ms: u64,
    pub bump_apart_m: f64,
    /// Unheard for this long, a friend is out of reach.
    pub quiet_ms: u64,
    /// And for this long, their location is forgotten (forget.rs).
    pub forget_ms: u64,
    /// A location this old still counts as where someone is.
    pub fresh_ms: u64,
    pub buzz_gap_ms: u64,
    pub buzz_per_hour: usize,
    /// A location (or a stop) that didn't send is tried again after this
    /// long, then twice that, and so on, to [`RETRY_MAX_MS`].
    pub retry_ms: u64,
    /// A sticker's changes go out at most this often, the last one last.
    pub sticker_every_ms: u64,
    pub weather_ms: u64,
    /// How often the client checks what's due.
    pub tick_ms: u64,
    pub caps: rate::Caps,
    /// Payloads taken from one friend a minute (more are dropped).
    pub inbound_per_minute: usize,
}

const RETRY_MAX_MS: u64 = 15 * 60_000;

impl Default for Timings {
    fn default() -> Self {
        Timings {
            heartbeat_ms: 10 * 60_000,
            move_m: 100.0,
            move_min_ms: 30_000,
            approx_every_ms: 5 * 60_000,
            live_ms: 5_000,
            watch_lapse_ms: 60_000,
            watch_renew_ms: 30_000,
            trip_every_ms: 30_000,
            bump_m: 50.0,
            bump_ms: 2 * 60_000,
            bump_apart_m: 150.0,
            quiet_ms: 45 * 60_000,
            forget_ms: forget::FORGET_MS,
            fresh_ms: 20 * 60_000,
            buzz_gap_ms: 10_000,
            buzz_per_hour: 20,
            retry_ms: 15_000,
            sticker_every_ms: 3_000,
            weather_ms: 30 * 60_000,
            tick_ms: 1_000,
            caps: rate::Caps::default(),
            // Live, and held a burst: 12 and 30.
            inbound_per_minute: 60,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareMode {
    Precise,
    /// Snapped to a ~3 km grid cell's centre.
    Approximate,
    /// Always the same spot.
    Frozen,
    /// They see a ghost: that we share, but not where we are.
    Ghost,
}

impl ShareMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ShareMode::Precise => "precise",
            ShareMode::Approximate => "approximate",
            ShareMode::Frozen => "frozen",
            ShareMode::Ghost => "ghost",
        }
    }
    /// A mode by name; "off" (or anything else) is None.
    pub fn parse(s: &str) -> Option<ShareMode> {
        Some(match s {
            "precise" => ShareMode::Precise,
            "approximate" => ShareMode::Approximate,
            "frozen" => ShareMode::Frozen,
            "ghost" => ShareMode::Ghost,
            _ => return None,
        })
    }
}

/// What we share with one friend.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Share {
    /// None: not sharing (the default for everyone).
    #[serde(default)]
    pub mode: Option<ShareMode>,
    /// Sharing stops at this time (ms); None: until turned off.
    #[serde(default)]
    pub until: Option<u64>,
    /// Where a frozen share shows us.
    #[serde(default)]
    pub frozen: Option<(f64, f64)>,
    /// Send the name of a place of ours we're at.
    #[serde(default)]
    pub place_names: bool,
    /// Send the weather where we are.
    #[serde(default)]
    pub weather: bool,
}

/// A location from this device's GPS (or, in the demo, made up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    /// Accuracy, metres.
    #[serde(default)]
    pub acc: f32,
    /// When it was taken (ms).
    pub at: u64,
    /// m/s and degrees from north, when the platform knows.
    #[serde(default)]
    pub speed: Option<f32>,
    #[serde(default)]
    pub heading: Option<f32>,
    /// Battery percent and charging.
    #[serde(default)]
    pub battery: Option<u8>,
    #[serde(default)]
    pub charging: bool,
}

/// What a friend last told us.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    #[serde(default)]
    pub ghost: bool,
    #[serde(default)]
    pub loc: Option<Loc>,
    #[serde(default)]
    pub battery: Option<u8>,
    /// Which of their devices.
    #[serde(default)]
    pub device: u32,
    /// By our clock. Since when, for what stands (still.rs).
    pub received: u64,
    /// When Signal took the last one: long before, if we were away.
    #[serde(default)]
    pub sent: u64,
}

/// Everything kept on disk.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MapState {
    /// The person turned the map on (after the explanation).
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub shares: BTreeMap<Aci, Share>,
    /// Friends who have had anything from us since we last said stop, so
    /// they're told when we stop (even if that happens while closed).
    #[serde(default)]
    pub told: BTreeSet<Aci>,
    /// Whose Stop is on its way: if the app is closed for good before it's
    /// gone, it's owed again (`new`).
    #[serde(default)]
    pub stopping: BTreeSet<Aci>,
    /// Who a location is on its way to, since when, and which (leaving.rs).
    #[serde(default)]
    pub leaving: BTreeMap<Aci, (u64, Loc)>,
    #[serde(default)]
    pub heard: BTreeMap<Aci, Heard>,
    #[serde(default)]
    pub bumps: BTreeMap<Aci, u32>,
    #[serde(default)]
    pub places: Vec<Place>,
    /// Never sent.
    #[serde(default)]
    pub visits: Vec<Visit>,
    /// Never sent.
    #[serde(default)]
    pub footprint: BTreeSet<u64>,
    #[serde(default)]
    pub trip: Option<Trip>,
    /// Our last fix.
    #[serde(default)]
    pub me: Option<Fix>,
    /// The weather we fetched, when, and for which 0.1° cell.
    #[serde(default)]
    pub weather: Option<(wire::Weather, u64, (i32, i32))>,
    #[serde(default)]
    pub next_id: u32,
    /// Whether this device sends our location (None: the app's default,
    /// [`FriendMap::default_source`]). Only one of our devices does.
    #[serde(default)]
    pub source: Option<bool>,
    /// When this device last became the source (ms): the newest claim wins.
    #[serde(default)]
    pub source_at: u64,
    /// Whose share was chosen here since then: what the old source hands
    /// over, maybe much later, doesn't undo it.
    #[serde(default)]
    pub chosen: BTreeSet<Aci>,
    /// When a location (or a ghost) last went to each friend.
    #[serde(default)]
    pub went: BTreeMap<Aci, u64>,
    /// The ghost or frozen spot each friend has from us, if that's the last
    /// thing they got (still.rs), and when each spot was frozen.
    #[serde(default)]
    pub still: BTreeMap<Aci, String>,
    #[serde(default)]
    pub frozen_at: BTreeMap<Aci, u64>,
    /// Friends' own, sent while we couldn't show them, with the device.
    #[serde(default)]
    pub held: BTreeMap<Aci, (u32, Payload)>,
    #[serde(default)]
    pub stickers: stickers::Stickers,
    #[serde(default)]
    pub extras: extras::Extras,
    /// What the burst wheel offers, chosen on this device (empty: ours).
    #[serde(default)]
    pub burst_quick: Vec<stickers::Art>,
    /// The last 24 hours (life.rs): friends', from what they sent; ours; and
    /// ours as each friend has it, from what went to them.
    #[serde(default)]
    pub lives: BTreeMap<Aci, life::Life>,
    #[serde(default)]
    pub my_life: life::Life,
    #[serde(default)]
    pub given: BTreeMap<Aci, life::Life>,
    /// How far we've opened each friend's story.
    #[serde(default)]
    pub story_seen: BTreeMap<Aci, u64>,
    /// Whose buzzes, bursts and asks are kept quiet here.
    #[serde(default)]
    pub muted: BTreeSet<Aci>,
    #[serde(default)]
    pub asks: Vec<ask::Ask>,
    /// Who may never ask for our location again.
    #[serde(default)]
    pub refused: BTreeSet<Aci>,
    /// Rules by place and by closeness, and what they need remembered.
    #[serde(default)]
    pub gates: gates::Gates,
    /// What our own devices tell each other (own_devices.rs).
    #[serde(default)]
    pub own: own_devices::OwnDevices,
}

/// Something for the client to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Send { to: Aci, payload: Payload, carry: Carry },
    /// To our own other devices.
    Own(Payload),
    Event(MapEvent),
    /// Fetch the weather for this (0.1°-rounded) point.
    Weather { lat: f64, lon: f64 },
}

/// What the apps hear about.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum MapEvent {
    /// Reload the map.
    Changed,
    /// A friend buzzed us: vibrate and notify.
    Buzz { from: Aci },
    /// "You're with X": we've been together a while.
    /// `shaken`: both shook their phones for it. That comes for friends
    /// already together too, with `count` as it was.
    Bump { with: Aci, count: u32, shaken: bool },
    /// A friend's burst, or a held buzz: each time its count grows. Only the
    /// `first` of one is worth a notice.
    Burst { from: Aci, id: u32, kind: &'static str, emoji: String, count: u32, first: bool },
    /// A friend asks us something.
    Ask { from: Aci, kind: shape::AskKind },
    /// A friend answered us: yes, or later.
    Answered { by: Aci, kind: shape::AskKind, yes: bool },
    /// A friend started looking at our pin.
    Watching { by: Aci },
    /// A friend put a sticker up for us (moving it says nothing).
    Sticker { from: Aci, emoji: String, by_pin: bool },
    /// We arrived where our trip was going.
    Arrived { name: String },
    /// A friend's trip arrived.
    FriendArrived { who: Aci, name: String },
}

impl MapEvent {
    /// Whose doing it is; None for the map's own, and ours.
    pub fn whose(&self) -> Option<&Aci> {
        match self {
            MapEvent::Buzz { from } | MapEvent::Burst { from, .. } | MapEvent::Ask { from, .. } | MapEvent::Sticker { from, .. } => Some(from),
            MapEvent::Bump { with, .. } => Some(with),
            MapEvent::Answered { by, .. } | MapEvent::Watching { by } => Some(by),
            MapEvent::FriendArrived { who, .. } => Some(who),
            MapEvent::Changed | MapEvent::Arrived { .. } => None,
        }
    }
}

/// How much location the app should capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Capture {
    /// The map is off: none.
    Off,
    /// The map is on but we share with nobody: only while the map is on
    /// screen (our own pin, the footprint).
    Foreground,
    /// We share: significant changes, in the background too.
    Background,
    /// Someone is watching or we're on a trip: every few seconds.
    Live,
}

/// What a computer's location service is asked for (the phones ask in
/// their own code): how good a fix, how far a move is worth one, and how
/// often. What's sent, how often and how coarsely is ours to decide,
/// whatever comes back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    /// As good as it gets; else `accuracy_m` is plenty.
    pub best: bool,
    pub accuracy_m: f64,
    pub moved_m: f64,
    /// Not more often than this (ms).
    pub every_ms: u64,
}

impl Ask {
    /// Whether `fix` says more than `last`, the one before it, for a
    /// service that can't be told how far or how often (GeoClue can, but
    /// drops a good position that comes soon after a rough one).
    pub fn worth(&self, last: Option<&Fix>, fix: &Fix) -> bool {
        last.is_none_or(|l| fix.acc < l.acc || fix.at >= l.at.saturating_add(self.every_ms) || geo::distance_m((l.lat, l.lon), (fix.lat, fix.lon)) >= self.moved_m)
    }
}

impl Capture {
    /// None: don't look at all, and don't ask to.
    pub fn ask(self) -> Option<Ask> {
        let t = Timings::default();
        let ask = |best, moved_m, every_ms| Some(Ask { best, accuracy_m: 100.0, moved_m, every_ms });
        match self {
            Capture::Off => None,
            Capture::Foreground => ask(false, 50.0, t.live_ms),
            Capture::Background => ask(false, t.move_m, t.move_min_ms),
            Capture::Live => ask(true, 5.0, t.live_ms),
        }
    }
}

/// The last location payload sent to a friend.
#[derive(Clone, Debug)]
pub struct SentMark {
    at: u64,
    /// As it went; `chosen`: as we share, which our rules may lower.
    mode: ShareMode,
    chosen: ShareMode,
    on_trip: Option<u32>,
    share: Share,
    pos: Option<(f64, f64)>,
    fix_at: u64,
    live: bool,
    place: Option<String>,
    trip: Option<(u32, Option<u32>, bool, bool)>,
    weather: bool,
}

/// Sends to a friend that fail: how many in a row, when to try again, and
/// whether the last was a stop.
#[derive(Clone, Copy, Debug)]
pub struct Failing {
    times: u32,
    next: u64,
    stop: bool,
}

/// A day of one every 30 s, which nobody's app sends more of.
const LATE_PER_HOUR: usize = 2_880;

pub struct FriendMap {
    pub state: MapState,
    pub timings: Timings,
    /// Whether this device is the location source until told otherwise:
    /// phones are, a Mac isn't (it opts in).
    pub default_source: bool,
    /// The packs installed in our Signal, once known.
    pub packs: Option<BTreeSet<crate::ids::PackRef>>,
    /// Friends watching us, until.
    watchers: HashMap<Aci, u64>,
    /// Friends we're watching, and when we last said so (0: say it now).
    watching: HashMap<Aci, u64>,
    sent: HashMap<Aci, SentMark>,
    failing: HashMap<Aci, Failing>,
    limiter: rate::Limiter,
    inbound: rate::Limiter,
    /// Co-presence: near since; together (counted, until apart).
    pub near: HashMap<Aci, u64>,
    together: BTreeSet<Aci>,
    /// Friends near each other: since when, and whether they're together.
    pairs: BTreeMap<(Aci, Aci), (u64, bool)>,
    buzzes: HashMap<Aci, VecDeque<u64>>,
    /// When each friend buzzed us in the last hour, and last arrived anywhere.
    buzzes_in: HashMap<Aci, VecDeque<u64>>,
    arrived_at: HashMap<Aci, u64>,
    /// Locations let in past the inbound cap, as from while we slept.
    late: rate::Limiter,
    buzzed_by: HashMap<Aci, u64>,
    dwell: Option<places::Dwell>,
    track: VecDeque<trip::TrackPoint>,
    weather_asked: u64,
    /// Weather fetches failed in a row (each doubles the wait before the next).
    weather_fails: u32,
    pruned: u64,
    dirty: bool,
    sticker_memory: stickers::Memory,
    pub extras: extras::Memory,
    pub bursts: burst::Bursts,
    shakes: shake::Shakes,
    /// This run asked our other devices whom we share with (own_devices.rs).
    asked_whom: bool,
}

/// Round to about a metre.
fn r5(v: f64) -> f64 {
    geo::round_to(v, 5)
}

impl FriendMap {
    pub fn new(state: MapState, timings: Timings) -> Self {
        let mut m = FriendMap {
            state,
            timings,
            default_source: true,
            packs: None,
            watchers: HashMap::new(),
            watching: HashMap::new(),
            sent: HashMap::new(),
            failing: HashMap::new(),
            limiter: Default::default(),
            inbound: Default::default(),
            near: HashMap::new(),
            together: BTreeSet::new(),
            pairs: BTreeMap::new(),
            buzzes: HashMap::new(),
            buzzes_in: HashMap::new(),
            arrived_at: HashMap::new(),
            late: rate::Limiter::default(),
            buzzed_by: HashMap::new(),
            dwell: None,
            track: VecDeque::new(),
            weather_asked: 0,
            weather_fails: 0,
            pruned: 0,
            dirty: false,
            sticker_memory: Default::default(),
            extras: Default::default(),
            bursts: Default::default(),
            shakes: Default::default(),
            asked_whom: false,
        };
        for f in std::mem::take(&mut m.state.stopping) {
            m.state.told.insert(f.clone());
            m.state.gates.take_back.insert(f);
        }
        m.leaving_resume();
        m.days_resume();
        m
    }

    /// Whether the state changed since last asked (so it's saved).
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    fn changed(&mut self, out: &mut Vec<Out>) {
        self.dirty = true;
        if !out.contains(&Out::Event(MapEvent::Changed)) {
            out.push(Out::Event(MapEvent::Changed));
        }
    }

    fn trip_to(&self, friend: &Aci) -> bool {
        self.state.trip.as_ref().is_some_and(|t| t.ended.is_none() && t.to.contains(friend))
    }

    /// Whether this device sends our location.
    pub fn is_source(&self) -> bool {
        self.state.source.unwrap_or(self.default_source)
    }

    /// How we share with `friend` from this device right now (None: we
    /// don't, or another of our devices does).
    pub fn mode_for(&self, friend: &Aci, now: u64) -> Option<ShareMode> {
        if !self.is_source() {
            return None;
        }
        self.chosen_mode(friend, now)
    }

    /// How we chose to share with `friend`, whichever device sends it.
    fn chosen_mode(&self, friend: &Aci, now: u64) -> Option<ShareMode> {
        if !self.state.enabled {
            return None;
        }
        // A trip we share with them shows where we are, whatever else.
        if self.trip_to(friend) {
            return Some(ShareMode::Precise);
        }
        let s = self.state.shares.get(friend)?;
        if s.until.is_some_and(|u| now >= u) {
            return None;
        }
        s.mode
    }

    /// Whether `who` is on our map at all (we share with them, or they
    /// with us): only they may buzz us.
    pub fn is_friend(&self, who: &Aci, now: u64) -> bool {
        self.chosen_mode(who, now).is_some() || self.state.heard.contains_key(who) || self.shown_to(who)
    }

    /// How much location the app should capture.
    pub fn capture(&self, now: u64) -> Capture {
        // Another of our devices is the source: this one never looks.
        if !self.state.enabled || !self.is_source() {
            return Capture::Off;
        }
        let watched = self.watchers.iter().any(|(f, until)| *until > now && self.given_mode(f, now) == Some(ShareMode::Precise));
        if watched || self.state.trip.as_ref().is_some_and(|t| t.ended.is_none()) {
            return Capture::Live;
        }
        let sharing = self.state.shares.keys().any(|f| matches!(self.mode_for(f, now), Some(ShareMode::Precise | ShareMode::Approximate)));
        if sharing {
            Capture::Background
        } else {
            Capture::Foreground
        }
    }

    // ----------------------------------------------------------- choices

    pub fn set_enabled(&mut self, on: bool, now: u64) -> Vec<Out> {
        let mut out = vec![];
        if self.state.enabled == on {
            return out;
        }
        self.state.enabled = on;
        self.own_anew();
        if on && self.is_source() {
            self.claim(now, &mut out);
        }
        if !on {
            // Off means off: friends are told, watching stops, a trip ends.
            for f in self.watching.keys().cloned().collect::<Vec<_>>() {
                self.limiter.note(&f, now);
                out.push(Out::send(f, Payload::Watch { on: false }));
            }
            self.watching.clear();
            self.watchers.clear();
            self.state.trip = None;
            // What friends shared goes too: we no longer listen.
            self.hold_all();
            self.state.heard.clear();
            self.near.clear();
            self.together.clear();
            self.pairs.clear();
            self.state.lives.clear();
            self.state.given.clear();
            self.state.story_seen.clear();
            self.state.my_life = Default::default();
            self.bursts = Default::default();
            self.stickers_off(now, &mut out);
            self.extras_off(now, &mut out);
        }
        self.changed(&mut out);
        self.run(now, &mut out);
        out
    }

    /// Make this device the one that sends our location (our other
    /// devices stop and hand over what they shared), or stop it doing so
    /// (friends are told, as when sharing stops).
    pub fn set_source(&mut self, on: bool, now: u64) -> Vec<Out> {
        let mut out = vec![];
        if self.state.source == Some(on) {
            return out;
        }
        self.state.source = Some(on);
        self.own_anew();
        if on && self.state.enabled {
            self.claim(now, &mut out);
        }
        if on {
            self.state.gates.unkept = false;
        } else {
            self.watchers.clear();
            self.state.trip = None;
        }
        self.changed(&mut out);
        self.run(now, &mut out);
        out
    }

    fn claim(&mut self, now: u64, out: &mut Vec<Out>) {
        self.state.source_at = now;
        self.state.chosen.clear();
        self.tell_own(Payload::Claim { at: now, rules: true }, out);
    }

    /// A payload from another of our own devices.
    pub fn receive_own(&mut self, payload: Payload, now: u64) -> Vec<Out> {
        let mut out = vec![];
        if !self.state.enabled {
            // The map is off here, but turned on again it mustn't take our
            // location back from the device that has it now.
            match payload {
                Payload::Claim { at, .. } => {
                    if self.is_source() && at >= self.state.source_at {
                        self.state.source = Some(false);
                        self.dirty = true;
                    }
                    self.rules_for_claim(now, &mut out);
                }
                Payload::Rules { r } => self.receive_rules(&r, now, &mut out),
                Payload::Kept { at } => self.receive_kept(at, &mut out),
                _ => {}
            }
            return out;
        }
        match payload {
            // A newer source: stop, and hand over what we shared. Friends
            // aren't told to stop (the new source carries on); they keep
            // whichever of our locations is newest.
            Payload::Claim { at, rules } if self.is_source() && at >= self.state.source_at => {
                self.state.source = Some(false);
                // (The new one says whom it shares with.)
                self.own_anew();
                self.asked_whom = true;
                self.state.told.clear();
                self.state.leaving.clear();
                self.watchers.clear();
                self.sent.clear();
                self.state.still.clear();
                let trip = self.state.trip.take();
                let g = &mut self.state.gates;
                g.had.clear();
                g.take_back.clear();
                // Till it says it keeps them.
                g.unkept = !g.rules.is_none();
                g.told_at = now;
                let (shares, trip) = if rules { (self.state.shares.clone(), trip) } else { self.lower_for_old(trip) };
                let rules = (!self.state.gates.rules.is_none()).then(|| self.state.gates.rules.clone());
                self.tell_own(Payload::Handoff { at, shares, trip, frozen_at: self.state.frozen_at.clone(), rules }, &mut out);
                self.changed(&mut out);
            }
            // The answer to our claim: share as the old source did.
            Payload::Handoff { at, shares, trip, frozen_at, rules } if self.is_source() && at == self.state.source_at => {
                // Before anything's shared by it.
                self.receive_rules(&rules.unwrap_or_default(), now, &mut out);
                for (a, t) in frozen_at.into_iter().filter(|(a, _)| !self.state.chosen.contains(a)) {
                    self.state.frozen_at.insert(a, t);
                }
                let mut shares = shares;
                self.raise_again(&mut shares, now);
                for a in &self.state.chosen {
                    match self.state.shares.get(a) {
                        Some(s) => shares.insert(a.clone(), s.clone()),
                        None => shares.remove(a),
                    };
                }
                // The old source told them, so stopping is ours to say.
                self.state.told.extend(shares.iter().filter(|(_, s)| s.mode.is_some()).map(|(a, _)| a.clone()));
                self.state.shares = shares;
                if self.state.trip.is_none() {
                    self.state.trip = trip;
                }
                self.changed(&mut out);
                self.run(now, &mut out);
            }
            Payload::OwnSticker(m) => self.receive_own_sticker(m, now, &mut out),
            Payload::Claim { .. } => self.rules_for_claim(now, &mut out),
            Payload::Rules { r } => self.receive_rules(&r, now, &mut out),
            Payload::Kept { at } => self.receive_kept(at, &mut out),
            Payload::Sharing { to } => self.receive_sharing(to, &mut out),
            Payload::Whom => self.receive_whom(now, &mut out),
            _ => {}
        }
        out
    }

    pub fn set_share(&mut self, friend: &Aci, share: Share, now: u64) -> Result<Vec<Out>, String> {
        self.set_share_as(friend, share, None, now)
    }

    /// With what holds for them (gates.rs), so that neither goes without
    /// the other.
    pub fn set_share_as(&mut self, friend: &Aci, share: Share, person: Option<gates::PersonRules>, now: u64) -> Result<Vec<Out>, String> {
        if let Some((lat, lon)) = share.frozen {
            if !geo::valid(lat, lon) {
                return Err(tr!("That isn't a place on Earth.").into());
            }
        }
        if share.mode == Some(ShareMode::Frozen) && share.frozen.is_none() && self.state.me.is_none() {
            return Err(tr!("Pick a spot to freeze at.", in "where friends see you from then on").into());
        }
        let mut share = share;
        if share.mode == Some(ShareMode::Frozen) && share.frozen.is_none() {
            share.frozen = self.state.me.map(|m| (m.lat, m.lon));
        }
        if let (Some(ShareMode::Frozen), Some(spot)) = (share.mode, share.frozen) {
            let mut rules = self.state.gates.rules.clone();
            if let Some(p) = person {
                gates::set_person(&mut rules, friend, p, now);
            }
            if self.keeps_from(&rules, friend, spot) {
                return Err(tr!("That spot is in one of your protected areas: pick another way to share, or make them a close friend.").into());
            }
        }
        let mut out = vec![];
        let before = self.helds(now);
        if let Some(p) = person {
            self.edit_rules(now, &mut out, |r, at| gates::set_person(r, friend, p, at));
        }
        self.state.chosen.insert(friend.clone());
        if share == Share::default() {
            self.state.shares.remove(friend);
        } else {
            if share.mode.is_some() {
                self.shared_as_asked(friend, now);
            }
            if share.mode == Some(ShareMode::Frozen) && self.frozen_since(friend, &share).is_none() {
                self.state.frozen_at.insert(friend.clone(), now);
            }
            self.state.shares.insert(friend.clone(), share);
        }
        if matches!(self.mode_for(friend, now), None | Some(ShareMode::Ghost)) {
            self.watchers.remove(friend);
        }
        if person.is_some() {
            self.held_anew(&before, now);
        }
        self.changed(&mut out);
        self.run(now, &mut out);
        Ok(out)
    }

    /// People we've blocked get nothing more from our map and leave it: the
    /// share goes (unblocking doesn't bring it back), they're off a trip,
    /// and their pin is forgotten. They're told we stopped, as when a share
    /// is turned off, so our last location doesn't stay on their map.
    pub fn drop_blocked(&mut self, blocked: &[Aci], now: u64) -> Vec<Out> {
        let mut out = vec![];
        let mut any = false;
        for who in blocked {
            if self.state.gates.rules.is_close(who) {
                any |= self.edit_rules(now, &mut out, |r, at| gates::set_person(r, who, gates::PersonRules { close: false, city: r.city_of(who) }, at));
            }
            any |= self.state.shares.remove(who).is_some();
            if self.state.heard.remove(who).is_some() {
                any = true;
                self.day_forget(who, now);
            }
            self.drop_bursts(who);
            any |= self.state.held.remove(who).is_some();
            let asks = self.state.asks.len();
            self.state.asks.retain(|a| &a.who != who);
            any |= self.state.asks.len() != asks;
            any |= self.watchers.remove(who).is_some();
            any |= self.watching.remove(who).is_some();
            any |= self.extras_blocked(who);
            let Some(t) = self.state.trip.as_mut() else { continue };
            let theirs = matches!(&t.dest, TripDest::Friend { aci, .. } if aci == who);
            let was = t.to.remove(who);
            any |= theirs || was;
            if theirs || (was && t.to.is_empty()) {
                self.finish_trip(now, false, &mut out);
            }
        }
        if any {
            self.changed(&mut out);
            self.run(now, &mut out);
        }
        out
    }

    /// Start (or stop) looking at a friend's pin.
    pub fn watch(&mut self, friend: &Aci, on: bool, now: u64) -> Vec<Out> {
        let mut out = vec![];
        if !self.state.enabled {
            return out;
        }
        if on {
            if !self.state.heard.contains_key(friend) {
                return out;
            }
            self.watching.entry(friend.clone()).or_insert(0);
        } else if self.watching.remove(friend).is_some() && self.limiter.allow(friend, now, &self.timings.caps) {
            out.push(Out::send(friend.clone(), Payload::Watch { on: false }));
        }
        self.run(now, &mut out);
        out
    }

    pub fn buzz(&mut self, friend: &Aci, now: u64) -> Result<Vec<Out>, String> {
        if !self.state.enabled {
            return Err(tr!("Turn the map on first.").into());
        }
        if !self.is_friend(friend, now) {
            return Err(tr!("You can only buzz friends on your map.").into());
        }
        let t = self.timings;
        let q = self.buzzes.entry(friend.clone()).or_default();
        while q.front().is_some_and(|x| now.saturating_sub(*x) >= 3_600_000) {
            q.pop_front();
        }
        if q.back().is_some_and(|x| now.saturating_sub(*x) < t.buzz_gap_ms) {
            return Err(tr!("Give it a few seconds before buzzing again.").into());
        }
        if q.len() >= t.buzz_per_hour {
            return Err(tr!("That's a lot of buzzing: try again later.").into());
        }
        if !self.limiter.allow_act(now, &t.caps) {
            return Err(tr!("Too many updates to your friends just now: try again in a minute.").into());
        }
        q.push_back(now);
        Ok(vec![Out::send(friend.clone(), Payload::Buzz)])
    }

    /// The buzz from `at` never went: it doesn't hold up the next.
    pub fn buzz_failed(&mut self, friend: &Aci, at: u64) {
        if let Some(q) = self.buzzes.get_mut(friend) {
            q.retain(|x| *x != at);
        }
    }

    /// Start "On my way" to a place or a friend, shared live with `to`
    /// (and always with the friend we're going to).
    pub fn start_trip(&mut self, dest: TripDest, to: BTreeSet<Aci>, now: u64) -> Result<Vec<Out>, String> {
        self.start_trip_as(dest, to, false, now)
    }

    /// `open`: shown the whole way, whatever our rules keep from them, as
    /// the person chose when asked ([`Self::trip_ask`]).
    pub fn start_trip_as(&mut self, dest: TripDest, to: BTreeSet<Aci>, open: bool, now: u64) -> Result<Vec<Out>, String> {
        if !self.state.enabled {
            return Err(tr!("Turn the map on first.").into());
        }
        let mut to = to;
        match &dest {
            TripDest::Place { lat, lon, name } => {
                if !geo::valid(*lat, *lon) {
                    return Err(tr!("That isn't a place on Earth.").into());
                }
                if name.trim().is_empty() {
                    return Err(tr!("Name the place.", in "you're on your way to").into());
                }
            }
            TripDest::Friend { aci, .. } => {
                to.insert(aci.clone());
            }
        }
        if to.is_empty() {
            return Err(tr!("Choose who sees your trip.").into());
        }
        self.state.next_id = self.state.next_id.wrapping_add(1);
        let name = self.dest_name(&dest);
        self.state.trip = Some(Trip { id: self.state.next_id, dest, to, started: now, ended: None, open });
        self.day_trip(self.state.next_id, name, false, false, now);
        let mut out = vec![];
        self.changed(&mut out);
        self.run(now, &mut out);
        Ok(out)
    }

    pub fn end_trip(&mut self, now: u64) -> Vec<Out> {
        let mut out = vec![];
        self.finish_trip(now, false, &mut out);
        self.run(now, &mut out);
        out
    }

    fn finish_trip(&mut self, now: u64, arrived: bool, out: &mut Vec<Out>) {
        let Some(t) = self.state.trip.as_mut().filter(|t| t.ended.is_none()) else { return };
        t.ended = Some((now, arrived));
        let t = t.clone();
        self.judge(now);
        // Everyone on it hears how it ended, caps or not.
        // Where a rule holds, the end says that we've got there: nothing goes.
        for f in &t.to {
            if self.held_to(f, ShareMode::Precise, &Share::default(), now) != gates::Held::No {
                continue;
            }
            if let Some(p) = self.payload_for(f, ShareMode::Precise, &Share::default(), now, false, Some(&t)) {
                self.limiter.note(f, now);
                self.state.told.insert(f.clone());
                // What they had from us is gone, a frozen spot too: their
                // share goes out again after this, also when the trip was
                // over as it began.
                self.state.still.remove(f);
                self.sent.remove(f);
                out.push(Out::send(f.clone(), p));
            }
        }
        self.day_trip(t.id, self.dest_name(&t.dest), true, arrived, now);
        if arrived {
            out.push(Out::Event(MapEvent::Arrived { name: self.dest_name(&t.dest) }));
        }
        self.state.trip = None;
        self.changed(out);
    }

    fn dest_name(&self, d: &TripDest) -> String {
        match d {
            TripDest::Place { name, .. } => name.clone(),
            TripDest::Friend { name, .. } => name.clone(),
        }
    }

    pub fn add_place(&mut self, name: &str, kind: PlaceKind, lat: f64, lon: f64, radius_m: Option<u32>, now: u64) -> Result<(String, Vec<Out>), String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > wire::MAX_NAME {
            return Err(tr_n!(n = wire::MAX_NAME, "A place's name is 1 to {n} characters."));
        }
        if !geo::valid(lat, lon) {
            return Err(tr!("That isn't a place on Earth.").into());
        }
        if self.state.places.len() >= places::MAX_PLACES {
            return Err(tr!("That's as many places as you can name.").into());
        }
        // One home and one work: naming another moves it.
        let old: Vec<Place> = self.state.places.iter().filter(|p| kind != PlaceKind::Custom && p.kind == kind).cloned().collect();
        self.state.places.retain(|p| kind == PlaceKind::Custom || p.kind != kind);
        self.state.next_id = self.state.next_id.wrapping_add(1);
        let id = format!("p{}", self.state.next_id);
        let radius_m = radius_m.unwrap_or(places::VISIT_RADIUS_M as u32).clamp(25, 1000);
        self.state.places.push(Place { id: id.clone(), name: name.to_string(), kind, lat, lon, radius_m });
        for v in &mut self.state.visits {
            if v.place.is_none() && geo::distance_m((v.lat, v.lon), (lat, lon)) <= radius_m as f64 {
                v.place = Some(id.clone());
            }
        }
        let mut out = self.area_follows(&old, &id, now);
        self.changed(&mut out);
        Ok((id, out))
    }

    pub fn remove_place(&mut self, id: &str) -> Vec<Out> {
        let mut out = vec![];
        let before = self.state.places.len();
        self.state.places.retain(|p| p.id != id);
        if self.state.places.len() != before {
            for v in &mut self.state.visits {
                if v.place.as_deref() == Some(id) {
                    v.place = None;
                }
            }
            self.changed(&mut out);
        }
        out
    }

    /// Forget visits (all of them, or one).
    pub fn clear_visits(&mut self, start: Option<u64>) -> Vec<Out> {
        let mut out = vec![];
        match start {
            Some(s) => self.state.visits.retain(|v| v.start != s),
            None => self.state.visits.clear(),
        }
        self.dwell = None;
        self.changed(&mut out);
        out
    }

    pub fn clear_footprint(&mut self) -> Vec<Out> {
        let mut out = vec![];
        self.state.footprint.clear();
        self.state.extras.explored.clear();
        self.changed(&mut out);
        out
    }

    // ------------------------------------------------------------- input

    /// A new fix from this device.
    pub fn fix(&mut self, f: Fix, now: u64) -> Vec<Out> {
        let mut out = vec![];
        if !self.state.enabled || !geo::valid(f.lat, f.lon) {
            return out;
        }
        // Platforms sometimes hand back an old cached fix; never go back,
        // unless the last came from a clock ahead of ours.
        let f = Fix { at: f.at.min(now), ..f };
        if self.state.me.is_some_and(|m| m.at > f.at && m.at <= now) {
            return out;
        }
        let was = self.state.me;
        let prev = was.map(|m| (m.lat, m.lon, m.at));
        let f = Fix { battery: f.battery.map(|b| b.min(100)), ..f };
        self.state.me = Some(f);
        self.day_fix(&f);
        self.track.push_back((f.lat, f.lon, f.at, f.speed));
        while self.track.len() > 200 || self.track.front().is_some_and(|p| f.at.saturating_sub(p.2) > 2 * trip::SPEED_WINDOW_MS) {
            self.track.pop_front();
        }
        let new = footprint::add(&mut self.state.footprint, prev, f.lat, f.lon, f.at);
        self.extras_fix(was, &f, &new);
        places::on_fix(&mut self.dwell, &mut self.state.visits, &self.state.places, Some((f.lat, f.lon, f.at)), now);
        self.changed(&mut out);
        self.run(now, &mut out);
        out
    }

    /// Time passing.
    pub fn tick(&mut self, now: u64) -> Vec<Out> {
        let mut out = vec![];
        self.run(now, &mut out);
        self.own_due(now, &mut out);
        out
    }

    /// The weather we asked for.
    pub fn set_weather(&mut self, w: wire::Weather, lat: f64, lon: f64, now: u64) {
        let cell = ((lat * 10.0).round() as i32, (lon * 10.0).round() as i32);
        self.state.weather = Some((w, now, cell));
        self.weather_fails = 0;
        self.dirty = true;
    }

    /// The weather we asked for didn't come.
    pub fn weather_failed(&mut self) {
        self.weather_fails = self.weather_fails.saturating_add(1);
    }

    /// How a send to a friend went. One that failed doesn't count: it's
    /// tried again, less often each time.
    pub fn sent(&mut self, to: &Aci, payload: &Payload, now: u64, ok: bool) {
        let stop = matches!(payload, Payload::Stop);
        if !stop && !matches!(payload, Payload::Loc(_) | Payload::Ghost) {
            if !ok {
                self.extras_failed(to, payload, now);
            }
            return;
        }
        self.dirty = true;
        self.left(to, payload);
        if stop {
            self.state.stopping.remove(to);
        }
        if ok {
            self.failing.remove(to);
            // Taken back, or replaced by one they may have.
            if stop || !self.quiet_to(to, now) {
                self.state.gates.take_back.remove(to);
            }
            if stop {
                self.state.went.remove(to);
                self.state.gates.had.remove(to);
            } else {
                self.state.went.insert(to.clone(), now);
                match payload {
                    Payload::Loc(l) => self.state.gates.had.insert(to.clone(), (now, l.clone())),
                    _ => self.state.gates.had.remove(to),
                };
                if let Some(said) = still::said(payload).filter(|_| self.mode_for(to, now).is_some_and(still::stands)) {
                    self.state.still.insert(to.clone(), said);
                }
                self.day_given(to, if let Payload::Loc(l) = payload { Some(l) } else { None }, now);
            }
            return;
        }
        let times = self.failing.get(to).filter(|f| f.stop == stop).map_or(0, |f| f.times) + 1;
        self.failing.insert(to.clone(), Failing { times, next: now + self.retry_wait(times), stop });
        if stop {
            self.state.told.insert(to.clone());
            // Owed until it gets through, whatever we share by then.
            self.state.gates.take_back.insert(to.clone());
        }
    }

    fn retry_wait(&self, times: u32) -> u64 {
        (self.timings.retry_ms << (times - 1).min(10)).min(RETRY_MAX_MS)
    }

    /// A payload from a friend, or nothing if it's ignored ([`Self::take_in`]).
    #[cfg(test)]
    fn receive(&mut self, from: &Aci, device: u32, payload: Payload, now: u64, trusted: bool) -> Vec<Out> {
        self.take_in(from, device, payload, now, trusted).unwrap_or_default()
    }

    /// A payload from a friend. `trusted`: not blocked, and someone we
    /// talk to or share with (strangers' payloads are dropped). Why it's
    /// ignored, if it is, names nobody.
    // Not translated: for the log.
    pub fn take_in(&mut self, from: &Aci, device: u32, payload: Payload, now: u64, trusted: bool) -> Result<Vec<Out>, &'static str> {
        self.take_in_sent(from, device, payload, now, now, trusted)
    }

    /// One that Signal took at `sent`, and may have kept till we were back.
    // Not translated: for the log.
    pub fn take_in_sent(&mut self, from: &Aci, device: u32, payload: Payload, sent: u64, now: u64, trusted: bool) -> Result<Vec<Out>, &'static str> {
        let mut out = vec![];
        if !self.state.enabled {
            return Err("the map is off here");
        }
        if !trusted {
            return Err("from someone blocked, or a message request");
        }
        let sent = sent.min(now);
        if let Some(said) = self.day_late(from, &payload, sent, now) {
            return said;
        }
        let caps = rate::Caps { per_friend_minute: self.timings.inbound_per_minute, per_friend_hour: usize::MAX, all_minute: usize::MAX, all_hour: usize::MAX, acts_minute: 0, acts_hour: 0 };
        // A phone that slept gets hours of locations at once: the buzz
        // among them must show (it has a limit of its own), and a Stop
        // must count.
        // Nor do those from while it slept count, so the newest gets in; one
        // every 20 s at most of any time, and no more than a day has, so they
        // do end.
        let late = matches!(&payload, Payload::Loc(l) if l.at + 60_000 < now && self.state.heard.get(from).and_then(|h| h.loc.as_ref()).is_none_or(|h| l.at >= h.at + 20_000))
            && self.late.allow(from, now, &rate::Caps { per_friend_minute: usize::MAX, per_friend_hour: LATE_PER_HOUR, ..caps });
        if !late && !matches!(payload, Payload::Buzz | Payload::Stop) && !self.inbound.allow(from, now, &caps) {
            return Err("too many from them at once");
        }
        let new = !self.state.heard.contains_key(from);
        if matches!(payload, Payload::Loc(_) | Payload::Ghost | Payload::Stop) {
            self.state.held.remove(from);
        }
        match payload {
            Payload::Loc(loc) => {
                // Another of their devices may share too: keep the newest.
                // One device's come in order, though a time may go back:
                // approximate and frozen ones say only the minute.
                if self.state.heard.get(from).is_some_and(|h| h.device != device && h.loc.as_ref().is_some_and(|l| l.at.min(now) > loc.at)) {
                    return Err("older than their other device's");
                }
                let before = self.state.heard.get(from).and_then(|h| h.loc.as_ref()).and_then(|l| l.tr.clone());
                if let Some(tr) = &loc.tr {
                    let new_arrival = tr.arr && before.as_ref().is_none_or(|b| b.id != tr.id || !b.arr);
                    // An app can make up trips: one notice in ten minutes.
                    let news = new_arrival && !self.state.muted.contains(from) && self.arrived_at.get(from).is_none_or(|t| now.saturating_sub(*t) >= 10 * 60_000);
                    if news {
                        self.arrived_at.insert(from.clone(), now);
                        out.push(Out::Event(MapEvent::FriendArrived { who: from.clone(), name: tr.n.clone() }));
                    }
                }
                let (loc, received) = if loc.m == WireMode::Frozen { self.hear_frozen(from, loc, now) } else { (loc, now) };
                let battery = loc.bt;
                self.day_heard(from, &loc, now);
                self.state.heard.insert(from.clone(), Heard { ghost: false, loc: Some(loc), battery, device, received, sent });
            }
            Payload::Ghost => {
                // Since when, not when last: an older build says so again and
                // again, as long as it's in use.
                let since = self.state.heard.get(from).filter(|h| h.ghost).map_or(now, |h| h.received);
                self.day_forget(from, now);
                self.state.heard.insert(from.clone(), Heard { ghost: true, loc: None, battery: None, device, received: since, sent });
                self.watching.remove(from);
            }
            Payload::Stop => {
                if !self.state.heard.contains_key(from) {
                    return Err("nothing of theirs is on the map");
                }
                self.off_map(from, now);
                self.extras_gone(from);
            }
            Payload::Watch { on } => {
                // Whoever can look at our pin is seen looking; only for a
                // precise one does that make us go live (`run`, `capture`).
                if matches!(self.mode_for(from, now), None | Some(ShareMode::Ghost)) {
                    return Err("this device doesn't send them a pin");
                }
                if on {
                    if self.watchers.insert(from.clone(), now + self.timings.watch_lapse_ms).is_none_or(|u| u <= now) {
                        out.push(Out::Event(MapEvent::Watching { by: from.clone() }));
                    }
                } else if self.watchers.remove(from).is_none() {
                    return Ok(out);
                }
            }
            Payload::Buzz => {
                if !self.is_friend(from, now) {
                    return Err("not from a friend this device knows on the map");
                }
                if self.state.muted.contains(from) {
                    return Err("their buzzes are muted");
                }
                if self.buzzed_by.get(from).is_some_and(|t| now.saturating_sub(*t) < self.timings.buzz_gap_ms) {
                    return Err("too soon after their last");
                }
                // Their app holds to this too; one that doesn't gains nothing.
                let q = self.buzzes_in.entry(from.clone()).or_default();
                while q.front().is_some_and(|x| now.saturating_sub(*x) >= 3_600_000) {
                    q.pop_front();
                }
                if q.len() >= self.timings.buzz_per_hour {
                    return Err("too many buzzes from them");
                }
                q.push_back(now);
                self.buzzed_by.insert(from.clone(), now);
                out.push(Out::Event(MapEvent::Buzz { from: from.clone() }));
                return Ok(out);
            }
            Payload::Burst(w) => {
                self.receive_burst(from, w, now, &mut out)?;
                return Ok(out);
            }
            Payload::Ask { k, id } => {
                self.receive_ask(from, k, id, now, &mut out)?;
                return Ok(out);
            }
            Payload::Answer { k, id, y } => {
                self.receive_answer(from, k, id, y, now, &mut out)?;
                return Ok(out);
            }
            Payload::Shake => {
                self.receive_shake(from, now, &mut out)?;
                return Ok(out);
            }
            Payload::Sticker(s) => {
                self.receive_sticker(from, s, now, &mut out);
                return Ok(out);
            }
            Payload::Unstick { id } => {
                self.receive_unstick(from, id, &mut out);
                return Ok(out);
            }
            p @ (Payload::Music { .. } | Payload::Explored { .. }) => {
                if !self.extras_heard(from, p, now) {
                    return Err("not from a friend this device knows on the map");
                }
                out.push(Out::Event(MapEvent::Changed));
                return Ok(out);
            }
            // Only our own devices send these (receive_own).
            Payload::Claim { .. } | Payload::Handoff { .. } | Payload::OwnSticker(_) | Payload::Rules { .. } | Payload::Kept { .. } | Payload::Sharing { .. } | Payload::Whom => return Err("only our own devices send it"),
        }
        // They've just turned their map on, or started to share: what we
        // sent before may be gone there, so they get ours now, not at the
        // next heartbeat.
        if new && self.state.heard.contains_key(from) {
            if let Some(s) = self.sent.get_mut(from) {
                s.at = 0;
            }
            self.asked_and_came(from, now, &mut out);
        }
        self.changed(&mut out);
        self.run(now, &mut out);
        Ok(out)
    }

    // -------------------------------------------------------------- work

    /// Everything that's due: expiries, lapses, stops, locations, watch
    /// renewals, togetherness, visits, the trip and the weather.
    fn run(&mut self, now: u64, out: &mut Vec<Out>) {
        let t = self.timings;
        // Shares that ran out.
        let expired: Vec<Aci> = self.state.shares.iter().filter(|(_, s)| s.mode.is_some() && s.until.is_some_and(|u| now >= u)).map(|(a, _)| a.clone()).collect();
        for f in expired {
            if let Some(s) = self.state.shares.get_mut(&f) {
                s.mode = None;
                s.until = None;
            }
            self.changed(out);
        }
        // Watchers who stopped renewing.
        let before = self.watchers.len();
        self.watchers.retain(|_, until| *until > now);
        if self.watchers.len() != before {
            self.changed(out);
        }
        if !self.state.enabled && self.state.told.is_empty() {
            return;
        }
        // Tell whoever no longer gets anything that we stopped.
        let stop: Vec<Aci> = self.state.told.iter().filter(|f| self.mode_for(f, now).is_none() && !self.failing.get(*f).is_some_and(|x| x.stop && now < x.next)).cloned().collect();
        for f in stop {
            self.say_stop(f, now, out);
        }
        if !self.state.enabled {
            return;
        }
        if self.forget_old(now) {
            self.changed(out);
        }
        self.judge(now);
        self.trip_progress(now, out);
        self.date_frozen(now);
        self.take_back(now, out);
        // Locations.
        let mut friends: BTreeSet<Aci> = self.state.shares.keys().cloned().collect();
        if let Some(tr) = &self.state.trip {
            friends.extend(tr.to.iter().cloned());
        }
        for f in friends {
            let Some(mode) = self.mode_for(&f, now) else { continue };
            let share = self.state.shares.get(&f).cloned().unwrap_or_default();
            // Our rules may give less than we share.
            let (chosen, held) = (mode, self.held_to(&f, mode, &share, now));
            let mode = match held {
                gates::Held::No => mode,
                gates::Held::Quiet => continue,
                gates::Held::Rough(_) => if mode == ShareMode::Frozen { mode } else { ShareMode::Approximate },
            };
            let free = held == gates::Held::No;
            let live = mode == ShareMode::Precise && self.watchers.get(&f).is_some_and(|u| *u > now);
            let trip = self.state.trip.clone().filter(|tr| tr.to.contains(&f));
            let Some(p) = self.payload_for(&f, chosen, &share, now, live, trip.as_ref()) else { continue };
            // They have it: once is all.
            if still::said(&p).is_some_and(|s| self.state.still.get(&f) == Some(&s)) {
                continue;
            }
            // The first since they chose to share, changed what they share
            // or set out is the person's doing.
            // (With one that stands, only the spot is news to them.)
            let same = |s: &Share| if still::stands(mode) { still::same_spot(s.frozen, share.frozen) } else { *s == share };
            // (Where a rule holds, setting out changes nothing they get, and
            // crossing into it or out isn't the person's doing.)
            let on_trip = trip.as_ref().map(|x| x.id);
            let act = self.sent.get(&f).is_none_or(|l| (l.mode != mode && l.chosen != chosen) || !same(&l.share) || (free && l.on_trip != on_trip));
            let setting_out = free && on_trip.is_some() && self.sent.get(&f).is_none_or(|l| l.on_trip != on_trip);
            // After a failure, the next is a try of its own, once its wait
            // is up; else when there's news.
            let due = match self.failing.get(&f) {
                Some(x) => now >= x.next,
                None => self.due(&f, mode, &share, &p, live, free, now),
            };
            if !act && !due {
                continue;
            }
            if !(if act { self.limiter.allow_act(now, &t.caps) } else { self.limiter.allow(&f, now, &t.caps) }) {
                continue;
            }
            // Not again while this one is on its way.
            if let Some(times) = self.failing.get(&f).map(|x| x.times) {
                let next = now + self.retry_wait(times);
                self.failing.insert(f.clone(), Failing { times, next, stop: false });
            }
            let (pos, fix_at, place, tr, weather) = match &p {
                Payload::Loc(l) => (Some((l.la, l.lo)), l.at, l.pl.clone(), l.tr.as_ref().map(|x| (x.id, x.dm, x.end, x.arr)), l.wx.is_some()),
                _ => (None, 0, None, None, false),
            };
            self.state.still.remove(&f);
            self.sent.insert(f.clone(), SentMark { at: now, mode, chosen, on_trip, share, pos, fix_at, live, place, trip: tr, weather });
            if self.state.told.insert(f.clone()) {
                self.dirty = true;
            }
            let carry = if setting_out { Carry::Urgent } else { urgency::of(&p) };
            out.push(Out::Send { to: f, payload: p, carry });
        }
        // "Watching": renewed before it lapses on their side.
        let renew: Vec<Aci> = self.watching.iter().filter(|(_, last)| **last == 0 || now.saturating_sub(**last) >= t.watch_renew_ms).map(|(f, _)| f.clone()).collect();
        for f in renew {
            if self.limiter.allow(&f, now, &t.caps) {
                self.watching.insert(f.clone(), now.max(1));
                out.push(Out::send(f, Payload::Watch { on: true }));
            }
        }
        self.stickers_due(now, out);
        self.extras_due(now, out);
        self.bursts_due(now, out);
        self.asks_due(now, out);
        self.rules_due(now, out);
        self.copresence(now, out);
        if places::on_fix(&mut self.dwell, &mut self.state.visits, &self.state.places, None, now).is_some() {
            self.changed(out);
        }
        self.weather_due(now, out);
        let prune = now.saturating_sub(self.pruned) >= 10 * 60_000;
        self.days_due(now, prune, out);
        if prune {
            self.pruned = now;
            self.limiter.prune(now);
            self.inbound.prune(now);
            self.late.prune(now);
        }
    }

    /// Whether a location payload is due for a friend.
    fn due(&self, f: &Aci, mode: ShareMode, share: &Share, p: &Payload, live: bool, free: bool, now: u64) -> bool {
        let t = &self.timings;
        let Some(last) = self.sent.get(f) else { return true };
        if last.mode == mode && still::stands(mode) {
            return false;
        }
        let elapsed = now.saturating_sub(last.at);
        // A rule begins to hold: on a rough location's own schedule, so that
        // passing through an area doesn't show, nor the moment of getting there.
        if !free && last.mode != mode && &last.share == share {
            return elapsed >= t.approx_every_ms;
        }
        if last.mode != mode || &last.share != share || elapsed >= t.heartbeat_ms {
            return true;
        }
        let Payload::Loc(l) = p else { return false };
        // The weather they asked for has just come in.
        if l.wx.is_some() && !last.weather {
            return true;
        }
        match mode {
            ShareMode::Ghost | ShareMode::Frozen => false,
            ShareMode::Approximate => elapsed >= t.approx_every_ms && last.pos != Some((l.la, l.lo)),
            ShareMode::Precise => {
                let fresh = l.at > last.fix_at;
                let tr = l.tr.as_ref().map(|x| (x.id, x.dm, x.end, x.arr));
                if live && fresh && (!last.live || elapsed >= t.live_ms) {
                    return true;
                }
                // Live ones aren't kept for a device that was away: once
                // nobody looks, one that is says where we ended up.
                if last.live && !live {
                    return true;
                }
                if let (Some(a), Some(b)) = (tr, last.trip) {
                    if (a.0, a.2, a.3) != (b.0, b.2, b.3) || (elapsed >= t.trip_every_ms && a.1 != b.1) {
                        return true;
                    }
                } else if tr.is_some() != last.trip.is_some() {
                    return true;
                }
                if l.pl != last.place {
                    return true;
                }
                let moved = last.pos.map_or(f64::INFINITY, |p| geo::distance_m(p, (l.la, l.lo)));
                moved >= t.move_m && elapsed >= t.move_min_ms
            }
        }
    }

    /// Someone's told that we stopped.
    fn say_stop(&mut self, f: Aci, now: u64, out: &mut Vec<Out>) {
        self.limiter.note(&f, now);
        self.state.told.remove(&f);
        self.sent.remove(&f);
        self.state.still.remove(&f);
        self.state.given.remove(&f);
        self.state.gates.had.remove(&f);
        self.watchers.remove(&f);
        self.state.stopping.insert(f.clone());
        self.dirty = true;
        out.push(Out::send(f, Payload::Stop));
    }

    /// What we'd send a friend now, as the mode and our rules allow.
    fn payload_for(&self, f: &Aci, mode: ShareMode, share: &Share, now: u64, live: bool, trip: Option<&Trip>) -> Option<Payload> {
        self.payload_by(&self.state.gates.rules, f, mode, share, now, live, trip)
    }

    #[allow(clippy::too_many_arguments)]
    fn payload_by(&self, rules: &gates::Rules, f: &Aci, mode: ShareMode, share: &Share, now: u64, live: bool, trip: Option<&Trip>) -> Option<Payload> {
        let me = self.state.me;
        // In an area, always the same rough spot; and to someone who had us
        // exactly, no battery or weather: charging says that we've settled.
        // (Someone who gets rough ones anyway would miss them.)
        let (chosen, held) = (mode, self.held_by(rules, f, mode, share, now).0);
        let (mode, middle) = match held {
            gates::Held::No => (mode, None),
            gates::Held::Quiet => return None,
            gates::Held::Rough(m) => (if mode == ShareMode::Frozen { mode } else { ShareMode::Approximate }, m),
        };
        let bare = chosen == ShareMode::Precise && middle.is_some();
        let battery = me.and_then(|m| m.battery);
        let weather = || {
            let (w, at, _) = self.state.weather?;
            (share.weather && now.saturating_sub(at) <= 3 * self.timings.weather_ms).then_some(w)
        };
        match mode {
            ShareMode::Ghost => Some(Payload::Ghost),
            ShareMode::Frozen => {
                let (lat, lon) = share.frozen.or(me.map(|m| (m.lat, m.lon)))?;
                let (lat, lon, ac) = middle.map_or((lat, lon, 0), |m| geo::approximate(m.0, m.1));
                // The spot and since when. Anything more, or any later time,
                // could give away that we're not where we seem.
                Some(Payload::Loc(Loc {
                    m: WireMode::Frozen,
                    la: r5(lat),
                    lo: r5(lon),
                    ac,
                    at: self.frozen_since(f, share).unwrap_or(now),
                    bt: None,
                    ch: false,
                    sp: None,
                    hd: None,
                    wx: None,
                    pl: None,
                    tr: None,
                    lv: false,
                }))
            }
            ShareMode::Approximate => {
                let m = me?;
                let (lat, lon) = middle.unwrap_or((m.lat, m.lon));
                let (la, lo, ac) = geo::approximate(lat, lon);
                // Only the cell, the minute and the battery: speed, heading,
                // accuracy and place names would all narrow it down.
                Some(Payload::Loc(Loc {
                    m: WireMode::Approximate,
                    la,
                    lo,
                    ac,
                    at: m.at / 60_000 * 60_000,
                    bt: battery.filter(|_| !bare),
                    ch: m.charging && !bare,
                    sp: None,
                    hd: None,
                    wx: weather().filter(|_| !bare),
                    pl: None,
                    tr: None,
                    lv: false,
                }))
            }
            ShareMode::Precise => {
                let m = me?;
                let place = share
                    .place_names
                    .then(|| places::place_at(&self.state.places, m.lat, m.lon).filter(|p| !self.keeps_from(rules, f, (p.lat, p.lon))).map(|p| wire::clip(&p.name)))
                    .flatten();
                Some(Payload::Loc(Loc {
                    m: WireMode::Precise,
                    la: r5(m.lat),
                    lo: r5(m.lon),
                    ac: m.acc.max(0.0).round() as u32,
                    at: m.at,
                    bt: battery,
                    ch: m.charging,
                    sp: m.speed.filter(|s| s.is_finite() && *s >= 0.0).map(|s| (s * 10.0).round() / 10.0),
                    hd: m.heading.filter(|h| h.is_finite()).map(|h| (h.rem_euclid(360.0)).round() as u16 % 360),
                    wx: weather(),
                    pl: place,
                    tr: trip.map(|t| self.trip_wire(rules, t, f, now)),
                    lv: live,
                }))
            }
        }
    }

    /// Where the trip is going, and how far: for a trip to a friend, only
    /// that friend learns how far we are from them (anyone else could
    /// work out where they are from it).
    fn trip_wire(&self, rules: &gates::Rules, t: &Trip, f: &Aci, now: u64) -> TripWire {
        let (end, arr) = match t.ended {
            Some((_, arrived)) => (true, arrived),
            None => (false, false),
        };
        let (d, you) = match &t.dest {
            TripDest::Place { lat, lon, .. } => (Some((r5(*lat), r5(*lon))), false),
            TripDest::Friend { aci, .. } => (None, aci == f),
        };
        let left = self.trip_left(t, now);
        let show = matches!(t.dest, TripDest::Place { .. }) || you;
        let (dm, eta) = match left {
            Some((dist, eta)) if show && !end => (Some(dist.round() as u32), eta),
            _ => (None, None),
        };
        let n = if you { String::new() } else { wire::clip(&self.dest_name(&t.dest)) };
        // To a spot we keep from them: where, how far and by when all give it
        // away, so they hear of somewhere.
        if !t.open && d.is_some_and(|p| self.keeps_from(rules, f, p)) {
            return TripWire { id: t.id, n: places::SOMEWHERE.into(), d: None, you, dm: None, eta: None, end, arr };
        }
        TripWire { id: t.id, n, d, you, dm, eta, end, arr }
    }

    /// Distance (m) and time (s) left on a trip, if we know where it goes.
    fn trip_left(&self, t: &Trip, now: u64) -> Option<(f64, Option<u32>)> {
        let me = self.state.me?;
        let dest = match &t.dest {
            TripDest::Place { lat, lon, .. } => (*lat, *lon),
            TripDest::Friend { aci, .. } => {
                // Only a precise location says how far we have to go.
                let l = self.state.heard.get(aci)?.loc.as_ref()?;
                (l.m == WireMode::Precise).then_some((l.la, l.lo))?
            }
        };
        let dist = geo::distance_m((me.lat, me.lon), dest);
        Some((dist, trip::eta_s(dist, trip::recent_speed(&self.track, now))))
    }

    fn trip_progress(&mut self, now: u64, out: &mut Vec<Out>) {
        let Some(t) = self.state.trip.clone().filter(|t| t.ended.is_none()) else { return };
        if let Some((dist, _)) = self.trip_left(&t, now) {
            // Arrived only on a fix we took after setting out.
            if dist <= trip::ARRIVE_M && self.state.me.is_some_and(|m| m.at >= t.started) {
                self.finish_trip(now, true, out);
            }
        }
    }

    fn copresence(&mut self, now: u64, out: &mut Vec<Out>) {
        let t = self.timings;
        let me = self.state.me.filter(|m| now.saturating_sub(m.at) <= t.fresh_ms);
        let friends: Vec<(Aci, Option<(f64, f64)>)> = self
            .state
            .heard
            .iter()
            .map(|(a, h)| {
                let pos = h.loc.as_ref().filter(|l| l.m == WireMode::Precise && now.saturating_sub(l.at) <= t.fresh_ms).map(|l| (l.la, l.lo));
                (a.clone(), pos)
            })
            .collect();
        for (f, pos) in friends {
            // Both sides sharing precisely, both locations fresh.
            let both = self.given_mode(&f, now) == Some(ShareMode::Precise);
            let (Some(m), Some(p), true) = (me, pos, both) else {
                self.part(&f, now, out);
                continue;
            };
            let d = geo::distance_m((m.lat, m.lon), p);
            if d <= t.bump_m {
                let since = *self.near.entry(f.clone()).or_insert(now);
                if now.saturating_sub(since) >= t.bump_ms {
                    self.meet(&f, false, now, out);
                }
            } else if d > t.bump_apart_m {
                self.part(&f, now, out);
            } else if !self.together.contains(&f) {
                // In between: not near yet, but not a parting either.
                self.near.remove(&f);
            }
        }
    }

    /// We're with them from now, and it counts; unless we were already. Then
    /// a shake still shows on both phones, with the count as it was.
    fn meet(&mut self, who: &Aci, shaken: bool, now: u64, out: &mut Vec<Out>) {
        if !self.together.insert(who.clone()) {
            if shaken {
                let count = self.state.bumps.get(who).copied().unwrap_or(1);
                out.push(Out::Event(MapEvent::Bump { with: who.clone(), count, shaken }));
            }
            return;
        }
        let n = self.state.bumps.entry(who.clone()).or_default();
        *n += 1;
        out.push(Out::Event(MapEvent::Bump { with: who.clone(), count: *n, shaken }));
        self.day_met(who, now);
        self.changed(out);
    }

    fn part(&mut self, who: &Aci, now: u64, out: &mut Vec<Out>) {
        self.near.remove(who);
        if self.together.remove(who) {
            self.day_parted(who, now);
            self.changed(out);
        }
    }

    fn weather_due(&mut self, now: u64, out: &mut Vec<Out>) {
        let Some(me) = self.state.me else { return };
        let wanted = self.state.shares.iter().any(|(f, s)| s.weather && matches!(self.given_mode(f, now), Some(ShareMode::Precise | ShareMode::Approximate)));
        if !wanted {
            return;
        }
        // Only ever ask for a point rounded to 0.1° (about 11 km).
        let cell = ((me.lat * 10.0).round() as i32, (me.lon * 10.0).round() as i32);
        let stale = match self.state.weather {
            Some((_, at, c)) => c != cell || now.saturating_sub(at) >= self.timings.weather_ms,
            None => true,
        };
        // A failed fetch isn't retried for five minutes, and while it keeps
        // failing (a network that blocks it), for longer each time, to an hour.
        let gap = (5 * 60_000u64 << self.weather_fails.min(4)).min(60 * 60_000);
        if stale && now.saturating_sub(self.weather_asked) >= gap {
            self.weather_asked = now;
            out.push(Out::Weather { lat: cell.0 as f64 / 10.0, lon: cell.1 as f64 / 10.0 });
        }
    }

    // ------------------------------------------------------------- views

    pub fn view(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> MapView {
        let s = &self.state;
        let reader = self.reader(now, name);
        let me = s.me.map(|m| MeView {
            lat: m.lat,
            lon: m.lon,
            acc: m.acc,
            at: m.at,
            battery: m.battery,
            charging: m.charging,
            speed: m.speed,
            place: places::place_at(&s.places, m.lat, m.lon).map(|p| places::said(&p.name).into_owned()),
            weather: s.weather.map(|w| w.0),
            status: self.my_status(&reader),
        });
        let mut friends: Vec<FriendView> = s
            .heard
            .iter()
            // A phone that wakes draws the map before anything's due.
            .filter(|(_, h)| !self.day_old(h, now))
            .map(|(a, h)| {
                let mut f = self.friend_view(a, h, s.me.map(|m| (m.lat, m.lon)), name(a), now);
                f.status = Some(self.status_of(a, h, &reader));
                f.story = self.story_badge(a, &reader);
                f.looking = f.watching_you.then(|| looking::line(&[Person { aci: a.clone(), name: f.name.clone() }])).flatten();
                f
            })
            .collect();
        friends.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.aci.cmp(&b.aci)));
        // A trip shares with people we otherwise don't share with.
        let unshared = Share::default();
        let on_trip = s.trip.iter().flat_map(|t| &t.to).filter(|a| !s.shares.contains_key(*a)).map(|a| (a, &unshared));
        let mut shares: Vec<ShareView> = s
            .shares
            .iter()
            .chain(on_trip)
            .map(|(a, sh)| ShareView {
                aci: a.clone(),
                name: name(a),
                detail: None,
                on: self.chosen_mode(a, now).is_some(),
                mode: sh.mode.filter(|_| sh.until.is_none_or(|u| now < u)).map_or("off", |m| m.as_str()).into(),
                until: sh.until,
                frozen: sh.frozen,
                place_names: sh.place_names,
                weather: sh.weather,
                on_trip: self.trip_to(a),
                went: self.mode_for(a, now).map(|m| words::went(s.went.get(a).copied(), self.failing.contains_key(a), s.me.is_some() || matches!(m, ShareMode::Ghost | ShareMode::Frozen), now)),
                can_buzz: self.is_friend(a, now) && !s.heard.contains_key(a),
                play: self.play(a, now),
                close: s.gates.rules.is_close(a),
                city: s.gates.rules.city_of(a),
                rule: self.mode_for(a, now).and_then(|m| self.rule_line(&s.gates.rules, a, m, sh, now)),
            })
            .collect();
        shares.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        let watchers: Vec<Person> = self
            .watchers
            .iter()
            .filter(|(_, u)| **u > now)
            .map(|(a, _)| Person { aci: a.clone(), name: name(a) })
            .collect();
        let trip = s.trip.as_ref().map(|t| {
            let left = self.trip_left(t, now);
            let (lat, lon) = match &t.dest {
                TripDest::Place { lat, lon, .. } => (Some(*lat), Some(*lon)),
                TripDest::Friend { aci, .. } => match s.heard.get(aci).and_then(|h| h.loc.as_ref()) {
                    Some(l) => (Some(l.la), Some(l.lo)),
                    None => (None, None),
                },
            };
            let to_name = places::said(&self.dest_name(&t.dest)).into_owned();
            let (distance_m, eta_s) = (left.map(|l| l.0.round()), left.and_then(|l| l.1));
            TripView {
                id: t.id,
                line: words::trip(&to_name, distance_m, eta_s),
                name: to_name,
                friend: match &t.dest {
                    TripDest::Friend { aci, .. } => Some(aci.clone()),
                    _ => None,
                },
                lat,
                lon,
                distance_m,
                eta_s,
                to: t.to.iter().map(|a| Person { aci: a.clone(), name: name(a) }).collect(),
                started: t.started,
            }
        });
        let around = s.me.map(|m| footprint::around(&s.footprint, m.lat, m.lon));
        MapView {
            enabled: s.enabled,
            source: self.is_source(),
            capture: self.capture(now),
            me,
            friends,
            shares,
            looking: looking::line(&watchers),
            watchers,
            trip,
            places: s.places.iter().map(PlaceView::of).collect(),
            stickers: self.sticker_views(now, name),
            sticker_words: stickers::WORDS,
            sticker_friends: self.sticker_friends(now, name),
            pick_words: person::PICK_WORDS,
            footprint: FootprintView {
                cells: s.footprint.len(),
                km2: (footprint::area_km2(&s.footprint) * 10.0).round() / 10.0,
                area: explored::km2(footprint::area_km2(&s.footprint)),
                squares: words::squares(s.footprint.len()),
                around: around.filter(|a| a.1 > 0).map(|(n, all)| words::around_us(&explored::percent(n, all))),
            },
            intro: looking::INTRO.to_vec(),
            stories: self.story_heads(&reader),
            bursts: self.burst_views(now, name),
            burst_rules: self.burst_rules(),
            asks: self.ask_views(now, name),
            refused: s.refused.iter().map(|a| Person { aci: a.clone(), name: name(a) }).collect(),
            shake: shake::rules(),
            play_words: shape::PLAY_WORDS,
            gates: self.gates_view(name),
        }
    }

    /// Someone's pin and card, from what they last told. `from`: where the
    /// distance is measured from.
    fn friend_view(&self, a: &Aci, h: &Heard, from: Option<(f64, f64)>, name: String, now: u64) -> FriendView {
        let l = h.loc.as_ref();
        let mode = if h.ghost {
            "ghost"
        } else {
            match l.map(|l| l.m) {
                Some(WireMode::Approximate) => "approximate",
                Some(WireMode::Frozen) => "frozen",
                _ => "precise",
            }
        };
        let distance_m = match (from, l) {
            (Some(p), Some(l)) => Some(geo::distance_m(p, (l.la, l.lo)).round()),
            _ => None,
        };
        let mut f = FriendView {
            aci: a.clone(),
            name,
            mode: mode.into(),
            lat: l.map(|l| l.la),
            lon: l.map(|l| l.lo),
            acc: l.map_or(0, |l| l.ac),
            at: l.map_or(h.received, |l| l.at),
            received: h.received,
            battery: h.battery,
            charging: l.is_some_and(|l| l.ch),
            speed: l.and_then(|l| l.sp),
            heading: l.and_then(|l| l.hd),
            weather: l.and_then(|l| l.wx),
            place: l.and_then(|l| l.pl.clone()),
            live: l.is_some_and(|l| l.lv) && now.saturating_sub(h.received) < 3 * self.timings.live_ms,
            trip: l.and_then(|l| l.tr.clone()).filter(|t| !t.end),
            bumps: self.state.bumps.get(a).copied().unwrap_or(0),
            together: self.together.contains(a),
            watching: self.watching.contains_key(a),
            watching_you: self.watchers.get(a).is_some_and(|u| *u > now),
            distance_m,
            stale: !matches!(mode, "ghost" | "frozen") && now.saturating_sub(l.map_or(h.received, |l| l.at)) > self.timings.heartbeat_ms + self.timings.heartbeat_ms / 3,
            facts: vec![],
            status: None,
            story: Default::default(),
            play: self.play(a, now),
            looking: None,
        };
        f.facts = words::facts(&f, now);
        f
    }

    /// What we can do with `who` from the map.
    pub fn play(&self, who: &Aci, now: u64) -> shape::Play {
        let on = self.can_buzz(who, now);
        shape::Play { buzz: on, burst: on, ask_hang: on, ask_location: self.state.enabled && !self.state.heard.contains_key(who), muted: self.state.muted.contains(who) }
    }

    /// Our visits, newest first, with their places' names.
    pub fn visits(&self, limit: usize) -> Vec<VisitView> {
        let s = &self.state;
        s.visits
            .iter()
            .rev()
            .take(limit)
            .map(|v| VisitView {
                lat: v.lat,
                lon: v.lon,
                start: v.start,
                end: v.end,
                place: v.place.as_ref().and_then(|id| s.places.iter().find(|p| &p.id == id)).map(|p| places::said(&p.name).into_owned()),
            })
            .collect()
    }

    /// Footprint cells (zoom 15) inside a box of cells.
    pub fn footprint_cells(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<(u32, u32)> {
        footprint::in_box(&self.state.footprint, x0, y0, x1.max(x0), y1.max(y0), 20_000)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Person {
    pub aci: Aci,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MeView {
    pub lat: f64,
    pub lon: f64,
    pub acc: f32,
    pub at: u64,
    pub battery: Option<u8>,
    pub charging: bool,
    pub speed: Option<f32>,
    pub place: Option<String>,
    pub weather: Option<wire::Weather>,
    /// What we're doing.
    pub status: Option<shape::StatusView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FriendView {
    pub aci: Aci,
    pub name: String,
    /// "precise", "approximate", "frozen" or "ghost".
    pub mode: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub acc: u32,
    /// When their fix was taken, and when we got it (ms).
    pub at: u64,
    pub received: u64,
    pub battery: Option<u8>,
    pub charging: bool,
    pub speed: Option<f32>,
    pub heading: Option<u16>,
    pub weather: Option<wire::Weather>,
    pub place: Option<String>,
    /// Updating every few seconds (we're watching).
    pub live: bool,
    pub trip: Option<TripWire>,
    pub bumps: u32,
    /// "You're with them" right now.
    pub together: bool,
    /// We're looking at their pin; they're looking at ours.
    pub watching: bool,
    pub watching_you: bool,
    pub distance_m: Option<f64>,
    /// Nothing heard for longer than a heartbeat.
    pub stale: bool,
    /// Their card, in words ([`words::facts`]).
    pub facts: Vec<words::Fact>,
    /// What they're doing.
    pub status: Option<shape::StatusView>,
    pub story: shape::StoryBadge,
    pub play: shape::Play,
    /// "Ada is looking", while they look at our pin.
    pub looking: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShareView {
    pub aci: Aci,
    pub name: String,
    /// What tells them from someone of the same name ([`person::Pick`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// "off" or a [`ShareMode`] name.
    pub mode: String,
    /// They get something now: they're listed under "You share with".
    pub on: bool,
    pub until: Option<u64>,
    pub frozen: Option<(f64, f64)>,
    pub place_names: bool,
    pub weather: bool,
    /// They see our trip (so our location) for now, whatever the mode.
    pub on_trip: bool,
    /// Whether our location gets to them, in words ([`words::went`]); None
    /// if this device sends them none.
    pub went: Option<String>,
    /// They don't share back, so they've no card in `friends` with a Buzz
    /// button: it goes here.
    pub can_buzz: bool,
    pub play: shape::Play,
    /// Our rules (gates.rs): whether they're a close friend, what they get
    /// in another city, and, if one holds now, what it makes of this share.
    pub close: bool,
    pub city: gates::City,
    pub rule: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TripView {
    pub id: u32,
    /// "On my way to Ada · 1.3 km as the crow flies · about 10 min".
    pub line: String,
    pub name: String,
    pub friend: Option<Aci>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// Straight-line ("as the crow flies").
    pub distance_m: Option<f64>,
    pub eta_s: Option<u32>,
    pub to: Vec<Person>,
    pub started: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FootprintView {
    pub cells: usize,
    pub km2: f64,
    /// "0.4 km²".
    pub area: String,
    pub squares: String,
    /// How much of the ~20 km square we're in is explored.
    pub around: Option<String>,
}

/// One of our places. A trip to it goes by `name`, as friends get it;
/// `said` is what to draw.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaceView {
    pub id: String,
    pub name: String,
    pub said: String,
    pub kind: PlaceKind,
    pub lat: f64,
    pub lon: f64,
    pub radius_m: u32,
}

impl PlaceView {
    fn of(p: &Place) -> PlaceView {
        PlaceView { id: p.id.clone(), name: p.name.clone(), said: places::said(&p.name).into_owned(), kind: p.kind, lat: p.lat, lon: p.lon, radius_m: p.radius_m }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VisitView {
    pub lat: f64,
    pub lon: f64,
    pub start: u64,
    pub end: Option<u64>,
    pub place: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MapView {
    pub enabled: bool,
    /// This device sends our location (else another of ours does).
    pub source: bool,
    pub capture: Capture,
    pub me: Option<MeView>,
    /// Friends sharing with us.
    pub friends: Vec<FriendView>,
    /// What we share, with whom.
    pub shares: Vec<ShareView>,
    /// Who's looking at our pin.
    pub watchers: Vec<Person>,
    /// "Ada is looking", "Ada and Bea are looking"; None: nobody is.
    pub looking: Option<String>,
    pub trip: Option<TripView>,
    pub places: Vec<PlaceView>,
    /// Ours, then friends' for us.
    pub stickers: Vec<stickers::StickerView>,
    pub sticker_words: stickers::Words,
    /// Who a sticker can be for.
    pub sticker_friends: Vec<Person>,
    pub pick_words: person::PickWords,
    pub footprint: FootprintView,
    /// The introduction, before the map is turned on.
    pub intro: Vec<shape::IntroLine>,
    /// Who has a story, ours first, then the newest.
    pub stories: Vec<shape::StoryHead>,
    pub bursts: Vec<shape::BurstView>,
    pub burst_rules: shape::BurstRules,
    /// Asks to answer, then ours.
    pub asks: Vec<shape::AskView>,
    /// Who may never ask us for our location again.
    pub refused: Vec<Person>,
    pub shake: shape::ShakeRules,
    pub play_words: shape::PlayWords,
    pub gates: gates::GatesView,
}

#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod sticker_tests;
#[cfg(test)]
mod tests;
