//! Where the map looks: web-mercator maths, pans, zooms and flings. Kept
//! free of GPUI so it can be tested.

use guild_map::{tile_lat_lon, tile_xy, MAX_ZOOM};

pub const TILE: f64 = 256.0;
pub const MIN_ZOOM: f64 = 2.0;
/// Past the data's zoom 14, tiles are drawn larger.
pub const TOP_ZOOM: f64 = 19.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

/// A tile to draw: which, and where its top-left corner and size land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub left: f64,
    pub top: f64,
    pub size: f64,
}

impl Camera {
    fn centre_px(&self) -> (f64, f64) {
        let (x, y) = tile_xy(self.lat, self.lon, 0);
        let s = TILE * 2f64.powf(self.zoom);
        (x * s, y * s)
    }

    /// A point's position in a view `w` × `h`, from its top left.
    pub fn to_screen(&self, lat: f64, lon: f64, w: f64, h: f64) -> (f64, f64) {
        let (cx, cy) = self.centre_px();
        let s = TILE * 2f64.powf(self.zoom);
        let (x, y) = tile_xy(lat, lon, 0);
        let mut dx = x * s - cx;
        // The shorter way round the world.
        if dx > s / 2.0 {
            dx -= s;
        } else if dx < -s / 2.0 {
            dx += s;
        }
        (w / 2.0 + dx, h / 2.0 + y * s - cy)
    }

    pub fn from_screen(&self, sx: f64, sy: f64, w: f64, h: f64) -> (f64, f64) {
        let (cx, cy) = self.centre_px();
        let s = TILE * 2f64.powf(self.zoom);
        let (lat, lon) = tile_lat_lon((cx + sx - w / 2.0) / s, (cy + sy - h / 2.0) / s, 0);
        (lat, wrap(lon))
    }

    /// Move the map with the pointer by (dx, dy) pixels.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        let (cx, cy) = self.centre_px();
        let s = TILE * 2f64.powf(self.zoom);
        let y = ((cy - dy) / s).clamp(0.0, 1.0);
        let (lat, lon) = tile_lat_lon((cx - dx) / s, y, 0);
        self.lat = lat.clamp(-85.0, 85.0);
        self.lon = wrap(lon);
    }

    /// Zoom by `dz` levels, keeping the point under (sx, sy) where it is.
    pub fn zoom_at(&mut self, dz: f64, sx: f64, sy: f64, w: f64, h: f64) {
        let before = self.from_screen(sx, sy, w, h);
        self.zoom = (self.zoom + dz).clamp(MIN_ZOOM, TOP_ZOOM);
        let (ax, ay) = self.to_screen(before.0, before.1, w, h);
        self.pan(sx - ax, sy - ay);
    }

    /// The tiles covering a `w` × `h` view, nearest the centre first.
    pub fn tiles(&self, w: f64, h: f64) -> Vec<Placed> {
        let z = (self.zoom.round() as i64).clamp(0, MAX_ZOOM as i64) as u8;
        let n = 1i64 << z;
        let size = TILE * 2f64.powf(self.zoom - z as f64);
        let (cx, cy) = tile_xy(self.lat, self.lon, z);
        let (left, top) = (w / 2.0 - cx * size, h / 2.0 - cy * size);
        let (x0, x1) = (((-left) / size).floor() as i64, ((w - left) / size).ceil() as i64);
        let (y0, y1) = ((((-top) / size).floor() as i64).max(0), (((h - top) / size).ceil() as i64).min(n));
        let mut out = vec![];
        for ty in y0..y1 {
            for tx in x0..x1 {
                out.push(Placed { z, x: tx.rem_euclid(n) as u32, y: ty as u32, left: left + tx as f64 * size, top: top + ty as f64 * size, size });
            }
        }
        let (mx, my) = (w / 2.0, h / 2.0);
        out.sort_by(|a, b| {
            let d = |p: &Placed| (p.left + p.size / 2.0 - mx).powi(2) + (p.top + p.size / 2.0 - my).powi(2);
            d(a).total_cmp(&d(b))
        });
        out
    }

    /// The zoom-`z` tile range (x0, y0, x1, y1) a view covers.
    pub fn tile_box(&self, z: u8, w: f64, h: f64) -> (u32, u32, u32, u32) {
        let (la0, lo0) = self.from_screen(0.0, 0.0, w, h);
        let (la1, lo1) = self.from_screen(w, h, w, h);
        let (x0, y0) = tile_xy(la0, lo0, z);
        let (x1, y1) = tile_xy(la1, lo1, z);
        let max = ((1u64 << z) - 1) as f64;
        (x0.clamp(0.0, max) as u32, y0.clamp(0.0, max) as u32, x1.clamp(0.0, max) as u32, y1.clamp(0.0, max) as u32)
    }

    /// Metres per pixel at the centre.
    pub fn metres_per_px(&self) -> f64 {
        156_543.033_92 * self.lat.to_radians().cos() / 2f64.powf(self.zoom)
    }
}

