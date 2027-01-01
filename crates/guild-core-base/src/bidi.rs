//! Text written from right to left, as Arabic and Hebrew are, and text that
//! goes both ways: which edge a line starts at, and in what order its
//! pieces stand (docs/design/right-to-left.md). Unicode's algorithm (UAX 9,
//! from the unicode-bidi crate) says; here is what it's asked for a message,
//! whose words, pictures and mentions are drawn each by itself.
//!
//! Nearly no text is like that. [`any`] says so first, and then nothing
//! here is called and the apps draw as if it weren't there.

use std::ops::Range;
use unicode_bidi::{bidi_class, get_base_direction, BidiClass, Direction, Level, ParagraphBidiInfo};
use unicode_segmentation::UnicodeSegmentation as _;

/// Whether any letter of `text` is of a script written from right to left.
pub fn any(text: &str) -> bool {
    // The first bytes of those letters, Hebrew's the lowest: English and
    // most of Europe stop here.
    text.bytes().any(|b| b >= 0xd6) && text.chars().any(right_to_left)
}

pub(crate) fn right_to_left(c: char) -> bool {
    matches!(u32::from(c), 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff | 0x10800..=0x10fff | 0x1e800..=0x1efff)
}

/// A name or someone's words among ours, as a run of its own if it's read
/// from right to left (Signal's app does the same): a phrase that begins
/// with one isn't turned round by it. (A translated phrase does so for all
/// its parts: lang.rs.)
pub fn apart(text: &str) -> String {
    if any(text) {
        format!("\u{2068}{text}\u{2069}")
    } else {
        text.to_string()
    }
}

/// What a line is made of, as far as its order goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bit<'a> {
    Text(&'a str),
    /// A run of its own: what's round it doesn't change how it reads, nor
    /// does it change them. "foo()" keeps its brackets in a Hebrew line.
    Code(&'a str),
    /// A run of its own that's drawn in one piece: an emoji, a mention, a
    /// link.
    Whole,
}

/// Whether a name, a title or a line of a list is read from the right: its
/// first letter says.
pub fn from_right(text: &str) -> bool {
    any(text) && starts_right(&[Bit::Text(text)]) == Some(true)
}

/// Whether a line starts at the right edge: its first letter says, as in
/// Unicode's rules P2 and P3. None for a line without any.
pub fn starts_right(line: &[Bit]) -> Option<bool> {
    match get_base_direction(joined(line).0.as_str()) {
        Direction::Rtl => Some(true),
        Direction::Ltr => Some(false),
        Direction::Mixed => None,
    }
}

/// The line as one text, and where each bit is in it. A run of its own goes
/// between Unicode's marks for one; one drawn whole is the character that
/// stands for an object.
fn joined(line: &[Bit]) -> (String, Vec<Range<usize>>) {
    let mut all = String::new();
    let at = line
        .iter()
        .map(|b| {
            let (s, apart) = match b {
                Bit::Text(s) => (*s, false),
                Bit::Code(s) => (*s, true),
                Bit::Whole => ("\u{fffc}", false),
            };
            all.extend(apart.then_some('\u{2068}'));
            let from = all.len();
            all.push_str(s);
            let to = all.len();
            all.extend(apart.then_some('\u{2069}'));
            from..to
        })
        .collect();
    (all, at)
}

/// A word or a part of one, a space, or a whole bit: what's drawn by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Which bit it's of.
    pub bit: usize,
    /// Where in that bit's text.
    pub text: Range<usize>,
    /// What to draw, where it isn't that text: marks that stand among
    /// letters from right to left, turned round. By themselves nothing says
    /// so to what draws them, and "(2)" would be ")2(".
    pub turned: Option<String>,
    pub space: bool,
    /// It goes on from the piece before it, and can't start a row.
    pub goes_on: bool,
    level: Level,
}

impl Piece {
    /// It reads from right to left.
    pub fn from_right(&self) -> bool {
        self.level.is_rtl()
    }
}

/// A line of a text (up to its line break), cut up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub from_right: bool,
    /// In the order they're read.
    pub pieces: Vec<Piece>,
}

