//! Our own map style: what to draw from OpenFreeMap's OpenMapTiles layers,
//! in which order and colours, and how wide roads are at each zoom. Warm
//! paper land, soft greens, bright water and white roads, so friends' pins
//! stand out.

use crate::draw::{DrawList, Item, Label, EXTENT};
use crate::mvt::{self, Layer, Tile};

/// Roads get this much wider per zoom level.
pub const GROWTH: f32 = 1.4;
/// What the apps paint under everything.
pub const LAND: u32 = 0xF5F1E8FF;

pub const WATER: u32 = 0x9DD0EEFF;
pub(crate) const WATER_TEXT: u32 = 0x2F6F99FF;
pub(crate) const TEXT: u32 = 0x5B544DFF;

/// The same map for dark themes: each colour of the style above with its
/// night counterpart (RGB), picked by hand so roads stay lighter than the
/// land, casings darker, water blue and parks green.
pub const NIGHT: [(u32, u32); 35] = [
    (LAND >> 8, 0x1F2228),
    (WATER >> 8, 0x1B4A70),
    (WATER_TEXT >> 8, 0xA6D0F0),
    (TEXT >> 8, 0xC8C2BA),
    (0xB7DCA0, 0x23462E),
    (0xCFE8B9, 0x26412F),
    (0xF3E6C0, 0x2D2A21),
    (0xF4F9FC, 0x2A3138),
    (0xF0EBE1, 0x24272E),
    (0xF8E2E0, 0x32252A),
    (0xF4ECD4, 0x2B2922),
    (0xD5E6CA, 0x273A2F),
    (0xBFE3A4, 0x254A33),
    (0xECE6E3, 0x25242A),
    (0xC3E6A6, 0x22513A),
    (0xEBE5DB, 0x2B2F37),
    (0xD8C9B0, 0x424348),
    (0xBDB4A8, 0x45433F),
    (0xE6DECF, 0x1C1F24),
    (0xFFFFFF, 0x3C434D),
    (0xFFFFFE, 0x59626F),
    (0xE0D5C3, 0x1A1C21),
    (0xE6C987, 0x2B261A),
    (0xFFE7A3, 0xA18A4E),
    (0xE0A955, 0x33271A),
    (0xFFC970, 0xC99148),
    (0x6FB0D8, 0x3E6F91),
    (0xA99C92, 0x6E6A70),
    // Names (labels.rs): streets, then spots by what they are.
    (0x7B7266, 0xA7A198),
    (0xA85A1E, 0xE0A678),
    (0x3F6796, 0x9DBBE2),
    (0xB34A55, 0xE99CA3),
    (0x7A559B, 0xC5A8E0),
    (0x33708F, 0x8CC0DB),
    (0x47753A, 0x9CC78C),
];

/// Every colour the style and the names are drawn in.
#[cfg(test)]
pub(crate) fn colors() -> Vec<u32> {
    PASSES.iter().map(|p| p.look().1).chain([LAND, TEXT, WATER_TEXT, crate::labels::STREET, crate::labels::FOOD, crate::labels::SHOP, crate::labels::HEALTH, crate::labels::CULTURE, crate::labels::TRANSIT, crate::labels::PARK]).collect()
}

/// A style colour (RRGGBBAA) as it is at night; one the table doesn't
/// know is darkened the same way, inverted and dimmed.
pub fn night(rgba: u32) -> u32 {
    let rgb = rgba >> 8;
    let n = NIGHT.iter().find(|(d, _)| *d == rgb).map(|(_, n)| *n).unwrap_or_else(|| {
        let ch = |shift: u32| 0x18 + (0xFF - ((rgb >> shift) & 0xFF)) / 4;
        (ch(16) << 16) | (ch(8) << 8) | ch(0)
    });
    (n << 8) | (rgba & 0xFF)
}

/// One paint pass: a fill or a line of one look. Passes are drawn in this
/// order; a feature goes into the first that takes it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Pass {
    Wood,
    Grass,
    Sand,
    Ice,
    Residential,
    Hospital,
    School,
    Cemetery,
    Pitch,
    Industrial,
    Park,
    Water,
    River,
    Stream,
    Building,
    Border,
    Path,
    Rail,
    Service,
    MinorCase,
    MinorRoad,
    MidCase,
    MidRoad,
    MajorCase,
    MajorRoad,
    MotorwayCase,
    Motorway,
    Ferry,
}

