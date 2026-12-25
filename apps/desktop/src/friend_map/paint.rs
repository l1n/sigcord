//! Painting the map in a GPUI canvas: the ground from the tiles' draw
//! lists, the footprint's fog, accuracy rings, the On My Way line, and the
//! threads and arrows that go with the pins. The pins themselves are
//! elements laid over it (pins.rs), and the names are names.rs's.
//!
//! GPUI's masks can't be turned, so nothing here is cut to its tile. Wider
//! stand-ins are painted first, each finer zoom covers its own squares, and
//! within one zoom the tiles go down together, item by item, so that no
//! tile's land lies over the end of its neighbour's road.
//!
//! The ground is drawn on a [`Board`]: the window, or one of the pictures
//! (cells.rs) that it's mostly made of.

use gpui_kit::*;
use super::explored::Layers;
use guild_core::friend_map::geo::tile_xy;
use guild_core::map_stage::{Camera, Placed};
use guild_map::draw::{DrawList, Item, EXTENT};
use guild_map::palette::Palette;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Everything the paint pass needs, gathered while rendering.
pub struct Scene {
    pub camera: Camera,
    /// The part no picture covers yet (left, top, right, bottom).
    pub live: Option<Live>,
    /// The rest, widest first: where each goes.
    pub pictures: Vec<([f64; 4], Arc<RenderImage>)>,
    /// Accuracy circles: centre, radius in metres, colour.
    pub circles: Vec<(f64, f64, f64, Rgba)>,
    /// From, to (dashed).
    pub route: Option<((f64, f64), (f64, f64))>,
    pub palette: Arc<Palette>,
    pub fog_color: Rgba,
    pub route_color: Rgba,
}

pub struct Live {
    pub part: [f64; 4],
    /// The tiles to draw, by zoom.
    pub ground: Ground,
    pub fog: Option<Layers>,
}

/// Tiles by zoom, the widest first; each once, placed as if north were up.
pub type Ground = BTreeMap<u8, Vec<(Placed, Arc<DrawList>)>>;

/// What to paint for `wanted`: each tile, or until it comes the wider one
/// it's in, or the finer ones in it.
pub fn ground(wanted: &[Placed], ready: impl Fn(u8, u32, u32) -> Option<Arc<DrawList>>) -> Ground {
    let mut out = Ground::new();
    let mut put = |p: Placed, d: Arc<DrawList>| {
        let all = out.entry(p.z).or_default();
        // The same tile twice, where the world comes round again, isn't in
        // the same place.
        if !all.iter().any(|(q, _)| (q.x, q.y) == (p.x, p.y) && (q.left - p.left).abs() < 1.0) {
            all.push((p, d));
        }
    };
    for p in wanted {
        if let Some(d) = ready(p.z, p.x, p.y) {
            put(*p, d);
            continue;
        }
        let wider = (1..=p.z).find_map(|k| Some((k, ready(p.z - k, p.x >> k, p.y >> k)?)));
        if let Some((k, d)) = wider {
            let part = |v: u32| (v & ((1u32 << k) - 1)) as f64 * p.size;
            put(Placed { z: p.z - k, x: p.x >> k, y: p.y >> k, left: p.left - part(p.x), top: p.top - part(p.y), size: p.size * (1u64 << k) as f64 }, d);
        }
        if p.z < guild_map::MAX_ZOOM {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                if let Some(d) = ready(p.z + 1, p.x * 2 + dx, p.y * 2 + dy) {
                    let s = p.size / 2.0;
                    put(Placed { z: p.z + 1, x: p.x * 2 + dx, y: p.y * 2 + dy, left: p.left + dx as f64 * s, top: p.top + dy as f64 * s, size: s }, d);
                }
            }
        }
    }
    out
}

/// A map colour (RRGGBBAA) in the chosen palette.
pub fn map_color(c: u32, palette: &Palette) -> Rgba {
    rgba(palette.of(c))
}

pub trait Pen {
    fn to(&mut self, x: f32, y: f32, first: bool);
    fn shut(&mut self);
}

