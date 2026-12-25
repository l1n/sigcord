//! The map's words: which street, place and park names a tile has, and
//! which of them a view has room for (docs/design/friend-map.md, Names on
//! the map). Placed here once for both apps: they draw what [`place`]
//! picks, and ask again as the map comes to rest.

use crate::draw::EXTENT;
use crate::mvt::{self, Layer};
use crate::style::{TEXT, WATER_TEXT};
use std::sync::Arc;

pub const FOOD: u32 = 0xA85A1EFF;
pub const SHOP: u32 = 0x3F6796FF;
pub const HEALTH: u32 = 0xB34A55FF;
pub const CULTURE: u32 = 0x7A559BFF;
pub const TRANSIT: u32 = 0x33708FFF;
pub const PARK: u32 = 0x47753AFF;
pub const STREET: u32 = 0x7B7266FF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A town, a country, a sea: words alone.
    Area,
    /// Along a street.
    Street,
    /// A shop, a museum: a dot with its name under it.
    Spot,
}

/// A name a tile has.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub kind: Kind,
    /// Its middle (a spot's dot), in tile units.
    pub x: i16,
    pub y: i16,
    /// A street's way there, degrees clockwise from east, within ±90.
    pub angle: f32,
    /// How much straight street it has, in tile units.
    pub room: f32,
    /// Not shown further out than this.
    pub from: f32,
    pub size: u8,
    pub color: u32,
    /// Lower wins the room.
    pub rank: u16,
    /// Long ones on two lines.
    pub text: String,
}

/// Roughly how wide `text` is drawn at `size` (a little over: names must
/// not touch, and an app's fonts are its own).
pub fn width(text: &str, size: f32) -> f32 {
    let em = |c: char| match c {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | '\'' | '’' | ':' | '|' => 0.28,
        ' ' | 'f' | 't' | 'r' | '-' | '(' | ')' => 0.36,
        'm' | 'w' | 'M' | 'W' | '&' | '@' => 0.88,
        c if c.is_uppercase() || c.is_ascii_digit() => 0.66,
        c if (c as u32) < 0x2E80 => 0.56,
        _ => 1.0,
    };
    text.lines().map(|l| l.chars().map(em).sum::<f32>()).fold(0.0, f32::max) * size * 1.04
}

/// At the space nearest the middle, when it's long.
fn two_lines(text: String) -> String {
    let n = text.chars().count();
    if n <= 18 {
        return text;
    }
    let mid = text.len() / 2;
    match text.char_indices().filter(|(_, c)| *c == ' ').min_by_key(|(i, _)| i.abs_diff(mid)) {
        Some((i, _)) => format!("{}\n{}", &text[..i], &text[i + 1..]),
        None => text,
    }
}

/// A street's stretches straight enough to write along: the middle, the
/// angle and the length of each.
fn straights(line: &[(f32, f32)]) -> Vec<((f32, f32), f32, f32)> {
    /// As far as a stretch may stray from its chord, in tile units: a few
    /// pixels where streets are named.
    const STRAY: f32 = 14.0;
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < line.len() {
        let (ax, ay) = line[i];
        let mut end = i + 1;
        for j in i + 1..line.len() {
            let (dx, dy) = (line[j].0 - ax, line[j].1 - ay);
            let len = dx.hypot(dy).max(1e-3);
            // Going back on itself is no stretch.
            let mut last = 0.0;
            let ok = line[i + 1..=j].iter().all(|(x, y)| {
                let (px, py) = (x - ax, y - ay);
                let along = (px * dx + py * dy) / len;
                let fine = ((px * dy - py * dx) / len).abs() <= STRAY && along >= last;
                last = along;
                fine
            });
            if !ok {
                break;
            }
            end = j;
        }
        let (bx, by) = line[end];
        let len = (bx - ax).hypot(by - ay);
        let mut angle = (by - ay).atan2(bx - ax).to_degrees();
        if angle > 90.0 {
            angle -= 180.0;
        } else if angle <= -90.0 {
            angle += 180.0;
        }
        // A long street is named again as it goes.
        let n = (len / 1400.0).ceil().max(1.0);
        for k in 0..n as usize {
            let t = (k as f32 + 0.5) / n;
            out.push(((ax + (bx - ax) * t, ay + (by - ay) * t), angle, len / n));
        }
        i = end;
    }
    out
}

