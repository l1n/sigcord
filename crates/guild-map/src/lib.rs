//! Map tiles for the friend map.
//!
//! OpenFreeMap's vector tiles (OpenMapTiles schema) are fetched through the
//! app's plain web GET, kept on disk under a size cap ([`source`]), decoded
//! with our own prost structs ([`mvt`]), styled ([`style`]) into compact
//! draw lists ([`draw`]) that the desktop paints as GPUI paths and the
//! phones as a Flutter CustomPainter.

// A browser's files and clocks (docs/design/web.md, The platform layer).
#[cfg(target_arch = "wasm32")]
extern crate web_std as std;

pub mod draw;
pub mod mvt;
pub mod source;
pub mod style;

pub use draw::DrawList;
pub use source::{Tiles, Trouble, CREDITS, MAX_ZOOM};

/// A web-mercator tile's (fractional) x, y at zoom `z`.
pub fn tile_xy(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let lat = lat.clamp(-85.05112878, 85.05112878).to_radians();
    let n = (1u64 << z) as f64;
    ((lon + 180.0) / 360.0 * n, (1.0 - lat.tan().asinh() / std::f64::consts::PI) / 2.0 * n)
}

/// The latitude and longitude at a tile position.
pub fn tile_lat_lon(x: f64, y: f64, z: u8) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n)).sinh().atan().to_degrees();
    (lat, x / n * 360.0 - 180.0)
}

/// Real OpenFreeMap answers recorded once (style, TileJSON, and four
/// zoom-14 tiles around San Francisco's Marina, where the demo's friends
/// are), for tests and demo mode, which never go online. Each is
/// (URL, body). Map data © OpenStreetMap contributors (ODbL), tiles ©
/// OpenMapTiles, served by OpenFreeMap; see tests/fixtures/README.md.
pub fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    fn gunzip(b: &[u8]) -> Vec<u8> {
        use std::io::Read;
        let mut out = vec![];
        flate2::read::GzDecoder::new(b).read_to_end(&mut out).expect("fixture tiles are gzipped");
        out
    }
    vec![
        (source::STYLE_URL, include_bytes!("../tests/fixtures/liberty-style.json").to_vec()),
        ("https://tiles.openfreemap.org/planet", include_bytes!("../tests/fixtures/planet-tilejson.json").to_vec()),
        ("https://tiles.openfreemap.org/planet/20261122_124456_pt/14/2618/6330.pbf", gunzip(include_bytes!("../tests/fixtures/14-2618-6330.pbf.gz"))),
        ("https://tiles.openfreemap.org/planet/20261122_124456_pt/14/2619/6330.pbf", gunzip(include_bytes!("../tests/fixtures/14-2619-6330.pbf.gz"))),
        ("https://tiles.openfreemap.org/planet/20261122_124456_pt/14/2618/6331.pbf", gunzip(include_bytes!("../tests/fixtures/14-2618-6331.pbf.gz"))),
        ("https://tiles.openfreemap.org/planet/20261122_124456_pt/14/2619/6331.pbf", gunzip(include_bytes!("../tests/fixtures/14-2619-6331.pbf.gz"))),
    ]
}

/// Answers from [`fixtures`] only: a [`source::Fetch`] for tests and demos.
pub fn fixture_fetch(url: &str, max: usize) -> Result<Vec<u8>, String> {
    // The TileJSON's URL is a prefix of the tiles': match whole URLs.
    fixtures().into_iter().find(|(u, _)| *u == url).map(|(_, b)| b).filter(|b| b.len() <= max).ok_or_else(|| format!("HTTP 404: {url}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_round_trip() {
        let (x, y) = tile_xy(37.8027, -122.4485, 14);
        assert_eq!((x as u32, y as u32), (2619, 6331));
        let (lat, lon) = tile_lat_lon(x, y, 14);
        assert!((lat - 37.8027).abs() < 1e-9 && (lon + 122.4485).abs() < 1e-9);
    }
}
