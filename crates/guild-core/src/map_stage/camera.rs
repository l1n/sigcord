//! Where the friend map looks: web-mercator maths with rotation, and the
//! flight from one view to another.

use crate::friend_map::geo::{tile_lat_lon, tile_xy};
use serde::{Deserialize, Serialize};

const TILE: f64 = 256.0;
pub const MIN_ZOOM: f64 = 2.0;
/// Past the tiles' zoom 14 they're drawn larger.
pub const TOP_ZOOM: f64 = 19.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    /// Degrees clockwise from north that point up the screen (-180..180).
    #[serde(default)]
    pub bearing: f64,
}

/// A tile to draw, placed as if north were up: the whole is then turned by
/// `-bearing` about the view's middle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Placed {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub left: f64,
    pub top: f64,
    pub size: f64,
}

pub(super) fn wrap(deg: f64) -> f64 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

/// `d` turned clockwise on screen.
fn turn(d: (f64, f64), degrees: f64) -> (f64, f64) {
    let (s, c) = degrees.to_radians().sin_cos();
    (d.0 * c - d.1 * s, d.0 * s + d.1 * c)
}

impl Camera {
    pub fn new(lat: f64, lon: f64, zoom: f64) -> Self {
        Camera { lat, lon, zoom, bearing: 0.0 }
    }

    /// Pixels round the world.
    fn world(&self) -> f64 {
        TILE * 2f64.powf(self.zoom)
    }

    /// A point's place in a `w` × `h` view, from its top left.
    pub fn to_screen(&self, lat: f64, lon: f64, w: f64, h: f64) -> (f64, f64) {
        let s = self.world();
        let ((cx, cy), (x, y)) = (tile_xy(self.lat, self.lon, 0), tile_xy(lat, lon, 0));
        // The shorter way round the world.
        let dx = (x - cx + 0.5).rem_euclid(1.0) - 0.5;
        let (dx, dy) = turn((dx * s, (y - cy) * s), -self.bearing);
        (w / 2.0 + dx, h / 2.0 + dy)
    }

    pub fn from_screen(&self, sx: f64, sy: f64, w: f64, h: f64) -> (f64, f64) {
        let s = self.world();
        let (cx, cy) = tile_xy(self.lat, self.lon, 0);
        let (dx, dy) = turn((sx - w / 2.0, sy - h / 2.0), self.bearing);
        let (lat, lon) = tile_lat_lon(cx + dx / s, (cy + dy / s).clamp(0.0, 1.0), 0);
        (lat, wrap(lon))
    }

