//! What a chat looks like with its colour and wallpaper on, in the theme
//! that's on: how much of the wallpaper shows and what colour the words on
//! it are, so they're readable everywhere on it (docs/design/chat-colours.md).
//!
//! There are no bubbles here, so the messages' words lie on the wallpaper
//! itself, whose colours are made as deep (or pale) as its own text needs
//! (deep.rs); or, where the person wants it as it is, on cards over it. The
//! quieter inks then move towards white or black until they're readable
//! there too.

use super::deep::{along, deep_in_photo, deep_ramp, furthest, Depth};
use super::oklch::{self, Lch};
use super::palette::Ramp;
use super::photo::Reach;
use super::skin::{skin, worst, Skin};
use serde::{Deserialize, Serialize};

/// WCAG's 4.5:1 for words, and 3:1 for marks.
pub const WORDS: f64 = 4.5;
pub const MARKS: f64 = 3.0;
/// What a message's own text keeps on a wallpaper: AAA's 7:1.
pub const BODY: f64 = 7.0;
/// With the system's higher contrast on.
const HIGH: (f64, f64, f64) = (7.0, 4.5, 10.0);
/// A wallpaper that's shown as it is still has this much black over it in
/// a dark theme: white sand at night is a lamp.
const DIM: f64 = 0.12;
/// A photo's decoders differ by a level or two, and so do blends.
const SLACK: i32 = 4;
/// How much of the accent a mention of us is on (theme.rs, theme.dart).
const PILL: f64 = 0.6;

/// The theme's own colours that a chat's words and washes are in
/// (0xRRGGBB), by the desktop's names (theme.rs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Theme {
    pub dark: bool,
    /// The system asks for more contrast.
    #[serde(default)]
    pub high: bool,
    /// The message pane.
    pub chat: u32,
    /// A message under the pointer.
    pub hover: u32,
    /// The tints of a message that mentions us, and of one jumped to.
    pub mention_bar: u32,
    pub accent: u32,
    pub text: u32,
    pub text_strong: u32,
    pub muted: u32,
    pub faint: u32,
    pub link: u32,
    /// On a mention's pill.
    pub mention_text: u32,
    pub danger_text: u32,
    pub green: u32,
    pub warning: u32,
    /// The dot of what's unread.
    pub unread: u32,
    pub border: u32,
    pub spoiler: u32,
}

/// The wallpaper as it's painted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Paper {
    /// Its colours, as deep as they have to be.
    Colors { ramp: Ramp },
    /// The photo `id` (`Client::wallpaper`), as deep as `depth` says or as
    /// it is, with `scrim` (0xAARRGGBB) over it. `behind` shows until it's
    /// read.
    Photo { id: String, blur: bool, depth: Option<Depth>, scrim: u32, behind: u32 },
}

/// The colours for what lies on the wallpaper itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Inks {
    pub text: u32,
    pub text_strong: u32,
    pub muted: u32,
    pub faint: u32,
    pub link: u32,
    pub mention_text: u32,
    pub danger_text: u32,
    pub green: u32,
    pub warning: u32,
    pub unread: u32,
    /// Lines: a quote's elbow, a divider.
    pub line: u32,
    pub spoiler: u32,
}

/// What's ours, in the chat's colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mine {
    /// Our name over our messages, where no role colours it.
    pub name: u32,
    /// The Send button, with white on it.
    pub send: Ramp,
}

/// The spot that's hardest to read on, and how much words need there: what
/// a role's colour is held to ([`readable`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ground {
    pub worst: u32,
    pub dark: bool,
    pub high: bool,
}

/// A chat's look. With nothing chosen every part is `None`, and the chat
/// is the theme's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub paper: Option<Paper>,
    pub inks: Option<Inks>,
    pub ground: Option<Ground>,
    pub mine: Option<Mine>,
    pub skin: Option<Skin>,
}

/// What [`look`] is worked out from: what holds in this chat, resolved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worn {
    pub color: Option<Ramp>,
    pub paper: Option<WornPaper>,
    /// Its colours are made deep, and words lie right on them (page.rs's
    /// switch, Signal's "Dark mode dims wallpaper"); else words are on
    /// cards.
    pub dim: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WornPaper {
    Colors(Ramp),
    /// `tint` is the colour that's the most of it.
    Photo { id: String, blur: bool, reach: Reach, tint: u32 },
}

