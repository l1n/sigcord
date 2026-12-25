//! The ground as pictures. Drawing a city's streets takes longer than a
//! frame lasts, so the view is cut into squares, each drawn once, away
//! from the window's thread, and then only moved and scaled (DESIGN.md has
//! the figures: Friend map, On the desktop). A square is drawn for the next
//! half zoom up and shown smaller, never larger, so it stays sharp.
//!
//! Under them lie a few much wider ones, a little rough: something to show
//! at once where a flick or a zoom goes. What not even those cover (the map
//! just opened) is drawn anew each frame until they do.
//!
//! GPUI can't turn a picture, so squares lie as the map is turned; while it
//! turns, guild_map's spin makes one picture of those from before it did.

use super::explored::Layers;
use super::paint::{self, Board, Flat, Ground, Pen, Turn};
use super::*;
use guild_core::map_stage::Placed;
use guild_map::palette::Palette;
use guild_map::spin::{self, turned};
use std::hash::{DefaultHasher, Hash, Hasher};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// A square's side, in the window's pixels at its own zoom. Small, so that
/// few of their pixels lie outside the window; with its edge just under 512
/// of a sharp screen's, as GPUI packs four of those into one texture.
const SIDE: f64 = 254.0;
/// The screen's pixels drawn over each edge: no seam between neighbours.
const EDGE: u32 = 1;
/// Pictures are let go over this, but for those in sight.
const KEEP: usize = 128 << 20;
/// Drawn at once. A browser draws them on the page's own thread.
const AT_ONCE: usize = if cfg!(target_arch = "wasm32") { 1 } else { 6 };

/// How much wider those underneath are, in half zooms.
const UNDER: i32 = 4;
/// A turned picture may take this long (ms).
const SPIN_MS: f64 = 6.0;
/// Squares looked at again in a frame, when something changed.
const LOOKS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Key {
    /// In half zooms.
    step: i32,
    /// The bearing's bits: only squares turned just alike fit together.
    turned: u64,
    i: i64,
    j: i64,
}

struct Cell {
    image: Arc<RenderImage>,
    bytes: usize,
    /// What it was drawn from, and when that was last asked.
    sig: u64,
    checked: u64,
    /// The frame it was last in sight.
    seen: u64,
}

#[derive(Default)]
pub(super) struct Cells {
    have: HashMap<Key, Cell>,
    busy: HashSet<Key>,
    /// Those that can't be drawn yet, and when that was last asked.
    lacking: HashMap<Key, u64>,
    /// The last frame's.
    bearing: Option<f64>,
    /// The bearing of the pictures on screen.
    lying: Option<f64>,
    /// The last frame's turned picture.
    spun: Option<Arc<RenderImage>>,
    /// That took too long: until this turn is over, with half the pixels.
    rough: bool,
    /// All drawn anew, to time the two side by side.
    pub(super) off: bool,
    frame: u64,
    /// Something may have changed under the pictures (our footprint).
    pub(super) changed: u64,
    /// Some of the last frame's ground was drawn anew.
    live: bool,
    /// Let go: GPUI is told in the next frame.
    old: Vec<Arc<RenderImage>>,
}

/// The view, cut into squares.
struct Plan {
    key: Key,
    step: f64,
    /// How large a square's pixel is shown.
    k: f64,
    /// The view's middle, in squares.
    mid: (f64, f64),
    w: f64,
    h: f64,
}

impl Plan {
    fn new(view: &Flat, step: i32) -> Plan {
        let half = step as f64 / 2.0;
        let world = 256.0 * 2f64.powf(half);
        let mid = turned((view.mid.0 * world, view.mid.1 * world), -view.bearing);
        Plan { key: Key { step, turned: view.bearing.to_bits(), i: 0, j: 0 }, step: half, k: view.world / world, mid: (mid.0 / SIDE, mid.1 / SIDE), w: view.w, h: view.h }
    }

