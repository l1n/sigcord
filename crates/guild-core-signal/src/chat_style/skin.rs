//! What a chat's own screen is made of while it has a wallpaper: tints of
//! the wallpaper's hue in the place of the theme's greys, by the themes'
//! own names for them (docs/design/chat-colours.md, The whole screen).
//! Every colour is 0xAARRGGBB, see-through where the wallpaper is under it.

use super::ink::{channels, luminance, mix, packed, stands_out, Theme};
use super::oklch::Lch;
use serde::{Deserialize, Serialize};

/// The surfaces a theme has, for one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Surfaces {
    /// The pane itself.
    pub chat: u32,
    /// A card, a file, a reply's bar; the channel list's own ground.
    pub sidebar: u32,
    /// Code, and boxes to type in outside the composer.
    pub rail: u32,
    /// Your name, under the channel list.
    pub panel: u32,
    /// The composer's box.
    pub input: u32,
    pub hover: u32,
    pub hover_strong: u32,
    pub selected: u32,
    pub border: u32,
    /// A reaction that isn't ours.
    pub chip: u32,
    pub wash: Wash,
}

/// How a colour lies faintly behind words (a mention's row): `share` of it
/// over `base`, `alpha` of 255 of that showing. With no alpha it's laid on
/// what's there, as a theme does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Wash {
    pub base: u32,
    pub alpha: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Skin {
    /// Over the wallpaper, behind the header and the composer.
    pub bar: u32,
    /// Behind a run of messages, and every line between them, where the
    /// wallpaper is as it is; words lie on nothing else there.
    pub card: Option<u32>,
    /// In the chat, over its wallpaper.
    pub over: Surfaces,
    /// Beside it: the lists of channels and members, a thread, a forum.
    pub beside: Surfaces,
}

/// `c` (0xAARRGGBB) as it looks on `under`.
pub fn over(c: u32, under: u32) -> u32 {
    mix(under, c & 0xffffff, (c >> 24) as f64 / 255.0)
}

impl Wash {
    /// `share` of `c`, as it's drawn: 0xAARRGGBB.
    pub fn of(self, c: u32, share: f64) -> u32 {
        if self.alpha == 0 {
            (share * 255.0).round() as u32 * 0x100_0000 | c
        } else {
            (self.alpha as u32) << 24 | mix(self.base, c, share)
        }
    }
}

/// Tints of one hue. `most` is how colourful each is where the wallpaper
/// is; a grey one's are grey.
struct Tints {
    hue: f64,
    much: f64,
}

impl Tints {
    fn of(c: u32) -> Tints {
        let c = Lch::of(c);
        Tints { hue: c.h, much: (c.c / 0.1).min(1.0) }
    }

    fn solid(&self, l: f64, most: f64) -> u32 {
        0xff00_0000 | Lch { l: l.clamp(0.0, 1.0), c: most * self.much, h: self.hue }.rgb()
    }

    fn at(&self, l: f64, most: f64, alpha: f64) -> u32 {
        self.solid(l, most) & 0xffffff | ((alpha * 255.0).round() as u32) << 24
    }
}

const fn white(alpha: u32) -> u32 {
    alpha << 24 | 0xffffff
}

const fn black(alpha: u32) -> u32 {
    alpha << 24
}

/// Solid ones: beside the chat there's no wallpaper.
fn beside(t: &Tints, dark: bool) -> Surfaces {
    let s = |l, c| t.solid(l, c);
    let wash = Wash::default();
    if dark {
        Surfaces {
            chat: s(0.265, 0.07),
            sidebar: s(0.225, 0.06),
            rail: s(0.18, 0.045),
            panel: s(0.2, 0.052),
            input: s(0.2, 0.05),
            hover: s(0.295, 0.07),
            hover_strong: s(0.295, 0.07),
            selected: s(0.345, 0.08),
            border: s(0.32, 0.07),
            chip: s(0.325, 0.07),
            wash,
        }
    } else {
        Surfaces {
            chat: s(0.965, 0.022),
            sidebar: s(0.945, 0.032),
            rail: s(0.92, 0.046),
            panel: s(0.925, 0.042),
            input: s(0.915, 0.042),
            hover: s(0.915, 0.048),
            hover_strong: s(0.875, 0.062),
            selected: s(0.87, 0.065),
            border: s(0.86, 0.06),
            chip: s(0.885, 0.058),
            wash,
        }
    }
}

