//! Signal's chat colours and wallpapers: the same names and the same
//! values as its Android app's (ChatColorsPalette, SingleColorChatWallpaper
//! and GradientChatWallpaper), and which colour "Auto" gives each
//! wallpaper (ChatColorsMapper).

use serde::{Deserialize, Serialize};

/// One colour, or two and the way from the first to the second: 0 is
/// upwards, 90 to the right, 180 downwards, as CSS and Signal count them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ramp {
    #[serde(default)]
    pub degrees: u16,
    pub from: u32,
    pub to: u32,
}

impl Ramp {
    pub const fn solid(c: u32) -> Ramp {
        Ramp { degrees: 180, from: c, to: c }
    }

    pub fn is_solid(self) -> bool {
        self.from == self.to
    }

    /// Where only one colour can show (a name): a gradient's last, as in
    /// Signal.
    pub fn one(self) -> u32 {
        self.to
    }

    /// Both ends changed the same way.
    pub fn map(self, f: impl Fn(u32) -> u32) -> Ramp {
        Ramp { degrees: self.degrees, from: f(self.from), to: f(self.to) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    /// How it's saved.
    pub id: &'static str,
    pub name: &'static str,
    pub ramp: Ramp,
}

const fn solid(id: &'static str, name: &'static str, c: u32) -> Preset {
    Preset { id, name, ramp: Ramp::solid(c) }
}

const fn ramp(id: &'static str, name: &'static str, degrees: u16, from: u32, to: u32) -> Preset {
    Preset { id, name, ramp: Ramp { degrees, from, to } }
}

/// In the order of Signal's picker, which is also its backups' numbers
/// ([`from_signal`]).
pub const COLORS: [Preset; 22] = [
    solid("ultramarine", "Ultramarine", 0x315FF4),
    solid("crimson", "Crimson", 0xCF163E),
    solid("vermilion", "Vermilion", 0xC73F0A),
    solid("burlap", "Burlap", 0x6F6A58),
    solid("forest", "Forest", 0x3B7845),
    solid("wintergreen", "Wintergreen", 0x1D8663),
    solid("teal", "Teal", 0x077D92),
    solid("blue", "Blue", 0x336BA3),
    solid("indigo", "Indigo", 0x6058CA),
    solid("violet", "Violet", 0x9932CB),
    solid("plum", "Plum", 0xAA377A),
    solid("taupe", "Taupe", 0x8F616A),
    solid("steel", "Steel", 0x71717F),
    ramp("ember", "Ember", 168, 0xE57C00, 0x5E0000),
    ramp("midnight", "Midnight", 180, 0x2C2C3A, 0x787891),
    ramp("infrared", "Infrared", 192, 0xF65560, 0x442CED),
    ramp("lagoon", "Lagoon", 180, 0x004066, 0x32867D),
    ramp("fluorescent", "Fluorescent", 192, 0xEC13DD, 0x1B36C6),
    ramp("basil", "Basil", 180, 0x2F9373, 0x077343),
    ramp("sublime", "Sublime", 180, 0x6281D5, 0x974460),
    ramp("sea", "Sea", 180, 0x498FD4, 0x2C66A0),
    ramp("tangerine", "Tangerine", 192, 0xDB7133, 0x911231),
];

/// The wallpapers, and the colour that goes with each. Signal's gradients
/// are eased by sixteen stops between these two ends; ours go straight.
pub const WALLPAPERS: [(Preset, &str); 21] = [
    (solid("blush", "Blush", 0xE26983), "crimson"),
    (solid("copper", "Copper", 0xDF9171), "vermilion"),
    (solid("dust", "Dust", 0x9E9887), "burlap"),
    (solid("celadon", "Celadon", 0x89AE8F), "forest"),
    (solid("rainforest", "Rainforest", 0x146148), "wintergreen"),
    (solid("pacific", "Pacific", 0x32C7E2), "teal"),
    (solid("frost", "Frost", 0x7C99B6), "blue"),
    (solid("navy", "Navy", 0x403B91), "indigo"),
    (solid("lilac", "Lilac", 0xC988E7), "violet"),
    (solid("pink", "Pink", 0xE297C3), "plum"),
    (solid("eggplant", "Eggplant", 0x624249), "taupe"),
    (solid("silver", "Silver", 0xA2A2AA), "steel"),
    (ramp("sunset", "Sunset", 168, 0xF3DC47, 0xE44040), "ember"),
    (ramp("noir", "Noir", 180, 0x16161D, 0x6E6E87), "midnight"),
    (ramp("heatmap", "Heatmap", 192, 0xF53844, 0x42378F), "infrared"),
    (ramp("aqua", "Aqua", 180, 0x0093E9, 0x80D0C7), "lagoon"),
    (ramp("iridescent", "Iridescent", 192, 0xF04CE6, 0x0E2FDD), "fluorescent"),
    (ramp("monstera", "Monstera", 180, 0x65CDAC, 0x0A995A), "basil"),
    (ramp("bliss", "Bliss", 180, 0xD8E1FA, 0xD6A4B5), "sublime"),
    (ramp("sky", "Sky", 180, 0xD8EBFD, 0x9DCCFB), "sea"),
    (ramp("peach", "Peach", 192, 0xFFE5C2, 0xFCAC92), "tangerine"),
];

pub fn color(id: &str) -> Option<&'static Preset> {
    COLORS.iter().find(|p| p.id == id)
}

pub fn wallpaper(id: &str) -> Option<&'static Preset> {
    WALLPAPERS.iter().map(|(p, _)| p).find(|p| p.id == id)
}

/// The colour that goes with a wallpaper.
pub fn goes_with(id: &str) -> Option<&'static Preset> {
    WALLPAPERS.iter().find(|(p, _)| p.id == id).and_then(|(_, c)| color(c))
}

/// Signal's backups number both lists from 1, in this order
/// (Backup.proto, ChatStyle); 0 and what we don't know are nothing.
pub fn from_signal<T>(list: &[T], number: i32) -> Option<&T> {
    usize::try_from(number).ok()?.checked_sub(1).and_then(|i| list.get(i))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_preset_has_an_id_and_auto_uses_every_colour_but_the_default() {
        let ids: BTreeSet<_> = COLORS.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), COLORS.len());
        let papers: BTreeSet<_> = WALLPAPERS.iter().map(|(p, _)| p.id).collect();
        assert_eq!(papers.len(), WALLPAPERS.len());
        let auto: BTreeSet<_> = WALLPAPERS.iter().map(|(p, _)| goes_with(p.id).expect("a colour of ours").id).collect();
        assert_eq!(auto.len(), 21, "each wallpaper has a colour of its own");
        assert!(!auto.contains("ultramarine"));
        assert_eq!(goes_with("navy").unwrap().name, "Indigo");
        assert_eq!(goes_with("mauve"), None);
    }

    /// The numbers in Signal's Backup.proto.
    #[test]
    fn signals_numbers_are_these() {
        let c = |n| from_signal(&COLORS, n).map(|p| p.id);
        assert_eq!([c(0), c(1), c(13), c(14), c(22), c(23), c(-1)], [None, Some("ultramarine"), Some("steel"), Some("ember"), Some("tangerine"), None, None]);
        let w = |n| from_signal(&WALLPAPERS, n).map(|(p, _)| p.id);
        assert_eq!([w(0), w(1), w(12), w(13), w(21), w(22)], [None, Some("blush"), Some("silver"), Some("sunset"), Some("peach"), None]);
    }
}