/// (colour, rank among spots, the zoom it's named from) of a `poi` class.
fn spot(class: &str, rank: f64) -> Option<(u32, u16, f32)> {
    // Landmarks people steer by, first and from further out.
    let (color, base, from) = match class {
        "museum" | "castle" | "stadium" | "theatre" | "attraction" | "zoo" | "monument" | "art_gallery" | "library" | "cinema" | "music" => (CULTURE, 80, 15.0),
        "park" | "garden" | "golf" | "campsite" | "picnic_site" => (PARK, 85, 15.0),
        "railway" | "bus" | "harbor" | "ferry_terminal" | "airport" | "aerialway" | "entrance" => (TRANSIT, 95, 15.8),
        "hospital" | "college" | "school" | "town_hall" => (if class == "hospital" { HEALTH } else { TEXT }, 100, 15.5),
        "restaurant" | "fast_food" | "cafe" | "bar" | "beer" | "ice_cream" | "bakery" => (FOOD, 120, 16.2),
        "shop" | "grocery" | "clothing_store" | "alcohol_shop" | "bank" | "lodging" | "swimming" | "pitch" | "place_of_worship" | "post" | "cemetery" | "pharmacy" | "doctors" => {
            (if class == "pharmacy" || class == "doctors" { HEALTH } else { SHOP }, 130, 16.6)
        }
        // Benches, bins, bollards, parking.
        "bicycle_parking" | "parking" | "toilets" | "drinking_water" | "waste_basket" | "bollard" | "gate" | "atm" | "office" | "information" | "bicycle_rental" | "fuel" | "motorcycle_parking" | "playground" | "dog_park" => return None,
        _ => (TEXT, 150, 17.2),
    };
    // `rank` counts from the most notable of its part of the tile.
    let later = if rank <= 4.0 { 0.0 } else if rank <= 20.0 { 0.4 } else { 1.0 };
    Some((color, base + rank.clamp(0.0, 60.0) as u16, from + later))
}

