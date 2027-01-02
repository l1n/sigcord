//! The map's colours to choose from, in the map's settings (kept on each
//! device). The style's own colours (style.rs) are Paper; every other
//! palette is a table from those to its own, so a tile styled once is
//! drawn in any of them.

use crate::labels::{CULTURE, FOOD, HEALTH, PARK, SHOP, STREET, TRANSIT};
use crate::style::{LAND, NIGHT, TEXT, WATER_TEXT};
use guild_core_base::{lang::Word, word};
use serde::Serialize;

/// Follows the app's theme: Paper by day, Night on a dark one.
pub const AUTO: &str = "auto";

/// What a palette is made of (RGB); the rest are between these.
struct Mix {
    land: u32,
    /// Blocks of houses, and what stands on them.
    town: u32,
    building: u32,
    water: u32,
    green: u32,
    wood: u32,
    sand: u32,
    street: u32,
    street_edge: u32,
    main: u32,
    main_edge: u32,
    motorway: u32,
    motorway_edge: u32,
    path: u32,
    text: u32,
    water_text: u32,
    /// Spots' names lean to the text by this much, so none shouts.
    calm: f32,
}

const HARBOUR: Mix = Mix {
    land: 0xE9EFF1,
    town: 0xE1E8EB,
    building: 0xCFDAE0,
    water: 0x7FB6CF,
    green: 0xC5DDCB,
    wood: 0xAFCFB8,
    sand: 0xEDE6D3,
    street: 0xFFFFFF,
    street_edge: 0xC9D5DB,
    main: 0xFFF3D6,
    main_edge: 0xD3C49A,
    motorway: 0xF7C98B,
    motorway_edge: 0xC48F4B,
    path: 0xB9C6CC,
    text: 0x37505E,
    water_text: 0x1D5872,
    calm: 0.15,
};

const PEACH: Mix = Mix {
    land: 0xFBEDE4,
    town: 0xF7E3D8,
    building: 0xEFCFC0,
    water: 0xA9D5D9,
    green: 0xD6E3BC,
    wood: 0xC0D6A6,
    sand: 0xF8E1B4,
    street: 0xFFFFFF,
    street_edge: 0xEBCDBD,
    main: 0xFFE1C2,
    main_edge: 0xE2A783,
    motorway: 0xF9AE8E,
    motorway_edge: 0xCF7357,
    path: 0xE1BBA8,
    text: 0x6A463C,
    water_text: 0x2E6A72,
    calm: 0.1,
};

const INK: Mix = Mix {
    land: 0xF7F7F5,
    town: 0xF0F0EE,
    building: 0xDADAD7,
    water: 0xC3CDD4,
    green: 0xE3E9DF,
    wood: 0xD5DED0,
    sand: 0xEFEDE6,
    street: 0xFFFFFF,
    street_edge: 0xC4C4C0,
    main: 0xFFFFFF,
    main_edge: 0x9A9A95,
    motorway: 0xE4E4E0,
    motorway_edge: 0x6E6E69,
    path: 0xBDBDB8,
    text: 0x2B2B29,
    water_text: 0x4B5B66,
    calm: 0.8,
};

const DUSK: Mix = Mix {
    land: 0x2A2438,
    town: 0x302941,
    building: 0x3E3553,
    water: 0x0C1530,
    green: 0x2A3A41,
    wood: 0x26353C,
    sand: 0x3B3142,
    street: 0x574B70,
    street_edge: 0x211C2E,
    main: 0x7D5F80,
    main_edge: 0x2B2036,
    motorway: 0xB9788A,
    motorway_edge: 0x4B2C40,
    path: 0x5A4E6B,
    text: 0xD9CDE6,
    water_text: 0x93ABDD,
    calm: 0.35,
};

const DEEP: Mix = Mix {
    land: 0x142937,
    town: 0x182F3E,
    building: 0x213D4E,
    water: 0x06121B,
    green: 0x12302E,
    wood: 0x0F2A2A,
    sand: 0x20302F,
    street: 0x2F4C5C,
    street_edge: 0x0A1822,
    main: 0x3F6F76,
    main_edge: 0x0C2028,
    motorway: 0x57A193,
    motorway_edge: 0x12343A,
    path: 0x345060,
    text: 0xBCD3DC,
    water_text: 0x6FA3C0,
    calm: 0.35,
};

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xFF) as f32, ((b >> s) & 0xFF) as f32);
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// The style's colour and what it's for, in the order of [`NIGHT`]'s.
fn table(m: &Mix, dark: bool) -> Vec<(u32, u32)> {
    // Spots' own colours, lightened for a dark map.
    let spot = |c: u32| mix(if dark { mix(c >> 8, 0xFFFFFF, 0.55) } else { c >> 8 }, m.text, m.calm);
    let mut t = vec![
        (LAND >> 8, m.land),
        (crate::style::WATER >> 8, m.water),
        (WATER_TEXT >> 8, m.water_text),
        (TEXT >> 8, m.text),
        (0xB7DCA0, m.wood),
        (0xCFE8B9, m.green),
        (0xF3E6C0, m.sand),
        (0xF4F9FC, mix(m.land, m.water, 0.2)),
        (0xF0EBE1, m.town),
        (0xF8E2E0, mix(m.town, 0xD86070, 0.10)),
        (0xF4ECD4, mix(m.town, m.sand, 0.5)),
        (0xD5E6CA, mix(m.green, m.town, 0.35)),
        (0xBFE3A4, mix(m.green, m.wood, 0.6)),
        (0xECE6E3, mix(m.town, m.building, 0.3)),
        (0xC3E6A6, mix(m.green, m.wood, 0.4)),
        (0xEBE5DB, mix(m.building, m.town, 0.35)),
        (0xD8C9B0, m.path),
        (0xBDB4A8, mix(m.path, m.text, 0.25)),
        (0xE6DECF, mix(m.street_edge, m.land, 0.35)),
        (0xFFFFFF, if dark { mix(m.street, m.land, 0.4) } else { m.street }),
        (0xFFFFFE, m.street),
        (0xE0D5C3, mix(m.street_edge, m.main_edge, 0.15)),
        (0xE6C987, m.main_edge),
        (0xFFE7A3, m.main),
        (0xE0A955, m.motorway_edge),
        (0xFFC970, m.motorway),
        (0x6FB0D8, mix(m.water, m.water_text, 0.4)),
        (0xA99C92, mix(m.path, m.text, 0.4)),
        (STREET >> 8, mix(m.text, m.street_edge, if dark { 0.15 } else { 0.2 })),
    ];
    t.extend([FOOD, SHOP, HEALTH, CULTURE, TRANSIT, PARK].map(|c| (c >> 8, spot(c))));
    t
}

