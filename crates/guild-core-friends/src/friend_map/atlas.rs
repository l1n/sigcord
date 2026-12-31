//! Which country, region and city a point is in, from a file in the app
//! (assets/places, from Natural Earth), so nobody is asked where someone
//! has been. Borders are good to about 1.5 km, as coarse as a footprint's
//! square.

use super::geo::distance_m;
use std::collections::HashMap;
use std::io::Read;
use std::sync::LazyLock;

static PACKED: &[u8] = include_bytes!("../../../guild-core/assets/places/places.bin");
/// Points in the file are in these parts of a degree.
const UNIT: f64 = 500.0;
/// A point this far from any land is at sea; nearer, the simplified coast
/// just missed it (a pier, a small island).
const OFFSHORE_M: f64 = 4_000.0;

pub struct Country {
    /// Natural Earth's three letters, which is what's kept.
    pub code: String,
    pub name: String,
    /// Two letters, for the flag; empty if it has none.
    iso: String,
    pub regions: u32,
}

impl Country {
    /// Its flag as an emoji, or "".
    pub fn flag(&self) -> String {
        self.iso.chars().filter(char::is_ascii_uppercase).filter_map(|c| char::from_u32(0x1F1E6 + (c as u32 - 'A' as u32))).collect()
    }
}

pub struct Region {
    pub id: u32,
    pub country: usize,
    pub name: String,
    /// South, west, north, east.
    bounds: [i32; 4],
    rings: Vec<Vec<(i32, i32)>>,
}

pub struct City {
    pub id: u32,
    pub country: usize,
    pub name: String,
    pub people: u32,
    pub lat: f64,
    pub lon: f64,
}

pub struct Atlas {
    pub countries: Vec<Country>,
    pub regions: Vec<Region>,
    pub cities: Vec<City>,
    region_ix: HashMap<u32, usize>,
    city_ix: HashMap<u32, usize>,
    country_ix: HashMap<String, usize>,
}

/// Where a point is, as indexes into the [`Atlas`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub region: Option<usize>,
    pub city: Option<usize>,
}

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn num(&mut self) -> Option<u32> {
        let (mut n, mut shift) = (0u64, 0);
        loop {
            let (b, rest) = self.0.split_first()?;
            self.0 = rest;
            n |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return u32::try_from(n).ok();
            }
            shift += 7;
            if shift > 28 {
                return None;
            }
        }
    }
    fn signed(&mut self) -> Option<i32> {
        let n = self.num()?;
        Some((n >> 1) as i32 ^ -((n & 1) as i32))
    }
    fn text(&mut self) -> Option<String> {
        let n = self.num()? as usize;
        let (s, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        String::from_utf8(s.to_vec()).ok()
    }
}

fn read(packed: &[u8]) -> Option<Atlas> {
    let mut raw = Vec::new();
    flate2::read::DeflateDecoder::new(packed).read_to_end(&mut raw).ok()?;
    let mut b = Bytes(&raw);
    let mut countries = vec![];
    for _ in 0..b.num()? {
        let (code, iso, name) = (b.text()?, b.text()?, b.text()?);
        countries.push(Country { code, iso, name, regions: 0 });
    }
    let mut regions = vec![];
    for _ in 0..b.num()? {
        let (id, country, name) = (b.num()?, b.num()? as usize, b.text()?);
        countries.get_mut(country)?.regions += 1;
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        let mut rings = vec![];
        for _ in 0..b.num()? {
            let (mut y, mut x) = (0, 0);
            let mut ring = vec![];
            for _ in 0..b.num()? {
                y += b.signed()?;
                x += b.signed()?;
                bounds = [bounds[0].min(y), bounds[1].min(x), bounds[2].max(y), bounds[3].max(x)];
                ring.push((y, x));
            }
            rings.push(ring);
        }
        regions.push(Region { id, country, name, bounds, rings });
    }
    let mut cities = vec![];
    for _ in 0..b.num()? {
        let (id, country, name, people) = (b.num()?, b.num()? as usize, b.text()?, b.num()?);
        let (lat, lon) = (f64::from(b.signed()?) / UNIT, f64::from(b.signed()?) / UNIT);
        countries.get(country)?;
        cities.push(City { id, country, name, people, lat, lon });
    }
    Some(Atlas {
        region_ix: regions.iter().enumerate().map(|(i, r)| (r.id, i)).collect(),
        city_ix: cities.iter().enumerate().map(|(i, c)| (c.id, i)).collect(),
        country_ix: countries.iter().enumerate().map(|(i, c)| (c.code.clone(), i)).collect(),
        countries,
        regions,
        cities,
    })
}

/// The one in the app, read the first time it's wanted.
pub fn atlas() -> &'static Atlas {
    static ATLAS: LazyLock<Atlas> = LazyLock::new(|| read(PACKED).expect("assets/places/places.bin is whole"));
    &ATLAS
}

