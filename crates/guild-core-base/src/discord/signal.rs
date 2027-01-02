//! A post as Signal's own apps can show it: words without a marker, with
//! Signal's styles for what it has. A heading is bold, a quote's lines
//! start with a bar, a list's with • or a number, and a link under other
//! words is followed by its address. Signal has nothing for small or
//! underlined text, so those are just text.

use super::doc::{Block, Doc, Kind, Link, Marker, Piece, Run};
use crate::rich::{BodyRange, RangeKind, Style};

/// What a quoted line starts with.
const BAR: &str = "▎ ";
const BULLET: &str = "• ";
/// How far in each list in a list is.
const STEP: &str = "  ";

/// Signal's apps read no more styles than this in a message.
const MOST_RANGES: usize = 250;

/// Writes a text and the styles on it.
#[derive(Default)]
struct Writer {
    text: String,
    utf16: u32,
    /// Of each style, where it has been on since.
    on: [Option<u32>; 5],
    ranges: Vec<BodyRange>,
}

const KINDS: [RangeKind; 5] = [RangeKind::Spoiler, RangeKind::Bold, RangeKind::Italic, RangeKind::Strikethrough, RangeKind::Monospace];

fn flags(s: &Style) -> [bool; 5] {
    [s.spoiler, s.bold, s.italic, s.strikethrough, s.monospace]
}

impl Writer {
    fn push(&mut self, text: &str, style: &Style) {
        if text.is_empty() {
            return;
        }
        self.styles(flags(style));
        self.text.push_str(text);
        self.utf16 += text.encode_utf16().count() as u32;
    }

    fn styles(&mut self, want: [bool; 5]) {
        for (i, want) in want.into_iter().enumerate() {
            match (self.on[i], want) {
                (None, true) => self.on[i] = Some(self.utf16),
                (Some(start), false) => {
                    self.on[i] = None;
                    self.ranges.push(BodyRange { start, length: self.utf16 - start, kind: KINDS[i].clone() });
                }
                _ => {}
            }
        }
    }

    /// Words that may have line breaks: each line but the first starts with
    /// `before`, in the same style, so it's one range and not one a line.
    fn words(&mut self, text: &str, style: &Style, before: &str) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.push("\n", style);
                self.push(before, style);
            }
            self.push(line, style);
        }
    }

    fn done(mut self) -> (String, Vec<BodyRange>) {
        self.styles([false; 5]);
        // What's hidden stays so, if not all of it fits.
        self.ranges.sort_by_key(|r| (r.kind != RangeKind::Spoiler, r.start));
        self.ranges.truncate(MOST_RANGES);
        self.ranges.sort_by_key(|r| (r.start, r.length));
        (self.text, self.ranges)
    }
}

pub(super) fn show(doc: &Doc) -> (String, Vec<BodyRange>) {
    let mut w = Writer::default();
    let plain = Style::default();
    for (i, b) in doc.blocks.iter().enumerate() {
        if i > 0 {
            w.push("\n", &plain);
        }
        let quote = if b.quote { BAR } else { "" };
        let depth = usize::from(b.depth);
        // A list's lines are as far in as its item's words, near enough.
        let before = format!("{quote}{}", STEP.repeat(depth));
        match b.marker {
            Some(m) => {
                w.push(quote, &plain);
                w.push(&STEP.repeat(depth.saturating_sub(1)), &plain);
                match m {
                    Marker::Bullet => w.push(BULLET, &plain),
                    Marker::Number(n) => w.push(&format!("{n}. "), &plain),
                }
            }
            None => w.push(&before, &plain),
        }
        let style = |s: &Style| Style { bold: s.bold || matches!(b.kind, Kind::Heading(_)), ..*s };
        for p in &b.pieces {
            for r in p.runs() {
                w.words(&r.text, &style(&r.style), &before);
            }
            if let Piece::Link(l) = p {
                address(&mut w, l);
            }
        }
    }
    w.done()
}

/// After a link's words, where it goes: hidden if they are.
fn address(w: &mut Writer, l: &Link) {
    if !l.masked() {
        return;
    }
    let spoiler = l.words.iter().any(|r| r.style.spoiler);
    w.push(&format!(" ({})", l.url), &Style { spoiler, ..Style::default() });
}

/// A text that's in Signal's form already: its words in their styles.
pub(super) fn as_it_is(text: &str, ranges: &[BodyRange]) -> Doc {
    // Where each style goes on and off, in UTF-16 units.
    let units = text.encode_utf16().count();
    let mut change = vec![[0i32; 5]; units + 1];
    for r in ranges {
        let Some(k) = KINDS.iter().position(|k| *k == r.kind) else { continue };
        change[(r.start as usize).min(units)][k] += 1;
        change[(r.start.saturating_add(r.length) as usize).min(units)][k] -= 1;
    }
    let (mut on, mut at, mut runs) = ([0i32; 5], 0, Vec::<Run>::new());
    for c in text.chars() {
        for _ in 0..c.len_utf16() {
            on.iter_mut().zip(change[at]).for_each(|(o, c)| *o += c);
            at += 1;
        }
        let [spoiler, bold, italic, strikethrough, monospace] = on.map(|n| n > 0);
        let style = Style { bold, italic, strikethrough, monospace, spoiler, underline: false };
        match runs.last_mut() {
            Some(r) if r.style == style => r.text.push(c),
            _ => runs.push(Run { text: c.into(), style }),
        }
    }
    Doc::new(vec![Block { kind: Kind::Text, quote: false, depth: 0, marker: None, pieces: runs.into_iter().map(Piece::Run).collect() }])
}
