//! Words and styles → Discord's markdown: what a bridge posts there of a
//! message from here. [`super::parse`] the other way.
//!
//! There it must look as it does here. So what somebody typed plainly (a
//! lone `*`, `snake_case`, "1.") can't turn into something, and what's
//! hidden stays hidden. What's written is read back as Discord reads it,
//! and goes only if it says the same: first as it stands, as most messages
//! need nothing, then with backslashes, then with an invisible space beside
//! each marker. If nothing would do, only what's hidden keeps its style; if
//! not even that would, it stays here.

use super::doc::{Doc, Kind, Piece};
use super::parse::parse;
use crate::emoji::is_shortcode;
use crate::rich::{cover, find_links, Style, FENCE};

/// Nobody sees it, and two markers on its sides aren't one.
const APART: char = '\u{200b}';

/// The styles with a marker on each side, the outermost first.
const MARKS: [&str; 4] = ["||", "~~", "**", "*"];

fn flags(s: &mut Style) -> [&mut bool; 4] {
    [&mut s.spoiler, &mut s.strikethrough, &mut s.bold, &mut s.italic]
}

/// What Discord calls an emoji of ours (":owl:" is "<:owl:12>"), if it's
/// there.
type Theirs<'a> = &'a dyn Fn(&str) -> Option<String>;

#[derive(Clone, Copy, PartialEq)]
enum What {
    Words,
    Link,
    Code,
}

/// Letters that are written in one way.
struct Part {
    what: What,
    text: String,
    style: Style,
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Care {
    None,
    /// A backslash before what could be a marker and isn't.
    Escaped,
    /// And nothing beside what is one.
    Apart,
}

/// `words` in posts of at most `most` characters, each with all its markers.
pub(super) fn posts(words: &[(String, Style)], theirs: Theirs, most: usize) -> Vec<String> {
    // A tab is as wide as it likes there, and eight letters to who sends it.
    let letters = words.iter().flat_map(|(t, s)| t.chars().map(|c| (c, *s))).filter(|l| l.0 != '\r');
    let letters: Vec<(char, Style)> = letters.flat_map(|(c, s)| if c == '\t' { vec![(' ', s); 4] } else { vec![(c, s)] }).collect();
    let (mut left, mut out) = (&letters[..], vec![]);
    while !left.is_empty() {
        let mut n = cut(left, most);
        let post = loop {
            let post = write(left[..n].to_vec(), theirs);
            let long = post.chars().count();
            if long <= most || n == 1 {
                break post;
            }
            n = cut(left, (n * most / long).clamp(1, n - 1));
        };
        if !post.trim().is_empty() {
            out.push(post.trim().to_string());
        }
        left = &left[n..];
    }
    out
}

/// How many of `letters` go together, at most `most`: to the end of a line,
/// or of a word, if that isn't long before.
fn cut(letters: &[(char, Style)], most: usize) -> usize {
    if letters.len() <= most {
        return letters.len();
    }
    let after = |end: fn(char) -> bool| letters[most / 2..most].iter().rposition(|l| end(l.0)).map(|i| most / 2 + i + 1);
    after(|c| c == '\n').or_else(|| after(char::is_whitespace)).unwrap_or(most)
}

fn write(mut letters: Vec<(char, Style)>, theirs: Theirs) -> String {
    // Nobody sees what style a space is in where the style starts or ends.
    for m in 0..MARKS.len() {
        bare_edges(letters.iter_mut(), m);
        bare_edges(letters.iter_mut().rev(), m);
    }
    // Our emoji by our names: the reader knows no others.
    let ours = |name: &str| theirs(name).map(|_| format!(":{name}:"));
    for keep in [|s: Style| s, |s: Style| Style { spoiler: s.spoiler, ..Style::default() }] {
        let parts = parts(&letters.iter().map(|(c, s)| (*c, keep(*s))).collect::<Vec<_>>());
        let meant = gist(parts.iter().flat_map(|p| p.text.chars().map(|c| (c, p.style))));
        for care in [Care::None, Care::Escaped, Care::Apart] {
            if seen(&parse(&written(&parts, care, &ours))).is_some_and(|s| gist(s) == meant) {
                return to_nobody(written(&parts, care, theirs));
            }
        }
    }
    let each: Vec<(String, bool)> = letters.iter().map(|(c, s)| (c.to_string(), s.spoiler)).collect();
    let text = cover(each.iter().map(|(c, hidden)| (c.as_str(), *hidden)));
    to_nobody(written(&parts(&text.chars().map(|c| (c, Style::default())).collect::<Vec<_>>()), Care::Escaped, theirs))
}

/// "@everyone" stays two words there, whatever a post may do.
fn to_nobody(post: String) -> String {
    ["everyone", "here"].into_iter().fold(post, |p, all| p.replace(&format!("@{all}"), &format!("@{APART}{all}")))
}

/// Takes a style off the spaces it starts with.
fn bare_edges<'a>(letters: impl Iterator<Item = &'a mut (char, Style)>, mark: usize) {
    let mut inside = false;
    for (c, style) in letters {
        let on = &mut *flags(style)[mark];
        *on &= inside || !c.is_whitespace();
        inside = *on;
    }
}