    /// Those in sight, or up to `round` squares out of it, the middle's first.
    fn keys(&self, round: i64) -> Vec<Key> {
        let side = SIDE * self.k;
        let span = |mid: f64, size: f64| ((mid - size / 2.0 / side).floor() as i64 - round, (mid + size / 2.0 / side).ceil() as i64 + round);
        let ((i0, i1), (j0, j1)) = (span(self.mid.0, self.w), span(self.mid.1, self.h));
        let mut all: Vec<Key> = (j0..j1).flat_map(|j| (i0..i1).map(move |i| Key { i, j, ..self.key })).collect();
        let far = |k: &Key| (k.i as f64 + 0.5 - self.mid.0).powi(2) + (k.j as f64 + 0.5 - self.mid.1).powi(2);
        all.sort_by(|a, b| far(a).total_cmp(&far(b)));
        all
    }

    /// Where it goes: left, top, right, bottom.
    fn rect(&self, key: &Key) -> [f64; 4] {
        let side = SIDE * self.k;
        let (l, t) = (self.w / 2.0 + (key.i as f64 - self.mid.0) * side, self.h / 2.0 + (key.j as f64 - self.mid.1) * side);
        [l, t, l + side, t + side]
    }

    /// A square as a view of its own.
    fn flat(&self, key: &Key) -> Flat {
        let world = 256.0 * 2f64.powf(self.step);
        let bearing = f64::from_bits(key.turned);
        let (x, y) = turned(((key.i as f64 + 0.5) * SIDE, (key.j as f64 + 0.5) * SIDE), bearing);
        Flat { mid: (x / world, y / world), world, bearing, w: SIDE, h: SIDE }
    }
}

/// The half zoom to draw at for `zoom`: it, or the next up.
fn step_for(zoom: f64) -> i32 {
    (zoom * 2.0 - 1e-6).ceil() as i32
}

/// What a square covers with north up, in shares of the world; and a little
/// round it, as its edge is drawn too: with no tile there it would lie as a
/// line of bare land over its neighbour.
pub(super) fn covers(v: &Flat) -> [f64; 4] {
    let (s, c) = v.bearing.to_radians().sin_cos();
    let over = 2.0 * EDGE as f64;
    let half = |a: f64, b: f64| ((a * c.abs() + b * s.abs()) / 2.0 + over) / v.world;
    let (x, y) = (half(v.w, v.h), half(v.h, v.w));
    [v.mid.0 - x, v.mid.1 - y, v.mid.0 + x, v.mid.1 + y]
}

/// The tiles under a square, as if north were up.
fn tiles_of(v: &Flat, step: f64) -> Vec<Placed> {
    // As the stage rounds, for the zooms this step is for.
    let z = ((step - 0.01).round() as i64).clamp(0, guild_map::MAX_ZOOM as i64) as u8;
    let n = (1i64 << z) as f64;
    let size = v.world / n;
    let [l, t, r, b] = covers(v).map(|c| c * n);
    let mut out = vec![];
    for y in (t.floor() as i64).max(0)..(b.ceil() as i64).min(n as i64) {
        for x in l.floor() as i64..r.ceil() as i64 {
            out.push(Placed {
                z,
                x: x.rem_euclid(n as i64) as u32,
                y: y as u32,
                left: v.w / 2.0 + (x as f64 - v.mid.0 * n) * size,
                top: v.h / 2.0 + (y as f64 - v.mid.1 * n) * size,
                size,
            });
        }
    }
    out
}

/// A picture to draw on.
struct OnPicture {
    map: Pixmap,
    to: Transform,
}

impl Pen for PathBuilder {
    fn to(&mut self, x: f32, y: f32, first: bool) {
        if first { self.move_to(x, y) } else { self.line_to(x, y) }
    }

    fn shut(&mut self) {
        self.close();
    }
}

fn ink(c: Rgba) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    if let Some(c) = tiny_skia::Color::from_rgba(c.r, c.g, c.b, c.a) {
        p.set_color(c);
    }
    p
}

impl Board for OnPicture {
    type Pen = PathBuilder;
    const FINE: f64 = 0.4;

    fn fill(&mut self, color: Rgba, draw: impl FnOnce(&mut PathBuilder)) {
        let mut b = PathBuilder::new();
        draw(&mut b);
        if let Some(p) = b.finish() {
            self.map.fill_path(&p, &ink(color), FillRule::Winding, self.to, None);
        }
    }

