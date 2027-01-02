//! sigcord: a text with letters written from right to left (Arabic, Hebrew)
//! that takes more than one row. GPUI shapes the whole line and cuts it up
//! by where its glyphs are, from the left: the end of an Arabic sentence
//! came first. Here it's cut as it's read, and each row is shaped by itself.

use super::{FontRun, LineLayout, LineWrapper, ShapedGlyph, ShapedGlyphs, ShapedRun, WrapBoundary};
use crate::{Pixels, PlatformTextSystem, px};
use smallvec::SmallVec;

fn right_to_left(c: char) -> bool {
    matches!(u32::from(c), 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff | 0x10800..=0x10fff | 0x1e800..=0x1efff)
}

pub(super) fn any(text: &str) -> bool {
    text.bytes().any(|b| b >= 0xd6) && text.chars().any(right_to_left)
}

/// The glyphs of a shaped line as they stand, from the left, which is how
/// everything that reads them takes them. macOS and Windows give them so;
/// cosmic-text, which shapes Linux's, lays a line that starts at the right
/// from there, each glyph left of the one before.
pub(super) fn from_the_left(layout: &mut LineLayout) {
    let x = |g: Option<&ShapedGlyph>| g.map(|g| g.position.x);
    let first = x(layout.runs.first().and_then(|r| r.glyphs.first()));
    let last = x(layout.runs.last().and_then(|r| r.glyphs.last()));
    if first <= last {
        return;
    }
    layout.runs.reverse();
    for run in &mut layout.runs {
        let mut glyphs = std::mem::take(&mut run.glyphs).into_vec();
        glyphs.reverse();
        run.glyphs = ShapedGlyphs::from_vec(glyphs);
    }
}

/// Whether its first letter says it starts at the right; what's marked as a
/// run of its own doesn't count.
fn from_right(text: &str) -> bool {
    let mut inside = 0;
    for c in text.chars() {
        match c {
            '\u{2066}'..='\u{2068}' => inside += 1,
            '\u{2069}' => inside = (inside - 1).max(0),
            c if inside == 0 && c.is_alphabetic() => return right_to_left(c),
            _ => {}
        }
    }
    false
}

/// What's put before the row at `start`, which is shaped without what's over
/// it: the way the whole text goes, and the runs of their own it's inside.
fn before(text: &str, start: usize, from_the_right: bool) -> String {
    let mut inside = vec![];
    for (i, c) in text[..start].char_indices() {
        match c {
            '\u{2068}' => inside.push(if from_right(&text[i + c.len_utf8()..]) {
                '\u{2067}'
            } else {
                '\u{2066}'
            }),
            '\u{2066}' | '\u{2067}' => inside.push(c),
            '\u{2069}' => {
                inside.pop();
            }
            _ => {}
        }
    }
    let mark = if from_the_right {
        '\u{200f}'
    } else {
        '\u{200e}'
    };
    [mark].into_iter().chain(inside).collect()
}

pub(super) struct Rows {
    /// Every row's glyphs, one row after another.
    pub layout: LineLayout,
    pub boundaries: SmallVec<[WrapBoundary; 1]>,
    /// The text starts at the right edge.
    pub from_right: bool,
}

/// Where each row starts, by how wide `whole`'s glyphs are.
fn starts(
    text: &str,
    whole: &LineLayout,
    wrap_width: Pixels,
    max_lines: Option<usize>,
) -> Vec<usize> {
    let glyphs: Vec<(usize, Pixels)> = whole
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|g| (g.index, g.position.x)))
        .collect();
    let ends = glyphs.iter().skip(1).map(|g| g.1).chain([whole.width]);
    let mut wide: Vec<(usize, Pixels)> = glyphs
        .iter()
        .zip(ends)
        .map(|(g, end)| (g.0, end - g.1))
        .collect();
    wide.sort_by_key(|g| g.0);
    let breaks: Vec<usize> = LineWrapper::break_indices(text).collect();
    let mut rows = vec![0];
    let mut row = px(0.);
    // The last place to break at in this row, and how wide it is from there.
    let mut word: Option<(usize, Pixels)> = None;
    for (index, width) in wide {
        let start = rows[rows.len() - 1];
        if index > start && breaks.binary_search(&index).is_ok() {
            word = Some((index, px(0.)));
        }
        let space = text
            .get(index..)
            .is_none_or(|t| t.starts_with(char::is_whitespace));
        if !space
            && index > start
            && row + width > wrap_width
            && max_lines.is_none_or(|most| rows.len() < most)
        {
            let (from, since) = word.take().unwrap_or((index, px(0.)));
            rows.push(from);
            row = since;
        }
        row += width;
        if let Some((_, since)) = &mut word {
            *since += width;
        }
    }
    rows
}

/// The fonts of a part of a text, and of `before` in front of it.
fn fonts(runs: &[FontRun], part: std::ops::Range<usize>, before: usize) -> Vec<FontRun> {
    let mut at = 0;
    let mut out: Vec<FontRun> = vec![];
    for run in runs {
        let (from, to) = (at.max(part.start), (at + run.len).min(part.end));
        at += run.len;
        if from < to {
            let before = if out.is_empty() { before } else { 0 };
            out.push(FontRun {
                len: to - from + before,
                font_id: run.font_id,
            });
        }
    }
    out
}

pub(super) fn rows(
    text: &str,
    whole: &LineLayout,
    runs: &[FontRun],
    wrap_width: Pixels,
    max_lines: Option<usize>,
    system: &dyn PlatformTextSystem,
) -> Rows {
    let from_right = from_right(text);
    let starts = starts(text, whole, wrap_width, max_lines);
    let mut layout = LineLayout {
        font_size: whole.font_size,
        width: px(0.),
        ascent: whole.ascent,
        descent: whole.descent,
        runs: vec![],
        len: whole.len,
    };
    let mut boundaries = SmallVec::new();
    for (i, start) in starts.iter().copied().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(text.len());
        // The space it ends in would be at the left of one from the right.
        let row = text[start..end].trim_end();
        let before = before(text, start, from_right);
        let fonts = fonts(runs, start..start + row.len(), before.len());
        if fonts.is_empty() {
            continue;
        }
        let mut shaped = system.layout_line(&format!("{before}{row}"), whole.font_size, &fonts);
        from_the_left(&mut shaped);
        let first = layout.runs.len();
        for run in shaped.runs {
            let mut glyphs = run.glyphs.into_vec();
            glyphs.retain(|g| g.index >= before.len());
            for g in &mut glyphs {
                g.index = g.index - before.len() + start;
                g.position.x += layout.width;
            }
            if !glyphs.is_empty() {
                layout.runs.push(ShapedRun {
                    font_id: run.font_id,
                    glyphs: ShapedGlyphs::from_vec(glyphs),
                });
            }
        }
        if first > 0 && layout.runs.len() > first {
            boundaries.push(WrapBoundary {
                run_ix: first,
                glyph_ix: 0,
            });
        }
        layout.width += shaped.width;
    }
    Rows {
        layout,
        boundaries,
        from_right,
    }
}
