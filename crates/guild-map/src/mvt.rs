//! Mapbox Vector Tiles (version 2), decoded with our own prost structs
//! (the spec's `vector_tile.proto`, written out by hand).

use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct Tile {
    #[prost(message, repeated, tag = "3")]
    pub layers: Vec<Layer>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Layer {
    #[prost(uint32, tag = "15")]
    pub version: u32,
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(message, repeated, tag = "2")]
    pub features: Vec<Feature>,
    #[prost(string, repeated, tag = "3")]
    pub keys: Vec<String>,
    #[prost(message, repeated, tag = "4")]
    pub values: Vec<Value>,
    #[prost(uint32, optional, tag = "5")]
    pub extent: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Feature {
    #[prost(uint64, optional, tag = "1")]
    pub id: Option<u64>,
    #[prost(uint32, repeated, packed = "true", tag = "2")]
    pub tags: Vec<u32>,
    /// 1 point, 2 line, 3 polygon.
    #[prost(int32, optional, tag = "3")]
    pub kind: Option<i32>,
    #[prost(uint32, repeated, packed = "true", tag = "4")]
    pub geometry: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Value {
    #[prost(string, optional, tag = "1")]
    pub string_value: Option<String>,
    #[prost(float, optional, tag = "2")]
    pub float_value: Option<f32>,
    #[prost(double, optional, tag = "3")]
    pub double_value: Option<f64>,
    #[prost(int64, optional, tag = "4")]
    pub int_value: Option<i64>,
    #[prost(uint64, optional, tag = "5")]
    pub uint_value: Option<u64>,
    #[prost(sint64, optional, tag = "6")]
    pub sint_value: Option<i64>,
    #[prost(bool, optional, tag = "7")]
    pub bool_value: Option<bool>,
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        self.string_value.as_deref()
    }
    pub fn as_f64(&self) -> Option<f64> {
        self.double_value
            .or(self.float_value.map(f64::from))
            .or(self.int_value.map(|v| v as f64))
            .or(self.uint_value.map(|v| v as f64))
            .or(self.sint_value.map(|v| v as f64))
    }
}

pub const POINT: i32 = 1;
pub const LINE: i32 = 2;
pub const POLYGON: i32 = 3;

/// A tile's bytes, gunzipped if they came compressed (some servers and
/// caches store them so), decoded.
pub fn decode(bytes: &[u8]) -> Result<Tile, String> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        use std::io::Read;
        let mut out = Vec::new();
        // A tile is well under this; anything bigger is junk or an attack.
        flate2::read::GzDecoder::new(bytes).take(16 << 20).read_to_end(&mut out).map_err(|e| e.to_string())?;
        return Tile::decode(&out[..]).map_err(|e| e.to_string());
    }
    Tile::decode(bytes).map_err(|e| e.to_string())
}

impl Layer {
    pub fn units(&self) -> u32 {
        self.extent.filter(|e| *e > 0).unwrap_or(4096)
    }

    /// A feature's tag by key.
    pub fn tag<'a>(&'a self, f: &Feature, key: &str) -> Option<&'a Value> {
        f.tags.chunks_exact(2).find_map(|kv| {
            let k = self.keys.get(kv[0] as usize)?;
            (k == key).then(|| self.values.get(kv[1] as usize)).flatten()
        })
    }
}

fn zigzag(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

/// A feature's geometry as parts (rings, lines or points) in tile units.
/// Malformed command streams end the geometry where they go wrong.
pub fn geometry(f: &Feature) -> Vec<Vec<(i32, i32)>> {
    let g = &f.geometry;
    let mut parts: Vec<Vec<(i32, i32)>> = vec![];
    let (mut x, mut y) = (0i32, 0i32);
    let mut i = 0;
    while i < g.len() {
        let (cmd, count) = (g[i] & 7, (g[i] >> 3) as usize);
        i += 1;
        match cmd {
            1 | 2 => {
                if i + 2 * count > g.len() {
                    break;
                }
                for _ in 0..count {
                    x = x.wrapping_add(zigzag(g[i]));
                    y = y.wrapping_add(zigzag(g[i + 1]));
                    i += 2;
                    if cmd == 1 {
                        parts.push(vec![(x, y)]);
                    } else if let Some(p) = parts.last_mut() {
                        p.push((x, y));
                    }
                }
            }
            7 => {
                if let Some(p) = parts.last_mut() {
                    if let Some(first) = p.first().copied() {
                        p.push(first);
                    }
                }
            }
            _ => break,
        }
    }
    parts
}

/// Twice a ring's signed area (positive: clockwise with y pointing down,
/// which the spec makes an outer ring).
pub fn ring_area2(r: &[(i32, i32)]) -> i64 {
    r.windows(2).map(|w| w[0].0 as i64 * w[1].1 as i64 - w[1].0 as i64 * w[0].1 as i64).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_commands() {
        // The spec's examples: a point at (25, 17), and a polygon
        // MoveTo(3,6) LineTo(8,12) (20,34) ClosePath.
        let point = Feature { id: None, tags: vec![], kind: Some(POINT), geometry: vec![9, 50, 34] };
        assert_eq!(geometry(&point), vec![vec![(25, 17)]]);
        let poly = Feature { id: None, tags: vec![], kind: Some(POLYGON), geometry: vec![9, 6, 12, 18, 10, 12, 24, 44, 15] };
        let g = geometry(&poly);
        assert_eq!(g, vec![vec![(3, 6), (8, 12), (20, 34), (3, 6)]]);
        assert!(ring_area2(&g[0]) > 0);
        // A truncated stream stops rather than panicking.
        let bad = Feature { id: None, tags: vec![], kind: Some(LINE), geometry: vec![9, 6, 12, 18 << 3 | 2, 1] };
        assert_eq!(geometry(&bad), vec![vec![(3, 6)]]);
    }
}