    /// Move the map with the finger by (dx, dy) pixels.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        let (lat, lon) = self.from_screen(-dx, -dy, 0.0, 0.0);
        self.lat = lat.clamp(-85.0, 85.0);
        self.lon = lon;
    }

    /// Change the zoom and bearing, keeping what's under (sx, sy) there.
    pub fn about(&mut self, zoom: f64, bearing: f64, sx: f64, sy: f64, w: f64, h: f64) {
        let held = self.from_screen(sx, sy, w, h);
        self.zoom = zoom.clamp(MIN_ZOOM, TOP_ZOOM);
        self.bearing = wrap(bearing);
        let (ax, ay) = self.to_screen(held.0, held.1, w, h);
        self.pan(sx - ax, sy - ay);
    }

    /// The view with (lat, lon) at (sx, sy).
    pub fn putting(lat: f64, lon: f64, zoom: f64, bearing: f64, at: (f64, f64), w: f64, h: f64) -> Self {
        let mut c = Camera { lat, lon, zoom: zoom.clamp(MIN_ZOOM, TOP_ZOOM), bearing };
        c.pan(at.0 - w / 2.0, at.1 - h / 2.0);
        c
    }

    pub fn metres_per_px(&self) -> f64 {
        156_543.033_92 * self.lat.to_radians().cos() / 2f64.powf(self.zoom)
    }

    /// The tiles (to zoom `max`) covering the view, nearest its middle first.
    pub fn tiles(&self, max: u8, w: f64, h: f64) -> Vec<Placed> {
        let z = (self.zoom.round() as i64).clamp(0, max as i64) as u8;
        let n = 1i64 << z;
        let size = TILE * 2f64.powf(self.zoom - z as f64);
        let (cx, cy) = tile_xy(self.lat, self.lon, z);
        let (left, top) = (w / 2.0 - cx * size, h / 2.0 - cy * size);
        // What a turned view covers, north up.
        let (s, c) = self.bearing.to_radians().sin_cos();
        let (hw, hh) = ((w * c.abs() + h * s.abs()) / 2.0, (w * s.abs() + h * c.abs()) / 2.0);
        let span = |c: f64, half: f64| (((c * size - half) / size).floor() as i64, ((c * size + half) / size).ceil() as i64);
        let ((x0, x1), (y0, y1)) = (span(cx, hw), span(cy, hh));
        let mut out = vec![];
        for ty in y0.max(0)..y1.min(n) {
            for tx in x0..x1 {
                out.push(Placed { z, x: tx.rem_euclid(n) as u32, y: ty as u32, left: left + tx as f64 * size, top: top + ty as f64 * size, size });
            }
        }
        let far = |p: &Placed| (p.left + p.size / 2.0 - w / 2.0).powi(2) + (p.top + p.size / 2.0 - h / 2.0).powi(2);
        out.sort_by(|a, b| far(a).total_cmp(&far(b)));
        out
    }

    /// The view at `t` (0..1) of the way to `to`: out, across and in, as
    /// little as feels smooth (van Wijk and Nuij's path).
    pub fn toward(&self, to: &Camera, t: f64, w: f64) -> Camera {
        if t >= 1.0 {
            return *to;
        }
        let p = Path::new(self, to, w);
        let (u, width) = p.at(t * p.length);
        let ((x0, y0), (x1, y1)) = (tile_xy(self.lat, self.lon, 0), tile_xy(to.lat, to.lon, 0));
        let dx = (x1 - x0 + 0.5).rem_euclid(1.0) - 0.5;
        let (lat, lon) = tile_lat_lon(x0 + dx * u, y0 + (y1 - y0) * u, 0);
        Camera { lat, lon: wrap(lon), zoom: (w / width / TILE).log2(), bearing: wrap(self.bearing + wrap(to.bearing - self.bearing) * t) }
    }

    /// How long that way is, in the path's own measure.
    pub fn far(&self, to: &Camera, w: f64) -> f64 {
        Path::new(self, to, w).length.abs().max(wrap(to.bearing - self.bearing).abs() / 180.0)
    }
}

const RHO: f64 = 1.42;

/// Widths in world units (1 is the whole world).
struct Path {
    w0: f64,
    distance: f64,
    r0: f64,
    length: f64,
}

impl Path {
    fn new(a: &Camera, b: &Camera, w: f64) -> Path {
        let (w0, w1) = (w / a.world(), w / b.world());
        let ((x0, y0), (x1, y1)) = (tile_xy(a.lat, a.lon, 0), tile_xy(b.lat, b.lon, 0));
        let distance = ((x1 - x0 + 0.5).rem_euclid(1.0) - 0.5).hypot(y1 - y0);
        // Less than a hundredth of the narrower view: only a zoom.
        if distance < w0.min(w1) / 100.0 {
            return Path { w0, distance: 0.0, r0: 0.0, length: (w1 / w0).ln() / RHO };
        }
        let (r2, r4) = (RHO * RHO, RHO.powi(4));
        let b0 = (w1 * w1 - w0 * w0 + r4 * distance * distance) / (2.0 * w0 * r2 * distance);
        let b1 = (w1 * w1 - w0 * w0 - r4 * distance * distance) / (2.0 * w1 * r2 * distance);
        let r = |b: f64| -(b.asinh());
        Path { w0, distance, r0: r(b0), length: (r(b1) - r(b0)) / RHO }
    }

