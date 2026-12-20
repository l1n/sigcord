//! The stories screens' arithmetic, apart from the drawing so it's tested
//! on its own: where the viewer goes next, how a text card's background and
//! colours come out, and how a caption is cut. Plain std, nothing of GPUI's.

/// Where the viewer is: a row (a person's or a group's stories, in the
/// order the list had them when the viewer opened) and a story in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Nav {
    /// Each row's length and where it starts (its oldest not yet viewed).
    rows: Vec<(usize, usize)>,
    pub row: usize,
    pub story: usize,
}

/// What a move did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nowhere to go back to: the same story, from its start.
    Stay,
    Moved,
    /// Past the last story of the last row: the viewer closes.
    Close,
}

impl Nav {
    /// At `story` of `row`; None if there's nothing to show.
    pub fn new(rows: Vec<(usize, usize)>, row: usize, story: usize) -> Option<Nav> {
        let mut n = Nav { rows, row, story };
        if n.row >= n.rows.len() {
            return None;
        }
        if n.len(n.row) == 0 {
            return match n.forward_row() {
                Step::Moved => Some(n),
                _ => None,
            };
        }
        n.story = n.story.min(n.len(n.row) - 1);
        Some(n)
    }

    fn len(&self, row: usize) -> usize {
        self.rows.get(row).map(|r| r.0).unwrap_or(0)
    }

    /// The next story: on in this row, else the next row with any, where
    /// it starts (as Signal does).
    pub fn next(&mut self) -> Step {
        if self.story + 1 < self.len(self.row) {
            self.story += 1;
            return Step::Moved;
        }
        self.forward_row()
    }

    fn forward_row(&mut self) -> Step {
        let Some(r) = (self.row + 1..self.rows.len()).find(|&r| self.len(r) > 0) else { return Step::Close };
        let (len, start) = self.rows[r];
        self.row = r;
        self.story = if start < len { start } else { 0 };
        Step::Moved
    }

    /// The story before: back in this row, else the last of the row
    /// before (the one just seen there); at the very first, stay.
    pub fn prev(&mut self) -> Step {
        if self.story > 0 {
            self.story -= 1;
            return Step::Moved;
        }
        match (0..self.row).rev().find(|&r| self.len(r) > 0) {
            Some(r) => {
                self.row = r;
                self.story = self.len(r) - 1;
                Step::Moved
            }
            None => Step::Stay,
        }
    }

    /// The rows' stories changed (one deleted, one expired, one came in):
    /// the same rows, in the same order, with their lengths now (0 for a
    /// row that's gone). Moved: the story shown is another one now.
    pub fn refresh(&mut self, rows: Vec<(usize, usize)>) -> Step {
        let before = (self.row, self.story);
        self.rows = rows;
        if self.len(self.row) == 0 {
            return self.forward_row();
        }
        self.story = self.story.min(self.len(self.row) - 1);
        if (self.row, self.story) == before {
            Step::Stay
        } else {
            Step::Moved
        }
    }

    /// The current row's length (its progress bars).
    pub fn row_len(&self) -> usize {
        self.len(self.row)
    }
}

/// A click on the card: its left fifth goes back, the rest on.
pub fn tap_back(x: f32, left: f32, width: f32) -> bool {
    width > 0. && x - left < width * 0.2
}

/// A press shorter than this is a click (it moves on); longer, it was a
/// hold, which only paused.
pub const TAP_MS: u128 = 250;

/// One progress bar's fill: those before the current one are full, those
/// after empty.
pub fn bar_fill(i: usize, current: usize, frac: f32) -> f32 {
    match i.cmp(&current) {
        std::cmp::Ordering::Less => 1.,
        std::cmp::Ordering::Equal => frac.clamp(0., 1.),
        std::cmp::Ordering::Greater => 0.,
    }
}

/// "1 reply", "3 replies"; none for none.
pub fn replies_label(n: u32) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 reply".into()),
        n => Some(format!("{n} replies")),
    }
}

