//! The little pictures that move: how a code gets from one screen to
//! Signal's camera, once for each way through. Core does all the thinking,
//! easing included, and hands over where every part is in every frame, so
//! each app's player only draws paths (docs/design/linking.md, The pictures
//! that move) and both look the same.

use crate::tr;
use serde::{Deserialize, Serialize};

pub const FPS: u32 = 30;
pub const SIZE: (f32, f32) = (360., 220.);
/// Frames it takes to come and go, so the loop has no jump.
const FADE: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Name {
    /// This phone sends the code to a computer, whose screen Signal looks at.
    Computer,
    /// Another device takes a photo of the code; Signal looks at the photo.
    Photo,
    /// Signal is on another phone, which looks at this one.
    OtherPhone,
    /// The computer's own first window, and the phone looks at it.
    Desktop,
}

impl Name {
    pub const ALL: [Name; 4] = [Name::Computer, Name::Photo, Name::OtherPhone, Name::Desktop];
}

/// What a line or a surface is, for each app to colour for light and dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ink {
    /// Other devices.
    Line,
    /// The device with sigcord.
    Ours,
    /// The camera's frame, and the rays around the tick.
    Glow,
    /// What the camera sees: its edges, and the light between.
    Look,
    Beam,
    Screen,
    Code,
    White,
    Good,
    /// Quieter than a line, for the drawings (drawings.rs).
    Muted,
    Faint,
    Rule,
}

impl Ink {
    pub const ALL: [Ink; 12] =
        [Ink::Line, Ink::Ours, Ink::Glow, Ink::Look, Ink::Beam, Ink::Screen, Ink::Code, Ink::White, Ink::Good, Ink::Muted, Ink::Faint, Ink::Rule];

    /// 0xAARRGGBB.
    pub fn argb(self, dark: bool) -> u32 {
        match (self, dark) {
            (Ink::Line, true) => 0xFFF3_F4F1,
            (Ink::Line, false) | (Ink::Code, _) => 0xFF17_181C,
            (Ink::Ours, true) => 0xFFF0_604B,
            (Ink::Ours, false) => 0xFFE8_503A,
            (Ink::Glow | Ink::Look, true) => 0xFFFF_C53D,
            (Ink::Glow | Ink::Look, false) => 0xFFD9_8E00,
            (Ink::Beam, true) => 0x21FF_C53D,
            (Ink::Beam, false) => 0x21E8_8C00,
            (Ink::Screen, true) => 0xFF25_272D,
            (Ink::Screen, false) | (Ink::White, _) => 0xFFFF_FFFF,
            (Ink::Good, true) => 0xFF2F_A862,
            (Ink::Good, false) => 0xFF1E_8A4C,
            (Ink::Muted, true) => 0xFFA6_A8AE,
            (Ink::Muted, false) => 0xFF5B_5E67,
            (Ink::Faint, true) => 0xFF8D_9098,
            (Ink::Faint, false) => 0xFF6A_6D76,
            (Ink::Rule, true) => 0xFF33_363E,
            (Ink::Rule, false) => 0xFFDA_D9D1,
        }
    }
}

/// A path's step: `m`ove, `l`ine, `c`urve, or close (`z`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cmd {
    M(f32, f32),
    L(f32, f32),
    C(f32, f32, f32, f32, f32, f32),
    Z,
}
use Cmd::*;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Path {
    pub d: Vec<Cmd>,
    pub stroke: Option<(Ink, f32)>,
    pub fill: Option<Ink>,
}

/// Where a part is in one frame: moved, turned (degrees), scaled, and how
/// much of it shows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub turn: f32,
    pub alpha: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Part {
    pub paths: Vec<Path>,
    /// One for each frame, or a single one for a part that never moves.
    pub poses: Vec<Pose>,
}