    /// How much of the way across, and how wide the view is, `s` along it.
    fn at(&self, s: f64) -> (f64, f64) {
        if self.distance == 0.0 {
            return (if self.length == 0.0 { 1.0 } else { s / self.length }, self.w0 * (RHO * s).exp());
        }
        let c = self.r0.cosh();
        let u = self.w0 / (RHO * RHO * self.distance) * (c * (RHO * s + self.r0).tanh() - self.r0.sinh());
        (u, self.w0 * c / (RHO * s + self.r0).cosh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: (f64, f64) = (400.0, 800.0);

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    #[test]
    fn turned_views_round_trip() {
        for bearing in [0.0, 30.0, -90.0, 179.0] {
            let c = Camera { bearing, ..Camera::new(37.8, -122.44, 15.3) };
            let p = c.from_screen(33.0, 700.0, V.0, V.1);
            assert!(near(c.to_screen(p.0, p.1, V.0, V.1), (33.0, 700.0)), "{bearing}");
        }
        // East up: what's to the east is above the middle.
        let c = Camera { bearing: 90.0, ..Camera::new(0.0, 0.0, 5.0) };
        let (x, y) = c.to_screen(0.0, 1.0, V.0, V.1);
        assert!((x - 200.0).abs() < 1e-6 && y < 400.0);
    }

    #[test]
    fn what_is_held_stays_under_the_finger() {
        let mut c = Camera::new(37.8, -122.44, 15.0);
        let held = c.from_screen(100.0, 200.0, V.0, V.1);
        c.about(16.5, 40.0, 100.0, 200.0, V.0, V.1);
        assert!(near(c.to_screen(held.0, held.1, V.0, V.1), (100.0, 200.0)));
        c.pan(20.0, -10.0);
        assert!(near(c.to_screen(held.0, held.1, V.0, V.1), (120.0, 190.0)));
        let c = Camera::putting(37.8, -122.44, 14.0, 25.0, (50.0, 90.0), V.0, V.1);
        assert!(near(c.to_screen(37.8, -122.44, V.0, V.1), (50.0, 90.0)));
    }

    #[test]
    fn a_turned_view_is_covered() {
        for bearing in [0.0, 45.0, 90.0, 200.0] {
            let c = Camera { bearing, ..Camera::new(37.8, -122.44, 14.6) };
            let tiles = c.tiles(14, V.0, V.1);
            for (sx, sy) in [(0.0, 0.0), (400.0, 0.0), (0.0, 800.0), (400.0, 800.0), (200.0, 400.0)] {
                let (la, lo) = c.from_screen(sx, sy, V.0, V.1);
                let (x, y) = tile_xy(la, lo, 14);
                assert!(tiles.iter().any(|t| (t.x, t.y) == (x as u32, y as u32)), "{bearing} {sx},{sy}");
            }
            assert!(tiles.len() < 16, "{}", tiles.len());
        }
        assert!(Camera::new(0.0, 179.99, 3.0).tiles(14, 800.0, 600.0).iter().any(|t| t.x == 0), "round the world");
    }

    #[test]
    fn a_flight_goes_out_across_and_in() {
        let a = Camera::new(37.8, -122.44, 15.0);
        let b = Camera { bearing: -20.0, ..Camera::new(40.7, -74.0, 15.0) };
        let at = |t: f64| a.toward(&b, t, V.0);
        let start = at(0.0);
        assert!((start.lat - a.lat).abs() < 1e-6 && (start.zoom - 15.0).abs() < 1e-6);
        assert!(at(0.5).zoom < 6.0, "{}", at(0.5).zoom);
        assert!((at(0.9999).lon - b.lon).abs() < 0.01);
        assert_eq!(at(1.0), b);
        // Across the date line the short way.
        let mid = Camera::new(0.0, 170.0, 4.0).toward(&Camera::new(0.0, -170.0, 4.0), 0.5, V.0);
        assert!(mid.lon.abs() > 170.0, "{}", mid.lon);
        // In place: a zoom alone.
        let z = a.toward(&Camera { zoom: 17.0, ..a }, 0.5, V.0);
        assert!((z.zoom - 16.0).abs() < 1e-6 && (z.lat - a.lat).abs() < 1e-9);
    }
}
