//! What a post from Discord says: blocks of styled words.

use crate::rich::Style;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// 1 is the largest, 3 the smallest. All of it is bold.
    Heading(u8),
    Small,
    /// A block of code.
    Code,
}

/// What stands before a list's item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Number(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

/// A link: its words are the address itself, or what's in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub words: Vec<Run>,
}

impl Link {
    pub fn masked(&self) -> bool {
        !self.words.iter().flat_map(|r| r.text.chars()).eq(self.url.chars())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Run(Run),
    Link(Link),
}

impl Piece {
    pub fn runs(&self) -> &[Run] {
        match self {
            Piece::Run(r) => std::slice::from_ref(r),
            Piece::Link(l) => &l.words,
        }
    }

    fn runs_mut(&mut self) -> &mut [Run] {
        match self {
            Piece::Run(r) => std::slice::from_mut(r),
            Piece::Link(l) => &mut l.words,
        }
    }
}

/// Lines that are drawn together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub quote: bool,
    /// How deep in lists: 1 is the outermost, 0 in none.
    pub depth: u8,
    /// Of a list's item, its first block's.
    pub marker: Option<Marker>,
    pub pieces: Vec<Piece>,
}

impl Block {
    pub fn words(&self) -> String {
        self.pieces.iter().flat_map(Piece::runs).map(|r| r.text.as_str()).collect()
    }

    pub(super) fn drop_last_char(&mut self) {
        if let Some(r) = self.pieces.last_mut().and_then(|p| p.runs_mut().last_mut()) {
            r.text.pop();
        }
    }

    /// Whether it's the next lines of `before`, as far as anyone sees.
    fn goes_on(&self, before: &Block) -> bool {
        (self.kind, before.kind) == (Kind::Text, Kind::Text) && (self.quote, self.depth) == (before.quote, before.depth) && self.marker.is_none()
    }

    fn tidy(&mut self) {
        let mut out: Vec<Piece> = vec![];
        for mut p in self.pieces.drain(..) {
            match &mut p {
                Piece::Link(l) => l.words = joined(std::mem::take(&mut l.words)),
                Piece::Run(r) => match out.last_mut() {
                    _ if r.text.is_empty() => continue,
                    Some(Piece::Run(last)) if last.style == r.style => {
                        last.text.push_str(&r.text);
                        continue;
                    }
                    _ => {}
                },
            }
            out.push(p);
        }
        if let Kind::Heading(_) = self.kind {
            out.iter_mut().flat_map(Piece::runs_mut).for_each(|r| r.style.bold = false);
        }
        self.pieces = out;
    }
}

fn joined(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = vec![];
    for r in runs {
        match out.last_mut() {
            _ if r.text.is_empty() => {}
            Some(last) if last.style == r.style => last.text.push_str(&r.text),
            _ => out.push(r),
        }
    }
    out
}

/// A post, in one form for all that look the same: two with the same words
/// drawn alike are equal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    pub blocks: Vec<Block>,
}

impl Doc {
    pub fn new(blocks: Vec<Block>) -> Doc {
        let mut out: Vec<Block> = vec![];
        for mut b in blocks {
            // A heading's bold is its own.
            b.tidy();
            match out.last_mut() {
                Some(last) if b.goes_on(last) => {
                    let style = last.pieces.last().and_then(|p| p.runs().last()).map(|r| r.style).filter(|s| b.pieces.first().and_then(|p| p.runs().first()).is_some_and(|r| r.style == *s)).unwrap_or_default();
                    last.pieces.push(Piece::Run(Run { text: "\n".into(), style }));
                    last.pieces.append(&mut b.pieces);
                }
                _ => out.push(b),
            }
        }
        // (Dropping bold can leave two runs alike.)
        out.iter_mut().for_each(Block::tidy);
        // Spaces at the end are nothing.
        while let Some(last) = out.last_mut() {
            match last.pieces.last_mut() {
                None => {
                    out.pop();
                }
                Some(Piece::Run(r)) if r.text.ends_with(char::is_whitespace) => {
                    r.text.truncate(r.text.trim_end().len());
                    last.tidy();
                }
                Some(_) => break,
            }
        }
        Doc { blocks: out }
    }

    /// Whether it's words alone, as anyone's message is drawn.
    pub fn is_plain(&self) -> bool {
        match &self.blocks[..] {
            [] => true,
            [b] => b.kind == Kind::Text && !b.quote && b.depth == 0,
            _ => false,
        }
    }
}
