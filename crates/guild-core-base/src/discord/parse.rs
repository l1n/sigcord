//! Discord's markdown → [`Doc`], by the rules of its own app: each marker
//! there is a pattern (it's built on the simple-markdown library), and the
//! longest of `*`, `**` and `__` at one place wins. So `**a `**` b**` is
//! bold up to the first `**`, in code or not, as it is there.
//!
//! What anyone can write goes through here each time it's shown, so nothing
//! looks for the same end twice: once a marker has none, none after it has
//! (`Dead`), and nothing is nested deeper than [`DEEPEST`]. The time it
//! takes grows with the text's length and no faster.

use super::doc::{Block, Doc, Kind, Link, Marker, Piece, Run};
use crate::emoji::is_shortcode;
use crate::rich::{fenced, link_here, Style, FENCE};

/// How many markers deep text is read; further in, they're text.
const DEEPEST: u8 = 12;

/// How deep lists go; further in, they stand under each other.
const DEEPEST_LIST: usize = 10;

/// Discord leaves this one's backslash and underscores alone.
const SHRUG: &str = "¯\\_(ツ)_/¯";

pub(super) fn parse(source: &str) -> Doc {
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut p = Parser::default();
    p.read(source.trim_end(), At::default());
    Doc::new(p.out.done())
}

/// Where the text being read is.
#[derive(Clone, Copy, Default)]
struct At {
    style: Style,
    quote: bool,
    /// In a list, how deep: 1 is the outermost.
    depth: u8,
    /// How many markers it's inside of.
    inside: u8,
    /// In a link's words: no links there, nor blocks of code.
    link: bool,
}

/// What a text is found not to have any more of, from where it's read to
/// its end.
#[derive(Default)]
struct Dead {
    strong: bool,
    under: bool,
    star: bool,
    low: bool,
    strike: bool,
    spoiler: bool,
    /// Rows of this many backticks, or fewer.
    code: usize,
}

/// Whether a marker closes, and where: its words' end and its own.
enum Close {
    At(usize, usize),
    /// Not this one; one further on may.
    Not,
    /// Nor any after it.
    Never,
}

#[derive(Default)]
struct Out {
    blocks: Vec<Block>,
    /// The text being written, if any.
    open: Option<Block>,
    /// The link whose words are being written.
    link: Option<Vec<Run>>,
    /// What stands before the next block of a list.
    marker: Option<Marker>,
}

impl Out {
    fn block(&mut self, kind: Kind, at: At) -> &mut Block {
        let marker = self.marker.take();
        self.open.get_or_insert_with(|| Block { kind, quote: at.quote, depth: at.depth, marker, pieces: vec![] })
    }

    fn text(&mut self, text: &str, at: At) {
        if text.is_empty() {
            return;
        }
        let run = Run { text: text.into(), style: at.style };
        match &mut self.link {
            Some(words) => words.push(run),
            None => self.block(Kind::Text, at).pieces.push(Piece::Run(run)),
        }
    }

    /// A block starts or ends here: the line break before it is the
    /// block's, and spaces alone between two are nothing.
    fn end(&mut self) {
        let Some(mut b) = self.open.take() else { return };
        if b.kind == Kind::Text {
            let whole = b.words();
            if b.marker.is_none() && whole.chars().all(|c| c == ' ') {
                return;
            }
            if whole.ends_with('\n') {
                b.drop_last_char();
            }
        } else if b.pieces.is_empty() {
            return;
        }
        self.blocks.push(b);
    }

    fn done(mut self) -> Vec<Block> {
        self.end();
        self.blocks
    }
}

#[derive(Default)]
struct Parser {
    out: Out,
}

/// A block at the start of a line.
enum Starts<'a> {
    Quote { lines: String, len: usize },
    Head { kind: Kind, words: &'a str, len: usize },
    List { len: usize },
}