/// What's seen of letters: of the spaces between words that there are some,
/// or a line break.
fn gist(letters: impl IntoIterator<Item = (char, Style)>) -> Vec<(char, Style)> {
    let mut out: Vec<(char, Style)> = vec![];
    let mut gap = None;
    for (c, style) in letters.into_iter().filter(|l| l.0 != APART) {
        if c.is_whitespace() {
            gap = if c == '\n' { Some('\n') } else { gap.or(Some(' ')) };
            continue;
        }
        if let Some(gap) = gap.take().filter(|_| !out.is_empty()) {
            out.push((gap, Style::default()));
        }
        out.push((c, style));
    }
    out
}

/// A post's letters, if it has nothing that a message from here hasn't.
fn seen(doc: &Doc) -> Option<Vec<(char, Style)>> {
    let mut out = vec![];
    for b in &doc.blocks {
        if b.quote || b.depth > 0 || b.marker.is_some() || !matches!(b.kind, Kind::Text | Kind::Code) {
            return None;
        }
        out.push(('\n', Style::default()));
        for p in &b.pieces {
            if matches!(p, Piece::Link(l) if l.masked()) {
                return None;
            }
            out.extend(p.runs().iter().flat_map(|r| r.text.chars().map(|c| (c, r.style))));
        }
    }
    Some(out)
}

fn parts(letters: &[(char, Style)]) -> Vec<Part> {
    let text: String = letters.iter().map(|l| l.0).collect();
    let mut out = Parts::default();
    // Links, by which letters they are: none in code, but not in pieces for
    // some of it that is.
    let (mut links, mut byte, mut n) = (vec![], 0, 0);
    for l in find_links(&text) {
        let from = n + text[byte..l.start].chars().count();
        let to = from + text[l.clone()].chars().count();
        (byte, n) = (l.end, to);
        if !letters[from..to].iter().all(|l| l.1.monospace) {
            links.push((from, to));
        }
    }
    let (mut links, mut i) = (links.into_iter().peekable(), 0);
    while i < letters.len() {
        if let Some((_, to)) = links.next_if(|l| l.0 == i) {
            out.link(&letters[i..to]);
            i = to;
            continue;
        }
        let stop = links.peek().map_or(letters.len(), |l| l.0);
        let style = letters[i].1;
        let end = i + letters[i..stop].iter().take_while(|l| l.1 == style).count();
        let run: String = letters[i..end].iter().map(|l| l.0).collect();
        let edge = |l: Option<&(char, Style)>| l.is_none_or(|l| l.0 == '\n');
        match style.monospace {
            true => out.code(&run, style, edge(i.checked_sub(1).and_then(|b| letters.get(b))), edge(letters.get(end))),
            false => out.words(&run, style),
        }
        i = end;
    }
    out.0
}

/// `style` without those whose marker is in `text`, where a backslash is a
/// backslash.
fn fits(text: &str, style: Style) -> Style {
    Style { strikethrough: style.strikethrough && !text.contains("~~"), bold: style.bold && !text.contains("**"), italic: style.italic && !text.contains('*'), ..style }
}

