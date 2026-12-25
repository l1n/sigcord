//! Painting the map in a GPUI canvas: tiles' draw lists as paths, the
//! footprint's fog, accuracy rings and the On My Way line. Pins and labels
//! are elements laid over it (see mod.rs).

use super::camera::{Camera, Placed};
use gpui_kit::*;
use guild_map::draw::{DrawList, EXTENT};
use std::sync::Arc;

/// Everything the paint pass needs, gathered while rendering.
pub struct Scene {
    pub camera: Camera,
    /// Tiles to draw, each with the draw list to use for it and, when that
    /// list is a bigger tile's (an ancestor, until its own arrives), which
    /// part of it.
    pub tiles: Vec<(Placed, Arc<DrawList>, Option<(f64, f64, f64)>)>,
    /// Explored cells (zoom 15), when the footprint is shown.
    pub fog: Option<Vec<(u32, u32)>>,
    /// Accuracy circles: centre, radius in metres, colour.
    pub circles: Vec<(f64, f64, f64, Rgba)>,
    /// From, to (dashed).
    pub route: Option<((f64, f64), (f64, f64))>,
    /// A dark theme: the map's night colours (guild_map::style::night).
    pub night: bool,
    pub fog_color: Rgba,
    pub route_color: Rgba,
}

pub fn rgba32(c: u32) -> Rgba {
    rgba(c)
}

/// A map colour (RRGGBBAA) as this theme shows it.
pub fn map_color(c: u32, night: bool) -> Rgba {
    rgba32(if night { guild_map::style::night(c) } else { c })
}

fn pt(origin: Point<Pixels>, x: f64, y: f64) -> Point<Pixels> {
    point(origin.x + px(x as f32), origin.y + px(y as f32))
}

pub fn paint(bounds: Bounds<Pixels>, scene: &Scene, window: &mut Window) {
    let (w, h) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
    window.paint_quad(fill(bounds, map_color(guild_map::style::LAND, scene.night)));
    for (placed, list, part) in &scene.tiles {
        paint_tile(bounds.origin, w, h, placed, list, *part, scene.camera.zoom, scene.night, window);
    }
    if let Some(cells) = &scene.fog {
        paint_fog(bounds.origin, w, h, &scene.camera, cells, scene.fog_color, window);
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

#[allow(clippy::too_many_arguments)]
fn paint_tile(origin: Point<Pixels>, w: f64, h: f64, placed: &Placed, list: &DrawList, part: Option<(f64, f64, f64)>, zoom: f64, night: bool, window: &mut Window) {
    // Where the list's (0..EXTENT) square lands: the tile itself, or for a
    // stand-in ancestor, the larger square of which this tile is a part.
    let (left, top, size) = match part {
        None => (placed.left, placed.top, placed.size),
        Some((fx, fy, frac)) => {
            let size = placed.size / frac;
            (placed.left - fx * size, placed.top - fy * size, size)
        }
    };
    let k = size / EXTENT as f64;
    let mask = Bounds::new(pt(origin, placed.left.max(0.0), placed.top.max(0.0)), size_of(placed, w, h));
    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
        for item in list.items.iter().filter(|i| zoom >= i.from as f64) {
            let width = if item.fill { 0.0 } else { (item.width as f64 * (item.growth as f64).powf(zoom - list.z as f64)).max(0.5) };
            let mut b = if item.fill {
                PathBuilder::fill().with_style(PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero }))
            } else {
                PathBuilder::stroke(px(width as f32)).with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: width as f32,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }))
            };
            let mut any = false;
            let pad = width + 2.0;
            for path in &item.paths {
                if path.len() < 2 {
                    continue;
                }
                // Skip what's wholly off screen.
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for (x, y) in path {
                    let (sx, sy) = (left + *x as f64 * k, top + *y as f64 * k);
                    x0 = x0.min(sx);
                    y0 = y0.min(sy);
                    x1 = x1.max(sx);
                    y1 = y1.max(sy);
                }
                if x1 < -pad || y1 < -pad || x0 > w + pad || y0 > h + pad || (item.fill && x1 - x0 < 0.7 && y1 - y0 < 0.7) {
                    continue;
                }
                let mut last = (f64::MAX, f64::MAX);
                let n = path.len();
                for (i, (x, y)) in path.iter().enumerate() {
                    let (sx, sy) = (left + *x as f64 * k, top + *y as f64 * k);
                    // Points closer than half a pixel add nothing.
                    if i > 0 && i < n - 1 && (sx - last.0).abs() < 0.5 && (sy - last.1).abs() < 0.5 {
                        continue;
                    }
                    if i == 0 {
                        b.move_to(pt(origin, sx, sy));
                    } else {
                        b.line_to(pt(origin, sx, sy));
                    }
                    last = (sx, sy);
                }
                if item.fill {
                    b.close();
                }
                any = true;
            }
            if any {
                if let Ok(p) = b.build() {
                    window.paint_path(p, map_color(item.color, night));
                }
            }
        }
    });
}

fn size_of(placed: &Placed, w: f64, h: f64) -> Size<Pixels> {
    let right = (placed.left + placed.size).min(w);
    let bottom = (placed.top + placed.size).min(h);
    size(px((right - placed.left.max(0.0)).max(0.0) as f32), px((bottom - placed.top.max(0.0)).max(0.0) as f32))
}

/// Unexplored land under a fog of the theme's window colour; the cells
/// we've been to clear.
fn paint_fog(origin: Point<Pixels>, w: f64, h: f64, camera: &Camera, cells: &[(u32, u32)], color: Rgba, window: &mut Window) {
    let mut b = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero }));
    // The view, clockwise...
    b.move_to(pt(origin, 0.0, 0.0));
    b.line_to(pt(origin, w, 0.0));
    b.line_to(pt(origin, w, h));
    b.line_to(pt(origin, 0.0, h));
    b.close();
    // ...and each explored cell the other way round: holes.
    let z = guild_core::friend_map::footprint::ZOOM;
    for (x, y) in cells {
        let (la0, lo0) = guild_map::tile_lat_lon(*x as f64, *y as f64, z);
        let (la1, lo1) = guild_map::tile_lat_lon(*x as f64 + 1.0, *y as f64 + 1.0, z);
        let (x0, y0) = camera.to_screen(la0, lo0, w, h);
        let (x1, y1) = camera.to_screen(la1, lo1, w, h);
        if x1 < 0.0 || y1 < 0.0 || x0 > w || y0 > h {
            continue;
        }
        b.move_to(pt(origin, x0, y0));
        b.line_to(pt(origin, x0, y1));
        b.line_to(pt(origin, x1, y1));
        b.line_to(pt(origin, x1, y0));
        b.close();
    }
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}