/// The names in one feature.
pub(crate) fn names(layer: &Layer, f: &mvt::Feature, scale: f64, z: u8, out: &mut Vec<Name>) {
    let class = layer.tag(f, "class").and_then(|v| v.as_str()).unwrap_or("");
    let rank = layer.tag(f, "rank").and_then(|v| v.as_f64());
    let text = || ["name:latin", "name_en", "name:en", "name"].iter().find_map(|k| layer.tag(f, k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.chars().take(64).collect::<String>()));
    // A tile names what's inside it: neighbours name their own.
    let inside = |x: f32, y: f32| (0.0..EXTENT as f32).contains(&x) && (0.0..EXTENT as f32).contains(&y);
    let area = |size: u8, color: u32, base: u16, from: f32| (Kind::Area, size, color, base + rank.unwrap_or(10.0).clamp(0.0, 30.0) as u16, from);
    if layer.name == "transportation_name" {
        let (size, rank, from) = match class {
            "motorway" | "trunk" => (12, 60, 12.5),
            "primary" => (12, 62, 13.5),
            "secondary" => (12, 66, 14.0),
            "tertiary" => (11, 70, 14.5),
            "minor" => (11, 76, 15.2),
            "service" | "track" => (10, 140, 16.8),
            "path" => (10, 145, 16.8),
            _ => return,
        };
        let Some(text) = text() else { return };
        for part in mvt::geometry(f) {
            let line: Vec<(f32, f32)> = part.iter().map(|(x, y)| ((*x as f64 * scale) as f32, (*y as f64 * scale) as f32)).collect();
            for ((x, y), angle, room) in straights(&line) {
                // At the nearest zoom a tile unit is under two pixels.
                if inside(x, y) && room * 2.0 > width(&text, size as f32) {
                    out.push(Name { kind: Kind::Street, x: x as i16, y: y as i16, angle, room, from, size, color: STREET, rank, text: text.clone() });
                }
            }
        }
        return;
    }
    if f.kind != Some(mvt::POINT) {
        return;
    }
    let (kind, size, color, rank, from) = match layer.name.as_str() {
        "place" => match class {
            "country" => area(16, TEXT, 0, 0.0),
            // After cities, and only once countries have room for them:
            // on a world map they crowded the countries out.
            "state" if z >= 5 => area(13, TEXT, 25, 0.0),
            "city" => area(15, TEXT, 10, 0.0),
            "town" => area(13, TEXT, 30, 0.0),
            "village" | "suburb" | "island" => area(13, TEXT, 45, 0.0),
            "quarter" | "neighbourhood" | "hamlet" if z >= 12 => area(12, TEXT, 50, 13.0),
            _ => return,
        },
        "water_name" => area(12, WATER_TEXT, 40, 0.0),
        "park" => area(11, PARK, 72, 14.0),
        "aerodrome_label" => (Kind::Spot, 12, TRANSIT, 55, 10.0),
        "mountain_peak" => (Kind::Spot, 11, TEXT, 74, 13.0),
        "poi" => match spot(class, rank.unwrap_or(30.0)) {
            Some((color, rank, from)) => (Kind::Spot, 11, color, rank, from),
            None => return,
        },
        _ => return,
    };
    let Some(text) = text() else { return };
    let Some((px, py)) = mvt::geometry(f).first().and_then(|p| p.first()).copied() else { return };
    let (x, y) = ((px as f64 * scale) as f32, (py as f64 * scale) as f32);
    if inside(x, y) {
        let text = if kind == Kind::Area && size >= 13 { text } else { two_lines(text) };
        out.push(Name { kind, x: x as i16, y: y as i16, angle: 0.0, room: 0.0, from, size, color, rank, text });
    }
}

/// A tile in the view, placed as if north were up (guild_core's Frame).
#[derive(Clone, Debug)]
pub struct Tile {
    pub names: Arc<Vec<Name>>,
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub left: f32,
    pub top: f32,
    pub size: f32,
}

/// A name the view has room for. Where it is stays true as the map moves:
/// `x`, `y` are the world's, 0 to 1.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Shown {
    /// The same name in the same place has the same one.
    pub id: u32,
    pub text: String,
    pub x: f64,
    pub y: f64,
    /// Degrees clockwise with north up; drawn upright whichever way the
    /// map is turned.
    pub angle: f32,
    pub size: u8,
    /// RGBA, the day's (the app's palette has its own for it).
    pub color: u32,
    /// The name hangs under a dot.
    pub dot: bool,
    /// It's written along its street: turned with the map.
    pub along: bool,
}

/// From a spot's dot to its name's top.
pub const UNDER: f32 = 6.0;
/// As many as a phone can draw at every frame.
const MOST: usize = 90;

fn id_of(n: &Name, x: f64, y: f64) -> u32 {
    // FNV-1a, on the name and where it is to a few metres.
    let at = ((x * 4e6) as u64) << 32 | (y * 4e6) as u64;
    n.text.bytes().chain(at.to_le_bytes()).fold(0x811C9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193))
}

