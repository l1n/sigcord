//! A small still map, for a home screen's widget: the map's own tiles
//! (guild_map::draw) painted here, as a widget can't run our painter.
//! No labels: they'd be a smudge, and the friend's face covers the middle.

use guild_map::palette::Palette;
use guild_map::style::LAND;
use guild_map::{tile_xy, DrawList, MAX_ZOOM};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

/// The widest and tallest. A widget's pictures share about a screenful of
/// memory on Android.
pub const MAX_SIDE: u32 = 900;

pub struct Shot<'a> {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    /// Pixels.
    pub width: u32,
    pub height: u32,
    /// Pixels to a point.
    pub scale: f64,
    /// The map's colours.
    pub look: &'a Palette,
}

fn color(rgba: u32, look: &Palette) -> Color {
    let [r, g, b, a] = look.of(rgba).to_be_bytes();
    Color::from_rgba8(r, g, b, a)
}

fn path(points: &[Vec<(i16, i16)>], close: bool) -> Option<Path> {
    let mut p = PathBuilder::new();
    for line in points.iter().filter(|l| l.len() > 1) {
        p.move_to(f32::from(line[0].0), f32::from(line[0].1));
        for (x, y) in &line[1..] {
            p.line_to(f32::from(*x), f32::from(*y));
        }
        if close {
            p.close();
        }
    }
    p.finish()
}

/// As a PNG. `tile` gives a tile's draw list; None if none could be had,
/// so that a widget shows no map rather than an empty one.
pub fn draw(shot: &Shot, tile: &dyn Fn(u8, u32, u32) -> Option<DrawList>) -> Option<Vec<u8>> {
    let (w, h) = (shot.width.clamp(16, MAX_SIDE), shot.height.clamp(16, MAX_SIDE));
    let mut out = Pixmap::new(w, h)?;
    out.fill(color(LAND, shot.look));
    let zoom = shot.zoom.clamp(2.0, 18.0);
    let z = (zoom.round() as u8).min(MAX_ZOOM);
    let size = 256.0 * 2f64.powf(zoom - f64::from(z)) * shot.scale.clamp(0.5, 4.0);
    let (cx, cy) = tile_xy(shot.lat, shot.lon, z);
    let (left, top) = (f64::from(w) / 2.0 - cx * size, f64::from(h) / 2.0 - cy * size);
    let n = 1i64 << z;
    let mut any = false;
    for ty in ((-top / size).floor() as i64).max(0)..(((f64::from(h) - top) / size).ceil() as i64).min(n) {
        for tx in (-left / size).floor() as i64..((f64::from(w) - left) / size).ceil() as i64 {
            let Some(list) = tile(z, tx.rem_euclid(n) as u32, ty as u32) else { continue };
            any = true;
            // Whole pixels, so neighbours meet without a line of land.
            let at = |v: i64, from: f64| (from + v as f64 * size).round() as i32;
            let (x0, y0, x1, y1) = (at(tx, left), at(ty, top), at(tx + 1, left), at(ty + 1, top));
            let mut part = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32)?;
            let k = (size / f64::from(guild_map::draw::EXTENT)) as f32;
            for item in &list.items {
                let Some(p) = path(&item.paths, item.fill) else { continue };
                let mut paint = Paint::default();
                paint.set_color(color(item.color, shot.look));
                let t = Transform::from_scale(k, k);
                if item.fill {
                    part.fill_path(&p, &paint, FillRule::Winding, t, None);
                } else {
                    let px = f64::from(item.width) * f64::from(item.growth).powf(zoom - f64::from(z));
                    let width = (px.max(0.5) * shot.scale) as f32 / k;
                    let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                    part.stroke_path(&p, &paint, &stroke, t, None);
                }
            }
            out.draw_pixmap(x0, y0, part.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
    }
    any.then(|| out.encode_png().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_map::palette::{chosen, AUTO};

    fn recorded(z: u8, x: u32, y: u32) -> Option<DrawList> {
        let t = guild_map::Tiles::new(None, 1 << 20);
        DrawList::decode(&t.draw(z, x, y, &guild_map::fixture_fetch).ok()?).ok()
    }

    #[test]
    fn a_map_by_day_and_by_night() {
        let looks = [chosen(AUTO, false), chosen(AUTO, true)];
        let shot = |dark: bool| Shot { lat: 37.8020, lon: -122.4477, zoom: 14.5, width: 320, height: 200, scale: 2.0, look: &looks[usize::from(dark)] };
        let mean = |png: Vec<u8>| {
            let p = Pixmap::decode_png(&png).unwrap();
            assert_eq!((p.width(), p.height()), (320, 200));
            let kinds: std::collections::HashSet<_> = p.pixels().iter().map(|c| (c.red(), c.green(), c.blue())).collect();
            assert!(kinds.len() > 5, "streets, not a blank");
            p.pixels().iter().map(|c| u64::from(c.green())).sum::<u64>() / u64::from(320u32 * 200)
        };
        let (day, night) = (mean(draw(&shot(false), &recorded).unwrap()), mean(draw(&shot(true), &recorded).unwrap()));
        assert!(day > 180 && night < 90, "{day} {night}");
        if let Ok(dir) = std::env::var("SG_MAP_PICTURE") {
            std::fs::write(std::path::Path::new(&dir).join("map-day.png"), draw(&shot(false), &recorded).unwrap()).unwrap();
        }
    }

    #[test]
    fn no_tiles_no_picture() {
        let look = chosen(AUTO, false);
        let shot = Shot { lat: 0.0, lon: 179.99, zoom: 14.0, width: 5000, height: 10, scale: 1.0, look: &look };
        assert!(draw(&shot, &|_, _, _| None).is_none());
    }
}