pub trait Board {
    type Pen: Pen;
    /// Points nearer together than this (pixels) add nothing.
    const FINE: f64;
    fn fill(&mut self, color: Rgba, draw: impl FnOnce(&mut Self::Pen));
    fn line(&mut self, width: f32, color: Rgba, draw: impl FnOnce(&mut Self::Pen));
}

/// GPUI's own paths, from the map's top left.
pub struct OnWindow<'a> {
    pub window: &'a mut Window,
    pub origin: Point<Pixels>,
}

pub struct WindowPen(PathBuilder, Point<Pixels>);

impl Pen for WindowPen {
    fn to(&mut self, x: f32, y: f32, first: bool) {
        let p = self.1 + point(px(x), px(y));
        if first { self.0.move_to(p) } else { self.0.line_to(p) }
    }

    fn shut(&mut self) {
        self.0.close();
    }
}

impl OnWindow<'_> {
    fn put(&mut self, b: PathBuilder, color: Rgba, draw: impl FnOnce(&mut WindowPen)) {
        let mut pen = WindowPen(b, self.origin);
        draw(&mut pen);
        if let Ok(p) = pen.0.build() {
            self.window.paint_path(p, color);
        }
    }
}

impl Board for OnWindow<'_> {
    type Pen = WindowPen;
    const FINE: f64 = 1.0;

    fn fill(&mut self, color: Rgba, draw: impl FnOnce(&mut WindowPen)) {
        self.put(PathBuilder::fill().with_style(PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero })), color, draw);
    }

    fn line(&mut self, width: f32, color: Rgba, draw: impl FnOnce(&mut WindowPen)) {
        // Round ends and corners take most of the time, and this is on
        // screen only while the map turns or a picture is on its way.
        let plain = StrokeOptions { line_width: width, line_cap: LineCap::Square, line_join: LineJoin::Bevel, ..Default::default() };
        self.put(PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(plain)), color, draw);
    }
}

/// Where the world's points are in a view: x and y as shares of the world
/// (web mercator), east past 1 going on round.
#[derive(Clone, Copy, Debug)]
pub struct Flat {
    pub mid: (f64, f64),
    /// Pixels round the world.
    pub world: f64,
    pub bearing: f64,
    pub w: f64,
    pub h: f64,
}

impl Flat {
    pub fn of(c: &Camera, w: f64, h: f64) -> Self {
        Flat { mid: tile_xy(c.lat, c.lon, 0), world: 256.0 * 2f64.powf(c.zoom), bearing: c.bearing, w, h }
    }

    fn at(&self, x: f64, y: f64, turn: &Turn) -> (f32, f32) {
        let dx = (x - self.mid.0 + 0.5).rem_euclid(1.0) - 0.5;
        turn.at(self.w / 2.0 + dx * self.world, self.h / 2.0 + (y - self.mid.1) * self.world)
    }
}

/// From a view with north up to the one on screen: turned about its middle.
pub struct Turn {
    mid: (f64, f64),
    sin: f64,
    cos: f64,
    /// What `part` of the turned view covers with north up: left, top,
    /// right, bottom.
    seen: (f64, f64, f64, f64),
}