impl Region {
    /// Even-odd over all its rings, so holes are holes.
    fn holds(&self, y: f64, x: f64) -> bool {
        let mut inside = false;
        for ring in &self.rings {
            let mut b = ring[ring.len() - 1];
            for &a in ring {
                let ((ay, ax), (by, bx)) = ((f64::from(a.0), f64::from(a.1)), (f64::from(b.0), f64::from(b.1)));
                if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
                    inside = !inside;
                }
                b = a;
            }
        }
        inside
    }

    /// How far its border is (m).
    fn border_m(&self, lat: f64, lon: f64) -> f64 {
        let (kx, ky) = (lat.to_radians().cos(), 1.0);
        let p = (lon * UNIT * kx, lat * UNIT * ky);
        let mut best = f64::MAX;
        for ring in &self.rings {
            let mut b = ring[ring.len() - 1];
            for &a in ring {
                let (ax, ay) = (f64::from(a.1) * kx, f64::from(a.0));
                let (dx, dy) = (f64::from(b.1) * kx - ax, f64::from(b.0) - ay);
                let ll = dx * dx + dy * dy;
                let t = if ll == 0.0 { 0.0 } else { (((p.0 - ax) * dx + (p.1 - ay) * dy) / ll).clamp(0.0, 1.0) };
                best = best.min((p.0 - ax - t * dx).hypot(p.1 - ay - t * dy));
                b = a;
            }
        }
        best / UNIT * 111_195.0
    }
}

impl City {
    /// How far from its middle still counts as having been there.
    fn reach_m(&self) -> f64 {
        match self.people {
            5_000_000.. => 25_000.0,
            1_000_000.. => 15_000.0,
            100_000.. => 8_000.0,
            _ => 4_000.0,
        }
    }
}

impl Atlas {
    pub fn country(&self, code: &str) -> Option<&Country> {
        self.country_ix.get(code).map(|i| &self.countries[*i])
    }
    pub fn region(&self, id: u32) -> Option<&Region> {
        self.region_ix.get(&id).map(|i| &self.regions[*i])
    }
    pub fn city(&self, id: u32) -> Option<&City> {
        self.city_ix.get(&id).map(|i| &self.cities[*i])
    }

    pub fn at(&self, lat: f64, lon: f64) -> Spot {
        let (y, x) = (lat * UNIT, lon * UNIT);
        let near = |r: &Region, by: f64| {
            let wide = by / lat.to_radians().cos().max(0.05);
            y >= f64::from(r.bounds[0]) - by && y <= f64::from(r.bounds[2]) + by && x >= f64::from(r.bounds[1]) - wide && x <= f64::from(r.bounds[3]) + wide
        };
        let region = self.regions.iter().position(|r| near(r, 0.0) && r.holds(y, x)).or_else(|| {
            let by = OFFSHORE_M / 111_195.0 * UNIT;
            self.regions
                .iter()
                .enumerate()
                .filter(|(_, r)| near(r, by))
                .map(|(i, r)| (i, r.border_m(lat, lon)))
                .filter(|(_, d)| *d <= OFFSHORE_M)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        });
        let country = region.map(|r| self.regions[r].country);
        let city = self
            .cities
            .iter()
            .enumerate()
            .filter(|(_, c)| (c.lat - lat).abs() < 0.3 && country.is_none_or(|k| k == c.country))
            .map(|(i, c)| (i, distance_m((c.lat, c.lon), (lat, lon)) / c.reach_m()))
            .filter(|(_, d)| *d <= 1.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        Spot { region, city }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(lat: f64, lon: f64) -> (String, String, String) {
        let a = atlas();
        let s = a.at(lat, lon);
        let r = s.region.map(|i| &a.regions[i]);
        (r.map_or(String::new(), |r| a.countries[r.country].name.clone()), r.map_or(String::new(), |r| r.name.clone()), s.city.map_or(String::new(), |c| a.cities[c].name.clone()))
    }

    #[test]
    fn names_places_all_over() {
        for (at, country, region, city) in [
            ((37.8020, -122.4477), "United States of America", "California", "San Francisco"),
            ((48.8584, 2.2945), "France", "Paris", "Paris"),
            ((35.6586, 139.7454), "Japan", "Tokyo", "Tokyo"),
            ((-33.8568, 151.2153), "Australia", "New South Wales", "Sydney"),
            // Either side of a border, 60 km apart.
            ((43.6045, 1.4440), "France", "Haute-Garonne", "Toulouse"),
            ((42.5078, 1.5211), "Andorra", "", "Andorra"),
        ] {
            let got = say(at.0, at.1);
            assert_eq!(got.0, country, "{at:?}");
            assert!(region.is_empty() || got.1 == region, "{at:?}: {}", got.1);
            assert_eq!(got.2, city, "{at:?}");
        }
        assert_eq!(say(30.0, -40.0), Default::default(), "mid-Atlantic");
        let us = atlas().country("USA").unwrap();
        assert_eq!((us.flag().as_str(), us.regions), ("🇺🇸", 51));
    }

    #[test]
    fn a_broken_file_is_none() {
        assert!(read(&PACKED[..PACKED.len() / 2]).is_none());
        assert!(read(b"nonsense").is_none());
    }
}