/// A caption longer than this is cut, with "...Read more" (Signal's 200).
pub const CAPTION_CUT: usize = 200;

/// The caption as shown: cut at [`CAPTION_CUT`] characters unless opened
/// out, and whether there's more.
pub fn cut_caption(text: &str, expanded: bool) -> (String, bool) {
    let text = text.trim();
    if expanded || text.chars().count() <= CAPTION_CUT {
        return (text.to_string(), false);
    }
    (text.chars().take(CAPTION_CUT).collect::<String>().trim_end().to_string(), true)
}

/// The biggest 9:16 card in `w` × `h` (Signal's 720 × 1280, scaled).
pub fn card_size(w: f32, h: f32) -> (f32, f32) {
    let cw = w.min(h * 9. / 16.).max(0.);
    (cw, cw * 16. / 9.)
}

// ------------------------------------------------------------ colours

/// White as Signal's composers send it, and black.
pub const WHITE: u32 = 0xFFFF_FFFF;
pub const BLACK: u32 = 0xFF00_0000;

/// An ARGB colour as GPUI's `rgba` takes it (RGBA).
pub fn argb_to_rgba(c: u32) -> u32 {
    (c << 8) | (c >> 24)
}

/// The composer's text background, and the text and fill colours for it
/// and the colour picked: core's (the phone's composer asks the same).
pub use guild_core::stories::{text_colors, TextBg};

/// How a background is drawn with GPUI, whose gradients take two colours.
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Solid(u32),
    /// Two colours, at any angle, with their positions (0 to 1).
    Linear { angle: f32, from: (u32, f32), to: (u32, f32) },
    /// More: bands top to bottom (`vertical`) or left to right, each from
    /// one colour to the next, `size` the share of the card it takes.
    Bands { vertical: bool, bands: Vec<Band> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub from: u32,
    pub to: u32,
    pub size: f32,
}

/// A gradient's stops: `positions` as given if they fit (clamped, never
/// going back), else evenly spread.
fn stops(colors: &[u32], positions: &[f32]) -> Vec<(u32, f32)> {
    let n = colors.len();
    let even = |i: usize| if n < 2 { 0. } else { i as f32 / (n - 1) as f32 };
    let mut last = 0f32;
    colors
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = if positions.len() == n { positions[i] } else { even(i) };
            let p = if p.is_finite() { p.clamp(0., 1.).max(last) } else { last };
            last = p;
            (*c, p)
        })
        .collect()
}