impl Turn {
    pub fn new(w: f64, h: f64, bearing: f64, part: [f64; 4]) -> Self {
        let (sin, cos) = (-bearing).to_radians().sin_cos();
        let mid = (w / 2.0, h / 2.0);
        let [l, t, r, b] = part;
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in [(l, t), (r, t), (r, b), (l, b)] {
            let (dx, dy) = (x - mid.0, y - mid.1);
            let (x, y) = (mid.0 + dx * cos + dy * sin, mid.1 - dx * sin + dy * cos);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        Turn { mid, sin, cos, seen: (x0, y0, x1, y1) }
    }

    fn at(&self, x: f64, y: f64) -> (f32, f32) {
        let (dx, dy) = (x - self.mid.0, y - self.mid.1);
        ((self.mid.0 + dx * self.cos - dy * self.sin) as f32, (self.mid.1 + dx * self.sin + dy * self.cos) as f32)
    }
}

fn pt(origin: Point<Pixels>, x: f64, y: f64) -> Point<Pixels> {
    point(origin.x + px(x as f32), origin.y + px(y as f32))
}

pub fn land(palette: &Palette) -> Rgba {
    map_color(guild_map::style::LAND, palette)
}

/// The ground, over land already there.
pub fn paint_ground<B: Board>(on: &mut B, turn: &Turn, zoom: f64, ground: &Ground, palette: &Palette) {
    for (i, (z, tiles)) in ground.iter().enumerate() {
        if i > 0 {
            // Over the wider ones, in one go: no seams between squares.
            on.fill(land(palette), |b| {
                for (p, _) in tiles {
                    let (r, bottom) = (p.left + p.size, p.top + p.size);
                    for (i, (x, y)) in [(p.left, p.top), (r, p.top), (r, bottom), (p.left, bottom)].into_iter().enumerate() {
                        let (x, y) = turn.at(x, y);
                        b.to(x, y, i == 0);
                    }
                    b.shut();
                }
            });
        }
        let mut passes: BTreeMap<usize, Vec<(&Placed, &Item)>> = BTreeMap::new();
        for (p, list) in tiles {
            for item in list.items.iter().filter(|i| zoom >= i.from as f64) {
                passes.entry(guild_map::style::order(*z, item)).or_default().push((p, item));
            }
        }
        for parts in passes.values() {
            paint_pass(on, turn, *z, zoom, parts, palette);
        }
    }
}

pub fn paint(bounds: Bounds<Pixels>, scene: &Scene, window: &mut Window) {
    let (w, h) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
    window.paint_quad(fill(bounds, land(&scene.palette)));
    let place = |[l, t, r, b]: [f64; 4]| Bounds::from_corners(pt(bounds.origin, l, t), pt(bounds.origin, r, b));
    if let Some(live) = &scene.live {
        window.with_content_mask(Some(ContentMask { bounds: place(live.part) }), |window| {
            let turn = Turn::new(w, h, scene.camera.bearing, live.part);
            let on = &mut OnWindow { window, origin: bounds.origin };
            paint_ground(on, &turn, scene.camera.zoom, &live.ground, &scene.palette);
            if let Some(layers) = &live.fog {
                paint_fog(on, &Flat::of(&scene.camera, w, h), &turn, layers, scene.fog_color);
            }
        });
    }
    for (at, picture) in &scene.pictures {
        let b = place(*at);
        let _ = window.paint_image(b, b, Corners::default(), picture.clone(), 0, false);
    }
    for (lat, lon, radius, color) in &scene.circles {
        let (x, y) = scene.camera.to_screen(*lat, *lon, w, h);
        let r = radius / scene.camera.metres_per_px();
        if r < 4.0 || x + r < 0.0 || y + r < 0.0 || x - r > w || y - r > h {
            continue;
        }
        let mut b = PathBuilder::fill();
        circle(&mut b, bounds.origin, x, y, r);
        if let Ok(p) = b.build() {
            window.paint_path(p, *color);
        }
    }
    if let Some(((la0, lo0), (la1, lo1))) = scene.route {
        let (x0, y0) = scene.camera.to_screen(la0, lo0, w, h);
        let (x1, y1) = scene.camera.to_screen(la1, lo1, w, h);
        let mut b = PathBuilder::stroke(px(3.)).dash_array(&[px(8.), px(6.)]);
        b.move_to(pt(bounds.origin, x0, y0));
        b.line_to(pt(bounds.origin, x1, y1));
        if let Ok(p) = b.build() {
            window.paint_path(p, scene.route_color);
        }
    }
}

fn circle(b: &mut PathBuilder, origin: Point<Pixels>, x: f64, y: f64, r: f64) {
    let n = 48;
    for i in 0..=n {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        let p = pt(origin, x + r * a.cos(), y + r * a.sin());
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close();
}

/// One item of every tile of zoom `z`, as one path.
fn paint_pass<B: Board>(on: &mut B, turn: &Turn, z: u8, zoom: f64, parts: &[(&Placed, &Item)], palette: &Palette) {
    let Some((_, first)) = parts.first() else { return };
    let width = if first.fill { 0.0 } else { (first.width as f64 * (first.growth as f64).powf(zoom - z as f64)).max(0.5) };
    let (pad, seen) = (width + 2.0, turn.seen);
    // Those in sight and large enough to see, and how large a tile's unit is.
    let mut shown = vec![];
    for (placed, item) in parts {
        let k = placed.size / EXTENT as f64;
        for path in item.paths.iter().filter(|p| p.len() > 1) {
            let (mut x0, mut y0, mut x1, mut y1) = (i16::MAX, i16::MAX, i16::MIN, i16::MIN);
            for (x, y) in path {
                (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
            }
            let (x0, y0, x1, y1) = (placed.left + x0 as f64 * k, placed.top + y0 as f64 * k, placed.left + x1 as f64 * k, placed.top + y1 as f64 * k);
            if x1 < seen.0 - pad || y1 < seen.1 - pad || x0 > seen.2 + pad || y0 > seen.3 + pad || (item.fill && x1 - x0 < 0.7 && y1 - y0 < 0.7) {
                continue;
            }
            shown.push((*placed, k, path));
        }
    }
    if shown.is_empty() {
        return;
    }
    let draw = |b: &mut B::Pen| {
        for (placed, k, path) in shown {
            let mut last = (f64::MAX, f64::MAX);
            let n = path.len();
            for (i, (x, y)) in path.iter().enumerate() {
                let (x, y) = (placed.left + *x as f64 * k, placed.top + *y as f64 * k);
                if i > 0 && i < n - 1 && (x - last.0).abs() < B::FINE && (y - last.1).abs() < B::FINE {
                    continue;
                }
                let at = turn.at(x, y);
                b.to(at.0, at.1, i == 0);
                last = (x, y);
            }
            if first.fill {
                b.shut();
            }
        }
    };
    let color = map_color(first.color, palette);
    if first.fill {
        on.fill(color, draw);
    } else {
        on.line(width as f32, color, draw);
    }
}

/// Unexplored land under a fog of the theme's window colour; the cells
/// we've been to clear.
pub fn paint_fog<B: Board>(on: &mut B, view: &Flat, turn: &Turn, layers: &[(u8, Vec<(u32, u32)>)], color: Rgba) {
    // A little over the edge, for a picture's own.
    let (w, h, over) = (view.w as f32, view.h as f32, 4.0);
    on.fill(color, |b| {
        // The view, clockwise...
        for (i, (x, y)) in [(-over, -over), (w + over, -over), (w + over, h + over), (-over, h + over)].into_iter().enumerate() {
            b.to(x, y, i == 0);
        }
        b.shut();
        // ...and each explored cell the other way round: holes.
        for (z, cells) in layers {
            let n = (1u64 << z) as f64;
            for (x, y) in cells {
                // From its own middle, as an edge may be half the world away.
                let mid = view.at((*x as f64 + 0.5) / n, (*y as f64 + 0.5) / n, turn);
                let half = view.world / n / 2.0;
                let (a, c) = ((half * turn.cos) as f32, (half * turn.sin) as f32);
                let far = a.abs() + c.abs();
                if mid.0 + far < -over || mid.1 + far < -over || mid.0 - far > w + over || mid.1 - far > h + over {
                    continue;
                }
                for (i, (dx, dy)) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)].into_iter().enumerate() {
                    b.to(mid.0 + dx * a - dy * c, mid.1 + dx * c + dy * a, i == 0);
                }
                b.shut();
            }
        }
    });
}

/// A point on the ring of a face: which way they're going, or are.
pub struct Arrow {
    pub x: f64,
    pub y: f64,
    /// Out to the ring.
    pub radius: f64,
    /// Degrees clockwise from up the screen.
    pub turn: f64,
    pub color: Rgba,
}

/// The way someone went, drawn as far as it's come: white round the accent.
pub fn paint_way(bounds: Bounds<Pixels>, way: &[(f64, f64)], window: &mut Window) {
    if way.len() < 2 {
        return;
    }
    for (width, color) in [(9.0, rgb(0xffffff)), (5.0, crate::theme::accent())] {
        let mut b = PathBuilder::stroke(px(width));
        for (i, (x, y)) in way.iter().enumerate() {
            let at = pt(bounds.origin, *x, *y);
            if i == 0 {
                b.move_to(at);
            } else {
                b.line_to(at);
            }
        }
        if let Ok(p) = b.build() {
            window.paint_path(p, color);
        }
    }
}

/// What's drawn just under the pins.
#[derive(Default)]
pub struct Marks {
    /// From an opened spot's faces to where each really is.
    pub threads: Vec<((f64, f64), (f64, f64))>,
    pub arrows: Vec<Arrow>,
}

pub fn paint_marks(bounds: Bounds<Pixels>, marks: &Marks, color: Rgba, window: &mut Window) {
    let o = bounds.origin;
    for (from, to) in &marks.threads {
        let mut b = PathBuilder::stroke(px(1.5));
        b.move_to(pt(o, from.0, from.1));
        b.line_to(pt(o, to.0, to.1));
        if let Ok(p) = b.build() {
            window.paint_path(p, color);
        }
        let mut b = PathBuilder::fill();
        circle(&mut b, o, from.0, from.1, 3.5);
        if let Ok(p) = b.build() {
            window.paint_path(p, color);
        }
    }
    for a in &marks.arrows {
        let (sin, cos) = a.turn.to_radians().sin_cos();
        // Along the way it points, and across.
        let at = |out: f64, side: f64| pt(o, a.x + sin * out + cos * side, a.y - cos * out + sin * side);
        let mut b = PathBuilder::fill();
        b.move_to(at(a.radius + 11.0, 0.0));
        b.line_to(at(a.radius - 2.0, 10.0));
        b.line_to(at(a.radius - 2.0, -10.0));
        b.close();
        if let Ok(p) = b.build() {
            window.paint_path(p, a.color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_missing_tile_has_a_stand_in() {
        let c = Camera::new(37.8027, -122.4485, 14.0);
        let wanted = c.tiles(guild_map::MAX_ZOOM, 500.0, 400.0);
        assert!(wanted.len() > 1 && wanted.iter().all(|p| p.z == 14));
        let list = || Some(Arc::new(DrawList::default()));
        // All here: they and nothing else.
        let g = ground(&wanted, |z, _, _| (z == 14).then(list).flatten());
        assert_eq!((g.len(), g[&14].len()), (1, wanted.len()));
        // Only a wider one: once, however many of its parts are wanted, and
        // lying where they'd lie.
        let g = ground(&wanted, |z, _, _| (z == 10).then(list).flatten());
        assert_eq!((g.len(), g[&10].len()), (1, 1));
        let (p, q) = (&g[&10][0].0, &wanted[0]);
        assert!((p.size - q.size * 16.0).abs() < 1e-6);
        assert!((p.left + (q.x % 16) as f64 * q.size - q.left).abs() < 1e-6 && (p.top + (q.y % 16) as f64 * q.size - q.top).abs() < 1e-6);
        // Zoomed out from finer ones: over the wider, which is painted first.
        let at11 = Camera::new(37.8027, -122.4485, 11.0).tiles(guild_map::MAX_ZOOM, 500.0, 400.0);
        let g = ground(&at11, |z, _, _| (z == 12 || z == 9).then(list).flatten());
        assert_eq!(g.keys().copied().collect::<Vec<_>>(), [9, 12]);
        assert!(ground(&wanted, |_, _, _| None).is_empty());
    }

    #[test]
    fn a_turned_view_agrees_with_the_camera() {
        let mut c = Camera::new(37.8027, -122.4485, 14.6);
        c.bearing = 33.0;
        let (w, h) = (700.0, 500.0);
        let turn = Turn::new(w, h, c.bearing, [0.0, 0.0, w, h]);
        let flat = Flat::of(&c, w, h);
        for p in c.tiles(14, w, h).iter().take(4) {
            let (lat, lon) = guild_map::tile_lat_lon(p.x as f64, p.y as f64, p.z);
            let (x, y) = c.to_screen(lat, lon, w, h);
            let at = turn.at(p.left, p.top);
            assert!((f64::from(at.0) - x).abs() < 0.1 && (f64::from(at.1) - y).abs() < 0.1, "{at:?} {x} {y}");
            let (nx, ny) = tile_xy(lat, lon, 0);
            let at = flat.at(nx, ny, &turn);
            assert!((f64::from(at.0) - x).abs() < 0.1 && (f64::from(at.1) - y).abs() < 0.1, "{at:?} {x} {y}");
        }
    }
}
