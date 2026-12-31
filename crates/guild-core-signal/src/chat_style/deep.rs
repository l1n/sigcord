//! A wallpaper's colours as deep as words on them need, or as pale in a
//! light theme (docs/design/chat-colours.md, Deep colour): each on its own,
//! its hue kept and as colourful as a screen can be there. A photo's go
//! towards one dark blue instead, or salmon would be rust: pixel by pixel,
//! once, into a copy of its own.

use super::ink::{contrast, luminance, mix};
use super::oklch::{bright, from_linear, linear, packed, to_linear, Lch};
use super::palette::Ramp;
use image::RgbImage;
use serde::{Deserialize, Serialize};

/// No brighter than this grey anywhere in a dark theme, no darker in a
/// light one: then the text it's for is readable on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Depth {
    pub dark: bool,
    pub grey: u8,
}

/// Which way of making a photo deep this is: one more when it changes, and
/// the copies made the old way are made again.
const RULE: u8 = 2;
/// As colourful as a colour is made: a screen's reddest looks like an alarm.
const MOST: f64 = 0.19;
/// A photo's decoders differ by a level or two, and so do blends.
const SLACK: u8 = 3;
/// What lies over a photo in a dark theme, and how much more colourful it
/// is under it: the mock-up's, which was chosen. The deeper the photo has
/// to be, the darker the veil: `l` is at the most, else `OF_LIMIT` of the
/// limit's.
const VEIL: Lch = Lch { l: 0.2, c: 0.055, h: 280.0 };
const OF_LIMIT: f64 = 0.46;
const FULLER: f64 = 1.35;
/// The veil lets white be this much too bright, and what's brighter than
/// `KNEE` of the limit gets more of it: one that did for white would leave
/// little of the rest.
const PAST: f64 = 1.5;
const KNEE: f64 = 0.6;

impl Depth {
    /// The furthest `text` still has `need` to 1 on.
    pub fn for_text(text: u32, dark: bool, need: f64) -> Depth {
        let ok = |g: &u8| contrast(text, *g as u32 * 0x010101) >= need;
        let grey = if dark { (0..=255u8).take_while(ok).last().unwrap_or(0) } else { (0..=255u8).rev().take_while(ok).last().unwrap_or(255) };
        Depth { dark, grey }
    }

    fn limit(self) -> f64 {
        luminance(self.grey as u32 * 0x010101)
    }

    pub fn holds(self, c: u32) -> bool {
        self.fits(luminance(c))
    }

    fn fits(self, y: f64) -> bool {
        if self.dark {
            y <= self.limit()
        } else {
            y >= self.limit()
        }
    }

    /// A little further than needed, by grey levels.
    pub fn tighter(self, by: u8) -> Depth {
        let grey = if self.dark { self.grey.saturating_sub(by) } else { self.grey.saturating_add(by) };
        Depth { grey, ..self }
    }

    /// By how many grey levels a picture's worst pixel misses it.
    pub fn over(self, rgb: &RgbImage) -> u8 {
        let ys = rgb.pixels().map(|p| luminance(u32::from_be_bytes([0, p.0[0], p.0[1], p.0[2]])));
        let far = if self.dark { ys.fold(0.0, f64::max) } else { ys.fold(1.0, f64::min) };
        let grey = from_linear(far) * 255.0;
        // `as` stops at 0.
        (if self.dark { (grey - 0.01).ceil() - self.grey as f64 } else { self.grey as f64 - (grey + 0.01).floor() }) as u8
    }

    /// Its name in the store (store.rs), with the rule's.
    pub fn key(self) -> String {
        format!("{}{}.{RULE}", self.side(), self.grey)
    }

    pub fn side(self) -> &'static str {
        if self.dark { "dark" } else { "light" }
    }
}

/// Dark yellow is olive: towards amber. What's redder than that and green
/// stay.
fn warm(h: f64) -> f64 {
    const AMBER: f64 = 62.0;
    const YELLOW: f64 = 112.0;
    const GREEN: f64 = 142.0;
    let least = AMBER + (YELLOW - AMBER) * 0.16;
    match h {
        h if h <= AMBER || h >= GREEN => h,
        h if h <= YELLOW => AMBER + (h - AMBER) * 0.16,
        h => least + (h - YELLOW) * (GREEN - least) / (GREEN - YELLOW),
    }
}