impl Part {
    pub fn at(&self, frame: usize) -> Pose {
        self.poses[frame.min(self.poses.len() - 1)]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Phase {
    /// Its first frame, and the one after its last.
    pub from: usize,
    pub to: usize,
    /// The frame that says it best, standing still (Reduce Motion).
    pub still: usize,
    pub says: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Scene {
    pub size: (f32, f32),
    pub fps: u32,
    pub frames: usize,
    pub parts: Vec<Part>,
    /// How much of the whole shows, by frame. Not for a still.
    pub fade: Vec<f32>,
    pub phases: Vec<Phase>,
    /// The whole of it in words, once, for a screen reader.
    pub describes: &'static str,
}

impl Scene {
    pub fn phase_at(&self, frame: usize) -> usize {
        self.phases.iter().position(|p| frame < p.to).unwrap_or(self.phases.len() - 1)
    }
}

const K: f32 = 0.5523;

pub(super) fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Cmd> {
    let k = r * (1. - K);
    vec![
        M(x + r, y),
        L(x + w - r, y),
        C(x + w - k, y, x + w, y + k, x + w, y + r),
        L(x + w, y + h - r),
        C(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h),
        L(x + r, y + h),
        C(x + k, y + h, x, y + h - k, x, y + h - r),
        L(x, y + r),
        C(x, y + k, x + k, y, x + r, y),
        Z,
    ]
}

pub fn line(p: &[(f32, f32)]) -> Vec<Cmd> {
    p.iter().enumerate().map(|(i, &(x, y))| if i == 0 { M(x, y) } else { L(x, y) }).collect()
}

pub fn path(d: Vec<Cmd>, stroke: Option<(Ink, f32)>, fill: Option<Ink>) -> Path {
    Path { d, stroke, fill }
}

/// A code, as a picture of one: three corners and some squares, `s` a side.
fn code(s: f32) -> Vec<Path> {
    let u = s / 9.;
    let o = -s / 2.;
    let mut out = vec![path(rounded(o - u * 0.9, o - u * 0.9, s + u * 1.8, s + u * 1.8, u * 1.3), None, Some(Ink::White))];
    for (a, b) in [(0., 0.), (6., 0.), (0., 6.)] {
        out.push(path(rounded(o + (a + 0.4) * u, o + (b + 0.4) * u, 2.2 * u, 2.2 * u, u * 0.5), Some((Ink::Code, 0.8 * u)), None));
        out.push(path(rounded(o + (a + 1.1) * u, o + (b + 1.1) * u, 0.8 * u, 0.8 * u, u * 0.15), None, Some(Ink::Code)));
    }
    let dots = [
        (4., 0.), (4., 2.), (3.9, 4.), (6., 4.), (8., 4.), (0., 4.), (2., 4.), (4., 6.), (4., 8.), (6., 6.), (8., 6.), (7., 7.), (6., 8.), (8., 8.),
    ];
    let squares = dots.iter().flat_map(|(a, b)| rounded(o + a * u, o + b * u, 0.95 * u, 0.95 * u, u * 0.2)).collect();
    out.push(path(squares, None, Some(Ink::Code)));
    out
}

fn phone(ink: Ink) -> Vec<Path> {
    vec![path(rounded(-42., -78., 84., 156., 15.), Some((ink, 4.)), Some(Ink::Screen)), path(line(&[(-9., -67.), (9., -67.)]), Some((ink, 4.)), None)]
}

fn laptop(ink: Ink) -> Vec<Path> {
    let foot = vec![M(-104., 56.), L(104., 56.), C(102., 66., 96., 68., 90., 68.), L(-90., 68.), C(-96., 68., -102., 66., -104., 56.), Z];
    vec![path(rounded(-84., -66., 168., 112., 10.), Some((ink, 4.)), Some(Ink::Screen)), path(foot, Some((ink, 4.)), Some(Ink::Screen))]
}

fn tablet(ink: Ink) -> Vec<Path> {
    vec![path(rounded(-58., -78., 116., 156., 12.), Some((ink, 4.)), Some(Ink::Screen))]
}

fn finder(s: f32, ink: Ink) -> Vec<Path> {
    let (a, l) = (s / 2., s * 0.28);
    let corner = |x: f32, y: f32| [M(x * a, y * (a - l)), L(x * a, y * a), L(x * (a - l), y * a)];
    let all = [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)].into_iter().flat_map(|(x, y)| corner(x, y)).collect();
    vec![path(all, Some((ink, 4.)), None)]
}

fn tick() -> Vec<Path> {
    vec![path(rounded(-27., -27., 54., 54., 27.), None, Some(Ink::Good)), path(line(&[(-11., 1.), (-3., 9.), (12., -8.)]), Some((Ink::White, 6.)), None)]
}

fn rays() -> Vec<Path> {
    let ray = |i: i32| {
        let a = std::f32::consts::TAU * i as f32 / 10. + 0.3;
        [M(38. * a.cos(), 38. * a.sin()), L(47. * a.cos(), 47. * a.sin())]
    };
    vec![path((0..10).flat_map(ray).collect(), Some((Ink::Glow, 4.)), None)]
}

/// What a camera at `eye` sees of something `2h` high at `at`.
fn cone(eye: (f32, f32), at: (f32, f32), h: f32) -> Vec<Path> {
    let (up, down) = ((at.0, at.1 - h), (at.0, at.1 + h));
    let mut light = line(&[eye, up, down]);
    light.push(Z);
    vec![path(light, None, Some(Ink::Beam)), path(line(&[up, eye, down]), Some((Ink::Look, 2.5)), None)]
}

fn scan_line(w: f32) -> Vec<Path> {
    vec![path(line(&[(-w, 0.), (w, 0.)]), Some((Ink::Ours, 3.)), None)]
}

/// How a part gets from what it was to something else, between two seconds.
#[derive(Clone, Copy, Default)]
struct Key {
    from: f32,
    to: f32,
    x: Option<f32>,
    y: Option<f32>,
    scale: Option<f32>,
    turn: Option<f32>,
    alpha: Option<f32>,
    /// Up on the way, as something thrown.
    arc: f32,
    /// A little too far, then back.
    springs: bool,
}

fn key(from: f32, to: f32) -> Key {
    Key { from, to, ..Key::default() }
}

impl Key {
    fn x(self, x: f32) -> Key {
        Key { x: Some(x), ..self }
    }
    fn y(self, y: f32) -> Key {
        Key { y: Some(y), ..self }
    }
    fn scale(self, v: f32) -> Key {
        Key { scale: Some(v), ..self }
    }
    fn turn(self, v: f32) -> Key {
        Key { turn: Some(v), ..self }
    }
    fn alpha(self, v: f32) -> Key {
        Key { alpha: Some(v), ..self }
    }
    fn arc(self, arc: f32) -> Key {
        Key { arc, ..self }
    }
    fn springs(self) -> Key {
        Key { springs: true, ..self }
    }

    fn apply(&self, p: &mut Pose, t: f32) {
        if t < self.from {
            return;
        }
        let u = ((t - self.from) / (self.to - self.from)).min(1.);
        let e = if self.springs { 1. + 2.9 * (u - 1.).powi(3) + 1.9 * (u - 1.).powi(2) } else { u * u * (3. - 2. * u) };
        for (v, to) in [(&mut p.x, self.x), (&mut p.y, self.y), (&mut p.scale, self.scale), (&mut p.turn, self.turn), (&mut p.alpha, self.alpha)] {
            if let Some(to) = to {
                *v += (to - *v) * e;
            }
        }
        if u < 1. {
            p.y -= self.arc * (std::f32::consts::PI * u).sin();
        }
    }
}

struct Stage {
    frames: usize,
    parts: Vec<Part>,
}

fn pose(x: f32, y: f32) -> Pose {
    Pose { x, y, scale: 1., turn: 0., alpha: 1. }
}

fn hidden(x: f32, y: f32) -> Pose {
    Pose { alpha: 0., ..pose(x, y) }
}

fn tiny(x: f32, y: f32) -> Pose {
    Pose { scale: 0., ..pose(x, y) }
}

impl Stage {
    fn new(secs: f32) -> Stage {
        Stage { frames: frame(secs), parts: vec![] }
    }

    fn add(&mut self, paths: Vec<Path>, start: Pose, mut keys: Vec<Key>) {
        keys.sort_by(|a, b| a.from.total_cmp(&b.from));
        let round = |v: f32, n: f32| (v * n).round() / n;
        let at = |i: usize| {
            let mut p = start;
            keys.iter().for_each(|k| k.apply(&mut p, i as f32 / FPS as f32));
            Pose { x: round(p.x, 10.), y: round(p.y, 10.), scale: round(p.scale, 1000.), turn: round(p.turn, 10.), alpha: round(p.alpha.clamp(0., 1.), 100.) }
        };
        let mut poses: Vec<Pose> = (0..self.frames).map(at).collect();
        // A part that's still from some frame on needs no more of them
        // (`Part::at` stays on the last).
        while poses.len() > 1 && poses[poses.len() - 1] == poses[poses.len() - 2] {
            poses.pop();
        }
        self.parts.push(Part { paths, poses });
    }

    /// A line up and down a code between two seconds.
    fn scan(&mut self, w: f32, x: f32, (top, bottom): (f32, f32), (from, to): (f32, f32)) {
        let mut keys = vec![key(from, from + 0.2).alpha(1.), key(to - 0.2, to).alpha(0.)];
        let (mut t, mut down) = (from, true);
        while t < to {
            keys.push(key(t, (t + 0.75).min(to)).y(if down { bottom } else { top }));
            (t, down) = (t + 0.75, !down);
        }
        self.add(scan_line(w), hidden(x, top), keys);
    }

    fn done(&mut self, x: f32, y: f32, t: f32) {
        let small = Pose { scale: 0.5, ..hidden(x, y) };
        self.add(rays(), small, vec![key(t + 0.12, t + 0.5).alpha(1.).scale(1.), key(t + 0.8, t + 1.3).alpha(0.).scale(1.25)]);
        self.add(tick(), tiny(x, y), vec![key(t, t + 0.45).scale(1.).springs()]);
    }

    fn scene(self, describes: &'static str, phases: &[(f32, f32, &'static str)]) -> Scene {
        let mut from = 0;
        let phases = phases
            .iter()
            .map(|&(to, still, says)| {
                let p = Phase { from, to: frame(to), still: frame(still), says };
                from = p.to;
                p
            })
            .collect();
        Scene { size: SIZE, fps: FPS, frames: self.frames, parts: self.parts, fade: fade(self.frames), phases, describes }
    }
}