const PASSES: [Pass; 28] = [
    Pass::Wood,
    Pass::Grass,
    Pass::Sand,
    Pass::Ice,
    Pass::Residential,
    Pass::Hospital,
    Pass::School,
    Pass::Cemetery,
    Pass::Pitch,
    Pass::Industrial,
    Pass::Park,
    Pass::Water,
    Pass::River,
    Pass::Stream,
    Pass::Building,
    Pass::Border,
    Pass::Path,
    Pass::Rail,
    Pass::Service,
    Pass::MinorCase,
    Pass::MinorRoad,
    Pass::MidCase,
    Pass::MidRoad,
    Pass::MajorCase,
    Pass::MajorRoad,
    Pass::MotorwayCase,
    Pass::Motorway,
    Pass::Ferry,
];

impl Pass {
    /// (fill, colour, width at zoom 14 for a 256-pixel tile).
    fn look(self) -> (bool, u32, f32) {
        match self {
            Pass::Wood => (true, 0xB7DCA0FF, 0.0),
            Pass::Grass => (true, 0xCFE8B9FF, 0.0),
            Pass::Sand => (true, 0xF3E6C0FF, 0.0),
            Pass::Ice => (true, 0xF4F9FCFF, 0.0),
            Pass::Residential => (true, 0xF0EBE1FF, 0.0),
            Pass::Hospital => (true, 0xF8E2E0FF, 0.0),
            Pass::School => (true, 0xF4ECD4FF, 0.0),
            Pass::Cemetery => (true, 0xD5E6CAFF, 0.0),
            Pass::Pitch => (true, 0xBFE3A4FF, 0.0),
            Pass::Industrial => (true, 0xECE6E3FF, 0.0),
            Pass::Park => (true, 0xC3E6A6FF, 0.0),
            Pass::Water => (true, WATER, 0.0),
            Pass::River => (false, WATER, 2.4),
            Pass::Stream => (false, WATER, 0.9),
            Pass::Building => (true, 0xEBE5DBFF, 0.0),
            Pass::Border => (false, 0xA99C92FF, 1.2),
            Pass::Path => (false, 0xD8C9B0FF, 0.6),
            Pass::Rail => (false, 0xBDB4A8FF, 0.9),
            Pass::Service => (false, 0xFFFFFFFF, 1.0),
            Pass::MinorCase => (false, 0xE6DECFFF, 2.1),
            Pass::MinorRoad => (false, 0xFFFFFFFF, 1.8),
            Pass::MidCase => (false, 0xE0D5C3FF, 3.2),
            Pass::MidRoad => (false, 0xFFFFFEFF, 2.8),
            Pass::MajorCase => (false, 0xE6C987FF, 4.1),
            Pass::MajorRoad => (false, 0xFFE7A3FF, 3.6),
            Pass::MotorwayCase => (false, 0xE0A955FF, 4.9),
            Pass::Motorway => (false, 0xFFC970FF, 4.2),
            Pass::Ferry => (false, 0x6FB0D8FF, 0.8),
        }
    }
}

impl Pass {
    /// Not drawn further out than this: footpaths, drives and houses are a
    /// grey noise under friends' faces until one looks at a street.
    fn from(self, z: u8) -> f32 {
        match self {
            _ if z < crate::MAX_ZOOM => 0.0,
            Pass::Building => 15.6,
            Pass::Path => 16.0,
            Pass::Service => 15.4,
            Pass::MinorCase => 15.0,
            Pass::Rail => 13.5,
            Pass::Stream => 14.5,
            _ => 0.0,
        }
    }
}

/// Where a zoom-`z` tile's item comes among all there are to paint. A view
/// of several tiles is painted item by item, not tile by tile, so that no
/// tile's land covers the end of the next one's road.
pub fn order(z: u8, item: &Item) -> usize {
    PASSES
        .iter()
        .position(|p| {
            let (fill, color, base) = p.look();
            (fill, color) == (item.fill, item.color) && (fill || width_at(*p, base, z) == item.width)
        })
        .unwrap_or(PASSES.len())
}

fn class<'a>(layer: &'a Layer, f: &mvt::Feature) -> &'a str {
    layer.tag(f, "class").and_then(|v| v.as_str()).unwrap_or("")
}