/// `c`, as far from its own lightness as it has to be.
pub fn deep(c: u32, d: Depth) -> u32 {
    let was = Lch::of(c);
    // A grey stays one.
    let to = Lch { c: (was.c * 1.15).min(MOST.max(was.c)), h: if d.dark { warm(was.h) } else { was.h }, ..was };
    if d.holds(c) {
        return c;
    }
    let (mut near, mut far) = (was.l, if d.dark { 0.0 } else { 1.0 });
    for _ in 0..14 {
        let mid = (near + far) / 2.0;
        if d.holds(Lch { l: mid, ..to }.rgb()) {
            far = mid;
        } else {
            near = mid;
        }
    }
    Lch { l: far, ..to }.rgb()
}

/// Both ends of a gradient, and everything between them.
pub fn deep_ramp(r: Ramp, d: Depth) -> Ramp {
    for by in 0..=255 {
        let out = r.map(|c| deep(c, d.tighter(by)));
        if along(out).all(|c| d.holds(c)) {
            return out;
        }
    }
    r.map(|_| if d.dark { 0 } else { 0xffffff })
}

/// The colours a gradient goes through.
pub fn along(r: Ramp) -> impl Iterator<Item = u32> {
    (0..=64).map(move |i| mix(r.from, r.to, i as f64 / 64.0))
}

/// How a photo's colours are made as deep as `depth`.
struct Photo {
    depth: Depth,
    /// In a dark theme: what's over it and how much of that, and how
    /// bright white is then. Nothing is brighter.
    veil: Lch,
    share: f64,
    white: f64,
}

/// `share` of `veil` over a colour, as a screen blends them, and fuller.
fn veiled(rgb: [f64; 3], veil: Lch, share: f64) -> [f64; 3] {
    let veil = veil.to_linear().map(from_linear);
    let v: [f64; 3] = std::array::from_fn(|i| from_linear(rgb[i]) * (1.0 - share) + veil[i] * share);
    // As CSS's saturate() does it.
    let grey = 0.213 * v[0] + 0.715 * v[1] + 0.072 * v[2];
    v.map(|v| to_linear((grey + (v - grey) * FULLER).clamp(0.0, 1.0)))
}

impl Photo {
    fn new(depth: Depth) -> Photo {
        let veil = Lch { l: VEIL.l.min(Lch::of_linear([depth.limit(); 3]).l * OF_LIMIT), ..VEIL };
        let white = |share: f64| bright(veiled([1.0; 3], veil, share));
        let (mut less, mut share) = (0.0, 1.0);
        for _ in 0..14 {
            let mid = (less + share) / 2.0;
            if white(mid) <= depth.limit() * PAST {
                share = mid;
            } else {
                less = mid;
            }
        }
        Photo { depth, veil, share, white: white(share) }
    }

    fn color(&self, rgb: [f64; 3]) -> [f64; 3] {
        if self.depth.dark {
            self.dusk(rgb)
        } else {
            self.day(rgb)
        }
    }

    fn dusk(&self, rgb: [f64; 3]) -> [f64; 3] {
        let out = veiled(rgb, self.veil, self.share);
        let (y, limit) = (bright(out), self.depth.limit());
        let knee = limit * KNEE;
        if y <= knee {
            return out;
        }
        // From the knee, where it changes nothing, to white, which comes
        // out right at the limit: a cloud keeps its shape.
        let (over, all, room) = ((y - knee).min(self.white - knee), self.white - knee, limit - knee);
        let to = (knee + over / (1.0 + over * (1.0 / room - 1.0 / all).max(0.0))).min(limit);
        // By more of the veil, not by less light: snow that's no brighter
        // than its shadows, and less blue, looks olive.
        let (mut less, mut share) = (self.share, 1.0);
        for _ in 0..12 {
            let mid = (less + share) / 2.0;
            if bright(veiled(rgb, self.veil, mid)) <= to {
                share = mid;
            } else {
                less = mid;
            }
        }
        veiled(rgb, self.veil, share)
    }

