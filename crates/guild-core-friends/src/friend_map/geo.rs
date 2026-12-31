//! Geometry on the sphere, the approximate-location grid, and Web Mercator
//! tile numbers (the map's and the footprint's).

/// Mean Earth radius in metres.
const R: f64 = 6_371_008.8;

/// Great-circle distance in metres.
pub fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, lo1) = (a.0.to_radians(), a.1.to_radians());
    let (la2, lo2) = (b.0.to_radians(), b.1.to_radians());
    let h = ((la2 - la1) / 2.0).sin().powi(2) + la1.cos() * la2.cos() * ((lo2 - lo1) / 2.0).sin().powi(2);
    2.0 * R * h.sqrt().min(1.0).asin()
}

/// Whether a coordinate pair is a real place.
pub fn valid(lat: f64, lon: f64) -> bool {
    lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

/// Side of an approximate-location cell, north to south, in degrees of
/// latitude (0.03° is about 3.3 km).
pub const GRID_DEG: f64 = 0.03;

/// The approximate-location cell a point is in, as (row, column).
///
/// Rows are bands of latitude; within a band, columns are as wide in
/// degrees of longitude as makes them about as wide as they are tall at the
/// band's middle. A point is replaced by its cell's centre, never jittered:
/// every point in a cell gives the same answer, so many updates from one
/// cell can't be averaged back to where someone really is.
pub fn grid_cell(lat: f64, lon: f64) -> (i64, i64) {
    let row = (lat / GRID_DEG).floor() as i64;
    let step = lon_step(row);
    let col = ((lon + 180.0) / step).floor() as i64;
    (row, col)
}

fn lon_step(row: i64) -> f64 {
    let mid = ((row as f64 + 0.5) * GRID_DEG).clamp(-89.9, 89.9);
    // Near the poles cells would get absurdly wide; cap them at 6°.
    (GRID_DEG / mid.to_radians().cos().max(GRID_DEG / 6.0)).min(6.0)
}

/// The centre of a cell from [`grid_cell`].
pub fn grid_centre(cell: (i64, i64)) -> (f64, f64) {
    let (row, col) = cell;
    let lat = ((row as f64 + 0.5) * GRID_DEG).clamp(-90.0, 90.0);
    let step = lon_step(row);
    let lon = (col as f64 + 0.5) * step - 180.0;
    (lat, if lon > 180.0 { lon - 360.0 } else { lon })
}

/// A cell's south-west and north-east corners.
pub fn cell_bounds(cell: (i64, i64)) -> ((f64, f64), (f64, f64)) {
    let step = lon_step(cell.0);
    let (lat0, lon0) = (cell.0 as f64 * GRID_DEG, cell.1 as f64 * step - 180.0);
    ((lat0, lon0), (lat0 + GRID_DEG, lon0 + step))
}

/// A point snapped to its approximate cell's centre, and the cell's
/// half-diagonal in metres (how far off it may be).
pub fn approximate(lat: f64, lon: f64) -> (f64, f64, u32) {
    let cell = grid_cell(lat, lon);
    let (clat, clon) = grid_centre(cell);
    let step = lon_step(cell.0);
    let corner = (clat + GRID_DEG / 2.0, clon + step / 2.0);
    let radius = distance_m((clat, clon), corner).ceil() as u32;
    // Rounded so the bytes sent carry nothing beyond the cell.
    (round_to(clat, 4), round_to(clon, 4), radius)
}

pub fn round_to(v: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (v * f).round() / f
}

/// Initial bearing from `a` to `b`, degrees clockwise from north.
pub fn bearing(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let dl = (b.1 - a.1).to_radians();
    let y = dl.sin() * la2.cos();
    let x = la1.cos() * la2.sin() - la1.sin() * la2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// Web Mercator latitude limit.
pub const MAX_LAT: f64 = 85.051_128_78;

/// Fractional Web Mercator tile coordinates of a point at zoom `z`.
pub fn tile_xy(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lat = lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x.clamp(0.0, n - 1e-9), y.clamp(0.0, n - 1e-9))
}

/// The point at fractional tile coordinates (the inverse of [`tile_xy`]).
pub fn tile_lat_lon(x: f64, y: f64, z: u8) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n)).sinh().atan().to_degrees();
    (lat, lon)
}

/// Ground area of tile (x, y) at zoom `z`, in km².
pub fn tile_area_km2(x: u32, y: u32, z: u8) -> f64 {
    let (lat, _) = tile_lat_lon(x as f64 + 0.5, y as f64 + 0.5, z);
    let side = 2.0 * std::f64::consts::PI * R / (1u64 << z) as f64 * lat.to_radians().cos() / 1000.0;
    side * side
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_and_bearings() {
        // One degree of latitude is about 111.2 km.
        let d = distance_m((0.0, 0.0), (1.0, 0.0));
        assert!((d - 111_195.0).abs() < 50.0, "{d}");
        assert!(distance_m((51.5, -0.12), (51.5, -0.12)) < 1e-6);
        assert!((bearing((0.0, 0.0), (1.0, 0.0)) - 0.0).abs() < 1e-6);
        assert!((bearing((0.0, 0.0), (0.0, 1.0)) - 90.0).abs() < 1e-6);
    }

    #[test]
    fn tiles_round_trip() {
        let (x, y) = tile_xy(37.77, -122.45, 14);
        assert_eq!((x as u32, y as u32), (2619, 6333));
        let (lat, lon) = tile_lat_lon(x, y, 14);
        assert!((lat - 37.77).abs() < 1e-9 && (lon + 122.45).abs() < 1e-9);
    }
}
