//! What a chat looks like with its colour and wallpaper on, in the theme
//! that's on: how much of the wallpaper shows and what colour the words on
//! it are, so they're readable everywhere on it (docs/design/chat-colours.md).
//!
//! There are no bubbles here, so the messages' words lie on the wallpaper
//! itself. A dark theme puts black over it and a light one white, just as
//! much as its own text needs at the wallpaper's worst spot; the quieter
//! inks then move towards white or black until they're readable there too.

use super::palette::Ramp;
use super::photo::Reach;
use serde::{Deserialize, Serialize};

/// WCAG's 4.5:1 for words, and 3:1 for marks.
pub const WORDS: f64 = 4.5;
pub const MARKS: f64 = 3.0;
/// What a message's own text keeps on a wallpaper: AAA's 7:1.
pub const BODY: f64 = 7.0;
/// With the system's higher contrast on.
const HIGH: (f64, f64, f64) = (7.0, 4.5, 10.0);
/// Signal's "Dark mode dims wallpaper": this much black.
const DIM: f64 = 0.2;
/// A photo's decoders differ by a level or two, and so do blends.
const SLACK: i32 = 4;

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
    pub danger_text: u32,
    pub green: u32,
    pub warning: u32,
    pub border: u32,
    pub spoiler: u32,
}

/// The wallpaper as it's painted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Paper {
    /// Its colours, the scrim already in them.
    Colors { ramp: Ramp },
    /// The photo `id` (`Client::wallpaper`), filling the chat, with
    /// `scrim` (0xAARRGGBB) over it. `behind` shows until it's read.
    Photo { id: String, blur: bool, scrim: u32, behind: u32 },
}

/// The colours for what lies on the wallpaper itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Inks {
    pub text: u32,
    pub text_strong: u32,
    pub muted: u32,
    pub faint: u32,
    pub link: u32,
    pub danger_text: u32,
    pub green: u32,
    pub warning: u32,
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
}

/// What [`look`] is worked out from: what holds in this chat, resolved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worn {
    pub color: Option<Ramp>,
    pub paper: Option<WornPaper>,
    /// "Dark mode dims wallpaper".
    pub dim: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WornPaper {
    Colors(Ramp),
    Photo { id: String, blur: bool, reach: Reach },
}

fn channels(c: u32) -> [i32; 3] {
    [(c >> 16 & 0xff) as i32, (c >> 8 & 0xff) as i32, (c & 0xff) as i32]
}

fn packed(c: [i32; 3]) -> u32 {
    c.iter().fold(0, |out, v| out << 8 | (*v).clamp(0, 255) as u32)
}

/// `share` of the way from `a` to `b` (0 to 1), as a screen blends them.
pub fn mix(a: u32, b: u32, share: f64) -> u32 {
    let (a, b) = (channels(a), channels(b));
    packed([0, 1, 2].map(|i| (a[i] as f64 + (b[i] - a[i]) as f64 * share).round() as i32))
}

pub fn luminance(c: u32) -> f64 {
    let [r, g, b] = channels(c).map(|v| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG 2's contrast ratio.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// How far `ink` stands out from `ground` the right way: lighter in a dark
/// theme, darker in a light one. Below 1 it's on the wrong side.
fn stands_out(ink: u32, ground: u32, dark: bool) -> f64 {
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

/// `ink` as it is if words in it are readable on `ground`, else moved
/// towards white (or black, in a light theme) until they are.
pub fn readable(ink: u32, ground: Ground) -> u32 {
    pushed(ink, ground.worst, ground.dark, if ground.high { HIGH.0 } else { WORDS })
}

/// White is on it: dark enough for a mark.
fn under_white(c: u32) -> u32 {
    pushed(c, 0xffffff, false, MARKS)
}

/// The least of `veil` over `worst` (0 to 255) that `text` needs.
fn scrim(text: u32, worst: u32, veil: u32, dark: bool, need: f64) -> u32 {
    (0..=255).find(|a| stands_out(text, mix(worst, veil, *a as f64 / 255.0), dark) >= need).unwrap_or(255)
}

pub fn look(worn: &Worn, t: &Theme) -> Look {
    let (words, marks, body) = if t.high { HIGH } else { (WORDS, MARKS, BODY) };
    let veil = if t.dark { 0x000000 } else { 0xffffff };
    // The brightest its red, green and blue get in a dark theme, the
    // darkest in a light one, each on its own: no spot is worse than that,
    // and between a gradient's ends none is outside them.
    let worst = worn.paper.as_ref().map(|p| {
        let (lo, hi) = match p {
            WornPaper::Colors(r) => (packed(least(r.from, r.to)), packed(most(r.from, r.to))),
            WornPaper::Photo { reach, .. } => (packed(channels(reach.lo).map(|v| v - SLACK)), packed(channels(reach.hi).map(|v| v + SLACK))),
        };
        if t.dark { hi } else { lo }
    });
    let mut cover = worst.map_or(0, |w| scrim(t.text, w, veil, t.dark, body));
    if t.dark && worn.dim {
        cover = 255 - ((255 - cover) as f64 * (1.0 - DIM)).round() as u32;
    }
    let share = cover as f64 / 255.0;
    let paper = worn.paper.as_ref().map(|p| match p {
        WornPaper::Colors(r) => Paper::Colors { ramp: r.map(|c| mix(c, veil, share)) },
        WornPaper::Photo { id, blur, reach } => Paper::Photo { id: id.clone(), blur: *blur, scrim: cover << 24 | veil, behind: mix(reach.mean, veil, share) },
    });
    // The same words lie on a message that's hovered, jumped to or
    // mentions us. Those washes are over the theme's own pane, not over
    // the wallpaper (docs/design/chat-colours.md, Washes).
    let grounds = [t.chat, t.hover, mix(t.chat, t.mention_bar, 0.15), mix(t.chat, t.accent, 0.2)];
    let key = |c: &u32| luminance(*c);
    let worst = grounds.into_iter().chain(worst.map(|w| mix(w, veil, share))).max_by(|a, b| {
        let by = key(a).total_cmp(&key(b));
        if t.dark { by } else { by.reverse() }
    });
    let ground = Ground { worst: worst.expect("the theme's own"), dark: t.dark, high: t.high };
    let ink = |c: u32| pushed(c, ground.worst, t.dark, words);
    let mark = |c: u32| pushed(c, ground.worst, t.dark, marks);
    let inks = paper.is_some().then(|| Inks {
        text: ink(t.text),
        text_strong: ink(t.text_strong),
        muted: ink(t.muted),
        faint: ink(t.faint),
        link: ink(t.link),
        danger_text: ink(t.danger_text),
        green: ink(t.green),
        warning: ink(t.warning),
        line: mark(t.border),
        spoiler: mark(t.spoiler),
    });
    let mine = worn.color.map(|c| Mine { name: ink(c.one()), send: c.map(under_white) });
    Look { ground: paper.is_some().then_some(ground), paper, inks, mine }
}

fn least(a: u32, b: u32) -> [i32; 3] {
    let (a, b) = (channels(a), channels(b));
    [0, 1, 2].map(|i| a[i].min(b[i]))
}

fn most(a: u32, b: u32) -> [i32; 3] {
    let (a, b) = (channels(a), channels(b));
    [0, 1, 2].map(|i| a[i].max(b[i]))
}

#[cfg(test)]
#[path = "ink_tests.rs"]
pub(crate) mod tests;