    /// Its light is pressed together over the limit, not cut off there: a
    /// highlight keeps most of its own, and a shadow its shape.
    fn day(&self, rgb: [f64; 3]) -> [f64; 3] {
        let limit = self.depth.limit();
        let was = Lch::of_linear(rgb);
        let (dark, room) = ((1.0 - was.l).clamp(0.0, 1.0), 1.0 - Lch::of_linear([limit; 3]).l);
        let l = 1.0 - (room * (0.38 * dark + 0.62 * (1.0 - (1.0 - dark).powf(2.2)))).min(1.0 - was.l);
        // As colourful, up to a point: a face twice as colourful as it was
        // is an odd one.
        let c = was.c * ((1.0 - l) / (1.0 - was.l).max(0.001)).powf(0.42);
        let out = Lch { l, c, h: was.h }.to_linear();
        // Blue looks darker than it's bright, yellow the other way: in light,
        // exactly.
        let y = bright(out);
        if y >= limit {
            out
        } else {
            out.map(|v| v + (1.0 - v) * (limit - y) / (1.0 - y))
        }
    }
}

/// The hardest colours a photo that's so deep may have in it: the purest,
/// all the way round. What's between them is no harder.
pub fn furthest(d: Depth) -> Vec<u32> {
    const ROUND: [u32; 7] = [0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000];
    let end = if d.dark { 0xffffff } else { 0 };
    let pure = ROUND.windows(2).flat_map(|w| (0..8).map(|i| mix(w[0], w[1], i as f64 / 8.0)));
    pure.chain([end]).map(|c| deep(c, d)).chain([0xffffff ^ end]).collect()
}

/// As a photo's pixel of this colour comes out.
pub fn deep_in_photo(c: u32, d: Depth) -> u32 {
    packed(Photo::new(d.tighter(SLACK)).color(linear(c)))
}