fn frame(secs: f32) -> usize {
    (secs * FPS as f32).round() as usize
}

fn fade(frames: usize) -> Vec<f32> {
    (0..frames).map(|i| ((i as f32 / FADE).min((frames - 1 - i) as f32 / FADE).min(1.) * 100.).round() / 100.).collect()
}

fn linked() -> &'static str {
    tr!("Linked!", in "under a little film of how to link sigcord: its last part")
}

/// The scene, from its phase `from` on: what's before is done, and playing
/// it again would only be in the way.
pub fn scene(name: Name, from: usize) -> Scene {
    let s = whole(name);
    let Some(start) = s.phases.get(from).map(|p| p.from).filter(|f| *f > 0) else {
        return s;
    };
    let frames = s.frames - start;
    let parts = s.parts.into_iter().map(|p| Part { poses: if p.poses.len() > start { p.poses[start..].to_vec() } else { vec![p.at(start)] }, paths: p.paths }).collect();
    let phases = s.phases[from..].iter().map(|p| Phase { from: p.from - start, to: p.to - start, still: p.still - start, says: p.says }).collect();
    Scene { frames, parts, phases, fade: fade(frames), ..s }
}

fn whole(name: Name) -> Scene {
    match name {
        Name::Computer => {
            let mut s = Stage::new(8.4);
            s.add(laptop(Ink::Line), pose(246., 106.), vec![]);
            s.add(phone(Ink::Ours), pose(66., 112.), vec![key(2.9, 3.7).x(78.).turn(5.)]);
            s.add(code(48.), tiny(66., 112.), vec![key(0.25, 0.7).scale(1.).springs(), key(2.7, 3.).alpha(0.)]);
            s.add(code(48.), hidden(66., 112.), vec![key(1.1, 1.12).alpha(1.), key(1.15, 2.1).x(246.).y(96.).scale(1.55).arc(34.), key(6.1, 6.5).alpha(0.25)]);
            s.add(cone((121., 112.), (206., 96.), 42.), hidden(0., 0.), vec![key(3.7, 4.).alpha(1.), key(5.9, 6.1).alpha(0.)]);
            s.add(code(34.), hidden(79., 112.), vec![key(3.8, 4.1).alpha(1.), key(6., 6.2).alpha(0.)]);
            s.add(finder(58., Ink::Glow), Pose { turn: 5., ..hidden(78., 112.) }, vec![key(3., 3.3).alpha(1.), key(5.4, 5.7).scale(0.86), key(6., 6.2).alpha(0.)]);
            s.scan(42., 246., (58., 134.), (3.9, 5.7));
            s.done(78., 112., 6.15);
            s.scene(
                tr!("The code goes from this phone to the computer’s screen. Then Signal’s camera, on this phone, points at the computer, and it’s linked."),
                &[(2.7, 2.35, tr!("Send the code to yourself", in "under a little film of how to link sigcord")), (6.1, 4.6, tr!("Point Signal at the computer", in "under a little film of how to link sigcord")), (8.4, 7.1, linked())],
            )
        }
        Name::Photo => {
            let mut s = Stage::new(9.6);
            s.add(phone(Ink::Ours), pose(86., 112.), vec![key(3.9, 4.6).x(92.).turn(5.)]);
            s.add(code(54.), tiny(86., 112.), vec![key(0.25, 0.7).scale(1.).springs(), key(3.7, 4.).alpha(0.)]);
            s.add(tablet(Ink::Line), Pose { turn: 6., ..pose(420., 112.) }, vec![key(0.7, 1.5).x(268.).turn(0.)]);
            s.add(cone((208., 112.), (116., 112.), 34.), hidden(0., 0.), vec![key(1.6, 1.9).alpha(1.), key(2.75, 2.95).alpha(0.)]);
            s.add(finder(84., Ink::Line), hidden(268., 112.), vec![key(1.4, 1.7).alpha(1.), key(2.3, 2.6).scale(0.9), key(2.9, 3.1).alpha(0.)]);
            let taken = vec![key(1.8, 2.1).alpha(0.45), key(2.75, 2.8).alpha(1.), key(2.8, 3.3).scale(1.12).springs(), key(7.3, 7.7).alpha(0.25)];
            s.add(code(62.), hidden(268., 112.), taken);
            let flash = vec![path(rounded(-56., -76., 112., 152., 10.), None, Some(Ink::White))];
            s.add(flash, hidden(268., 112.), vec![key(2.7, 2.76).alpha(0.95), key(2.78, 3.2).alpha(0.)]);
            s.add(cone((135., 112.), (232., 112.), 38.), hidden(0., 0.), vec![key(4.7, 5.).alpha(1.), key(7.1, 7.3).alpha(0.)]);
            s.add(code(34.), hidden(93., 112.), vec![key(4.8, 5.1).alpha(1.), key(7.2, 7.4).alpha(0.)]);
            s.add(finder(58., Ink::Glow), Pose { turn: 5., ..hidden(92., 112.) }, vec![key(4., 4.3).alpha(1.), key(6.6, 6.9).scale(0.86), key(7.2, 7.4).alpha(0.)]);
            s.scan(40., 268., (74., 150.), (4.9, 6.9));
            s.done(92., 112., 7.35);
            s.scene(
                tr!("Another device takes a photo of the code on this phone. Then Signal’s camera, on this phone, points at that photo, and it’s linked."),
                &[(3.7, 2.5, tr!("Take a photo of the code", in "under a little film of how to link sigcord")), (7.3, 5.6, tr!("Point Signal at the photo", in "under a little film of how to link sigcord")), (9.6, 8.3, linked())],
            )
        }
        Name::OtherPhone => {
            let mut s = Stage::new(6.6);
            s.add(phone(Ink::Ours), pose(262., 112.), vec![]);
            s.add(code(54.), tiny(262., 112.), vec![key(0.2, 0.65).scale(1.).springs(), key(4.3, 4.6).alpha(0.)]);
            s.add(phone(Ink::Line), Pose { turn: -6., ..pose(-60., 112.) }, vec![key(0.6, 1.4).x(98.).turn(5.)]);
            s.add(cone((141., 112.), (230., 112.), 34.), hidden(0., 0.), vec![key(1.5, 1.8).alpha(1.), key(4.1, 4.3).alpha(0.)]);
            s.add(code(34.), hidden(99., 112.), vec![key(1.6, 1.9).alpha(1.), key(4.2, 4.4).alpha(0.)]);
            s.add(finder(58., Ink::Glow), Pose { turn: 5., ..hidden(98., 112.) }, vec![key(1.3, 1.6).alpha(1.), key(3.6, 3.9).scale(0.86), key(4.2, 4.4).alpha(0.)]);
            s.scan(34., 262., (80., 144.), (1.8, 4.));
            s.done(262., 112., 4.35);
            s.scene(
                tr!("The phone with Signal points its camera at the code on this phone, and it’s linked."),
                &[(4.3, 2.9, tr!("Point the other phone at this one", in "under a little film of how to link sigcord")), (6.6, 5.3, linked())],
            )
        }
        Name::Desktop => {
            let mut s = Stage::new(6.6);
            s.add(laptop(Ink::Ours), pose(246., 106.), vec![]);
            s.add(code(74.), tiny(246., 96.), vec![key(0.2, 0.65).scale(1.).springs(), key(4.3, 4.6).alpha(0.)]);
            s.add(phone(Ink::Line), Pose { turn: -6., ..pose(-60., 112.) }, vec![key(0.6, 1.4).x(78.).turn(5.)]);
            s.add(cone((121., 112.), (206., 96.), 42.), hidden(0., 0.), vec![key(1.5, 1.8).alpha(1.), key(4.1, 4.3).alpha(0.)]);
            s.add(code(34.), hidden(79., 112.), vec![key(1.6, 1.9).alpha(1.), key(4.2, 4.4).alpha(0.)]);
            s.add(finder(58., Ink::Glow), Pose { turn: 5., ..hidden(78., 112.) }, vec![key(1.3, 1.6).alpha(1.), key(3.6, 3.9).scale(0.86), key(4.2, 4.4).alpha(0.)]);
            s.scan(42., 246., (58., 134.), (1.8, 4.));
            s.done(246., 96., 4.35);
            s.scene(
                tr!("Your phone’s Signal points its camera at the code on this computer, and it’s linked."),
                &[(4.3, 2.9, tr!("Point Signal at this window", in "under a little film of how to link sigcord")), (6.6, 5.3, linked())],
            )
        }
    }
}

#[cfg(test)]
mod tests;
