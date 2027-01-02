//! A post as both apps draw it: the spans any message has, and the blocks
//! they stand in. The body is all its words with no marker, but for what's
//! shown in front of a list's items, so whatever reads a message's text
//! (search, notifications, a reply's quote, a screen reader) reads those.

use super::doc::{Block, Doc, Kind, Marker, Piece};
use crate::emoji::{self, Segment};
use crate::manifest::Manifest;
use crate::rich::{cover, right_to_left, Span, Style};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// What a block of a message is drawn as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Text,
    H1,
    H2,
    H3,
    Small,
    /// A box of code.
    Code,
}

/// Some of a message's spans, drawn together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextBlock {
    pub shape: Shape,
    /// Beside a bar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quote: bool,
    /// How deep in lists: 1 is the outermost.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depth: u8,
    /// What stands before it: "•", "◦", "▪" or "12.".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub marker: String,
    /// Its spans' places in the message's. Those between two blocks' are the
    /// line break and the marker, for who draws the spans alone.
    pub from: usize,
    pub to: usize,
    /// As the message's own, for its lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub right_to_left: Vec<bool>,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// A post's words, spans and blocks; no blocks if it's words alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLook {
    pub body: String,
    pub spans: Vec<Span>,
    pub blocks: Vec<TextBlock>,
}

/// A piece of the body, and how it's drawn.
struct Part<'a> {
    at: Range<usize>,
    style: Style,
    link: Option<&'a str>,
    masked: bool,
}

#[derive(Default)]
struct Laid<'a> {
    body: String,
    parts: Vec<Part<'a>>,
    /// Each block's parts.
    blocks: Vec<Range<usize>>,
}

impl<'a> Laid<'a> {
    fn push(&mut self, text: &str, style: Style, link: Option<&'a str>, masked: bool) {
        if text.is_empty() {
            return;
        }
        let from = self.body.len();
        self.body.push_str(text);
        self.parts.push(Part { at: from..self.body.len(), style, link, masked });
    }
}

fn marker(b: &Block) -> String {
    match b.marker {
        None => String::new(),
        Some(Marker::Number(n)) => format!("{n}."),
        Some(Marker::Bullet) => match b.depth {
            0 | 1 => "•",
            2 => "◦",
            _ => "▪",
        }
        .into(),
    }
}

fn lay(doc: &Doc) -> Laid<'_> {
    let mut out = Laid::default();
    for (i, b) in doc.blocks.iter().enumerate() {
        let mut before = if i > 0 { String::from("\n") } else { String::new() };
        if b.marker.is_some() {
            before.push_str(&format!("{}{} ", "  ".repeat(usize::from(b.depth).saturating_sub(1)), marker(b)));
        }
        out.push(&before, Style::default(), None, false);
        let from = out.parts.len();
        for p in &b.pieces {
            match p {
                Piece::Run(r) => out.push(&r.text, r.style, None, false),
                Piece::Link(l) => {
                    let masked = l.masked();
                    for r in &l.words {
                        out.push(&r.text, r.style, Some(&l.url), masked);
                    }
                    let words = || l.words.iter().map(|r| r.text.as_str()).collect::<String>();
                    if let Some(site) = masked.then(words).and_then(|w| super::elsewhere(&w, &l.url)) {
                        let style = Style { spoiler: l.words.iter().any(|r| r.style.spoiler), ..Default::default() };
                        out.push(&format!(" ({site})"), style, Some(&l.url), true);
                    }
                }
            }
        }
        out.blocks.push(from..out.parts.len());
    }
    out
}

/// A post's words alone.
pub(super) fn words(doc: &Doc) -> String {
    lay(doc).body
}

pub(super) fn covered(doc: &Doc) -> String {
    let laid = lay(doc);
    cover(laid.parts.iter().map(|p| (&laid.body[p.at.clone()], p.style.spoiler)))
}

/// A post as it's drawn. `groups` finds the group mentions that count in
/// its body, whose code and links are blanked: their places there, and in
/// the message's list.
pub fn look(doc: &Doc, manifest: Option<&Manifest>, groups: &mut dyn FnMut(&str) -> Vec<(Range<usize>, u16)>) -> TextLook {
    let laid = lay(doc);
    let groups = if laid.body.contains('@') { groups(&open_words(&laid)) } else { vec![] };
    let mut groups = groups.into_iter().peekable();
    let mut spans: Vec<Span> = vec![];
    // Where each part's spans start.
    let mut starts = Vec::with_capacity(laid.parts.len() + 1);
    for p in &laid.parts {
        starts.push(spans.len());
        let mut from = p.at.start;
        let text = |at: Range<usize>, spans: &mut Vec<Span>| {
            if at.is_empty() {
                return;
            }
            let text = &laid.body[at];
            // Code and addresses show as they are, without pictures.
            let whole = p.style.monospace || (p.link.is_some() && !p.masked);
            let segments = if whole { vec![Segment::Text { text: text.into() }] } else { emoji::segment(text, manifest) };
            spans.extend(segments.into_iter().map(|segment| Span { segment, style: p.style, mention: None, link: p.link.map(Into::into), masked: p.masked, group: None }));
        };
        // (One that's in two styles isn't shown as one.)
        while let Some((at, n)) = groups.next_if(|g| g.0.start < p.at.end) {
            if at.start >= from && at.end <= p.at.end {
                text(from..at.start, &mut spans);
                spans.push(Span { segment: Segment::Text { text: laid.body[at.clone()].into() }, style: p.style, mention: None, link: None, masked: false, group: Some(n) });
                from = at.end;
            }
        }
        text(from..p.at.end, &mut spans);
    }
    starts.push(spans.len());
    let blocks = if doc.is_plain() { vec![] } else { doc.blocks.iter().zip(&laid.blocks).map(|(b, parts)| block(b, starts[parts.start]..starts[parts.end], &spans)).collect() };
    TextLook { body: laid.body, spans, blocks }
}

fn block(b: &Block, at: Range<usize>, spans: &[Span]) -> TextBlock {
    let shape = match b.kind {
        Kind::Text => Shape::Text,
        Kind::Heading(1) => Shape::H1,
        Kind::Heading(2) => Shape::H2,
        Kind::Heading(_) => Shape::H3,
        Kind::Small => Shape::Small,
        Kind::Code => Shape::Code,
    };
    TextBlock { shape, quote: b.quote, depth: b.depth, marker: marker(b), from: at.start, to: at.end, right_to_left: right_to_left(&spans[at]) }
}

/// The body with its code and links blanked, byte for byte: what nobody is
/// mentioned in.
fn open_words(laid: &Laid) -> String {
    let mut out = String::with_capacity(laid.body.len());
    for p in &laid.parts {
        match p.style.monospace || p.link.is_some() {
            true => out.extend(std::iter::repeat_n(' ', p.at.len())),
            false => out.push_str(&laid.body[p.at.clone()]),
        }
    }
    out
}