    fn line(&mut self, width: f32, color: Rgba, draw: impl FnOnce(&mut PathBuilder)) {
        let mut b = PathBuilder::new();
        draw(&mut b);
        if let Some(p) = b.finish() {
            let round = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.map.stroke_path(&p, &ink(color), &round, self.to, None);
        }
    }
}

/// All it takes to draw a square.
struct Job {
    view: Flat,
    step: f64,
    ground: Ground,
    fog: Option<Layers>,
    palette: Arc<Palette>,
    fog_color: Rgba,
    /// The screen's pixels to the window's.
    scale: f32,
}

impl Job {
    /// The same twice: nothing to draw again.
    fn sig(&self, looks: u64) -> u64 {
        let mut h = DefaultHasher::new();
        looks.hash(&mut h);
        for (z, tiles) in &self.ground {
            for (p, _) in tiles {
                (z, p.x, p.y).hash(&mut h);
            }
        }
        self.fog.hash(&mut h);
        h.finish()
    }

    fn side(&self) -> u32 {
        (SIDE as f32 * self.scale).ceil() as u32
    }

    fn draw(&self) -> Option<Pixmap> {
        let side = self.side() + 2 * EDGE;
        let scale = self.side() as f32 / SIDE as f32;
        let mut on = OnPicture { map: Pixmap::new(side, side)?, to: Transform::from_scale(scale, scale).post_translate(EDGE as f32, EDGE as f32) };
        let land = paint::land(&self.palette);
        on.map.fill(tiny_skia::Color::from_rgba(land.r, land.g, land.b, 1.0)?);
        let edge = EDGE as f64 / scale as f64;
        let turn = Turn::new(SIDE, SIDE, self.view.bearing, [-edge, -edge, SIDE + edge, SIDE + edge]);
        paint::paint_ground(&mut on, &turn, self.step, &self.ground, &self.palette);
        if let Some(layers) = &self.fog {
            paint::paint_fog(&mut on, &self.view, &turn, layers, self.fog_color);
        }
        Some(on.map)
    }

    fn image(&self) -> Option<Arc<RenderImage>> {
        let map = self.draw()?;
        let (w, h) = (map.width(), map.height());
        let mut data = map.take();
        // GPUI wants blue first.
        for p in data.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, data)?)])))
    }
}

/// Some of `r` is under none of `over`.
fn uncovered(r: [f64; 4], over: &[[f64; 4]]) -> bool {
    const N: usize = 8;
    (0..=N * N + 2 * N).any(|i| {
        let (x, y) = ((i % (N + 1)) as f64 / N as f64, (i / (N + 1)) as f64 / N as f64);
        let (x, y) = (r[0] + (r[2] - r[0]) * x, r[1] + (r[3] - r[1]) * y);
        !over.iter().any(|o| x >= o[0] - 0.5 && y >= o[1] - 0.5 && x <= o[2] + 0.5 && y <= o[3] + 0.5)
    })
}

/// What to paint: each picture where it goes, and the part to draw anew.
pub(super) type Shown = (Vec<([f64; 4], Arc<RenderImage>)>, Option<[f64; 4]>);

