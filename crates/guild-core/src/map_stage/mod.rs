//! The friend map as it moves (docs/design/friend-map.md, The stage): how
//! it answers fingers, where each pin is this moment, which friends gather
//! into one pin, who's off the edge, and when to draw again. Both apps keep
//! a [`Stage`] and ask it for a [`Frame`]; they only draw. The phone's goes
//! back and forth through `sg_pure` (`map_frame`), so it holds no clock and
//! no handle: the caller says what time it is.

mod camera;
mod captions;
pub mod look;
pub mod search;

pub use captions::Side;
pub use camera::{Camera, Placed, MIN_ZOOM, TOP_ZOOM};

use crate::friend_map::{geo, words};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Our own pin's key.
pub const ME: &str = "me";

/// Pins nearer than this gather; gathered ones part a little further out,
/// so none flickers on the border.
const GATHER: f64 = 46.0;
const PART: f64 = 58.0;
/// Room between the pins of an opened spot.
const ELBOW: f64 = 74.0;
/// Whoever's on the spot of the one we're looking at stands this far
/// beside them.
const BESIDE: f64 = 60.0;
/// Edge markers: how far in, and nearer than this they gather.
const EDGE_IN: f64 = 30.0;
const EDGE_GATHER: f64 = 58.0;
/// And this far from a face on the map.
const CLEAR: f64 = 62.0;
/// Turning must be meant before a pinch turns the map, and north is taken
/// for north when let go this near it (degrees).
const TURN_FREE: f64 = 12.0;
const NORTH: f64 = 8.0;
/// What a flick keeps of its speed each second.
const KEEP: f64 = 0.03;
/// How near a friend is looked at.
const NEAR: f64 = 16.0;

/// The map's place on screen (logical pixels) and what covers its sides,
/// the time (ms), and whether the person asked for less motion.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct View {
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub top: f64,
    #[serde(default)]
    pub right: f64,
    #[serde(default)]
    pub bottom: f64,
    #[serde(default)]
    pub left: f64,
    /// How far up from there the buttons in the corners reach.
    #[serde(default)]
    pub corner: f64,
    /// And how far in from each side; 0 both, all the way across.
    #[serde(default)]
    pub corner_left: f64,
    #[serde(default)]
    pub corner_right: f64,
    /// How far up the left corner's reach, if not as far as the right's.
    #[serde(default)]
    pub corner_left_up: Option<f64>,
    /// How large text is set (1, or 0 for not said, is the usual).
    #[serde(default)]
    pub text: f64,
    pub now: f64,
    #[serde(default)]
    pub still: bool,
}

impl View {
    /// The middle of what's not covered, and half its width and height.
    fn free(&self) -> ((f64, f64), (f64, f64)) {
        let (hw, hh) = ((self.w - self.left - self.right).max(80.0) / 2.0, (self.h - self.top - self.bottom).max(80.0) / 2.0);
        ((self.left + hw, self.top + hh), (hw, hh))
    }
    /// The buttons in the lower corners: left, top, right, bottom of each.
    fn buttons(&self) -> Vec<[f64; 4]> {
        let low = self.h - self.bottom;
        // Their room is given for a marker's middle; half a marker less.
        let wide = |c: f64| (c - EDGE_IN - 8.0).max(0.0);
        let (l, r) = (wide(self.corner_left), wide(self.corner_right));
        let mut out = vec![[self.left, low - self.corner_left_up.unwrap_or(self.corner), self.left + l, low], [self.w - self.right - r, low - self.corner, self.w - self.right, low]];
        out.retain(|b| b[0] < b[2] && b[1] < b[3]);
        out
    }
}

/// Someone to show: [`ME`] or a friend's ACI, where they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub key: String,
    pub lat: f64,
    pub lon: f64,
    /// Which way they say they're going (degrees from north), if they are.
    #[serde(default)]
    pub heading: Option<f64>,
    /// What's written by them, to know how wide it is: their name, and
    /// what they're doing (empty: nothing).
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub line: String,
}