/// One to choose.
#[derive(Clone, Debug, Serialize)]
pub struct Palette {
    pub id: &'static str,
    pub label: Word,
    /// Light words on dark land (the phone's bars follow).
    pub dark: bool,
    /// The style's RGB and this palette's (none: as styled).
    pub colors: Vec<(u32, u32)>,
}

impl Palette {
    /// A style colour (RRGGBBAA) in this one.
    pub fn of(&self, rgba: u32) -> u32 {
        let rgb = rgba >> 8;
        match self.colors.iter().find(|(d, _)| *d == rgb) {
            Some((_, n)) => (n << 8) | (rgba & 0xFF),
            None if self.id == "night" => crate::style::night(rgba),
            None => rgba,
        }
    }
}

/// Every palette, in the order they're offered (after "auto").
pub fn palettes() -> Vec<Palette> {
    let own = |id, label, dark, m: &Mix| Palette { id, label, dark, colors: table(m, dark) };
    vec![
        Palette { id: "paper", label: word!("Paper", in "the name of a light look of the map"), dark: false, colors: vec![] },
        own("harbour", word!("Harbour", in "the name of a light look of the map"), false, &HARBOUR),
        own("peach", word!("Peach", in "the name of a light look of the map"), false, &PEACH),
        own("ink", word!("Ink", in "the name of a light look of the map"), false, &INK),
        Palette { id: "night", label: word!("Night", in "the name of a dark look of the map"), dark: true, colors: NIGHT.to_vec() },
        own("dusk", word!("Dusk", in "the name of a dark look of the map"), true, &DUSK),
        own("deep", word!("Deep", in "the name of a dark look of the map"), true, &DEEP),
    ]
}

/// The palette a choice shows on a light or dark theme: an unknown one is
/// [`AUTO`].
pub fn chosen(choice: &str, dark: bool) -> Palette {
    let all = palettes();
    let id = if all.iter().any(|p| p.id == choice) { choice } else if dark { "night" } else { "paper" };
    all.into_iter().find(|p| p.id == id).unwrap()
}

/// The choice, in a small file beside the account's data.
pub fn load(file: &std::path::Path) -> String {
    std::fs::read_to_string(file).map(|s| s.trim().to_string()).ok().filter(|s| palettes().iter().any(|p| p.id == s)).unwrap_or_else(|| AUTO.into())
}

pub fn save(file: &std::path::Path, choice: &str) -> std::io::Result<()> {
    std::fs::write(file, choice)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(rgb: u32) -> f32 {
        let c = |s: u32| {
            let v = ((rgb >> s) & 0xFF) as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0)
    }

    fn contrast(a: u32, b: u32) -> f32 {
        let (x, y) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (x + 0.05) / (y + 0.05)
    }

    #[test]
    fn every_palette_reads() {
        for p in palettes() {
            let of = |c: u32| p.of(c) >> 8;
            let land = of(LAND);
            assert_eq!(p.dark, lum(land) < 0.2, "{}", p.id);
            // Names over land, and the seas' over water.
            for c in [TEXT, STREET, FOOD, SHOP, HEALTH, CULTURE, TRANSIT, PARK] {
                let k = contrast(of(c), land);
                assert!(k >= 4.0, "{}: {c:08X} on land is {k:.1}", p.id);
            }
            let k = contrast(of(WATER_TEXT), of(crate::style::WATER));
            assert!(k >= 3.0, "{}: the seas' names on water {k:.1}", p.id);
            // Streets stand off the land they cross, by themselves or by
            // their edges, and water off the shore.
            assert!(contrast(of(0xFFFFFEFF), land).max(contrast(of(0xFFFFFEFF), of(0xE0D5C3FF))) > 1.25, "{}: streets", p.id);
            assert!(contrast(of(crate::style::WATER), land) > 1.15, "{}: water", p.id);
            // Each colour of the style has one here.
            if p.id != "paper" {
                assert!(crate::style::colors().iter().all(|c| p.colors.iter().any(|(d, _)| *d == c >> 8)), "{}", p.id);
            }
        }
    }

    #[test]
    fn auto_follows_the_theme() {
        assert_eq!((chosen(AUTO, false).id, chosen(AUTO, true).id, chosen("gone", true).id, chosen("dusk", false).id), ("paper", "night", "night", "dusk"));
        let f = std::env::temp_dir().join(format!("map-colours-{}", std::process::id()));
        assert_eq!(load(&f), AUTO);
        save(&f, "ink").unwrap();
        assert_eq!(load(&f), "ink");
        save(&f, "gone").unwrap();
        assert_eq!(load(&f), AUTO);
        let _ = std::fs::remove_file(&f);
    }
}