impl MapScreen {
    /// The ground for this frame, and the squares it lacks begun.
    pub(super) fn ground_pictures(&mut self, cam: &Camera, w: f64, h: f64, palette: &Arc<Palette>, fog_color: Rgba, window: &mut Window, cx: &mut Context<Self>) -> Shown {
        if self.cells.off {
            self.cells.live = true;
            return (vec![], Some([0.0, 0.0, w, h]));
        }
        let scale = window.scale_factor();
        let view = Flat::of(cam, w, h);
        let plan = Plan::new(&view, step_for(cam.zoom));
        let foggy = (self.exploring(), self.fog);
        let mut hash = DefaultHasher::new();
        (palette.id, palette.colors.len(), [fog_color.r, fog_color.g, fog_color.b, fog_color.a, scale].map(f32::to_bits), foggy).hash(&mut hash);
        let looks = hash.finish();
        // Tiles that came, or squares walked: each is looked at again.
        (self.names.tiles, if foggy == (false, false) { 0 } else { self.cells.changed }).hash(&mut hash);
        let checked = hash.finish();
        let turning = self.cells.bearing.replace(cam.bearing).is_some_and(|b| b != cam.bearing);
        self.cells.frame += 1;
        let under = |view: &Flat| (plan.key.step - UNDER >= 0).then(|| Plan::new(view, plan.key.step - UNDER));
        // While it turns: those from before it did, for as far round as any
        // corner goes.
        let was = self.cells.lying.filter(|b| *b != cam.bearing);
        let round = w.hypot(h);
        let before = was.map(|bearing| Flat { bearing, w: round, h: round, ..view });

        let mut wanted: Vec<(Key, bool)> = vec![];
        let ask = if turning { before } else { Some(view) };
        for v in ask.iter() {
            let (mine, under) = (Plan::new(v, plan.key.step), under(v));
            let (sight, wide) = (mine.keys(0), under.as_ref().map_or(vec![], |p| p.keys(0)));
            wanted.extend(wide.iter().chain(&sight).map(|k| (*k, true)));
            if !turning {
                wanted.extend(mine.keys(1).into_iter().filter(|k| !sight.contains(k)).map(|k| (k, false)));
                wanted.extend(under.iter().flat_map(|p| p.keys(1)).filter(|k| !wide.contains(k)).map(|k| (k, false)));
            }
        }
        let frame = self.cells.frame;
        for (k, _) in &wanted {
            if let Some(c) = self.cells.have.get_mut(k) {
                c.seen = frame;
            }
        }
        let mut looked = 0;
        for (key, in_sight) in wanted {
            if self.cells.busy.len() >= AT_ONCE {
                break;
            }
            let known = self.cells.have.get(&key).map(|c| c.checked).or(self.cells.lacking.get(&key).copied());
            if known == Some(checked) || self.cells.busy.contains(&key) {
                continue;
            }
            looked += 1;
            if looked > LOOKS {
                window.request_animation_frame();
                break;
            }
            let of = Plan::new(&Flat { bearing: f64::from_bits(key.turned), ..view }, key.step);
            self.begin(&of, key, in_sight, looks, checked, scale, palette, fog_color, cx);
        }

        let (pictures, live) = self.lay(&view, &plan, scale);
        let mut out = (pictures, live);
        if let Some(live) = live {
            // Turned from those before, if they reach everywhere.
            if let Some(image) = before.and_then(|b| self.spin(&b, &plan, &view, palette)) {
                out = (vec![([0.0, 0.0, w, h], image.clone())], None);
                self.cells.old.extend(self.cells.spun.replace(image));
            } else {
                out.1 = Some(live);
            }
        } else {
            self.cells.lying = Some(cam.bearing);
        }
        if out.1.is_some() || live.is_none() {
            self.cells.old.extend(self.cells.spun.take());
            self.cells.rough = false;
        }
        self.cells.live = out.1.is_some();
        self.tidy(frame, window);
        out
    }

    /// The pictures that lie as the view does, the widest first, and the
    /// part they leave bare.
    fn lay(&mut self, view: &Flat, plan: &Plan, scale: f32) -> Shown {
        let (w, h, frame) = (view.w, view.h, self.cells.frame);
        let sight = plan.keys(0);
        let (mine, bare): (Vec<Key>, Vec<Key>) = sight.into_iter().partition(|k| self.cells.have.contains_key(k));
        let mut out = vec![];
        if !bare.is_empty() {
            let mut others: Vec<(i32, [f64; 4], Key)> = self
                .cells
                .have
                .keys()
                // Wider ones are few; of finer ones, only the next.
                .filter(|k| k.step != plan.key.step && k.step <= plan.key.step + 2 && k.turned == plan.key.turned)
                .map(|k| ((k.step - plan.key.step).abs(), Plan::new(view, k.step).rect(k), *k))
                .filter(|(_, r, _)| r[0] < w && r[1] < h && r[2] > 0.0 && r[3] > 0.0)
                .collect();
            others.sort_by_key(|(off, _, k)| (std::cmp::Reverse(*off), k.step, k.i, k.j));
            out.extend(others.into_iter().map(|(_, r, k)| (r, k)));
        }
        out.extend(mine.iter().map(|k| (plan.rect(k), *k)));
        let over: Vec<[f64; 4]> = out.iter().map(|(r, _)| *r).collect();
        let mut live: Option<[f64; 4]> = None;
        for r in bare.iter().map(|k| plan.rect(k)) {
            let r = [r[0].max(0.0), r[1].max(0.0), r[2].min(w), r[3].min(h)];
            if r[0] < r[2] && r[1] < r[3] && uncovered(r, &over) {
                live = Some(live.map_or(r, |l| [l[0].min(r[0]), l[1].min(r[1]), l[2].max(r[2]), l[3].max(r[3])]));
            }
        }
        let pictures = out
            .into_iter()
            .filter_map(|(r, k)| {
                let c = self.cells.have.get_mut(&k)?;
                c.seen = frame;
                // Its edge goes under its neighbours.
                let edge = (r[2] - r[0]) * EDGE as f64 / (SIDE * scale as f64);
                Some(([r[0] - edge, r[1] - edge, r[2] + edge, r[3] + edge], c.image.clone()))
            })
            .collect();
        (pictures, live)
    }