/// On deep colour: wells in it, darker in a dark theme and lighter in a
/// light one. `room` says it's nowhere as dark (or light) as they are; else
/// (a photo, a gradient out of black) they're of a middle tone, to be seen
/// on either. What's on a bar is a step past all that shows through it, or
/// in a light theme white, unless most of the photo is (`mid`).
fn on_deep(t: &Tints, dark: bool, room: bool, (spots, mid): (&[u32], u32), solid: &Surfaces) -> (u32, Surfaces) {
    let (bar, l, most) = match (dark, room) {
        (true, true) => (t.at(0.16, 0.03, 0.28), 0.19, 0.05),
        (true, false) => (t.at(0.17, 0.035, 0.5), 0.275, 0.05),
        (false, true) => (t.at(0.99, 0.012, 0.36), 0.985, 0.018),
        (false, false) => (t.at(0.965, 0.018, 0.5), 0.925, 0.03),
    };
    let more = if room { 0.0 } else { 0.12 };
    let s = |by: f64, alpha: f64| t.at(l + by, most, (alpha + more).min(1.0));
    let deeper = if dark { -0.03 } else { -0.035 };
    let mid = Lch::of(over(bar, mid)).l;
    let past = match dark {
        true => Lch::of(worst(spots.iter().map(|s| over(bar, *s)), dark)).l + 0.055,
        false if mid < 0.95 => 0.995,
        false => mid - 0.05,
    };
    let on_bar = |alpha: f64| if room { s(0.0, alpha) } else { t.at(past, most, alpha + 0.3) };
    let on = Surfaces {
        chat: solid.chat,
        sidebar: s(0.0, 0.66),
        rail: s(deeper, 0.72),
        panel: solid.panel,
        input: on_bar(0.6),
        hover: s(0.0, 0.26),
        hover_strong: on_bar(0.46),
        selected: s(0.0, 0.6),
        border: s(deeper, 0.5),
        chip: s(0.0, 0.7),
        wash: Wash { base: s(0.0, 1.0) & 0xffffff, alpha: 0xb8 },
    };
    (bar, on)
}

/// On cards: a little lighter or darker than the card is.
fn on_cards(dark: bool, solid: &Surfaces) -> Surfaces {
    let a = |n: u32| if dark { white(n) } else { black(n * 2 / 3) };
    Surfaces {
        chat: solid.chat,
        sidebar: a(0x14),
        rail: black(if dark { 0x48 } else { 0x12 }),
        panel: solid.panel,
        input: a(0x17),
        hover: a(0x0e),
        hover_strong: a(0x1e),
        selected: a(0x26),
        border: a(0x22),
        chip: a(0x1c),
        wash: Wash::default(),
    }
}

/// `hue` is the colour the tints are of, `spots` the wallpaper's as it's
/// painted, `mid` what most of it is like. Cards let as much of it through as the theme's text, `body` to
/// 1 on them, and any words on what lies on them (`faint` is as
/// [`Skin::grounds`] has it), `words` to 1, can have.
pub fn skin(t: &Theme, hue: u32, (spots, mid): (&[u32], u32), cards: bool, faint: &[(u32, f64)], (body, words): (f64, f64)) -> Skin {
    let tints = Tints::of(hue);
    let solid = beside(&tints, t.dark);
    if !cards {
        let best = Lch::of(worst(spots.iter().copied(), !t.dark)).l;
        let (bar, over) = on_deep(&tints, t.dark, if t.dark { best > 0.3 } else { best < 0.94 }, (spots, mid), &solid);
        return Skin { bar, card: None, over, beside: solid };
    }
    let tint = tints.solid(if t.dark { 0.22 } else { 0.985 }, if t.dark { 0.045 } else { 0.014 }) & 0xffffff;
    let least = if t.dark { 0xd2 } else { 0xd8 };
    let worst = worst(spots.iter().copied(), t.dark);
    let of = |alpha: u32| {
        let card = alpha << 24 | tint;
        Skin { bar: card, card: Some(card), over: on_cards(t.dark, &solid), beside: solid }
    };
    let ok = |s: &Skin| stands_out(t.text, over(s.bar, worst), t.dark) >= body && stands_out(if t.dark { 0xffffff } else { 0 }, s.hardest(&[worst], faint, t.dark), t.dark) >= words;
    (least..255).map(of).find(ok).unwrap_or_else(|| of(255))
}

impl Skin {
    /// Every ground words lie on, on a wallpaper whose colours are `spots`.
    /// `faint` are the colours that lie faintly behind words, and how much.
    pub fn grounds(&self, spots: &[u32], faint: &[(u32, f64)]) -> Vec<u32> {
        let mut out = vec![];
        let mut all = |s: &Surfaces, under: &[u32]| {
            for u in under {
                out.push(*u);
                out.extend([s.chat, s.sidebar, s.rail, s.panel, s.input, s.hover, s.hover_strong, s.selected, s.chip].map(|c| over(c, *u)));
                // Code and a chip in a card.
                out.extend([s.rail, s.chip, s.hover_strong].map(|c| over(c, over(s.sidebar, *u))));
                out.extend(faint.iter().map(|(c, share)| over(s.wash.of(*c, *share), *u)));
            }
        };
        let bars: Vec<u32> = spots.iter().map(|s| over(self.bar, *s)).collect();
        match self.card {
            Some(c) => all(&self.over, &spots.iter().map(|s| over(c, *s)).collect::<Vec<_>>()),
            None => all(&self.over, spots),
        }
        all(&self.over, &bars);
        all(&self.beside, &[self.beside.chat & 0xffffff, self.beside.sidebar & 0xffffff]);
        out
    }

    /// The hardest of them, and a little further: a photo has colours
    /// between those looked at, and a screen rounds.
    pub fn hardest(&self, spots: &[u32], faint: &[(u32, f64)], dark: bool) -> u32 {
        let by = if dark { 3 } else { -3 };
        packed(channels(worst(self.grounds(spots, faint), dark)).map(|v| v + by))
    }
}

/// The hardest of `of` to read on.
pub fn worst(of: impl IntoIterator<Item = u32>, dark: bool) -> u32 {
    let far = |c: &u32| if dark { luminance(*c) } else { -luminance(*c) };
    of.into_iter().max_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(if dark { 0 } else { 0xffffff })
}
