//! Colours and wallpapers in words, for a screen reader (`spoken` gives
//! these with the rest).

use super::palette::Ramp;
use crate::fmt::spoken_line as line;

/// A colour's name, for a swatch to pick (a role's, a folder's): near
/// enough to tell them apart. `rgb`: 0xRRGGBB.
pub fn color(rgb: u32) -> String {
    let [_, r, g, b] = rgb.to_be_bytes().map(|c| c as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (light, spread) = ((max + min) / 2.0, max - min);
    let vivid = if spread == 0.0 { 0.0 } else { spread / (1.0 - (2.0 * light - 1.0).abs()) };
    if vivid < 0.2 {
        return match light {
            l if l < 0.1 => "black",
            l if l < 0.4 => "dark gray",
            l if l < 0.7 => "gray",
            l if l < 0.95 => "light gray",
            _ => "white",
        }
        .into();
    }
    let hue = 60.0
        * if max == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
    let name = match hue {
        h if h < 14.0 => "red",
        h if h < 42.0 => "orange",
        h if h < 68.0 => "yellow",
        h if h < 160.0 => "green",
        h if h < 190.0 => "teal",
        h if h < 250.0 => "blue",
        h if h < 292.0 => "purple",
        h if h < 345.0 => "pink",
        _ => "red",
    };
    match light {
        l if l < 0.4 => format!("dark {name}"),
        l if l > 0.72 => format!("light {name}"),
        _ => name.into(),
    }
}

/// What a swatch is filled with: "teal", or "dark orange to dark red".
pub fn ramp(r: Ramp) -> String {
    let (from, to) = (color(r.from), color(r.to));
    if from == to { from } else { format!("{from} to {to}") }
}

/// A chat colour or a wallpaper to pick: "Ember, orange to dark red", as
/// its name alone needn't say what it looks like. `ramp`: none, it's the
/// theme's own.
pub fn swatch(name: &str, fill: Option<Ramp>) -> String {
    let fill = fill.map(ramp).filter(|f| !f.eq_ignore_ascii_case(name));
    line([name.to_string(), fill.unwrap_or_default()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_told_apart() {
        // Discord's role swatches, as the role editor offers them.
        for (rgb, name) in [
            (0x1ABC9C, "teal"), (0x2ECC71, "green"), (0x3498DB, "blue"), (0x9B59B6, "purple"), (0xE91E63, "pink"),
            (0xF1C40F, "yellow"), (0xE67E22, "orange"), (0xE74C3C, "red"), (0x11806A, "dark teal"), (0x992D22, "dark red"),
            (0x000000, "black"), (0xFFFFFF, "white"), (0x99AAB5, "gray"), (0xFFB3BA, "light red"),
        ] {
            assert_eq!(color(rgb), name, "{rgb:06X}");
        }
    }

    #[test]
    fn swatches_say_what_they_look_like() {
        use super::super::palette;
        let named = |p: &palette::Preset| swatch(p.name, Some(p.ramp));
        assert_eq!(named(palette::color("ember").unwrap()), "Ember, orange to dark red");
        assert_eq!(named(palette::color("basil").unwrap()), "Basil, dark teal to dark green");
        // Not "Blue, blue".
        assert_eq!(named(palette::color("blue").unwrap()), "Blue");
        assert_eq!(named(palette::wallpaper("sky").unwrap()), "Sky, light blue");
        assert_eq!(swatch("Auto", None), "Auto");
    }
}