    /// The view made of pictures lying as `before` does; None: they leave
    /// some of it bare.
    fn spin(&mut self, before: &Flat, plan: &Plan, view: &Flat, palette: &Palette) -> Option<Arc<RenderImage>> {
        let plans: Vec<Plan> = [plan.key.step, plan.key.step - UNDER].into_iter().filter(|s| *s >= 0).map(|s| Plan::new(before, s)).collect();
        let by = view.bearing - before.bearing;
        let here = |x: f64, y: f64| {
            let (dx, dy) = turned((x - view.w / 2.0, y - view.h / 2.0), by);
            plans.iter().any(|p| {
                let side = SIDE * p.k;
                let (i, j) = ((p.mid.0 + dx / side).floor() as i64, (p.mid.1 + dy / side).floor() as i64);
                self.cells.have.contains_key(&Key { i, j, ..p.key })
            })
        };
        const N: usize = 24;
        if !(0..=N).all(|a| (0..=N).all(|b| here(view.w * a as f64 / N as f64, view.h * b as f64 / N as f64))) {
            return None;
        }
        let fine = if self.cells.rough { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
        let layers: Vec<spin::Layer> = plans.iter().filter_map(|p| self.layer(p, fine)).collect();
        let (w, h) = ((view.w * fine).round() as usize, (view.h * fine).round() as usize);
        let l = paint::land(palette);
        let land = [l.b, l.g, l.r, 1.0].map(|v| (v * 255.0).round() as u8);
        let from = Instant::now();
        let data = spin::spin(&layers.iter().collect::<Vec<_>>(), -by, w, h, land);
        self.cells.rough |= from.elapsed().as_secs_f64() * 1000.0 > SPIN_MS;
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w as u32, h as u32, data)?)])))
    }

    fn layer(&self, plan: &Plan, fine: f64) -> Option<spin::Layer<'_>> {
        let keys = plan.keys(0);
        let (i0, i1) = (keys.iter().map(|k| k.i).min()?, keys.iter().map(|k| k.i).max()?);
        let (j0, j1) = (keys.iter().map(|k| k.j).min()?, keys.iter().map(|k| k.j).max()?);
        let mut side = 0;
        let squares = (j0..=j1)
            .flat_map(|j| (i0..=i1).map(move |i| (i, j)))
            .map(|(i, j)| {
                let image = &self.cells.have.get(&Key { i, j, ..plan.key })?.image;
                side = image.size(0).width.0 as usize - 2 * EDGE as usize;
                image.as_bytes(0)
            })
            .collect();
        (side > 0).then_some(spin::Layer { first: (i0, j0), across: i1 - i0 + 1, squares, mid: plan.mid, shown: SIDE * plan.k * fine, side, edge: EDGE as usize })
    }

    #[allow(clippy::too_many_arguments)]
    fn begin(&mut self, plan: &Plan, key: Key, in_sight: bool, looks: u64, checked: u64, scale: f32, palette: &Arc<Palette>, fog_color: Rgba, cx: &mut Context<Self>) {
        let view = plan.flat(&key);
        let tiles = tiles_of(&view, plan.step);
        if in_sight {
            self.want_tiles(tiles.iter().map(|p| (p.z, p.x, p.y)).collect(), cx);
        } else if tiles.iter().any(|p| self.ready(p.z, p.x, p.y).is_none()) {
            // Out of sight isn't worth asking anyone for.
            self.cells.lacking.insert(key, checked);
            return;
        }
        let ground = paint::ground(&tiles, |z, x, y| self.ready(z, x, y));
        // Nothing yet: what another zoom has is better than bare land. Once
        // none is on its way, bare land it is.
        if ground.is_empty() && tiles.iter().any(|p| matches!(self.slots.get(&(p.z, p.x, p.y)), Some(Slot::Loading))) {
            self.cells.lacking.insert(key, checked);
            return;
        }
        let fog = self.fog_over(covers(&view), plan.step);
        let job = Job { view, step: plan.step, ground, fog, palette: palette.clone(), fog_color, scale };
        let sig = job.sig(looks);
        if let Some(c) = self.cells.have.get_mut(&key).filter(|c| c.sig == sig) {
            c.checked = checked;
            return;
        }
        self.cells.busy.insert(key);
        let drawn = cx.background_spawn(async move { job.image() });
        cx.spawn(async move |this, cx| {
            let image = drawn.await;
            let _ = this.update(cx, |s, cx| {
                s.cells.busy.remove(&key);
                if let Some(image) = image {
                    let size = image.size(0);
                    let bytes = size.width.0 as usize * size.height.0 as usize * 4;
                    let seen = s.cells.frame;
                    if let Some(old) = s.cells.have.insert(key, Cell { image, bytes, sig, checked, seen }) {
                        s.cells.old.push(old.image);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The oldest pictures out of sight, once there are too many.
    fn tidy(&mut self, frame: u64, window: &mut Window) {
        let mut bytes: usize = self.cells.have.values().map(|c| c.bytes).sum();
        if bytes > KEEP {
            let mut old: Vec<(u64, Key)> = self.cells.have.iter().filter(|(_, c)| c.seen < frame).map(|(k, c)| (c.seen, *k)).collect();
            old.sort_by_key(|(seen, _)| *seen);
            for (_, k) in old {
                if bytes <= KEEP {
                    break;
                }
                if let Some(c) = self.cells.have.remove(&k) {
                    bytes -= c.bytes;
                    self.cells.old.push(c.image);
                }
            }
        }
        if self.cells.lacking.len() > 500 {
            self.cells.lacking.clear();
        }
        for image in self.cells.old.drain(..) {
            let _ = window.drop_image(image);
        }
    }

    /// The map closes: GPUI would keep some for a while.
    pub(super) fn drop_pictures(&mut self, cx: &mut App) {
        let kept = std::mem::take(&mut self.cells);
        for image in kept.have.into_values().map(|c| c.image).chain(kept.old).chain(kept.spun) {
            cx.drop_image(image, None);
        }
    }

    #[allow(dead_code)]
    pub fn debug_live(&self) -> bool {
        self.cells.live
    }

    #[cfg(test)]
    pub fn debug_picture(&self) -> Option<std::sync::Weak<RenderImage>> {
        self.cells.have.values().next().map(|c| Arc::downgrade(&c.image))
    }

    /// Pictures here, being drawn, and what they hold in bytes.
    #[allow(dead_code)]
    pub fn debug_cells(&self) -> (usize, usize, usize) {
        (self.cells.have.len(), self.cells.busy.len(), self.cells.have.values().map(|c| c.bytes).sum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use guild_map::draw::{DrawList, Item, EXTENT};

    /// Black on light land: a colour no palette changes for another.
    const INK: u32 = 0x000000FF;

    fn views() -> Vec<Camera> {
        [(14.0, 0.0), (14.2, 0.0), (14.5, 35.0), (3.0, -120.0), (18.99, 90.0)].map(|(zoom, bearing)| Camera { lat: 37.8, lon: -122.44, zoom, bearing }).to_vec()
    }

    #[test]
    fn squares_cover_the_view_and_stay_sharp() {
        for cam in views() {
            let view = Flat::of(&cam, 1300.0, 800.0);
            let plan = Plan::new(&view, step_for(cam.zoom));
            assert!(plan.k <= 1.0 + 1e-6 && plan.k > 0.7, "{}", plan.k);
            let rects: Vec<_> = plan.keys(0).iter().map(|k| plan.rect(k)).collect();
            assert!(!uncovered([0.0, 0.0, 1300.0, 800.0], &rects));
            assert!(plan.keys(1).len() > rects.len());
        }
    }

    #[test]
    fn a_square_shows_what_the_view_does_there() {
        for cam in views() {
            let (w, h) = (1300.0, 800.0);
            let view = Flat::of(&cam, w, h);
            let plan = Plan::new(&view, step_for(cam.zoom));
            for key in plan.keys(0) {
                let (r, v) = (plan.rect(&key), plan.flat(&key));
                // Its middle, on screen and as its own view has it.
                let (lat, lon) = guild_map::tile_lat_lon(v.mid.0, v.mid.1, 0);
                if !(0.001..0.999).contains(&v.mid.0) || !(0.001..0.999).contains(&v.mid.1) {
                    continue;
                }
                let (x, y) = cam.to_screen(lat, lon, w, h);
                assert!((x - (r[0] + r[2]) / 2.0).abs() < 0.01 && (y - (r[1] + r[3]) / 2.0).abs() < 0.01, "{cam:?} {key:?}: {x} {y} {r:?}");
            }
        }
    }

    /// Wherever its sides fall on the tiles' own.
    #[test]
    fn a_squares_edge_has_its_tiles() {
        let mut near = 0;
        for bearing in [0.0, 90.0, 20.0] {
            let at = Flat::of(&Camera { lat: 37.8, lon: -122.44, zoom: 13.0, bearing }, 9000.0, 9000.0);
            let plan = Plan::new(&at, step_for(13.0));
            for key in plan.keys(0) {
                let v = plan.flat(&key);
                let tiles = tiles_of(&v, plan.step);
                let e = EDGE as f64;
                for (x, y) in [(-e, -e), (SIDE + e, -e), (SIDE + e, SIDE + e), (-e, SIDE + e)] {
                    let (dx, dy) = turned((x - SIDE / 2.0, y - SIDE / 2.0), bearing);
                    let (x, y) = (SIDE / 2.0 + dx, SIDE / 2.0 + dy);
                    assert!(tiles.iter().any(|p| x >= p.left && x <= p.left + p.size && y >= p.top && y <= p.top + p.size), "{bearing} {key:?}");
                }
                near += tiles.iter().any(|p| (p.left - SIDE).abs() < 2.0 || (p.left + p.size).abs() < 2.0) as u32;
            }
        }
        assert!(near > 0, "some do fall there");
    }

    /// Two squares side by side: what crosses from one to the other meets.
    #[test]
    fn neighbours_meet() {
        let palette = Arc::new(guild_map::palette::chosen("paper", false));
        let e = EXTENT as i16;
        for bearing in [0.0, 30.0] {
            let cam = Camera { lat: 37.8, lon: -122.44, zoom: 14.0, bearing };
            let plan = Plan::new(&Flat::of(&cam, 900.0, 600.0), step_for(14.0));
            let key = plan.keys(0)[0];
            let job = |key: Key| {
                let view = plan.flat(&key);
                let list = |z, x, y| {
                    let paths = vec![vec![(0, 0), (e, e)], vec![(0, e / 2), (e, e / 2)], vec![(e / 2, 0), (e / 2, e)]];
                    Some(Arc::new(DrawList { z, x, y, items: vec![Item { fill: false, color: INK, width: 6.0, growth: 1.0, from: 0.0, paths }], labels: vec![] }))
                };
                let ground = paint::ground(&tiles_of(&view, plan.step), list);
                Job { view, step: plan.step, ground, fog: None, palette: palette.clone(), fog_color: rgb(0), scale: 1.0 }.draw().unwrap()
            };
            let (a, b) = (job(key), job(Key { i: key.i + 1, ..key }));
            let bare = (paint::land(&palette).r * 255.0) as u8;
            let (n, mut lines) = (a.width(), 0);
            for y in 1..n - 1 {
                // One's last column is what the other drew under its edge.
                let (p, q) = (a.pixel(n - 1 - EDGE, y).unwrap(), b.pixel(EDGE, y).unwrap());
                let (under, over) = (a.pixel(n - 1, y).unwrap(), b.pixel(0, y).unwrap());
                assert!(q.red().abs_diff(under.red()) < 40 && p.red().abs_diff(over.red()) < 40, "{bearing} {y}: {q:?} {under:?}, {p:?} {over:?}");
                lines += (q.red().abs_diff(bare) > 40) as u32;
            }
            assert!(lines > 3, "something crossed");
        }
    }

    /// Turned out of pictures that lie north up, a view looks as it does
    /// drawn turned.
    #[test]
    fn a_turned_view_is_the_same_ground() {
        let palette = Arc::new(guild_map::palette::chosen("paper", false));
        let e = EXTENT as i16;
        let list = |z, x, y| {
            let item = |color, width, paths| Item { fill: false, color, width, growth: 1.0, from: 0.0, paths };
            let items = vec![item(INK, 14.0, vec![vec![(0, 0), (e, e)]]), item(INK, 14.0, vec![vec![(0, e / 3), (e, e / 3)]])];
            Some(Arc::new(DrawList { z, x, y, items, labels: vec![] }))
        };
        let draw = |view: Flat| {
            let ground = paint::ground(&tiles_of(&view, 14.0), list);
            Job { view, step: 14.0, ground, fog: None, palette: palette.clone(), fog_color: rgb(0), scale: 1.0 }.draw().unwrap()
        };
        let north = Flat { w: 360.0, h: 360.0, ..Flat::of(&Camera::new(37.8, -122.44, 14.0), 0.0, 0.0) };
        let plan = Plan::new(&north, step_for(14.0));
        let maps: Vec<(Key, Pixmap)> = plan.keys(0).into_iter().map(|k| (k, draw(plan.flat(&k)))).collect();
        let (i0, j0) = (maps.iter().map(|m| m.0.i).min().unwrap(), maps.iter().map(|m| m.0.j).min().unwrap());
        let across = maps.iter().map(|m| m.0.i).max().unwrap() - i0 + 1;
        let mut squares = vec![None; maps.len()];
        for (k, m) in &maps {
            squares[((k.j - j0) * across + k.i - i0) as usize] = Some(m.data());
        }
        let layer = spin::Layer { first: (i0, j0), across, squares, mid: plan.mid, shown: SIDE * plan.k, side: SIDE as usize, edge: EDGE as usize };
        let n = SIDE as usize;
        for bearing in [0.0, 25.0, -110.0] {
            let want = draw(Flat { bearing, w: SIDE, h: SIDE, ..north });
            let got = spin::spin(&[&layer], -bearing, n, n, [255, 0, 0, 255]);
            let (mut off, mut ink) = (0u64, 0u64);
            for y in 0..n {
                for x in 0..n {
                    let a = want.pixel(x as u32 + EDGE, y as u32 + EDGE).unwrap().red();
                    off += a.abs_diff(got[(y * n + x) * 4]) as u64;
                    ink += (a < 100) as u64;
                }
            }
            // A line a pixel out all along would be off by a seventh of its ink.
            assert!(ink > 4000 && off < ink * 255 / 10, "{bearing}: {off} off, {ink} of ink");
        }
    }

    #[test]
    fn fog_lifts_where_weve_been() {
        let plan = Plan::new(&Flat::of(&Camera::new(37.8, -122.44, 14.0), 900.0, 600.0), step_for(14.0));
        let view = plan.flat(&plan.keys(0)[0]);
        let n = (1u32 << 15) as f64;
        let been = ((view.mid.0 * n) as u32, (view.mid.1 * n) as u32);
        let palette = Arc::new(guild_map::palette::chosen("paper", false));
        let job = Job { view, step: 14.0, ground: Ground::new(), fog: Some(vec![(15, vec![been])]), palette, fog_color: rgba(0x000000FF), scale: 1.0 };
        let map = job.draw().unwrap();
        let clear = map.pixels().iter().filter(|p| p.red() > 200).count() as i64;
        // A zoom 15 square is 128 a side here, some of it past the edge.
        assert!(clear > 128 * 30 && clear <= 129 * 129, "{clear}");
        assert_eq!(map.pixel(5, 5).map(|p| p.red()), Some(0));
    }
}