/// A photo as deep as `d`, pixel by pixel. The rule is worked out for a
/// grid of colours and read between them: a photo has millions of pixels.
pub fn deepen(rgb: &mut RgbImage, d: Depth) {
    const N: usize = 33;
    let rule = Photo::new(d.tighter(SLACK));
    let at = |i: usize| to_linear(i as f64 / (N - 1) as f64);
    let mut grid = Vec::with_capacity(N * N * N);
    for r in 0..N {
        for g in 0..N {
            for b in 0..N {
                let c = packed(rule.color([at(r), at(g), at(b)]));
                grid.push([16, 8, 0].map(|s| (c >> s & 0xff) as i32));
            }
        }
    }
    // Where a level lies in the grid: the cell, and how far into it (of 256).
    let place: Vec<(usize, i32)> = (0..256usize)
        .map(|v| {
            let x = v * (N - 1) * 256 / 255;
            (x / 256, (x % 256) as i32)
        })
        .collect();
    let step = [N * N, N, 1];
    for p in rgb.pixels_mut() {
        let on: [(usize, i32); 3] = p.0.map(|v| place[v as usize]);
        // Along the cell's edges, the furthest in first (tetrahedra): four
        // corners instead of eight.
        let mut order = [0usize, 1, 2];
        order.sort_unstable_by_key(|i| -on[*i].1);
        let mut i: usize = (0..3).map(|k| on[k].0 * step[k]).sum();
        let mut sum = grid[i].map(|v| v * (256 - on[order[0]].1));
        for (n, k) in order.iter().enumerate() {
            let in_ = on[*k].1;
            if in_ == 0 {
                break;
            }
            i += step[*k];
            let share = in_ - order.get(n + 1).map_or(0, |k| on[*k].1);
            for (s, v) in sum.iter_mut().zip(grid[i]) {
                *s += v * share;
            }
        }
        p.0 = sum.map(|v| ((v + 128) >> 8).clamp(0, 255) as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::super::palette::WALLPAPERS;
    use super::*;

    /// As the themes ask for, and a deeper and a paler one.
    const DEPTHS: [Depth; 5] = [Depth { dark: true, grey: 82 }, Depth { dark: true, grey: 64 }, Depth { dark: true, grey: 40 }, Depth { dark: false, grey: 187 }, Depth { dark: false, grey: 225 }];

    fn apart(a: f64, b: f64) -> f64 {
        let d = (a - b).abs() % 360.0;
        d.min(360.0 - d)
    }

    /// Text is readable all along every gradient, and nothing is deeper
    /// than it has to be for that.
    #[test]
    fn a_wallpaper_is_just_deep_enough_all_along() {
        for (p, _) in &WALLPAPERS {
            for d in DEPTHS {
                let r = deep_ramp(p.ramp, d);
                assert!(along(r).all(|c| d.holds(c)), "{} {d:?}: {r:x?}", p.id);
                let nearest = along(r).map(luminance).map(|y| (y - d.limit()).abs()).fold(1.0, f64::min);
                assert!(r == p.ramp || nearest < d.limit() * 0.07, "{} {d:?}: {r:x?}", p.id);
            }
        }
    }

    /// Its hue stays, and it's no mud: under a black veil as deep, it had
    /// less colour.
    #[test]
    fn a_colour_stays_that_colour() {
        let d = DEPTHS[0];
        for (p, _) in &WALLPAPERS {
            for c in [p.ramp.from, p.ramp.to] {
                let (was, now) = (Lch::of(c), Lch::of(deep(c, d)));
                if was.c < 0.03 {
                    assert!(now.c < 0.05, "{} is about grey: {now:?}", p.id);
                    continue;
                }
                assert!(apart(was.h, now.h) < 3.0 || (62.0..142.0).contains(&was.h), "{}: {was:?} {now:?}", p.id);
                let veiled = (0..=255).map(|a| mix(c, 0, a as f64 / 255.0)).find(|c| d.holds(*c)).unwrap();
                assert!(now.c >= Lch::of(veiled).c * 0.98, "{}: {now:?}, under a veil {:?}", p.id, Lch::of(veiled));
            }
        }
        // Yellow is amber in the dark, not olive; by day it's yellow.
        let amber = Lch::of(deep(0xF3DC47, d));
        assert!((60.0..75.0).contains(&amber.h) && amber.c > 0.08, "{amber:?}");
        assert!(apart(Lch::of(deep(0x8a7a10, DEPTHS[3])).h, Lch::of(0x8a7a10).h) < 3.0);
        // And no hue jumps past its neighbour on the way there.
        for h in 0..720 {
            let (a, b) = (h as f64 / 2.0, h as f64 / 2.0 + 0.5);
            let step = warm(b) - warm(a);
            assert!((0.0..=1.7).contains(&step), "{a}: {step}");
        }
    }

    #[test]
    fn whats_deep_enough_stays_as_it_is() {
        assert_eq!(deep(0x101030, DEPTHS[0]), 0x101030);
        assert_eq!(deep(0xf4f8ff, DEPTHS[3]), 0xf4f8ff);
        assert_eq!(Depth::for_text(0xffffff, true, 7.0).grey, 89);
        assert_eq!(Depth::for_text(0x000000, false, 7.0).grey, 149);
    }

    /// Between the grid's colours the rule is read, not worked out: as good.
    #[test]
    fn a_photos_pixels_are_the_rules_own() {
        let mut n = 7u32;
        let mut img = RgbImage::from_fn(120, 120, |_, _| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8])
        });
        let was = img.clone();
        for d in DEPTHS {
            img.clone_from(&was);
            deepen(&mut img, d);
            assert_eq!(d.over(&img), 0, "{d:?}");
            let word = |p: &image::Rgb<u8>| u32::from_be_bytes([0, p.0[0], p.0[1], p.0[2]]);
            let mut off: Vec<i32> = was.pixels().zip(img.pixels()).map(|(a, b)| {
                let (a, b) = (deep_in_photo(word(a), d), word(b));
                [16, 8, 0].map(|s| (a >> s & 0xff) as i32 - (b >> s & 0xff) as i32).into_iter().map(i32::abs).max().unwrap()
            }).collect();
            off.sort_unstable();
            assert!(off[off.len() / 2] <= 2 && off[off.len() * 99 / 100] <= 14, "{d:?}: {} {}", off[off.len() / 2], off[off.len() * 99 / 100]);
        }
    }

    /// The mock-up's photo in the dark comes out as the mock-up had it: dusk
    /// blue and mauve, not rust. Only its sun was too bright for words.
    #[test]
    fn a_photo_in_the_dark_is_the_one_that_was_chosen() {
        let d = DEPTHS[0];
        let word = |c: [f64; 3]| [16, 8, 0].map(|s| (packed(c) >> s & 0xff) as i32);
        for c in [0x3b5fa8, 0x9180a0, 0xe79a8d, 0xe8a489, 0x7d6a93, 0x4a4a78, 0x28446f, 0x1c2742] {
            // Its veil went from 62% at the top to 70%.
            let (want, now) = (word(veiled(linear(c), VEIL, 0.66)), word(linear(deep_in_photo(c, d))));
            assert!((0..3).all(|i| (want[i] - now[i]).abs() <= 8), "{c:06x}: {want:?} {now:?}");
        }
        assert!(!d.holds(packed(veiled(linear(0xfff3cf), VEIL, 0.66))));
        for sky in [0xe79a8d, 0xfa8072, 0xf4a08c] {
            let h = Lch::of(deep_in_photo(sky, d)).h;
            assert!(!(35.0..320.0).contains(&h), "{sky:06x} is rust: {h}");
        }
    }

    /// What's pressed together stays lavender, and in order.
    #[test]
    fn snow_and_the_moon_stay_blue() {
        let blue = |c: u32| (c & 0xff) as i32 - (c >> 16) as i32;
        for d in DEPTHS.into_iter().filter(|d| d.dark) {
            // Brightest first.
            let snow = [0xffffff, 0xf2f5fa, 0xe4eaf3, 0xd3dce8, 0xc2cedd, 0xb4c2d4].map(|c| deep_in_photo(c, d));
            assert!(snow.iter().all(|c| blue(*c) > 0), "{d:?}: {snow:06x?}");
            assert!(snow.windows(2).all(|w| luminance(w[0]) > luminance(w[1])), "{d:?}: {snow:06x?}");
        }
        // Made darker by less light it had 22, and looked olive.
        assert!(blue(deep_in_photo(0xffffff, DEPTHS[0])) >= 26);
    }

    /// Every photo's colour is as deep as it must be, known from white's
    /// alone: snow, salmon, yellow and neon.
    #[test]
    fn no_photo_is_brighter_than_white_comes_out() {
        for d in DEPTHS.into_iter().filter(|d| d.dark) {
            let white = deep_in_photo(0xffffff, d);
            assert!(d.holds(white) && !d.tighter(SLACK + 2).holds(white), "{d:?}: {white:06x}");
            for c in [0xfa8072, 0xffe135, 0xfff3cf, 0xffd59b, 0xffff00, 0xff00ff, 0x00ffff, 0xff0000, 0x00ff00, 0x0000ff, 0x87b5e8] {
                let c = luminance(deep_in_photo(c, d));
                assert!(c <= luminance(white) * 1.02, "{d:?} {c}");
            }
        }
    }

    /// A face, a sky, snow: no odd colours by day, and a cloud keeps its
    /// shape by day and night.
    #[test]
    fn a_photo_stays_natural() {
        for d in DEPTHS {
            // Skin, fair to dark, and lit.
            for c in [0xf3d3bd, 0xe0a88a, 0xb07a55, 0x7a4a30, 0x4a2c1c, 0xffe4d0, 0x87b5e8, 0x3f7fd0] {
                let (was, now) = (Lch::of(c), Lch::of(deep_in_photo(c, d)));
                assert!(now.c <= was.c.max(VEIL.c) * 1.05 && (d.dark || apart(was.h, now.h) < 24.0), "{d:?} {c:06x}: {was:?} {now:?}");
            }
            for grey in 0..=255u32 {
                let now = deep_in_photo(grey * 0x010101, d);
                assert!(Lch::of(now).c < if d.dark { 0.08 } else { 0.012 }, "{d:?} {grey}: {now:06x}");
                if grey > 0 {
                    assert!(luminance(now) >= luminance(deep_in_photo((grey - 1) * 0x010101, d)) * 0.995, "{d:?} {grey}");
                }
            }
            // Snow and a shadow in it are still two things, as far as there's
            // room for two.
            let room = contrast(d.grey as u32 * 0x010101, if d.dark { 0 } else { 0xffffff });
            assert!(contrast(deep_in_photo(0xffffff, d), deep_in_photo(0x606060, d)) > room.powf(0.3), "{d:?}");
        }
    }
}