/// What the person (or the app for them) did since the last frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Act {
    /// A finger's down: whatever moves stops under it.
    Hold,
    Pan { dx: f64, dy: f64 },
    /// Two fingers: how far apart and turned (degrees, clockwise) since
    /// [`Act::Hold`], about their middle.
    Pinch {
        scale: f64,
        #[serde(default)]
        turn: f64,
        x: f64,
        y: f64,
    },
    /// Let go, at this speed (pixels and zoom levels a second).
    Release {
        vx: f64,
        vy: f64,
        #[serde(default)]
        vz: f64,
        #[serde(default)]
        x: f64,
        #[serde(default)]
        y: f64,
    },
    /// Zoom in or out about a point: at once, or gliding there.
    Zoom {
        by: f64,
        x: f64,
        y: f64,
        #[serde(default)]
        glide: bool,
    },
    North,
    /// Go and look there (at least this near).
    Go {
        lat: f64,
        lon: f64,
        #[serde(default)]
        zoom: Option<f64>,
    },
    /// Fly to a pin and stay with it, or (None) stay where we are.
    Follow { key: Option<String> },
    /// A gathered pin was tapped: nearer if that parts them, else it opens
    /// out where it is.
    Open { keys: Vec<String> },
    /// All of these on screen.
    Fit { keys: Vec<String> },
    /// Close an opened spot.
    Close,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Glide {
    from: (f64, f64),
    to: (f64, f64),
    start: f64,
    ms: f64,
    /// At one speed (the next step is expected as this one ends), or
    /// slowing to rest.
    even: bool,
}

impl Glide {
    fn at(&self, now: f64) -> (f64, f64) {
        if self.ms <= 0.0 || now >= self.start + self.ms {
            return self.to;
        }
        let t = ((now - self.start) / self.ms).clamp(0.0, 1.0);
        let t = if self.even { t } else { 1.0 - (1.0 - t).powi(3) };
        let lon = camera::wrap(self.from.1 + camera::wrap(self.to.1 - self.from.1) * t);
        (self.from.0 + (self.to.0 - self.from.0) * t, lon)
    }