/// Which names show: the most important first, none over another, a
/// street not twice in one place. Those in `keep` (showing now) win over
/// others of their kind, so names don't come and go as the map moves.
/// `turn`: how far the map is turned on screen, degrees clockwise. `over`:
/// what lies over the map there (faces and their words: left, top, right,
/// bottom), which no name runs under.
pub fn place(tiles: &[Tile], w: f32, h: f32, zoom: f32, turn: f32, keep: &[u32], over: &[[f32; 4]]) -> Vec<Shown> {
    let (sn, cs) = turn.to_radians().sin_cos();
    let mut all: Vec<(u16, u32, f32, f32, &Name, f64, f64)> = vec![];
    for t in tiles {
        let k = t.size / EXTENT as f32;
        let n = (1u64 << t.z) as f64;
        for name in t.names.iter().filter(|n| zoom >= n.from) {
            if name.kind == Kind::Street && name.room * k < width(&name.text, name.size as f32) + 10.0 {
                continue;
            }
            let (dx, dy) = (t.left + name.x as f32 * k - w / 2.0, t.top + name.y as f32 * k - h / 2.0);
            let (x, y) = (w / 2.0 + dx * cs - dy * sn, h / 2.0 + dx * sn + dy * cs);
            if x < -20.0 || y < -20.0 || x > w + 20.0 || y > h + 20.0 {
                continue;
            }
            let at = |v: u32, u: i16| (v as f64 + u as f64 / EXTENT as f64) / n;
            let (wx, wy) = (at(t.x, name.x), at(t.y, name.y));
            let id = id_of(name, wx, wy);
            let rank = name.rank.saturating_sub(if keep.contains(&id) { 25 } else { 0 });
            all.push((rank, id, x, y, name, wx, wy));
        }
    }
    all.sort_by_key(|(rank, id, ..)| (*rank, *id));
    // What's taken: circles, which don't mind being turned.
    let mut taken: Vec<(f32, f32, f32)> = vec![];
    let mut streets: Vec<(&str, f32, f32)> = vec![];
    let mut out = vec![];
    for (_, id, x, y, n, wx, wy) in all {
        if out.len() >= MOST {
            break;
        }
        // A wider tile standing in has some of its neighbour's too.
        if out.iter().any(|s: &Shown| s.id == id) {
            continue;
        }
        let (size, wide) = (n.size as f32, width(&n.text, n.size as f32));
        let lines = n.text.lines().count().max(1) as f32;
        let r = size * 0.62 * lines + 1.5;
        let (dx, dy) = if n.kind == Kind::Street { (n.angle + turn).to_radians().sin_cos() } else { (0.0, 1.0) };
        // sin_cos gives (sin, cos): along is (cos, sin).
        let (ux, uy) = (dy, dx);
        let y = if n.kind == Kind::Spot { y + UNDER + size * 0.6 * lines } else { y };
        let half = (wide / 2.0 - r).max(0.0);
        let steps = (2.0 * half / (r * 1.3)).ceil().max(1.0) as usize;
        let mut mine: Vec<(f32, f32, f32)> = (0..=steps).map(|i| (i as f32 / steps as f32 * 2.0 - 1.0) * half).map(|d| (x + ux * d, y + uy * d, r)).collect();
        if n.kind == Kind::Spot {
            mine.push((x, y - UNDER - size * 0.6 * lines, 5.0));
        }
        let under = |(x, y, r): &(f32, f32, f32)| over.iter().any(|o| (x - x.clamp(o[0], o[2].max(o[0]))).hypot(y - y.clamp(o[1], o[3].max(o[1]))) < *r);
        if mine.iter().any(under) || mine.iter().any(|a| taken.iter().any(|b| (a.0 - b.0).hypot(a.1 - b.1) < a.2 + b.2)) {
            continue;
        }
        if n.kind == Kind::Street {
            if streets.iter().any(|(t, sx, sy)| *t == n.text && (sx - x).hypot(sy - y) < 230.0) {
                continue;
            }
            streets.push((&n.text, x, y));
        }
        taken.extend(mine);
        out.push(Shown { id, text: n.text.clone(), x: wx, y: wy, angle: n.angle, size: n.size, color: n.color, dot: n.kind == Kind::Spot, along: n.kind == Kind::Street });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streets_are_written_where_theyre_straight() {
        // Along, a corner, and up.
        let s = straights(&[(0.0, 0.0), (300.0, 4.0), (600.0, 0.0), (600.0, -500.0)]);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].0, s[0].1, s[0].2), ((300.0, 0.0), 0.0, 600.0));
        assert_eq!((s[1].0, s[1].1), ((600.0, -250.0), 90.0), "read from below, not on its head");
        // Leftwards reads rightwards.
        assert_eq!(straights(&[(500.0, 0.0), (0.0, 0.0)])[0].1, 0.0);
        // Named again along a long one, sharing its room.
        let long = straights(&[(0.0, 0.0), (4000.0, 0.0)]);
        assert_eq!((long.len(), long[0].2.round()), (3, 1333.0));
        // A hairpin isn't one stretch.
        assert_eq!(straights(&[(0.0, 0.0), (400.0, 0.0), (10.0, 5.0)]).len(), 2);
        assert!(straights(&[]).is_empty() && straights(&[(1.0, 1.0)]).is_empty());
    }

    fn name(kind: Kind, x: i16, y: i16, rank: u16, text: &str) -> Name {
        Name { kind, x, y, angle: 0.0, room: 4000.0, from: 0.0, size: 12, color: TEXT, rank, text: text.into() }
    }

    fn tile(names: Vec<Name>) -> Tile {
        Tile { names: Arc::new(names), z: 14, x: 100, y: 200, left: 0.0, top: 0.0, size: 512.0 }
    }

    #[test]
    fn a_friends_words_win_over_a_places_name() {
        let t = [tile(vec![name(Kind::Area, 2048, 2048, 1, "Little Marina Green")])];
        let shown = |over: &[[f32; 4]]| place(&t, 512.0, 512.0, 15.0, 0.0, &[], over).len();
        assert_eq!((shown(&[]), shown(&[[200.0, 240.0, 320.0, 262.0]]), shown(&[[200.0, 300.0, 320.0, 340.0]])), (1, 0, 1));
    }

    #[test]
    fn no_name_over_another_and_the_important_first() {
        let t = tile(vec![
            name(Kind::Spot, 2048, 2048, 120, "Cafe"),
            name(Kind::Area, 2060, 2090, 10, "Marina"),
            name(Kind::Spot, 2048, 3000, 120, "Bakery"),
            Name { from: 17.0, ..name(Kind::Spot, 400, 3000, 1, "Later") },
            Name { room: 100.0, ..name(Kind::Street, 1000, 400, 1, "Too long a name for it") },
        ]);
        let got = place(&[t.clone()], 512.0, 512.0, 15.0, 0.0, &[], &[]);
        assert_eq!(got.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Marina", "Bakery"]);
        assert!((got[0].x - (100.0 + 2060.0 / 4096.0) / 16384.0).abs() < 1e-12);
        // One showing keeps its place against a newcomer a little better.
        let two = tile(vec![name(Kind::Spot, 2048, 2048, 120, "Cafe"), name(Kind::Spot, 2060, 2060, 110, "Diner")]);
        let first = place(&[two.clone()], 512.0, 512.0, 15.0, 0.0, &[], &[]);
        assert_eq!(first[0].text, "Diner");
        let cafe = id_of(&two.names[0], (100.0 + 0.5) / 16384.0, (200.0 + 0.5) / 16384.0);
        assert_eq!(place(&[two], 512.0, 512.0, 15.0, 0.0, &[cafe], &[])[0].text, "Cafe");
    }

    #[test]
    fn a_street_once_in_a_place_whichever_way_the_map_is_turned() {
        let t = tile(vec![name(Kind::Street, 1000, 2048, 70, "Chestnut Street"), name(Kind::Street, 1900, 2048, 70, "Chestnut Street"), name(Kind::Street, 3900, 2048, 70, "Chestnut Street")]);
        assert_eq!(place(&[t.clone()], 512.0, 512.0, 15.0, 0.0, &[], &[]).len(), 2);
        // Turned, it runs up the screen: a name beside it has room.
        let mut two = (*t.names).clone();
        two.truncate(1);
        two.push(name(Kind::Area, 1000, 2250, 80, "Dockyard"));
        let two = tile(two);
        assert_eq!(place(&[two.clone()], 512.0, 512.0, 15.0, 0.0, &[], &[]).len(), 2);
        assert_eq!(place(&[two], 512.0, 512.0, 15.0, 90.0, &[], &[]).len(), 1, "the street now runs through it");
    }
}