/// The passes a feature is drawn in (a road is drawn twice: its casing,
/// then itself).
fn passes(layer: &Layer, f: &mvt::Feature, z: u8) -> &'static [Pass] {
    let c = class(layer, f);
    match layer.name.as_str() {
        "landcover" => match c {
            "wood" | "forest" => &[Pass::Wood],
            "grass" | "farmland" | "wetland" => &[Pass::Grass],
            "sand" => &[Pass::Sand],
            "ice" | "glacier" => &[Pass::Ice],
            _ => &[],
        },
        "landuse" => match c {
            "residential" | "suburb" | "neighbourhood" if z >= 12 => &[Pass::Residential],
            "hospital" => &[Pass::Hospital],
            "school" | "university" | "college" | "kindergarten" => &[Pass::School],
            "cemetery" => &[Pass::Cemetery],
            "pitch" | "stadium" | "playground" | "track" => &[Pass::Pitch],
            "industrial" | "commercial" | "retail" | "railway" | "garages" => &[Pass::Industrial],
            _ => &[],
        },
        "park" => &[Pass::Park],
        "water" => &[Pass::Water],
        "waterway" => match c {
            "river" | "canal" => &[Pass::River],
            _ if z >= 13 => &[Pass::Stream],
            _ => &[],
        },
        "building" if z >= 14 => &[Pass::Building],
        // Countries' borders on land, thin at every zoom.
        "boundary" => {
            let n = |k: &str| layer.tag(f, k).and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
            if n("admin_level") == 2 && n("maritime") == 0 {
                &[Pass::Border]
            } else {
                &[]
            }
        }
        "transportation" => {
            if layer.tag(f, "brunnel").and_then(|v| v.as_str()) == Some("tunnel") {
                return &[];
            }
            match c {
                "motorway" => &[Pass::MotorwayCase, Pass::Motorway],
                "trunk" | "primary" => &[Pass::MajorCase, Pass::MajorRoad],
                "secondary" | "tertiary" => &[Pass::MidCase, Pass::MidRoad],
                "service" if z >= 14 => &[Pass::Service],
                "minor" | "raceway" | "busway" if z >= 13 => &[Pass::MinorCase, Pass::MinorRoad],
                "path" | "track" | "bridleway" if z >= 14 => &[Pass::Path],
                "rail" | "transit" if z >= 12 => &[Pass::Rail],
                // Further out they'd hatch whole seas.
                "ferry" if z >= 7 => &[Pass::Ferry],
                _ => &[],
            }
        }
        _ => &[],
    }
}

/// Minor roads shrink more than major ones when zoomed out.
fn width_at(pass: Pass, base: f32, z: u8) -> f32 {
    let dz = z as f32 - 14.0;
    let w = base * GROWTH.powf(dz);
    let min = match pass {
        Pass::Motorway | Pass::MotorwayCase | Pass::MajorRoad | Pass::MajorCase => 0.8,
        Pass::Border => base,
        _ => 0.4,
    };
    w.max(min)
}

fn clamp16(v: i64) -> i16 {
    v.clamp(-8192, 12287) as i16
}

/// A part in our units, with repeated points dropped.
fn convert(part: &[(i32, i32)], scale: f64) -> Vec<(i16, i16)> {
    let mut out: Vec<(i16, i16)> = Vec::with_capacity(part.len());
    for (x, y) in part {
        let p = (clamp16((*x as f64 * scale).round() as i64), clamp16((*y as f64 * scale).round() as i64));
        if out.last() != Some(&p) {
            out.push(p);
        }
    }
    out
}

fn name(layer: &Layer, f: &mvt::Feature) -> Option<String> {
    ["name:latin", "name_en", "name:en", "name"].iter().find_map(|k| layer.tag(f, k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from))
}