#[derive(Default)]
struct Parts(Vec<Part>);

impl Parts {
    fn push(&mut self, what: What, text: &str, style: Style) {
        match self.0.last_mut() {
            _ if text.is_empty() => {}
            Some(last) if what == What::Words && last.what == what && last.style == style => last.text.push_str(text),
            _ => self.0.push(Part { what, text: text.into(), style }),
        }
    }

    /// `* a*` isn't slanted there.
    fn words(&mut self, text: &str, style: Style) {
        let bare = Style { italic: false, ..style };
        let inner = text.trim_start();
        self.push(What::Words, &text[..text.len() - inner.len()], bare);
        let words = inner.trim_end();
        self.push(What::Words, words, style);
        self.push(What::Words, &inner[words.len()..], bare);
    }

    /// A link is one thing, in the styles that all of it has.
    fn link(&mut self, letters: &[(char, Style)]) {
        let url: String = letters.iter().map(|l| l.0).collect();
        let all = |f: fn(&Style) -> bool| letters.iter().all(|l| f(&l.1));
        let spoiler = letters.iter().any(|l| l.1.spoiler);
        let style = fits(&url, Style { spoiler, strikethrough: all(|s| s.strikethrough), bold: all(|s| s.bold), italic: all(|s| s.italic), ..Style::default() });
        // The same address, and no end of what's hidden.
        let url = if spoiler { url.replace('|', "%7C") } else { url };
        self.push(What::Link, &url, style);
    }

    /// Code: a block if it has lines to itself, or each line of it.
    fn code(&mut self, text: &str, style: Style, starts: bool, ends: bool) {
        let words = Style { monospace: false, ..style };
        let inner = text.trim_start_matches('\n');
        let breaks = &text[..text.len() - inner.len()];
        self.words(breaks, words);
        let code = inner.trim_end_matches('\n');
        let after = &inner[code.len()..];
        // Nothing in it has a backslash, so what would end the hidden words
        // can't be in code.
        let hides = |t: &str| !(style.spoiler && t.contains("||"));
        if code.contains('\n') && (starts || !breaks.is_empty()) && (ends || !after.is_empty()) && !code.contains(FENCE) && !code.trim().is_empty() && hides(code) {
            self.push(What::Code, code, fits(code, style));
        } else {
            for (i, line) in code.split('\n').enumerate() {
                if i > 0 {
                    self.words("\n", words);
                }
                match ticks(line).is_some() && !line.trim().is_empty() && hides(line) {
                    true => self.push(What::Code, line, fits(line, style)),
                    false => self.words(line, words),
                }
            }
        }
        self.words(after, words);
    }
}

/// How many backticks can stand around `code`: as many as never stand in
/// it. Three are a block.
fn ticks(code: &str) -> Option<usize> {
    (1..=2).find(|n| !code.split(|c| c != '`').any(|row| row.len() == *n))
}

fn written(parts: &[Part], care: Care, theirs: Theirs) -> String {
    let mut w = Writer { out: String::new(), care, theirs, open: vec![], marker: false, line: Line::Start };
    for (i, p) in parts.iter().enumerate() {
        w.style(p.style);
        match p.what {
            What::Words => w.words(&p.text),
            What::Code => w.code(&p.text),
            What::Link => w.link(&p.text, i.checked_sub(1).map(|b| &parts[b]), parts.get(i + 1), p.style),
        }
    }
    w.style(Style::default());
    w.out
}

/// What the line has had so far.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// Spaces, if anything.
    Start,
    /// And a number.
    Number,
    Words,
}

struct Writer<'a> {
    out: String,
    care: Care,
    theirs: Theirs<'a>,
    /// The markers we're inside of, by their places in [`MARKS`].
    open: Vec<usize>,
    /// The last thing written is a marker.
    marker: bool,
    line: Line,
}

