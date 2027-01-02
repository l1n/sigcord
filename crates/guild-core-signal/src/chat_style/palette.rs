//! Signal's chat colours and wallpapers: the same names and the same
//! values as its Android app's (ChatColorsPalette, SingleColorChatWallpaper
//! and GradientChatWallpaper), and which colour "Auto" gives each
//! wallpaper (ChatColorsMapper).

use crate::lang::Word;
use crate::word;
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
    pub name: Word,
    pub ramp: Ramp,
}

const fn solid(id: &'static str, name: Word, c: u32) -> Preset {
    Preset { id, name, ramp: Ramp::solid(c) }
}

const fn ramp(id: &'static str, name: Word, degrees: u16, from: u32, to: u32) -> Preset {
    Preset { id, name, ramp: Ramp { degrees, from, to } }
}

/// In the order of Signal's picker, which is also its backups' numbers
/// ([`from_signal`]).
pub const COLORS: [Preset; 22] = [
    solid("ultramarine", word!("Ultramarine", in "the name of a color for chats"), 0x315FF4),
    solid("crimson", word!("Crimson", in "the name of a color for chats"), 0xCF163E),
    solid("vermilion", word!("Vermilion", in "the name of a color for chats"), 0xC73F0A),
    solid("burlap", word!("Burlap", in "the name of a color for chats"), 0x6F6A58),
    solid("forest", word!("Forest", in "the name of a color for chats"), 0x3B7845),
    solid("wintergreen", word!("Wintergreen", in "the name of a color for chats"), 0x1D8663),
    solid("teal", word!("Teal", in "the name of a color for chats"), 0x077D92),
    solid("blue", word!("Blue", in "the name of a color for chats"), 0x336BA3),
    solid("indigo", word!("Indigo", in "the name of a color for chats"), 0x6058CA),
    solid("violet", word!("Violet", in "the name of a color for chats"), 0x9932CB),
    solid("plum", word!("Plum", in "the name of a color for chats"), 0xAA377A),
    solid("taupe", word!("Taupe", in "the name of a color for chats"), 0x8F616A),
    solid("steel", word!("Steel", in "the name of a color for chats"), 0x71717F),
    ramp("ember", word!("Ember", in "the name of a color for chats"), 168, 0xE57C00, 0x5E0000),
    ramp("midnight", word!("Midnight", in "the name of a color for chats"), 180, 0x2C2C3A, 0x787891),
    ramp("infrared", word!("Infrared", in "the name of a color for chats"), 192, 0xF65560, 0x442CED),
    ramp("lagoon", word!("Lagoon", in "the name of a color for chats"), 180, 0x004066, 0x32867D),
    ramp("fluorescent", word!("Fluorescent", in "the name of a color for chats"), 192, 0xEC13DD, 0x1B36C6),
    ramp("basil", word!("Basil", in "the name of a color for chats"), 180, 0x2F9373, 0x077343),
    ramp("sublime", word!("Sublime", in "the name of a color for chats"), 180, 0x6281D5, 0x974460),
    ramp("sea", word!("Sea", in "the name of a color for chats"), 180, 0x498FD4, 0x2C66A0),
    ramp("tangerine", word!("Tangerine", in "the name of a color for chats"), 192, 0xDB7133, 0x911231),
];

/// The wallpapers, and the colour that goes with each. Signal's gradients
/// are eased by sixteen stops between these two ends; ours go straight.
pub const WALLPAPERS: [(Preset, &str); 21] = [
    (solid("blush", word!("Blush", in "the name of a wallpaper: a color, or two that run together"), 0xE26983), "crimson"),
    (solid("copper", word!("Copper", in "the name of a wallpaper: a color, or two that run together"), 0xDF9171), "vermilion"),
    (solid("dust", word!("Dust", in "the name of a wallpaper: a color, or two that run together"), 0x9E9887), "burlap"),
    (solid("celadon", word!("Celadon", in "the name of a wallpaper: a color, or two that run together"), 0x89AE8F), "forest"),
    (solid("rainforest", word!("Rainforest", in "the name of a wallpaper: a color, or two that run together"), 0x146148), "wintergreen"),
    (solid("pacific", word!("Pacific", in "the name of a wallpaper: a color, or two that run together"), 0x32C7E2), "teal"),
    (solid("frost", word!("Frost", in "the name of a wallpaper: a color, or two that run together"), 0x7C99B6), "blue"),
    (solid("navy", word!("Navy", in "the name of a wallpaper: a color, or two that run together"), 0x403B91), "indigo"),
    (solid("lilac", word!("Lilac", in "the name of a wallpaper: a color, or two that run together"), 0xC988E7), "violet"),
    (solid("pink", word!("Pink", in "the name of a wallpaper: a color, or two that run together"), 0xE297C3), "plum"),
    (solid("eggplant", word!("Eggplant", in "the name of a wallpaper: a color, or two that run together"), 0x624249), "taupe"),
    (solid("silver", word!("Silver", in "the name of a wallpaper: a color, or two that run together"), 0xA2A2AA), "steel"),
    (ramp("sunset", word!("Sunset", in "the name of a wallpaper: a color, or two that run together"), 168, 0xF3DC47, 0xE44040), "ember"),
    (ramp("noir", word!("Noir", in "the name of a wallpaper: a color, or two that run together"), 180, 0x16161D, 0x6E6E87), "midnight"),
    (ramp("heatmap", word!("Heatmap", in "the name of a wallpaper: a color, or two that run together"), 192, 0xF53844, 0x42378F), "infrared"),
    (ramp("aqua", word!("Aqua", in "the name of a wallpaper: a color, or two that run together"), 180, 0x0093E9, 0x80D0C7), "lagoon"),
    (ramp("iridescent", word!("Iridescent", in "the name of a wallpaper: a color, or two that run together"), 192, 0xF04CE6, 0x0E2FDD), "fluorescent"),
    (ramp("monstera", word!("Monstera", in "the name of a wallpaper: a color, or two that run together"), 180, 0x65CDAC, 0x0A995A), "basil"),
    (ramp("bliss", word!("Bliss", in "the name of a wallpaper: a color, or two that run together"), 180, 0xD8E1FA, 0xD6A4B5), "sublime"),
    (ramp("sky", word!("Sky", in "the name of a wallpaper: a color, or two that run together"), 180, 0xD8EBFD, 0x9DCCFB), "sea"),
    (ramp("peach", word!("Peach", in "the name of a wallpaper: a color, or two that run together"), 192, 0xFFE5C2, 0xFCAC92), "tangerine"),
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
        assert_eq!(goes_with("navy").unwrap().name.english(), "Indigo");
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