impl Parser {
    fn read(&mut self, s: &str, at: At) {
        let b = s.as_bytes();
        let (mut dead, mut brackets) = (Dead::default(), None);
        // What's before `i` and not written yet starts at `from`.
        let (mut from, mut i) = (0, 0);
        while i < s.len() {
            let rest = &s[i..];
            if at.inside == 0 && (i == 0 || b[i - 1] == b'\n') {
                if let Some(starts) = starts(rest, at) {
                    self.out.text(&s[from..i], at);
                    self.out.end();
                    i += self.start(rest, starts, at);
                    self.out.end();
                    from = i;
                    continue;
                }
            }
            let used = match b[i] {
                b'\\' | b'`' | b'<' | b'[' | b'*' | b'_' | b'~' | b'|' | b'h' | b'H' => {
                    let glued = s[..i].chars().next_back().is_some_and(char::is_alphanumeric);
                    self.marked(s, i, from, glued, (&mut dead, &mut brackets), at)
                }
                // An emoji's name: its underscores aren't markers.
                b':' => match rest[1..].find(':').filter(|n| is_shortcode(&rest[1..=*n])) {
                    Some(n) => {
                        i += n + 2;
                        continue;
                    }
                    None => None,
                },
                _ if rest.starts_with(SHRUG) => {
                    i += SHRUG.len();
                    continue;
                }
                _ => None,
            };
            match used {
                Some(n) => {
                    i += n;
                    from = i;
                }
                // All of a row of backticks that isn't code is text.
                None if b[i] == b'`' => i += rest.len() - rest.trim_start_matches('`').len(),
                None => i += rest.chars().next().map_or(1, char::len_utf8),
            }
        }
        self.out.text(&s[from..], at);
    }

    /// A marker at `i`, if it is one: what's from `from` is written, then
    /// what it marks. How long it is, all in all.
    fn marked(&mut self, s: &str, i: usize, from: usize, glued: bool, (dead, brackets): (&mut Dead, &mut Option<Vec<(usize, usize)>>), at: At) -> Option<usize> {
        let rest = &s[i..];
        let before = &s[from..i];
        let b = rest.as_bytes();
        match b[0] {
            b'\\' => {
                let c = rest[1..].chars().next().filter(|c| !c.is_ascii_alphanumeric() && !c.is_whitespace())?;
                self.out.text(before, at);
                self.out.text(&rest[1..=c.len_utf8()], at);
                Some(1 + c.len_utf8())
            }
            b'`' => {
                let block = if at.link { None } else { rest.strip_prefix(FENCE).and_then(fenced) };
                if let Some((code, after)) = block {
                    self.out.text(before, at);
                    self.out.end();
                    let style = Style { monospace: true, ..at.style };
                    self.out.block(Kind::Code, at).pieces.push(Piece::Run(Run { text: code.into(), style }));
                    self.out.end();
                    // Its line ends with it.
                    return Some(rest.len() - after.strip_prefix('\n').unwrap_or(after).len());
                }
                let (code, len) = code(rest, dead)?;
                self.out.text(before, at);
                self.out.text(code, At { style: Style { monospace: true, ..at.style }, ..at });
                Some(len)
            }
            b'<' if !at.link => {
                let (url, _) = rest[1..].split_once('>')?;
                // All of it a link, or it's as typed.
                if url.contains([' ', '<', '\n']) || !is_link(url) {
                    return None;
                }
                self.out.text(before, at);
                self.link(url, vec![Run { text: url.into(), style: at.style }], at);
                Some(url.len() + 2)
            }
            b'h' | b'H' if !at.link && !glued => {
                let url = link_here(rest).filter(|u| is_link(u))?;
                self.out.text(before, at);
                self.link(url, vec![Run { text: url.into(), style: at.style }], at);
                Some(url.len())
            }
            b'[' if !at.link && at.inside < DEEPEST => {
                let all = brackets.get_or_insert_with(|| self::brackets(s));
                let end = all[all.binary_search_by_key(&i, |b| b.0).ok()?].1;
                let m = masked(rest, end - i)?;
                self.out.text(before, at);
                let was = self.out.link.replace(vec![]);
                self.read(m.words, At { link: true, inside: at.inside + 1, ..at });
                let words = std::mem::replace(&mut self.out.link, was).unwrap_or_default();
                self.link(&m.url, words, at);
                Some(m.len)
            }
            b'*' | b'_' | b'~' | b'|' if at.inside < DEEPEST => {
                let (style, start, end, len) = styled(rest, dead, at.style)?;
                self.out.text(before, at);
                self.read(&rest[start..end], At { style, inside: at.inside + 1, ..at });
                Some(len)
            }
            _ => None,
        }
    }