impl Writer<'_> {
    fn style(&mut self, mut style: Style) {
        let on = flags(&mut style);
        let want: Vec<usize> = (0..MARKS.len()).filter(|m| *on[*m]).collect();
        let stay = self.open.iter().zip(&want).take_while(|(a, b)| a == b).count();
        for m in self.open.split_off(stay).into_iter().rev() {
            // `||a\|||` would end before the last of its words.
            self.mark(MARKS[m], m < 2 && !self.marker);
        }
        // `*a***b**`: whose are the three? (`***both***` is fine.)
        let mut beside = self.marker;
        for m in want.into_iter().skip(stay) {
            self.mark(MARKS[m], std::mem::take(&mut beside));
            self.open.push(m);
        }
    }

    /// A marker; `apart` from the same before it.
    fn mark(&mut self, marker: &str, apart: bool) {
        let same = self.out.ends_with(&marker[..1]);
        if (apart && same) || (self.care == Care::Apart && !self.out.is_empty()) {
            self.out.push(APART);
        }
        self.out.push_str(marker);
        self.marker = true;
    }

    fn words(&mut self, text: &str) {
        let mut i = 0;
        while let Some(c) = text[i..].chars().next() {
            let after = &text[i + c.len_utf8()..];
            if c == ':' {
                if let Some(name) = after.split_once(':').map(|(n, _)| n).filter(|n| is_shortcode(n)) {
                    if let Some(emoji) = (self.theirs)(name) {
                        self.out.push_str(&emoji);
                        self.line = Line::Words;
                        i += name.len() + 2;
                        continue;
                    }
                    // Discord draws those it knows; a time's no emoji.
                    if name.contains(|c: char| !c.is_ascii_digit()) || ["100", "1234"].contains(&name) {
                        self.out.push('\\');
                    }
                }
            }
            let could = match c {
                '\\' | '*' | '_' | '~' | '|' | '`' | '[' => true,
                '<' if markup(after) => {
                    self.out.push('\\');
                    false
                }
                '<' => true,
                '>' | '#' | '-' => self.line == Line::Start,
                // An address is a part of its own.
                ':' => after.starts_with("//"),
                '.' => self.line == Line::Number,
                _ => false,
            };
            if could && self.care >= Care::Escaped {
                self.out.push('\\');
            }
            self.out.push(c);
            self.line = match (self.line, c) {
                (_, '\n') => Line::Start,
                (Line::Start, ' ') => Line::Start,
                (Line::Start | Line::Number, '0'..='9') => Line::Number,
                _ => Line::Words,
            };
            i += c.len_utf8();
        }
        self.marker = false;
    }

    fn code(&mut self, text: &str) {
        match ticks(text) {
            _ if text.contains('\n') => self.out.push_str(&format!("{FENCE}\n{text}\n{FENCE}")),
            n => {
                let ticks = "`".repeat(n.unwrap_or(1));
                let space = |at_end: bool| if at_end { " " } else { "" };
                self.mark(&ticks, true);
                self.out.push_str(space(text.trim_start_matches(' ').starts_with('`')));
                self.out.push_str(text);
                self.out.push_str(space(text.trim_end_matches(' ').ends_with('`')));
                self.out.push_str(&ticks);
            }
        }
        (self.marker, self.line) = (true, Line::Words);
    }

    /// An address in `<>`, which aren't shown, goes only as far as it goes
    /// here, but has no preview there: where something touches it that
    /// Discord would take for more of it.
    fn link(&mut self, url: &str, before: Option<&Part>, after: Option<&Part>, style: Style) {
        let glued = before.is_some_and(|p| p.text.ends_with(char::is_alphanumeric));
        let next = after.and_then(|p| Some((p.text.chars().next()?, p.style == style)));
        let runs_on = next.is_some_and(|(c, same)| !c.is_whitespace() && !(same && ".,:;\"')]".contains(c)));
        match glued || runs_on || self.care == Care::Apart {
            true => self.out.push_str(&format!("<{url}>")),
            false => self.out.push_str(url),
        }
        (self.marker, self.line) = (false, Line::Words);
    }
}

/// Whether it's Discord's own markup, `<` before it: a mention, a channel,
/// an emoji, a time, a command.
fn markup(after: &str) -> bool {
    ["@", "#", "/", ":", "a:", "t:", "id:"].iter().any(|m| after.starts_with(m))
}