/// Cut up `bits`, a line that starts at the right or doesn't: between
/// words, and where the direction changes.
pub fn line(bits: &[Bit], from_right: bool) -> Line {
    let (all, at) = joined(bits);
    let base = if from_right { Level::rtl() } else { Level::ltr() };
    let info = ParagraphBidiInfo::new(&all, Some(base));
    let levels = info.reordered_levels(0..all.len());
    let mut pieces: Vec<Piece> = vec![];
    // The last character, if that was one of a text's.
    let mut before = None;
    for (bit, (what, at)) in bits.iter().zip(at).enumerate() {
        if *what == Bit::Whole {
            // A word beside it can be on another row, marks stay with it.
            let marks = !before.is_some_and(char::is_alphanumeric) && before.is_some_and(|c| !c.is_whitespace());
            pieces.push(Piece { bit, text: 0..0, turned: None, space: false, goes_on: marks, level: levels[at.start] });
            before = None;
            continue;
        }
        let text = &all[at.clone()];
        if text.is_empty() {
            continue;
        }
        let parted = before.is_none() && text.starts_with(char::is_alphanumeric);
        let mut from = 0;
        for (i, c) in text.char_indices().skip(1).chain([(text.len(), ' ')]) {
            let same = i < text.len() && levels[at.start + i] == levels[at.start + from] && c.is_whitespace() == text[from..].starts_with(char::is_whitespace);
            if !same {
                cut(text, from..i, bit, levels[at.start + from], &mut pieces);
                from = i;
            }
        }
        if let Some(p) = pieces.iter_mut().find(|p| p.bit == bit).filter(|_| parted) {
            p.goes_on = false;
        }
        before = text.chars().next_back().or(before);
    }
    Line { from_right, pieces }
}

/// The piece at `run`, whose characters all have one direction. The marks
/// at either end of a word from right to left are pieces of their own, so
/// that it doesn't matter which way what draws it takes a text to start.
fn cut(text: &str, run: Range<usize>, bit: usize, level: Level, pieces: &mut Vec<Piece>) {
    let word = &text[run.clone()];
    if word.is_empty() {
        return;
    }
    let space = word.starts_with(char::is_whitespace);
    let mut push = |text: Range<usize>, turned: Option<String>| {
        if !text.is_empty() {
            let goes_on = !space && pieces.last().is_some_and(|p| !p.space);
            pieces.push(Piece { bit, text, turned, space, goes_on, level });
        }
    };
    if space || level.is_ltr() {
        return push(run, None);
    }
    let letter = |c: char| matches!(bidi_class(c), BidiClass::R | BidiClass::AL);
    // What's written over or under a letter, or joins it, is the letter's.
    let with_one = |c: char| letter(c) || matches!(bidi_class(c), BidiClass::NSM | BidiClass::BN);
    let first = word.find(letter).unwrap_or(word.len());
    let last = word.char_indices().rev().find(|(i, c)| *i >= first && letter(*c)).map_or(first, |(i, c)| {
        let end = i + c.len_utf8();
        end + word[end..].find(|c| !with_one(c)).unwrap_or(word.len() - end)
    });
    let turned = |s: &str| Some(s.graphemes(true).rev().map(mirrored).collect::<String>());
    push(run.start..run.start + first, turned(&word[..first]));
    push(run.start + first..run.start + last, None);
    push(run.start + last..run.end, turned(&word[last..]));
}

/// Brackets and the like, which face the other way among letters from right
/// to left (UAX 9's rule L4): the pairs people type, of Unicode's 400.
fn mirrored(g: &str) -> String {
    const PAIRS: [&str; 11] = ["()", "[]", "{}", "<>", "«»", "‹›", "≤≥", "（）", "「」", "⟨⟩", "⁅⁆"];
    let other = |c: char| {
        PAIRS.iter().find_map(|p| {
            let (a, b) = (p.chars().next()?, p.chars().last()?);
            (c == a).then_some(b).or((c == b).then_some(a))
        })
    };
    g.chars().map(|c| other(c).unwrap_or(c)).collect()
}

impl Line {
    /// The pieces on one row of the screen (a long line takes several, each
    /// with the next of them), from the left.
    pub fn from_left(&self, row: Range<usize>) -> Vec<usize> {
        let on = &self.pieces[row.clone()];
        let base = if self.from_right { Level::rtl() } else { Level::ltr() };
        // The spaces it ends in are at its end (rule L1).
        let ends = on.iter().rposition(|p| !p.space).map_or(0, |i| i + 1);
        let levels: Vec<Level> = on.iter().enumerate().map(|(i, p)| if i < ends { p.level } else { base }).collect();
        ParagraphBidiInfo::reorder_visual(&levels).into_iter().map(|i| row.start + i).collect()
    }
}

#[cfg(test)]
mod tests;