    fn link(&mut self, url: &str, words: Vec<Run>, at: At) {
        self.out.block(Kind::Text, at).pieces.push(Piece::Link(Link { url: url.into(), words }));
    }

    fn start(&mut self, rest: &str, starts: Starts, at: At) -> usize {
        match starts {
            Starts::Quote { lines, len } => {
                self.read(&lines, At { quote: true, ..at });
                len
            }
            Starts::Head { kind, words, len } => {
                self.out.block(kind, at);
                self.read(words, At { inside: 1, ..at });
                len
            }
            Starts::List { len } => {
                self.list(&rest[..len], at);
                len
            }
        }
    }

    /// A list's lines: an item each, and those that go on with one.
    fn list(&mut self, lines: &str, at: At) {
        // The items we're in: how far in each starts, and its number.
        let mut open: Vec<(usize, Option<u32>)> = vec![];
        let mut item: Option<(Marker, String)> = None;
        for line in lines.split('\n').map(Some).chain([None]) {
            let next = line.map(item_of);
            if let (Some(None), Some(line), Some((_, words))) = (&next, line, &mut item) {
                // It goes on, and where the line starts is the list's doing.
                words.push('\n');
                words.push_str(line.trim_start_matches(' '));
                continue;
            }
            if let Some((marker, words)) = item.take() {
                let depth = (usize::from(at.depth) + open.len()).min(DEEPEST_LIST) as u8;
                self.out.marker = Some(marker);
                self.read(&words, At { depth, ..at });
                self.out.end();
            }
            let Some(Some(next)) = next else { continue };
            while open.len() > 1 && open.last().is_some_and(|o| o.0 > next.indent) {
                open.pop();
            }
            // As far in as the one before, or less than the first: beside it.
            let number = match open.last().copied() {
                Some((in_, n)) if next.indent <= in_ => {
                    open.pop();
                    next.number.map(|typed| n.map_or(typed, |n| n.saturating_add(1)))
                }
                _ => next.number,
            };
            open.push((next.indent, number));
            item = Some((number.map_or(Marker::Bullet, Marker::Number), next.words.to_string()));
        }
    }
}

struct Item<'a> {
    indent: usize,
    number: Option<u32>,
    words: &'a str,
}

/// A list's item, if the line starts one.
fn item_of(line: &str) -> Option<Item<'_>> {
    let text = line.trim_start_matches(' ');
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (number, after) = match digits {
        0 => (None, text.strip_prefix(['-', '*'])?),
        1..=9 => (text[..digits].parse().ok(), text[digits..].strip_prefix('.')?),
        _ => return None,
    };
    let words = after.trim_start_matches(' ');
    (words.len() < after.len() && !words.trim().is_empty()).then_some(Item { indent: line.len() - text.len(), number, words })
}

/// What starts with this line, if it's more than text.
fn starts(rest: &str, at: At) -> Option<Starts<'_>> {
    let line = rest.split('\n').next().unwrap_or(rest);
    let text = line.trim_start_matches(' ');
    match text.as_bytes().first()? {
        b'>' if !at.quote && at.depth == 0 => {
            if let Some(all) = text.strip_prefix(">>> ") {
                let from = line.len() - all.len();
                return Some(Starts::Quote { lines: rest[from..].into(), len: rest.len() });
            }
            let quoted = |l: &str| l.trim_start_matches(' ').strip_prefix("> ").map(str::len);
            let (mut lines, mut len) = (String::new(), 0);
            for l in rest.split('\n') {
                let Some(words) = quoted(l) else { break };
                if len > 0 {
                    lines.push('\n');
                }
                lines.push_str(&l[l.len() - words..]);
                len += l.len() + 1;
            }
            (len > 0).then(|| Starts::Quote { lines, len: len.min(rest.len()) })
        }
        b'#' | b'-' if line.starts_with('#') || line.starts_with("-#") => {
            let (kind, words) = match line.strip_prefix("-#") {
                Some(w) => (Kind::Small, w),
                None => {
                    let w = line.trim_start_matches('#');
                    (Kind::Heading(u8::try_from(line.len() - w.len()).ok().filter(|n| *n <= 3)?), w)
                }
            };
            let trimmed = words.trim_start_matches(' ');
            if trimmed.len() == words.len() || trimmed.trim().is_empty() {
                return None;
            }
            Some(Starts::Head { kind, words: trimmed.trim_end(), len: (line.len() + 1).min(rest.len()) })
        }
        b'-' | b'*' | b'0'..=b'9' if usize::from(at.depth) < DEEPEST_LIST => list_of(rest),
        _ => None,
    }
}