    fn over(&self, now: f64) -> bool {
        now >= self.start + self.ms
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Motion {
    Flight { from: Camera, to: Camera, start: f64, ms: f64 },
    Flick { vx: f64, vy: f64, vz: f64, x: f64, y: f64, at: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Grip {
    zoom: f64,
    bearing: f64,
    /// Turned this far when turning took hold.
    turning: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub camera: Camera,
    /// Who the camera stays with.
    #[serde(default)]
    pub follow: Option<String>,
    #[serde(default)]
    motion: Option<Motion>,
    #[serde(default)]
    grip: Option<Grip>,
    #[serde(default)]
    glides: BTreeMap<String, Glide>,
    /// The spots as last gathered.
    #[serde(default)]
    gathered: Vec<Vec<String>>,
    /// The opened spot, and since when.
    #[serde(default)]
    open: Option<(Vec<String>, f64)>,
}

/// One pin on the map: a person, or several at one spot.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Spot {
    pub keys: Vec<String>,
    pub x: f64,
    pub y: f64,
    /// Opened out of a gathered spot: where they really are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<(f64, f64)>,
    /// Someone alone and on the move: which way, clockwise from up the
    /// screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<f64>,
    /// Where its words go, and whether there's room for more than the name.
    pub side: Side,
    pub line: bool,
}

/// Friends off screen, at its edge.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Edge {
    /// The nearest first.
    pub keys: Vec<String>,
    pub x: f64,
    pub y: f64,
    /// Which way they are: degrees clockwise from up the screen.
    pub turn: f64,
    /// How far the nearest is from us (or from the middle of the map).
    pub away: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub camera: Camera,
    pub tiles: Vec<Placed>,
    pub spots: Vec<Spot>,
    pub edges: Vec<Edge>,
    /// What faces and their words cover (left, top, right, bottom): the
    /// map's own names keep clear of it.
    pub covered: Vec<[f64; 4]>,
    /// The camera is going somewhere by itself or under a finger.
    pub moving: bool,
    /// Ask again after this many ms (0: the next frame); None: nothing
    /// moves until something new comes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<f64>,
}

impl Stage {
    pub fn new(camera: Camera) -> Self {
        Stage { camera, follow: None, motion: None, grip: None, glides: BTreeMap::new(), gathered: vec![], open: None }
    }

    /// Where the map opens: at us, else with everyone in view, else the
    /// world.
    pub fn opening(pins: &[Pin], v: &View) -> Self {
        let mut s = Stage::new(Camera::new(20.0, 0.0, MIN_ZOOM));
        if let Some(me) = pins.iter().find(|p| p.key == ME) {
            s.camera = Camera::putting(me.lat, me.lon, 15.0, 0.0, v.free().0, v.w, v.h);
        } else if let Some(c) = s.fitting(&pins.iter().map(|p| (p.lat, p.lon)).collect::<Vec<_>>(), v, 15.0) {
            s.camera = c;
        }
        s
    }

    fn stop(&mut self) {
        self.motion = None;
    }

    fn fly(&mut self, to: Camera, v: &View) {
        self.grip = None;
        let ms = (self.camera.far(&to, v.w.max(1.0)) * 420.0).clamp(260.0, 1500.0);
        if v.still {
            self.camera = to;
            self.motion = None;
        } else {
            self.motion = Some(Motion::Flight { from: self.camera, to, start: v.now, ms });
        }
    }

    /// The view with every point in it, no nearer than `most`.
    fn fitting(&self, points: &[(f64, f64)], v: &View, most: f64) -> Option<Camera> {
        let first = *points.first()?;
        let ((_, _), (hw, hh)) = v.free();
        let (hw, hh) = ((hw - 50.0).max(30.0), (hh - 60.0).max(30.0));
        // Measured about the first, at zoom 0 and north up.
        let flat = Camera::new(first.0, first.1, 0.0);
        let at: Vec<_> = points.iter().map(|p| flat.to_screen(p.0, p.1, 0.0, 0.0)).collect();
        let span = |f: fn(&(f64, f64)) -> f64| at.iter().map(f).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        let ((x0, x1), (y0, y1)) = (span(|p| p.0), span(|p| p.1));
        let zoom = ((2.0 * hw / (x1 - x0).max(1e-9)).min(2.0 * hh / (y1 - y0).max(1e-9))).log2().clamp(MIN_ZOOM, most);
        let mid = flat.from_screen((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0, 0.0);
        Some(Camera::putting(mid.0, mid.1, zoom, 0.0, v.free().0, v.w, v.h))
    }

    fn shown(&self, key: &str, now: f64) -> Option<(f64, f64)> {
        self.glides.get(key).map(|g| g.at(now))
    }

    fn act(&mut self, act: &Act, v: &View) {
        match act {
            Act::Hold => {
                self.stop();
                self.grip = Some(Grip { zoom: self.camera.zoom, bearing: self.camera.bearing, turning: None });
            }
            Act::Pan { dx, dy } => {
                self.stop();
                if dx.hypot(*dy) > 0.0 {
                    self.follow = None;
                }
                self.camera.pan(*dx, *dy);
            }
            Act::Pinch { scale, turn, x, y } => {
                self.stop();
                let mut g = self.grip.unwrap_or(Grip { zoom: self.camera.zoom, bearing: self.camera.bearing, turning: None });
                if g.turning.is_none() && turn.abs() > TURN_FREE {
                    g.turning = Some(TURN_FREE.copysign(*turn));
                }
                self.grip = Some(g);
                let bearing = g.turning.map_or(g.bearing, |from| g.bearing - (turn - from));
                let (at, zoom) = (self.held(v).unwrap_or((*x, *y)), g.zoom + scale.max(1e-3).log2());
                self.camera.about(zoom, bearing, at.0, at.1, v.w, v.h);
            }
            Act::Release { vx, vy, vz, x, y } => {
                self.grip = None;
                let fast = vx.hypot(*vy) > 60.0;
                if self.camera.bearing != 0.0 && self.camera.bearing.abs() < NORTH {
                    let mut to = self.camera;
                    let at = self.held(v).unwrap_or((*x, *y));
                    to.about(to.zoom, 0.0, at.0, at.1, v.w, v.h);
                    self.fly(to, v);
                } else if fast || vz.abs() > 0.4 {
                    let (vx, vy) = if fast && self.follow.is_none() { (*vx, *vy) } else { (0.0, 0.0) };
                    let at = self.held(v).unwrap_or((*x, *y));
                    self.motion = Some(Motion::Flick { vx: vx.clamp(-6000.0, 6000.0), vy: vy.clamp(-6000.0, 6000.0), vz: vz.clamp(-6.0, 6.0), x: at.0, y: at.1, at: v.now });
                }
            }
            Act::Zoom { by, x, y, glide } => {
                let mut to = match self.motion {
                    // Pressed again on the way: from where it was going.
                    Some(Motion::Flight { to, .. }) if *glide => to,
                    _ => self.camera,
                };
                let at = self.held(v).unwrap_or((*x, *y));
                to.about(to.zoom + by, to.bearing, at.0, at.1, v.w, v.h);
                if *glide {
                    self.fly(to, v);
                } else {
                    self.stop();
                    self.camera = to;
                }
            }
            Act::North => {
                let mut to = self.camera;
                let at = v.free().0;
                to.about(to.zoom, 0.0, at.0, at.1, v.w, v.h);
                self.fly(to, v);
            }
            Act::Go { lat, lon, zoom } => {
                self.follow = None;
                let zoom = zoom.unwrap_or_else(|| self.camera.zoom.max(15.0));
                self.fly(Camera::putting(*lat, *lon, zoom, self.camera.bearing, v.free().0, v.w, v.h), v);
            }
            Act::Follow { key } => {
                self.open = None;
                self.follow = key.clone();
                if let Some((lat, lon)) = key.as_ref().and_then(|k| self.shown(k, v.now)) {
                    // Near enough already: only across.
                    let zoom = if self.camera.zoom < 14.0 { NEAR } else { self.camera.zoom };
                    self.fly(Camera::putting(lat, lon, zoom, self.camera.bearing, v.free().0, v.w, v.h), v);
                }
            }
            Act::Open { keys } => {
                self.follow = None;
                let at: Vec<_> = keys.iter().filter_map(|k| self.shown(k, v.now)).collect();
                // Would they part, close to?
                let close = Camera { zoom: 17.5, ..self.camera };
                let screen: Vec<_> = at.iter().map(|p| close.to_screen(p.0, p.1, v.w, v.h)).collect();
                let apart = screen.iter().enumerate().all(|(i, a)| screen[i + 1..].iter().all(|b| (a.0 - b.0).hypot(a.1 - b.1) > PART));
                match self.fitting(&at, v, 17.5).filter(|_| apart && at.len() > 1) {
                    Some(to) if to.zoom > self.camera.zoom + 0.1 => self.fly(to, v),
                    _ => self.open = Some((keys.clone(), v.now)),
                }
            }
            Act::Fit { keys } => {
                self.follow = None;
                let at: Vec<_> = keys.iter().filter_map(|k| self.shown(k, v.now)).collect();
                if let Some(to) = self.fitting(&at, v, NEAR) {
                    self.fly(to, v);
                }
            }
            Act::Close => self.open = None,
        }
    }

    /// What zooming and turning hold still: whoever we're with.
    fn held(&self, v: &View) -> Option<(f64, f64)> {
        let (lat, lon) = self.shown(self.follow.as_ref()?, v.now)?;
        Some(self.camera.to_screen(lat, lon, v.w, v.h))
    }

    /// Where everyone is now; those who moved set off from where they're
    /// shown.
    fn place(&mut self, pins: &[Pin], v: &View) {
        self.glides.retain(|k, _| pins.iter().any(|p| &p.key == k));
        for p in pins.iter().filter(|p| geo::valid(p.lat, p.lon)) {
            let to = (p.lat, p.lon);
            match self.glides.get_mut(&p.key) {
                None => {
                    self.glides.insert(p.key.clone(), Glide { from: to, to, start: v.now, ms: 0.0, even: false });
                }
                Some(g) if g.to != to => {
                    // Live, the next step comes as long after this one as
                    // this did after the last: one even walk.
                    let since = v.now - g.start;
                    let even = (500.0..8_000.0).contains(&since);
                    let ms = if v.still { 0.0 } else if even { since } else { 900.0 };
                    *g = Glide { from: g.at(v.now), to, start: v.now, ms, even };
                }
                Some(_) => {}
            }
        }
    }

    fn step(&mut self, v: &View) {
        match self.motion {
            Some(Motion::Flight { from, to, start, ms }) => {
                let t = ((v.now - start) / ms).clamp(0.0, 1.0);
                // Slow, fast, slow.
                let eased = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 };
                self.camera = from.toward(&to, eased, v.w.max(1.0));
                if t >= 1.0 {
                    self.motion = None;
                }
            }
            Some(Motion::Flick { vx, vy, vz, x, y, at }) => {
                let dt = ((v.now - at) / 1000.0).clamp(0.0, 0.1);
                let k = KEEP.powf(dt);
                // How far it goes while slowing from v to v·k.
                let f = (k - 1.0) / KEEP.ln();
                if vz != 0.0 {
                    let c = self.camera;
                    self.camera.about(c.zoom + vz * f, c.bearing, x, y, v.w, v.h);
                }
                self.camera.pan(vx * f, vy * f);
                let (vx, vy, vz) = (vx * k, vy * k, vz * k);
                self.motion = (vx.hypot(vy) > 12.0 || vz.abs() > 0.05).then_some(Motion::Flick { vx, vy, vz, x, y, at: v.now });
            }
            None => {}
        }
        // With someone: they stay in the middle of what's free.
        if self.grip.is_none() && self.motion.is_none() {
            if let Some((lat, lon)) = self.follow.as_ref().and_then(|k| self.shown(k, v.now)) {
                let to = Camera::putting(lat, lon, self.camera.zoom, self.camera.bearing, v.free().0, v.w, v.h);
                let (x, y) = to.to_screen(self.camera.lat, self.camera.lon, v.w, v.h);
                // A sheet that opened moved the middle: go there, don't jump.
                if (x - v.w / 2.0).hypot(y - v.h / 2.0) > 30.0 {
                    self.fly(to, v);
                } else {
                    self.camera = to;
                }
            }
        }
    }

    /// Everything to draw now, after `acts`.
    pub fn frame(&mut self, acts: &[Act], pins: &[Pin], v: &View) -> Frame {
        self.place(pins, v);
        for a in acts {
            self.act(a, v);
        }
        self.step(v);
        let at: Vec<(&Pin, f64, f64)> = pins
            .iter()
            .filter_map(|p| {
                let (lat, lon) = self.shown(&p.key, v.now)?;
                let (x, y) = self.camera.to_screen(lat, lon, v.w, v.h);
                Some((p, x, y))
            })
            .collect();
        let (mut spots, mut edges, mut covered) = (vec![], vec![], vec![]);
        if v.w > 0.0 && v.h > 0.0 {
            spots = self.spots(&at);
            // Under a button is as good as off the map (a gathering that's
            // been opened stays where it is).
            let buttons = v.buttons();
            let under = |s: &Spot| buttons.iter().any(|b| (b[0]..=b[2]).contains(&s.x) && (b[1]..=b[3]).contains(&s.y));
            let opened = |s: &Spot| self.open.as_ref().is_some_and(|(o, _)| s.keys.iter().any(|k| o.contains(k)));
            let hidden: Vec<String> = spots.iter().filter(|s| under(s) && !opened(s)).flat_map(|s| s.keys.clone()).collect();
            edges = self.edges(&at, &hidden, v);
            self.open_out(&mut spots, &at, v);
            for s in spots.iter_mut().filter(|s| s.keys.len() == 1 && s.from.is_none() && s.keys[0] != ME) {
                s.heading = pins.iter().find(|p| p.key == s.keys[0]).and_then(|p| self.heading(p, v.now)).map(|d| camera::wrap(d - self.camera.bearing));
            }
            // Off the screen altogether, or at its edge already: nothing
            // to draw.
            spots.retain(|s| !s.keys.iter().all(|k| edges.iter().any(|e| e.keys.contains(k))));
            spots.retain(|s| s.x > -90.0 && s.y > -90.0 && s.x < v.w + 90.0 && s.y < v.h + 90.0);
            // Whoever we look at chooses first, then the nearest to us.
            let place = |k: &str| at.iter().find(|(p, ..)| p.key == k).map(|(p, ..)| (p.lat, p.lon));
            let me = place(ME).unwrap_or((self.camera.lat, self.camera.lon));
            let far = |s: &Spot| match s.keys.iter().any(|k| self.follow.as_ref() == Some(k)) {
                true => -1.0,
                false => s.keys.iter().filter_map(|k| place(k)).map(|p| geo::distance_m(me, p)).fold(f64::MAX, f64::min),
            };
            let marked: Vec<_> = edges.iter().map(|e| (e.x, e.y)).collect();
            let said = |s: &Spot| {
                let who: Vec<&Pin> = s.keys.iter().filter_map(|k| pins.iter().find(|p| p.key == *k)).collect();
                match who.iter().filter(|p| p.key != ME).collect::<Vec<_>>()[..] {
                    [one] if who.len() == 1 => captions::Said::new(&one.name, &one.line),
                    // One friend with us: their line, under both names.
                    ref friends => {
                        let names: Vec<&str> = who.iter().map(|p| p.name.as_str()).filter(|n| !n.is_empty()).collect();
                        captions::Said::new(&look::together(&names), if let [one] = friends { &one.line } else { "" })
                    }
                }
            };
            let room = captions::Room { width: v.w, text: if v.text > 0.0 { v.text } else { 1.0 }, edges: &marked, buttons: &v.buttons() };
            covered = captions::place(&mut spots, &room, far, said);
            // Ours lies under a friend's words.
            spots.sort_by_key(|s| s.keys != [ME]);
        }
        let moving = self.motion.is_some() || self.grip.is_some();
        let next = if self.motion.is_some() || self.open.as_ref().is_some_and(|(_, since)| !v.still && v.now - since < OPEN_MS) { Some(0.0) } else { self.next_step(v) };
        Frame { camera: self.camera, tiles: if v.w > 0.0 { self.camera.tiles(DATA_ZOOM, v.w, v.h) } else { vec![] }, spots, edges, covered, moving, next }
    }

    /// When the quickest pin has gone a third of a pixel: a walker, from
    /// high up, needs a frame every second or two, not sixty.
    fn next_step(&self, v: &View) -> Option<f64> {
        let mpp = self.camera.metres_per_px();
        self.glides
            .values()
            .filter(|g| !g.over(v.now))
            .map(|g| {
                let px = geo::distance_m(g.from, g.to) / mpp;
                // Slowing to rest starts three times as fast.
                let speed = px / g.ms * if g.even { 1.0 } else { 3.0 };
                (0.33 / speed.max(1e-9)).min(g.start + g.ms - v.now)
            })
            .min_by(f64::total_cmp)
            .map(|ms| if ms < 16.0 { 0.0 } else { ms })
    }

    /// Where someone's headed: as they say, else as their pin is walking.
    fn heading(&self, p: &Pin, now: f64) -> Option<f64> {
        let walk = || self.glides.get(&p.key).filter(|g| g.even && !g.over(now) && geo::distance_m(g.from, g.to) > 3.0).map(|g| geo::bearing(g.from, g.to));
        p.heading.or_else(walk)
    }

    /// Everyone, gathered where they'd cover each other; whoever we're
    /// looking at stands alone, with whoever's on their spot beside them.
    fn spots(&mut self, at: &[(&Pin, f64, f64)]) -> Vec<Spot> {
        let mut out: Vec<Spot> = vec![];
        for (p, x, y) in at {
            if self.follow.as_ref() == Some(&p.key) {
                continue;
            }
            let reach = |s: &Spot| if self.gathered.iter().any(|g| g.contains(&p.key) && s.keys.iter().all(|k| g.contains(k))) { PART } else { GATHER };
            let near = out.iter_mut().map(|s| ((s.x - x).hypot(s.y - y), s)).filter(|(d, s)| *d < reach(s)).min_by(|a, b| a.0.total_cmp(&b.0));
            match near {
                Some((_, s)) => {
                    let n = s.keys.len() as f64;
                    (s.x, s.y) = ((s.x * n + x) / (n + 1.0), (s.y * n + y) / (n + 1.0));
                    s.keys.push(p.key.clone());
                }
                None => out.push(Spot { keys: vec![p.key.clone()], x: *x, y: *y, from: None, heading: None, side: Side::Below, line: true }),
            }
        }
        self.gathered = out.iter().filter(|s| s.keys.len() > 1).map(|s| s.keys.clone()).collect();
        // Drawn over the rest.
        if let Some((p, x, y)) = at.iter().find(|(p, ..)| self.follow.as_ref() == Some(&p.key)) {
            for s in &mut out {
                let (dx, dy) = (s.x - x, s.y - y);
                let d = dx.hypot(dy);
                if d < BESIDE {
                    let (ux, uy) = if d < 1.0 { (-1.0, 0.0) } else { (dx / d, dy / d) };
                    (s.x, s.y) = (x + ux * BESIDE, y + uy * BESIDE);
                }
            }
            out.push(Spot { keys: vec![p.key.clone()], x: *x, y: *y, from: None, heading: None, side: Side::Below, line: true });
        }
        out
    }

    /// The opened spot's people, in rings round it.
    fn open_out(&mut self, spots: &mut Vec<Spot>, at: &[(&Pin, f64, f64)], v: &View) {
        let Some((keys, since)) = self.open.clone() else { return };
        let Some(i) = spots.iter().position(|s| s.keys.len() > 1 && s.keys.iter().any(|k| keys.contains(k))) else {
            // They've parted, or left.
            self.open = None;
            return;
        };
        let spot = spots.remove(i);
        let n = spot.keys.len();
        let t = if v.still { 1.0 } else { ((v.now - since) / OPEN_MS).clamp(0.0, 1.0) };
        let t = 1.0 - (1.0 - t).powi(3);
        let mut left = n;
        let mut radius = 0.0;
        let mut out = vec![];
        while left > 0 {
            radius = if radius == 0.0 { (n.min(9) as f64 * ELBOW / std::f64::consts::TAU).max(ELBOW * 0.7) } else { radius + ELBOW };
            let room = ((std::f64::consts::TAU * radius / ELBOW + 0.01).floor() as usize).max(2).min(left);
            for k in 0..room {
                // Two side by side, more from the top round.
                let a = k as f64 / room as f64 * std::f64::consts::TAU - if n == 2 { std::f64::consts::PI } else { std::f64::consts::FRAC_PI_2 };
                let key = &spot.keys[n - left + k];
                let from = at.iter().find(|(p, ..)| &p.key == key).map(|(_, x, y)| (*x, *y));
                out.push(Spot { keys: vec![key.clone()], x: spot.x + radius * t * a.cos(), y: spot.y + radius * t * a.sin(), from, heading: None, side: Side::Below, line: true });
            }
            left -= room;
        }
        spots.extend(out);
    }

    fn edges(&self, at: &[(&Pin, f64, f64)], hidden: &[String], v: &View) -> Vec<Edge> {
        let ((cx, cy), (hw, hh)) = v.free();
        let (iw, ih) = ((hw - EDGE_IN).max(20.0), (hh - EDGE_IN).max(20.0));
        // How far down each side is open; not at all if the buttons fill it.
        let (down_left, down_right) = (ih - v.corner_left_up.unwrap_or(v.corner), ih - v.corner);
        // The edge, without the buttons in its lower corners: left, right,
        // top and bottom, each from one end to the other.
        let across = v.corner_left + v.corner_right == 0.0;
        let (left, right) = if across { (cx - iw, cx + iw) } else { (cx - hw + v.corner_left.max(EDGE_IN), cx + hw - v.corner_right.max(EDGE_IN)) };
        let low = if across { down_left.min(down_right).max(-ih) } else { ih };
        let ends = (if down_left >= -ih { cx - iw } else { left }, if down_right >= -ih { cx + iw } else { right });
        let mut sides = vec![((ends.0, cy - ih), (ends.1.max(ends.0), cy - ih))];
        for (x, down) in [(cx - iw, down_left), (cx + iw, down_right)] {
            if down >= -ih {
                sides.push(((x, cy - ih), (x, cy + down)));
            }
        }
        if left <= right {
            sides.push(((left, cy + low), (right, cy + low)));
        }
        // Whoever's on the map is worth more than a sign to someone who
        // isn't.
        let faces: Vec<_> = at.iter().filter(|(p, x, y)| !hidden.contains(&p.key) && (x - cx).abs() <= hw && (y - cy).abs() <= hh).map(|(_, x, y)| (*x, *y)).collect();
        let origin = self.shown(ME, v.now).unwrap_or((self.camera.lat, self.camera.lon));
        let mut off: Vec<(f64, &str, f64, f64)> = at
            .iter()
            .filter(|(p, x, y)| p.key != ME && (hidden.contains(&p.key) || (x - cx).abs() > hw + 12.0 || (y - cy).abs() > hh + 12.0))
            .filter_map(|(p, x, y)| Some((geo::distance_m(origin, self.shown(&p.key, v.now)?), p.key.as_str(), x - cx, y - cy)))
            .collect();
        off.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        let mut out: Vec<Edge> = vec![];
        for (m, key, dx, dy) in off {
            // Where the way to them leaves the screen, then the nearest
            // stretch of its edge that's open.
            let k = (iw / dx.abs().max(1e-9)).min(ih / dy.abs().max(1e-9));
            let (x, y) = open_edge(&sides, (cx + dx * k, cy + dy * k), &faces);
            match out.iter_mut().find(|e| (e.x - x).hypot(e.y - y) < EDGE_GATHER) {
                Some(e) => e.keys.push(key.into()),
                None => out.push(Edge { keys: vec![key.into()], x, y, turn: camera::wrap(dx.atan2(-dy).to_degrees()), away: words::distance(m) }),
            }
        }
        out
    }
}

type At = (f64, f64);

/// The point of `sides` (each level or upright) nearest to `to` that's
/// clear of every face; the nearest at all if none is.
fn open_edge(sides: &[(At, At)], to: At, faces: &[At]) -> At {
    let far = |a: At, b: At| (a.0 - b.0).hypot(a.1 - b.1);
    let clear = |p: At| faces.iter().all(|f| far(*f, p) >= CLEAR);
    let mut best: Option<(bool, f64, At)> = None;
    for (a, b) in sides {
        let level = a.1 == b.1;
        // Along the side, and across it.
        let split = |p: At| if level { p } else { (p.1, p.0) };
        let ((from, line), (end, _), (want, _)) = (split(*a), split(*b), split(to));
        let mut tries = vec![want];
        for f in faces {
            let (along, off) = split(*f);
            let half = (CLEAR * CLEAR - (off - line).powi(2)).max(0.0).sqrt() + 0.01;
            tries.extend([along - half, along + half]);
        }
        for t in tries {
            let p = split((t.clamp(from, end.max(from)), line));
            let new = (!clear(p), far(p, to), p);
            if best.is_none_or(|b| (new.0, new.1) < (b.0, b.1)) {
                best = Some(new);
            }
        }
    }
    best.map_or(to, |b| b.2)
}

/// OpenMapTiles' last zoom.
const DATA_ZOOM: u8 = 14;
/// How long a spot takes to open out.
const OPEN_MS: f64 = 220.0;

#[cfg(test)]
mod tests;