fn wrap(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// A flick's glide: velocity in pixels per second, slowing to a stop.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fling {
    pub vx: f64,
    pub vy: f64,
}

impl Fling {
    /// How quickly it slows (fraction of speed kept per second).
    const KEEP: f64 = 0.02;

    /// The move for the next `dt` seconds; None once it has stopped.
    pub fn step(&mut self, dt: f64) -> Option<(f64, f64)> {
        if self.vx.hypot(self.vy) < 20.0 {
            return None;
        }
        let k = Self::KEEP.powf(dt);
        // The distance covered while slowing from v to v·k.
        let f = (k - 1.0) / Self::KEEP.ln();
        let d = (self.vx * f, self.vy * f);
        self.vx *= k;
        self.vy *= k;
        Some(d)
    }
}

/// Recent pointer moves, for the flick's speed when the button comes up.
#[derive(Default)]
pub struct Track(Vec<(f64, f64, f64)>);

impl Track {
    pub fn push(&mut self, x: f64, y: f64, t: f64) {
        self.0.push((x, y, t));
        self.0.retain(|p| t - p.2 < 0.1);
    }

    pub fn fling(&self, now: f64) -> Fling {
        match (self.0.first(), self.0.last()) {
            (Some(a), Some(b)) if b.2 - a.2 > 0.005 && now - b.2 < 0.05 => Fling { vx: (b.0 - a.0) / (b.2 - a.2), vy: (b.1 - a.1) / (b.2 - a.2) },
            _ => Fling::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_round_trip_and_pan() {
        let mut c = Camera { lat: 37.8027, lon: -122.4485, zoom: 15.0 };
        let (w, h) = (800.0, 600.0);
        assert_eq!(c.to_screen(37.8027, -122.4485, w, h), (400.0, 300.0));
        let (lat, lon) = c.from_screen(123.0, 456.0, w, h);
        let (x, y) = c.to_screen(lat, lon, w, h);
        assert!((x - 123.0).abs() < 1e-6 && (y - 456.0).abs() < 1e-6);
        // Dragging the map right moves the centre west.
        let before = c;
        c.pan(100.0, 0.0);
        assert!(c.lon < before.lon && (c.lat - before.lat).abs() < 1e-9);
        let (x, _) = c.to_screen(before.lat, before.lon, w, h);
        assert!((x - 500.0).abs() < 1e-6);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut c = Camera { lat: 37.80, lon: -122.44, zoom: 14.0 };
        let (w, h) = (800.0, 600.0);
        let p = c.from_screen(200.0, 150.0, w, h);
        c.zoom_at(1.5, 200.0, 150.0, w, h);
        assert_eq!(c.zoom, 15.5);
        let (x, y) = c.to_screen(p.0, p.1, w, h);
        assert!((x - 200.0).abs() < 1e-6 && (y - 150.0).abs() < 1e-6, "{x},{y}");
        c.zoom_at(100.0, 0.0, 0.0, w, h);
        assert_eq!(c.zoom, TOP_ZOOM);
    }

    #[test]
    fn tiles_cover_the_view() {
        let c = Camera { lat: 37.8027, lon: -122.4485, zoom: 15.0 };
        let (w, h) = (800.0, 600.0);
        let t = c.tiles(w, h);
        // Past zoom 14, zoom-14 tiles drawn at 512 px.
        assert!(t.iter().all(|p| p.z == 14 && p.size == 512.0));
        assert_eq!((t[0].x, t[0].y), (2619, 6331), "the centre's tile first");
        assert!(t.iter().any(|p| p.left <= 0.0) && t.iter().any(|p| p.left + p.size >= w));
        assert!(t.iter().any(|p| p.top <= 0.0) && t.iter().any(|p| p.top + p.size >= h));
        assert!(t.len() <= 9);
        // Near the antimeridian, x wraps.
        let c = Camera { lat: 0.0, lon: 179.99, zoom: 3.0 };
        assert!(c.tiles(w, h).iter().any(|p| p.x == 0));
    }

    #[test]
    fn flings_slow_and_stop() {
        let mut f = Fling { vx: 1000.0, vy: 0.0 };
        let mut total = 0.0;
        let mut steps = 0;
        while let Some((dx, _)) = f.step(1.0 / 60.0) {
            total += dx;
            steps += 1;
            assert!(steps < 1000);
        }
        // About v / -ln(keep) pixels: a quarter of a second's worth.
        assert!(total > 200.0 && total < 260.0, "{total}");
        let mut t = Track::default();
        t.push(0.0, 0.0, 0.0);
        t.push(50.0, 0.0, 0.05);
        assert!((t.fling(0.06).vx - 1000.0).abs() < 1e-6);
        assert_eq!(t.fling(1.0).vx, 0.0, "held still before letting go");
    }
}