/// A list: from an item down to the last line that's one or is indented.
fn list_of(rest: &str) -> Option<Starts<'_>> {
    item_of(rest.split('\n').next()?)?;
    let len: usize = rest.split('\n').take_while(|l| (l.starts_with(' ') && !l.trim().is_empty()) || item_of(l).is_some()).map(|l| l.len() + 1).sum();
    Some(Starts::List { len: len.min(rest.len()) })
}

/// `code`, and how long it is with its backticks: as many at its end as at
/// its start. More at its start, and the rest of them are code.
fn code<'a>(rest: &'a str, dead: &mut Dead) -> Option<(&'a str, usize)> {
    let row = |at: usize| rest[at..].len() - rest[at..].trim_start_matches('`').len();
    let n = row(0);
    if n <= dead.code {
        return None;
    }
    let (mut i, mut best) = (n, None);
    while let Some(at) = rest[i..].find('`').map(|a| a + i) {
        let run = row(at);
        if run <= n && best.is_none_or(|(_, r)| run > r) {
            best = Some((at, run));
        }
        if run == n {
            break;
        }
        i = at + run;
    }
    let Some((at, run)) = best else {
        dead.code = n;
        return None;
    };
    let code = &rest[run..at];
    // Spaces that keep a backtick from the ends aren't code.
    let code = code.strip_prefix(' ').filter(|c| c.trim_start_matches(' ').starts_with('`')).unwrap_or(code);
    let code = code.strip_suffix(' ').filter(|c| c.trim_end_matches(' ').ends_with('`')).unwrap_or(code);
    Some((code, at + run))
}

struct Masked<'a> {
    words: &'a str,
    url: String,
    len: usize,
}

/// Each `[` of a text with the `]` that closes it, in order.
fn brackets(s: &str) -> Vec<(usize, usize)> {
    let (mut open, mut out) = (vec![], vec![]);
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'[' => open.push(i),
            b']' => out.extend(open.pop().map(|o| (o, i))),
            _ => {}
        }
    }
    out.sort_unstable();
    out
}

/// `[words](https://…)`, `[words](<https://…>)` and either with a "title",
/// whose words end at `end`.
fn masked(rest: &str, end: usize) -> Option<Masked<'_>> {
    let words = &rest[1..end];
    let after = rest[end + 1..].strip_prefix('(')?.trim_start();
    let (angled, after) = match after.strip_prefix('<') {
        Some(a) => (true, a),
        None => (false, after),
    };
    // Nothing else is one on Discord; and it ends the search here.
    link_here(after)?;
    let (mut url, mut inside, mut stop) = (String::new(), 0, after.len());
    let mut chars = after.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                url.push(chars.next()?.1);
                continue;
            }
            '(' => inside += 1,
            ')' if inside > 0 => inside -= 1,
            ')' => stop = i,
            '>' if angled => stop = i,
            c if c.is_whitespace() => stop = i,
            _ => {}
        }
        if stop < after.len() {
            break;
        }
        url.push(c);
    }
    let after = &after[stop..];
    let after = if angled { after.strip_prefix('>').unwrap_or(after) } else { after };
    let mut tail = after.trim_start();
    if tail.len() < after.len() && tail.starts_with(['"', '\'']) {
        let close = tail[1..].find(['"', '\''])?;
        tail = tail[close + 2..].trim_start();
    }
    let tail = tail.strip_prefix(')')?;
    (is_link(&url) && words.chars().any(|c| !c.is_whitespace())).then(|| Masked { words, url, len: rest.len() - tail.len() })
}