pub fn channels(c: u32) -> [i32; 3] {
    [(c >> 16 & 0xff) as i32, (c >> 8 & 0xff) as i32, (c & 0xff) as i32]
}

pub fn packed(c: [i32; 3]) -> u32 {
    c.iter().fold(0, |out, v| out << 8 | (*v).clamp(0, 255) as u32)
}

/// `share` of the way from `a` to `b` (0 to 1), as a screen blends them.
pub fn mix(a: u32, b: u32, share: f64) -> u32 {
    let (a, b) = (channels(a), channels(b));
    packed([0, 1, 2].map(|i| (a[i] as f64 + (b[i] - a[i]) as f64 * share).round() as i32))
}

pub fn luminance(c: u32) -> f64 {
    oklch::bright(oklch::linear(c))
}

/// WCAG 2's contrast ratio.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// How far `ink` stands out from `ground` the right way: lighter in a dark
/// theme, darker in a light one. Below 1 it's on the wrong side.
pub(super) fn stands_out(ink: u32, ground: u32, dark: bool) -> f64 {
    let (i, g) = (luminance(ink) + 0.05, luminance(ground) + 0.05);
    if dark { i / g } else { g / i }
}

fn pushed(ink: u32, ground: u32, dark: bool, need: f64) -> u32 {
    let end = if dark { 0xffffff } else { 0x000000 };
    // The first step that's enough: mixing towards the end only ever
    // makes it stand out more.
    let (mut lo, mut hi) = (0u32, 255u32);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if stands_out(mix(ink, end, mid as f64 / 255.0), ground, dark) >= need {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    mix(ink, end, lo as f64 / 255.0)
}

/// Lighter (darker, in a light theme) until it stands out, and as
/// colourful as it was: mixed with white, a colour is soon a grey.
fn lifted(ink: u32, ground: u32, dark: bool, need: f64) -> u32 {
    let ok = |c: u32| stands_out(c, ground, dark) >= need;
    if ok(ink) {
        return ink;
    }
    let was = Lch::of(ink);
    let at = |l: f64| Lch { l, ..was }.rgb();
    let (mut near, mut far) = (was.l, if dark { 1.0 } else { 0.0 });
    for _ in 0..14 {
        let mid = (near + far) / 2.0;
        if ok(at(mid)) {
            far = mid;
        } else {
            near = mid;
        }
    }
    at(far)
}

/// `ink` as it is if words in it are readable on `ground`, else made
/// lighter (or darker, in a light theme) until they are.
pub fn readable(ink: u32, ground: Ground) -> u32 {
    lifted(ink, ground.worst, ground.dark, if ground.high { HIGH.0 } else { WORDS })
}

/// [`readable`], of a mark, which needs less than words do: a service's
/// logo keeps its own colour wherever it stands out.
pub fn mark_ink(ink: u32, ground: Ground) -> u32 {
    lifted(ink, ground.worst, ground.dark, if ground.high { HIGH.1 } else { MARKS })
}

/// White is on it: dark enough for a mark.
fn under_white(c: u32) -> u32 {
    pushed(c, 0xffffff, false, MARKS)
}

/// A button's colour on a wallpaper's own: not lost in it.
fn button(c: u32, dark: bool) -> u32 {
    let was = Lch::of(c);
    let l = if dark { was.l.max(0.56) } else { was.l.min(0.6) };
    under_white(Lch { l, ..was }.rgb())
}

/// The Send button in a chat with a wallpaper, in the colour `c`.
pub fn send(c: Ramp, dark: bool) -> Ramp {
    c.map(|c| button(c, dark))
}

/// The extremes of a photo as it is, each of red, green and blue on its
/// own: no spot is worse than one of them.
fn reaches(r: &Reach) -> [u32; 2] {
    [packed(channels(r.lo).map(|v| v - SLACK)), packed(channels(r.hi).map(|v| v + SLACK))]
}

pub fn look(worn: &Worn, t: &Theme) -> Look {
    let (words, marks, body) = if t.high { HIGH } else { (WORDS, MARKS, BODY) };
    let Some(wall) = &worn.paper else { return Look { mine: worn.color.map(|c| plain_mine(c, t, words)), ..Look::default() } };
    let depth = worn.dim.then(|| Depth::for_text(t.text, t.dark, body));
    let (veil, share) = (0x000000, if t.dark { DIM } else { 0.0 });
    let dimmed = |c: u32| mix(c, veil, share);
    // As it's painted, what of it words may lie on, and the colour
    // everything round it is a tint of.
    let (paper, spots, mid, hue): (Paper, Vec<u32>, u32, u32) = match wall {
        WornPaper::Colors(r) => {
            let ramp = depth.map_or_else(|| r.map(dimmed), |d| deep_ramp(*r, d));
            (Paper::Colors { ramp }, along(ramp).collect(), mix(ramp.from, ramp.to, 0.5), if Lch::of(r.to).c < 0.02 { r.from } else { r.to })
        }
        WornPaper::Photo { id, blur, reach, tint } => {
            let (spots, behind) = match depth {
                Some(d) => (furthest(d), deep_in_photo(reach.mean, d)),
                None => (reaches(reach).map(dimmed).into(), dimmed(reach.mean)),
            };
            let scrim = if depth.is_some() { 0 } else { ((share * 255.0).round() as u32) << 24 | veil };
            // It's dusk in the photo, so in what's round it too.
            let tint = depth.filter(|d| d.dark).map_or(*tint, |d| deep_in_photo(*tint, d));
            (Paper::Photo { id: id.clone(), blur: *blur, depth, scrim, behind }, spots, behind, tint)
        }
    };
    // How faintly the theme's colours lie behind words, at the most
    // (theme.rs, theme.dart): a mention's row, a reaction of ours, a
    // spoiler that's shown.
    let faint = [(t.mention_bar, 0.15), (t.accent, 0.25), (if t.dark { 0xffffff } else { 0 }, 0.1)];
    let skin = skin(t, hue, (&spots, mid), depth.is_none(), &faint, (body, words));
    let ground = Ground { worst: skin.hardest(&spots, &faint, t.dark), dark: t.dark, high: t.high };
    let ink = |c: u32| lifted(c, ground.worst, t.dark, words);
    let mark = |c: u32| lifted(c, ground.worst, t.dark, marks);
    // The quiet ones take a little of its colour, as they do when they're
    // faded on it.
    let tone = Lch::of(skin.beside.chat & 0xffffff);
    let quiet = |c: u32| ink(Lch { c: (tone.c * 0.35).min(0.025), h: tone.h, ..Lch::of(c) }.rgb());
    let inks = Inks {
        text: ink(t.text),
        text_strong: ink(t.text_strong),
        muted: quiet(t.muted),
        faint: quiet(t.faint),
        link: ink(t.link),
        // On its pill, the strongest wash there is.
        mention_text: lifted(t.mention_text, skin.hardest(&spots, &[(t.accent, PILL)], t.dark), t.dark, words),
        danger_text: ink(t.danger_text),
        green: ink(t.green),
        warning: ink(t.warning),
        unread: mark(t.unread),
        line: mark(t.border),
        spoiler: mark(t.spoiler),
    };
    let mine = worn.color.map(|c| Mine { name: ink(c.one()), send: send(c, t.dark) });
    Look { paper: Some(paper), inks: Some(inks), ground: Some(ground), mine, skin: Some(skin) }
}

/// The theme's own pane, with or without a message that's hovered, jumped
/// to or mentions us: for [`mark_ink`] where there's no wallpaper.
pub fn plain_ground(t: &Theme) -> Ground {
    Ground { worst: worst([t.chat, t.hover, mix(t.chat, t.mention_bar, 0.15), mix(t.chat, t.accent, 0.2)], t.dark), dark: t.dark, high: t.high }
}

/// What's ours on it.
fn plain_mine(c: Ramp, t: &Theme, words: f64) -> Mine {
    Mine { name: pushed(c.one(), plain_ground(t).worst, t.dark, words), send: plain_send(c) }
}

pub(super) fn plain_send(c: Ramp) -> Ramp {
    c.map(under_white)
}

#[cfg(test)]
#[path = "ink_tests.rs"]
pub(crate) mod tests;
