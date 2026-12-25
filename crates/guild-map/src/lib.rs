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
pub mod labels;
pub mod mvt;
pub mod palette;
pub mod spin;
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

const RECORDED: &str = "https://tiles.openfreemap.org/planet/20261122_124456_pt/";

/// Real OpenFreeMap tiles recorded once: San Francisco's Marina whole, and
/// slimmed to what we draw, where else the demo's friends are (Dolores
/// Park) and the wider views of them all. Demo mode ships them, so they're
/// few: under 1 MB beside the Marina's.
const TILES: &[(&str, &[u8])] = &[
    ("14/2618/6330", include_bytes!("../tests/fixtures/14-2618-6330.pbf.gz")),
    ("14/2619/6330", include_bytes!("../tests/fixtures/14-2619-6330.pbf.gz")),
    ("14/2618/6331", include_bytes!("../tests/fixtures/14-2618-6331.pbf.gz")),
    ("14/2619/6331", include_bytes!("../tests/fixtures/14-2619-6331.pbf.gz")),
    ("14/2619/6333", include_bytes!("../tests/fixtures/demo/14-2619-6333.pbf.gz")),
    ("14/2620/6333", include_bytes!("../tests/fixtures/demo/14-2620-6333.pbf.gz")),
    ("14/2620/6334", include_bytes!("../tests/fixtures/demo/14-2620-6334.pbf.gz")),
    ("12/654/1582", include_bytes!("../tests/fixtures/demo/12-654-1582.pbf.gz")),
    ("12/654/1583", include_bytes!("../tests/fixtures/demo/12-654-1583.pbf.gz")),
    ("12/655/1582", include_bytes!("../tests/fixtures/demo/12-655-1582.pbf.gz")),
    ("12/655/1583", include_bytes!("../tests/fixtures/demo/12-655-1583.pbf.gz")),
    ("10/163/395", include_bytes!("../tests/fixtures/demo/10-163-395.pbf.gz")),
    ("10/163/396", include_bytes!("../tests/fixtures/demo/10-163-396.pbf.gz")),
    ("12/1943/1569", include_bytes!("../tests/fixtures/demo/12-1943-1569.pbf.gz")),
    ("12/1944/1569", include_bytes!("../tests/fixtures/demo/12-1944-1569.pbf.gz")),
    ("6/10/24", include_bytes!("../tests/fixtures/demo/6-10-24.pbf.gz")),
    ("0/0/0", include_bytes!("../tests/fixtures/demo/0-0-0.pbf.gz")),
    ("2/0/1", include_bytes!("../tests/fixtures/demo/2-0-1.pbf.gz")),
];

const JSON: &[(&str, &[u8])] = &[
    (source::STYLE_URL, include_bytes!("../tests/fixtures/liberty-style.json")),
    ("https://tiles.openfreemap.org/planet", include_bytes!("../tests/fixtures/planet-tilejson.json")),
];

fn gunzip(b: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut out = vec![];
    flate2::read::GzDecoder::new(b).read_to_end(&mut out).expect("fixture tiles are gzipped");
    out
}

/// The recorded style, TileJSON and tiles as (URL, body), for tests and
/// demo mode, which never go online. Map data © OpenStreetMap contributors
/// (ODbL), tiles © OpenMapTiles, served by OpenFreeMap; see
/// tests/fixtures/README.md.
pub fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut all: Vec<_> = JSON.iter().map(|(u, b)| (u.to_string(), b.to_vec())).collect();
    all.extend(TILES.iter().map(|(at, b)| (format!("{RECORDED}{at}.pbf"), gunzip(b))));
    all
}

/// Answers from the recorded files only: a [`source::Fetch`] for tests and
/// demos. Only the tile asked for is unpacked.
pub fn fixture_fetch(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let body = match url.strip_prefix(RECORDED).and_then(|t| t.strip_suffix(".pbf")) {
        Some(at) => TILES.iter().find(|(t, _)| *t == at).map(|(_, b)| gunzip(b)),
        // The TileJSON's URL is a prefix of the tiles': match whole URLs.
        None => JSON.iter().find(|(u, _)| *u == url).map(|(_, b)| b.to_vec()),
    };
    body.filter(|b| b.len() <= max).ok_or_else(|| format!("HTTP 404: {url}"))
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