/// Style a decoded tile.
pub fn render(z: u8, x: u32, y: u32, tile: &Tile) -> DrawList {
    let mut buckets: Vec<Vec<Vec<(i16, i16)>>> = vec![vec![]; PASSES.len()];
    let mut labels: Vec<Label> = vec![];
    for layer in &tile.layers {
        let scale = EXTENT as f64 / layer.units() as f64;
        for f in &layer.features {
            let kind = f.kind.unwrap_or(0);
            if kind == mvt::POINT {
                if let Some(l) = label(layer, f, scale, z) {
                    labels.push(l);
                }
                continue;
            }
            let ps = passes(layer, f, z);
            if ps.is_empty() {
                continue;
            }
            let parts: Vec<Vec<(i16, i16)>> = mvt::geometry(f).iter().map(|p| convert(p, scale)).filter(|p| p.len() >= 2).collect();
            for pass in ps {
                let ix = PASSES.iter().position(|q| q == pass).unwrap();
                let (fill, _, _) = pass.look();
                if fill != (kind == mvt::POLYGON) {
                    continue;
                }
                buckets[ix].extend(parts.iter().cloned());
            }
        }
    }
    let items = PASSES
        .iter()
        .zip(buckets)
        .filter(|(_, paths)| !paths.is_empty())
        .map(|(pass, paths)| {
            let (fill, color, base) = pass.look();
            Item { fill, color, from: pass.from(z), width: if fill { 0.0 } else { width_at(*pass, base, z) }, growth: GROWTH, paths }
        })
        .collect();
    labels.sort_by_key(|l| l.rank);
    labels.truncate(40);
    DrawList { z, x, y, items, labels }
}

/// The names a tile has, for [`crate::labels::place`].
pub fn names(z: u8, tile: &Tile) -> Vec<crate::labels::Name> {
    let mut out = vec![];
    for layer in &tile.layers {
        let scale = EXTENT as f64 / layer.units() as f64;
        for f in &layer.features {
            crate::labels::names(layer, f, scale, z, &mut out);
        }
    }
    out
}

fn label(layer: &Layer, f: &mvt::Feature, scale: f64, z: u8) -> Option<Label> {
    let (size, color, base_rank) = match layer.name.as_str() {
        "place" => match class(layer, f) {
            "country" => (16, TEXT, 0),
            // After cities, and only once countries have room for them:
            // on a world map they crowded the countries out.
            "state" if z >= 5 => (13, TEXT, 25),
            "city" => (15, TEXT, 10),
            "town" => (13, TEXT, 30),
            "village" | "suburb" | "island" => (12, TEXT, 50),
            "quarter" | "neighbourhood" | "hamlet" if z >= 12 => (11, TEXT, 70),
            _ => return None,
        },
        "water_name" => (12, WATER_TEXT, 40),
        _ => return None,
    };
    let text = name(layer, f)?;
    let (px, py) = *mvt::geometry(f).first()?.first()?;
    let (lx, ly) = ((px as f64 * scale).round() as i64, (py as f64 * scale).round() as i64);
    // Only labels inside the tile: neighbours carry their own.
    if !(0..EXTENT as i64).contains(&lx) || !(0..EXTENT as i64).contains(&ly) {
        return None;
    }
    let rank = layer.tag(f, "rank").and_then(|v| v.as_f64()).unwrap_or(10.0).clamp(0.0, 30.0) as u8;
    Some(Label { x: lx as i16, y: ly as i16, size, color, rank: base_rank + rank, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_know_their_order() {
        for (z, x, y) in [(14, 2619, 6331), (12, 654, 1583), (0, 0, 0)] {
            let list = crate::Tiles::new(None, 0).draw_list(z, x, y, &crate::fixture_fetch).unwrap();
            let at: Vec<usize> = list.items.iter().map(|i| order(z, i)).collect();
            assert!(!at.is_empty() && at.windows(2).all(|w| w[0] < w[1]) && *at.last().unwrap() < PASSES.len(), "{z}: {at:?}");
        }
    }

    #[test]
    fn every_colour_has_a_night() {
        let lum = |rgb: u32| 0.2126 * ((rgb >> 16) & 0xFF) as f32 + 0.7152 * ((rgb >> 8) & 0xFF) as f32 + 0.0722 * (rgb & 0xFF) as f32;
        for p in PASSES {
            let (_, c, _) = p.look();
            assert!(NIGHT.iter().any(|(d, _)| *d == c >> 8), "{p:?} has a night colour");
            assert!(lum(night(c) >> 8) < 160.0, "{p:?} is dark at night");
        }
        assert_eq!(night(LAND), 0x1F2228FF);
        assert_eq!(night(0x9DD0EE80) & 0xFF, 0x80, "alpha is kept");
        // Roads stay lighter than the land, their casings darker.
        let land = lum(night(LAND) >> 8);
        assert!(lum(night(0xFFFFFFFF) >> 8) > land && lum(night(0xE6DECFFF) >> 8) < land);
        // Unknown colours are darkened too.
        assert!(lum(night(0xF0F0F0FF) >> 8) < 60.0);
    }
}