/// Whether all of `url` is a web address, with a site in it.
fn is_link(url: &str) -> bool {
    link_here(url).is_some() && !url.contains(|c: char| c.is_whitespace() || c.is_control()) && !super::address::host(url).is_empty()
}

/// Which style starts here, the words that have it and how long it all is.
fn styled(rest: &str, dead: &mut Dead, style: Style) -> Option<(Style, usize, usize, usize)> {
    let b = rest.as_bytes();
    let ends = |find: fn(&[u8]) -> Close, dead: &mut bool| {
        if *dead {
            return None;
        }
        match find(b) {
            Close::At(words, all) => Some((words, all)),
            Close::Not => None,
            Close::Never => {
                *dead = true;
                None
            }
        }
    };
    match b[0] {
        b'~' => ends(|b| twice(b, b'~', Some(b'_'), false), &mut dead.strike).map(|(e, n)| (Style { strikethrough: true, ..style }, 2, e, n)),
        b'|' => ends(|b| twice(b, b'|', None, false), &mut dead.spoiler).map(|(e, n)| (Style { spoiler: true, ..style }, 2, e, n)),
        c => {
            let star = c == b'*';
            // A row of these closes itself, wherever it stands.
            let row = b.iter().take_while(|n| **n == c).count();
            let mut alone = false;
            let itself = row > 3 && row % 2 == 0;
            let one = if star { ends(single_star, if itself { &mut alone } else { &mut dead.star }) } else { ends(single_low, if itself { &mut alone } else { &mut dead.low }) };
            let two = if star { ends(|b| twice(b, b'*', Some(b'*'), true), &mut dead.strong) } else { ends(|b| twice(b, b'_', Some(b'_'), true), &mut dead.under) };
            // The longest, and italic of two alike.
            match (one, two) {
                (Some((e, n)), other) if other.is_none_or(|(_, m)| n >= m) => Some((Style { italic: true, ..style }, 1, e, n)),
                (_, Some((e, n))) if star => Some((Style { bold: true, ..style }, 2, e, n)),
                (_, Some((e, n))) => Some((Style { underline: true, ..style }, 2, e, n)),
                _ => None,
            }
        }
    }
}

/// How many bytes what a backslash escapes takes with it.
fn escaped(b: &[u8], i: usize) -> usize {
    1 + b.get(i + 1).map_or(0, |c| match c {
        0xf0.. => 4,
        0xe0.. => 3,
        0xc0.. => 2,
        _ => 1,
    })
}

/// `**words**` and the like: up to the next two that `not` doesn't follow,
/// a character at least, past what's `escaped` if it heeds that.
fn twice(b: &[u8], c: u8, not: Option<u8>, escapes: bool) -> Close {
    if b.get(1) != Some(&c) {
        return Close::Not;
    }
    let mut i = 2;
    while i < b.len() {
        if i > 2 && b[i] == c && b.get(i + 1) == Some(&c) && (not.is_none() || b.get(i + 2) != not.as_ref()) {
            return Close::At(i, i + 2);
        }
        i += if escapes && b[i] == b'\\' { escaped(b, i) } else { 1 };
    }
    Close::Never
}

/// `*words*`: not before a space, nor after one.
fn single_star(b: &[u8]) -> Close {
    let space = |i: usize| b.get(i).is_some_and(u8::is_ascii_whitespace);
    if space(1) {
        return Close::Not;
    }
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'*' if b.get(i + 1) == Some(&b'*') => i += 2,
            b'*' if i > 1 => return Close::At(i, i + 1),
            b'*' => return Close::Not,
            b'\\' => i += escaped(b, i),
            _ if space(i) => {
                while space(i) {
                    i += 1;
                }
                if b.get(i) == Some(&b'*') && b.get(i + 1) != Some(&b'*') {
                    return Close::Not;
                }
            }
            _ => i += 1,
        }
    }
    Close::Never
}

/// `_words_`: only where a word ends.
fn single_low(b: &[u8]) -> Close {
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'_' if i > 1 && !b.get(i + 1).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') => return Close::At(i, i + 1),
            b'_' if b.get(i + 1) == Some(&b'_') => i += 2,
            b'_' => return Close::Not,
            b'\\' => i += escaped(b, i),
            _ => i += 1,
        }
    }
    Close::Never
}