/// A text card's background. `angle` as Signal's proto has it, which is
/// CSS's (and GPUI's): 0 bottom to top, 90 left to right, 180 top to
/// bottom. Two colours keep their angle; with more, the bands go along the
/// nearest of those four ways (Signal's own composers use 180).
pub fn fill(colors: &[u32], positions: &[f32], angle: u32) -> Fill {
    let s = stops(colors, positions);
    match s.len() {
        0 => Fill::Solid(BLACK),
        1 => Fill::Solid(s[0].0),
        2 => Fill::Linear { angle: (angle % 360) as f32, from: s[0], to: s[1] },
        _ => {
            // 0 up, 1 right, 2 down, 3 left.
            let way = ((angle % 360) + 45) / 90 % 4;
            let vertical = way % 2 == 0;
            // Up and left start at the far end: drawn the other way round.
            let s: Vec<(u32, f32)> = if way == 0 || way == 3 { s.iter().rev().map(|(c, p)| (*c, 1. - p)).collect() } else { s };
            let mut bands = vec![];
            let (first, last) = (s[0], s[s.len() - 1]);
            if first.1 > 0. {
                bands.push(Band { from: first.0, to: first.0, size: first.1 });
            }
            for w in s.windows(2) {
                let size = w[1].1 - w[0].1;
                if size > 0. {
                    bands.push(Band { from: w[0].0, to: w[1].0, size });
                }
            }
            if last.1 < 1. {
                bands.push(Band { from: last.0, to: last.0, size: 1. - last.1 });
            }
            Fill::Bands { vertical, bands }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_runs_through_a_row_then_starts_the_next_where_it_starts() {
        // Ada: 2 stories; Grace: 3, starting at her third (unviewed);
        // Linus: 1.
        let mut n = Nav::new(vec![(2, 0), (3, 2), (1, 0)], 0, 0).unwrap();
        assert_eq!(n.next(), Step::Moved);
        assert_eq!((n.row, n.story), (0, 1));
        assert_eq!(n.next(), Step::Moved);
        assert_eq!((n.row, n.story), (1, 2));
        assert_eq!(n.row_len(), 3);
        assert_eq!(n.next(), Step::Moved);
        assert_eq!((n.row, n.story), (2, 0));
        assert_eq!(n.next(), Step::Close);
    }

    #[test]
    fn prev_goes_back_to_the_last_of_the_row_before_and_stays_at_the_first() {
        let mut n = Nav::new(vec![(2, 0), (3, 2)], 1, 2).unwrap();
        assert_eq!(n.prev(), Step::Moved);
        assert_eq!((n.row, n.story), (1, 1));
        n.story = 0;
        assert_eq!(n.prev(), Step::Moved);
        assert_eq!((n.row, n.story), (0, 1));
        n.story = 0;
        assert_eq!(n.prev(), Step::Stay);
        assert_eq!((n.row, n.story), (0, 0));
    }

    #[test]
    fn empty_rows_are_skipped_and_nothing_to_show_is_none() {
        assert!(Nav::new(vec![], 0, 0).is_none());
        assert!(Nav::new(vec![(0, 0)], 0, 0).is_none());
        let n = Nav::new(vec![(0, 0), (2, 1)], 0, 0).unwrap();
        assert_eq!((n.row, n.story), (1, 1));
        // A start past the end (it changed meanwhile) is the first.
        let mut n = Nav::new(vec![(1, 0), (0, 0), (2, 5)], 0, 0).unwrap();
        assert_eq!(n.next(), Step::Moved);
        assert_eq!((n.row, n.story), (2, 0));
        assert_eq!(n.prev(), Step::Moved);
        assert_eq!((n.row, n.story), (0, 0));
        // Asked for a story past the end: the last.
        assert_eq!(Nav::new(vec![(2, 0)], 0, 9).unwrap().story, 1);
    }

    #[test]
    fn refresh_keeps_the_place_or_moves_on_when_it_goes() {
        let mut n = Nav::new(vec![(3, 0), (1, 0)], 0, 2).unwrap();
        // One came in elsewhere: no change here.
        assert_eq!(n.refresh(vec![(3, 0), (2, 0)]), Step::Stay);
        // The shown one (the last) was deleted: the one before.
        assert_eq!(n.refresh(vec![(2, 0), (2, 0)]), Step::Moved);
        assert_eq!((n.row, n.story), (0, 1));
        // The whole row went: the next.
        assert_eq!(n.refresh(vec![(0, 0), (2, 1)]), Step::Moved);
        assert_eq!((n.row, n.story), (1, 1));
        // And nothing left after it: close.
        assert_eq!(n.refresh(vec![(0, 0), (0, 0)]), Step::Close);
    }

    #[test]
    fn taps_and_bars() {
        assert!(tap_back(110., 100., 400.));
        assert!(tap_back(179., 100., 400.));
        assert!(!tap_back(180., 100., 400.));
        assert!(!tap_back(490., 100., 400.));
        assert!(!tap_back(5., 0., 0.));
        assert_eq!(bar_fill(0, 1, 0.5), 1.);
        assert_eq!(bar_fill(1, 1, 0.5), 0.5);
        assert_eq!(bar_fill(1, 1, 3.), 1.);
        assert_eq!(bar_fill(2, 1, 0.5), 0.);
        assert_eq!(replies_label(0), None);
        assert_eq!(replies_label(1).as_deref(), Some("1 reply"));
        assert_eq!(replies_label(4).as_deref(), Some("4 replies"));
    }

    #[test]
    fn captions_cut_at_200_characters() {
        assert_eq!(cut_caption("  the moon  ", false), ("the moon".to_string(), false));
        let long: String = "é".repeat(150) + " " + &"x".repeat(100);
        let (shown, more) = cut_caption(&long, false);
        assert!(more);
        assert_eq!(shown.chars().count(), 200);
        assert_eq!(cut_caption(&long, true), (long.clone(), false));
        // Cut where a space falls: no space left hanging.
        let spaced = "a".repeat(199) + " " + &"b".repeat(10);
        assert_eq!(cut_caption(&spaced, false).0, "a".repeat(199));
    }

    #[test]
    fn the_card_fits_9_by_16() {
        assert_eq!(card_size(900., 1600.), (900., 1600.));
        assert_eq!(card_size(1000., 1600.), (900., 1600.));
        assert_eq!(card_size(450., 1600.), (450., 800.));
        assert_eq!(card_size(-5., 10.), (0., 0.));
    }

    #[test]
    fn colours() {
        assert_eq!(argb_to_rgba(0xFF68_8BD4), 0x688B_D4FF);
        assert_eq!(argb_to_rgba(0x8000_0000), 0x0000_0080);
        assert_eq!(TextBg::None.next().next().next(), TextBg::None);
        assert_eq!(TextBg::Background.label(), "Background");
    }

    #[test]
    fn two_colours_keep_their_angle() {
        assert_eq!(fill(&[1], &[], 0), Fill::Solid(1));
        assert_eq!(fill(&[1, 2], &[], 191), Fill::Linear { angle: 191., from: (1, 0.), to: (2, 1.) });
        assert_eq!(fill(&[1, 2], &[0.2, 0.9], 450), Fill::Linear { angle: 90., from: (1, 0.2), to: (2, 0.9) });
    }

    #[test]
    fn more_colours_go_in_bands_along_the_nearest_way() {
        // Signal's composer gradients: four colours, top to bottom.
        let Fill::Bands { vertical, bands } = fill(&[1, 2, 3, 4], &[0., 0.33, 0.66, 1.], 180) else { panic!() };
        assert!(vertical);
        assert_eq!(bands.iter().map(|b| (b.from, b.to)).collect::<Vec<_>>(), vec![(1, 2), (2, 3), (3, 4)]);
        assert!((bands.iter().map(|b| b.size).sum::<f32>() - 1.).abs() < 1e-5);
        // Bottom to top: drawn top down from the last colour.
        let Fill::Bands { vertical, bands } = fill(&[1, 2, 3], &[], 10) else { panic!() };
        assert!(vertical);
        assert_eq!(bands, vec![Band { from: 3, to: 2, size: 0.5 }, Band { from: 2, to: 1, size: 0.5 }]);
        // Left to right, and right to left.
        let Fill::Bands { vertical, bands } = fill(&[1, 2, 3], &[], 100) else { panic!() };
        assert!(!vertical);
        assert_eq!(bands[0].from, 1);
        let Fill::Bands { vertical, bands } = fill(&[1, 2, 3], &[], 260) else { panic!() };
        assert!(!vertical);
        assert_eq!(bands[0].from, 3);
        // Room before the first stop and after the last is their colour;
        // positions out of order or out of range are evened out.
        let Fill::Bands { bands, .. } = fill(&[1, 2, 3], &[0.25, 0.1, 2.], 180) else { panic!() };
        assert_eq!(bands, vec![Band { from: 1, to: 1, size: 0.25 }, Band { from: 2, to: 3, size: 0.75 }]);
        // Positions that don't match the colours: evenly spread.
        let Fill::Bands { bands, .. } = fill(&[1, 2, 3], &[0.5], 180) else { panic!() };
        assert_eq!(bands.len(), 2);
    }
}
