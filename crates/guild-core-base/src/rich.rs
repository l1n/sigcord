//! Mentions and text formatting.
//!
//! On the wire, Signal keeps the text plain and describes formatting as
//! ranges over it, measured in UTF-16 code units: a style (bold, italic,
//! spoiler, strikethrough, monospace) or a mention, where the text holds one
//! U+FFFC placeholder and the range names the person.
//!
//! People type Discord's way: `**bold**`, `*italic*` or `_italic_`,
//! `~~strike~~`, `` `code` ``, `||spoiler||`, and `<@aci>` for a mention (what
//! a mention picker inserts). [`compose`] turns that into Signal's body and
//! ranges, so official Signal apps show the same formatting; [`render`]
//! turns Signal's form into styled spans for display, with web links and
//! the group mentions that count marked, so the apps only draw them.

use crate::emoji::{self, Segment};
use crate::ids::Aci;
use crate::manifest::Manifest;
use serde::{Deserialize, Serialize};
use std::ops::Range;

mod cover;
mod lines;
mod source;
pub use cover::{cover, covered, covered_spans, COVER};
pub use lines::{lines, right_to_left};
pub use source::source;

/// Signal's placeholder for a mention.
pub const MENTION: char = '\u{FFFC}';

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum RangeKind {
    Mention { aci: Aci },
    Bold,
    Italic,
    Spoiler,
    Strikethrough,
    Monospace,
}

/// A range of a message body, in UTF-16 code units (Signal's measure).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyRange {
    pub start: u32,
    pub length: u32,
    pub kind: RangeKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strikethrough: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub monospace: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub spoiler: bool,
    /// Discord's ([`crate::discord`]): Signal has no such style.
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Style {
    fn with(mut self, k: &RangeKind) -> Style {
        match k {
            RangeKind::Bold => self.bold = true,
            RangeKind::Italic => self.italic = true,
            RangeKind::Strikethrough => self.strikethrough = true,
            RangeKind::Monospace => self.monospace = true,
            RangeKind::Spoiler => self.spoiler = true,
            RangeKind::Mention { .. } => {}
        }
        self
    }
}

/// A run of a message as shown: a text, emoji or custom emoji segment, its
/// style, and for a mention whom it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub segment: Segment,
    #[serde(default)]
    pub style: Style,
    /// The mentioned person's ACI; the segment's text is "@Name".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mention: Option<String>,
    /// A web link: where it goes (the text is the link, unless it's
    /// `masked`). Never in code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A link under other words ([`crate::discord`]): they don't say where
    /// it goes, so the app does, before it opens it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub masked: bool,
    /// A group mention that counts (@everyone, @here or a role): its place
    /// in the message's `group_mentions`, for its colour. Exactly those
    /// that notify (see [`Manifest::group_mention_ranges`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u16>,
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// What a backslash makes plain text, as in Discord: a character of a
/// marker, or the `<` of a mention.
const ESCAPABLE: [char; 6] = ['*', '_', '~', '|', '`', '<'];

/// Discord-style text → Signal body and ranges. Unmatched markers stay as
/// typed; nothing is parsed inside a code span or block ([`fenced`]); `\*`
/// is a plain `*`. A backslash before anything else is just one, so only those right before
/// a marker are written twice (`C:\\**x**`).
pub fn compose(text: &str) -> (String, Vec<BodyRange>) {
    let mut body = String::new();
    let mut ranges = vec![];
    // Open markers: (marker, kind, start in UTF-16 units of `body`,
    // byte position in `body` where the marker text would go back).
    let mut open: Vec<(&'static str, RangeKind, u32, usize)> = vec![];
    let markers: [(&'static str, RangeKind); 6] = [
        ("**", RangeKind::Bold),
        ("~~", RangeKind::Strikethrough),
        ("||", RangeKind::Spoiler),
        ("*", RangeKind::Italic),
        ("_", RangeKind::Italic),
        ("`", RangeKind::Monospace),
    ];
    let mut rest = text;
    'outer: while !rest.is_empty() {
        if rest.starts_with('\\') {
            let after = rest.trim_start_matches('\\');
            let n = rest.len() - after.len();
            let escaping = after.starts_with(ESCAPABLE);
            body.extend(std::iter::repeat_n('\\', if escaping { n / 2 } else { n }));
            rest = after;
            if escaping && n % 2 == 1 {
                body.push_str(&after[..1]);
                rest = &after[1..];
            }
            continue;
        }
        // A mention: <@aci>
        if let Some(after) = rest.strip_prefix("<@") {
            if let Some(end) = after.find('>') {
                let aci = &after[..end];
                if is_aci(aci) {
                    ranges.push(BodyRange { start: utf16_len(&body), length: 1, kind: RangeKind::Mention { aci: Aci(aci.into()) } });
                    body.push(MENTION);
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        // A code block, before a backtick means anything by itself.
        if let Some((code, after)) = rest.strip_prefix(FENCE).and_then(fenced) {
            ranges.push(BodyRange { start: utf16_len(&body), length: utf16_len(code), kind: RangeKind::Monospace });
            body.push_str(code);
            rest = after;
            continue;
        }
        for (m, kind) in &markers {
            if let Some(after) = rest.strip_prefix(m) {
                // `_` only at word boundaries, so snake_case stays as typed.
                let word_before = body.chars().last().map(|c| c.is_alphanumeric()).unwrap_or(false);
                let word_after = after.chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false);
                let opening_ok = *m != "_" || !word_before;
                let closing_ok = *m != "_" || !word_after;
                // "***" ending `*this***`: the `*` opened last closes first.
                if *m == "**" && after.starts_with('*') && open.last().is_some_and(|o| o.0 == "*" && utf16_len(&body) > o.2) && !body.ends_with(char::is_whitespace) {
                    continue;
                }
                if let Some(i) = open.iter().rposition(|(om, ..)| om == m).filter(|_| closing_ok) {
                    // Close (only if something is inside). Markers opened
                    // inside and never closed were literal text.
                    if utf16_len(&body) > open[i].2 {
                        let mut inner = open.split_off(i + 1);
                        let (_, k, start, _) = open.pop().unwrap();
                        // "***both** one*": those opened at one place may
                        // close in either order.
                        if m.starts_with('*') && inner.iter().all(|o| o.0.starts_with('*') && o.2 == start) {
                            open.append(&mut inner);
                        }
                        restore(&mut body, &mut ranges, inner);
                        let len = utf16_len(&body) - start;
                        ranges.push(BodyRange { start, length: len, kind: k });
                        rest = after;
                        continue 'outer;
                    }
                } else if *m == "`" {
                    // Code: everything up to the closing backtick, verbatim.
                    if let Some(end) = after.find('`').filter(|e| *e > 0) {
                        let start = utf16_len(&body);
                        body.push_str(&after[..end]);
                        ranges.push(BodyRange { start, length: utf16_len(&after[..end]), kind: RangeKind::Monospace });
                        rest = &after[end + 1..];
                        continue 'outer;
                    }
                } else if opening_ok && !open.iter().any(|(om, ..)| om == m) && !after.starts_with(char::is_whitespace) && !after.is_empty() {
                    open.push((m, kind.clone(), utf16_len(&body), body.len()));
                    rest = after;
                    continue 'outer;
                }
            }
        }
        let c = rest.chars().next().unwrap();
        body.push(c);
        rest = &rest[c.len_utf8()..];
    }
    // Unclosed markers were literal text after all: put them back.
    restore(&mut body, &mut ranges, open);
    ranges.sort_by_key(|r| (r.start, r.length));
    (body, ranges)
}

/// What opens and closes a code block.
pub(crate) const FENCE: &str = "```";

/// A code block, from just after its opening fence: its code and what
/// follows the closing one, as Discord reads it. A first line that's only a
/// language's name says how to colour it there and isn't shown; nor are the
/// line breaks next to the fences. Signal has one style for code, so it's
/// Monospace like any other. Unread, two backticks showed at each end.
pub(crate) fn fenced(after: &str) -> Option<(&str, &str)> {
    let block = |s: &'_ str| -> Option<(usize, usize)> {
        let code = s.trim_start_matches('\n');
        let first = code.chars().next()?.len_utf8();
        let end = first + code[first..].find(FENCE)?;
        let from = s.len() - code.len();
        Some((from, from + end))
    };
    let language = after.find('\n').filter(|n| *n > 0 && after[..*n].chars().all(|c| c.is_ascii_alphanumeric() || "_+-.#".contains(c)));
    // With nothing under it, the name is the code.
    let (from, end) = language.and_then(|n| block(&after[n + 1..]).map(|(a, b)| (a + n + 1, b + n + 1))).or_else(|| block(after))?;
    Some((after[from..end].trim_end_matches('\n'), &after[end + FENCE.len()..]))
}

/// Put markers that never closed back into the text, shifting ranges.
fn restore(body: &mut String, ranges: &mut [BodyRange], open: Vec<(&'static str, RangeKind, u32, usize)>) {
    for (m, _, _, at) in open.into_iter().rev() {
        let shift = utf16_len(m);
        let at16 = utf16_len(&body[..at]);
        body.insert_str(at, m);
        for r in ranges.iter_mut() {
            if r.start >= at16 {
                r.start += shift;
            } else if r.start + r.length > at16 {
                r.length += shift;
            }
        }
    }
}

/// Whether `s` is an ACI as written in a mention (`<@aci>`): a UUID.
pub fn is_aci(s: &str) -> bool {
    s.len() == 36 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Body and ranges → display text with mentions as "@Name" (for search, and
/// clients that don't render spans). Spoilers are in it: where it stands for
/// the message somewhere else, [`covered`].
pub fn plain(body: &str, ranges: &[BodyRange], name_of: &dyn Fn(&Aci) -> String) -> String {
    render_runs(body, ranges, name_of, &[], &[]).into_iter().map(|r| r.text).collect()
}

/// Body and ranges → styled spans, with emoji and the server's custom
/// emoji split out as usual, web links marked ([`find_links`], outside
/// code), and `groups`: the group mentions that count, as byte ranges of
/// `body` and their place in the message's list (from
/// [`Manifest::group_mention_ranges`]).
pub fn render(body: &str, ranges: &[BodyRange], name_of: &dyn Fn(&Aci) -> String, manifest: Option<&Manifest>, groups: &[(Range<usize>, u16)]) -> Vec<Span> {
    let links = find_links(&outside_code(body, ranges));
    let mut out = vec![];
    for run in render_runs(body, ranges, name_of, &links, groups) {
        let Run { text, style, mention, link, group } = run;
        if mention.is_some() {
            out.push(Span { segment: Segment::Text { text }, style, mention, link: None, masked: false, group: None });
            continue;
        }
        // Code, links and group mentions show verbatim: no emoji images
        // or shortcodes inside.
        let segs = if style.monospace || link.is_some() || group.is_some() { vec![Segment::Text { text }] } else { emoji::segment(&text, manifest) };
        let link = link.map(|r| body[r].to_string());
        out.extend(segs.into_iter().map(|segment| Span { segment, style, mention: None, link: link.clone(), masked: false, group }));
    }
    out
}

/// Web links in text, as Discord finds them: `http://` or `https://` (any
/// case), not straight after a letter or digit, up to a space, `<` or
/// `>`; the sentence's punctuation after one isn't part of it, nor a
/// closing bracket it didn't open, so "(https://example.org)." links
/// "https://example.org". As byte ranges of `text`.
pub fn find_links(text: &str) -> Vec<Range<usize>> {
    let (mut out, mut from) = (vec![], 0);
    while let Some((i, scheme)) = next_scheme(text, from) {
        from = i + scheme;
        if text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric()) {
            continue;
        }
        let end = link_end(text, i);
        let url = trimmed_link(&text[i..end]);
        if url.len() > scheme {
            out.push(i..i + url.len());
        }
        from = end.max(from);
    }
    out
}

/// The link that starts right at the start of `text`, if one does.
pub(crate) fn link_here(text: &str) -> Option<&str> {
    let scheme = scheme(text.as_bytes())?;
    let url = trimmed_link(&text[..link_end(text, 0)]);
    (url.len() > scheme).then_some(url)
}

/// `http://` or `https://`, in any case: how long it is.
fn scheme(text: &[u8]) -> Option<usize> {
    [&b"https://"[..], b"http://"].into_iter().find(|s| text.len() >= s.len() && text[..s.len()].eq_ignore_ascii_case(s)).map(<[u8]>::len)
}

fn next_scheme(text: &str, from: usize) -> Option<(usize, usize)> {
    let b = text.as_bytes();
    (from..b.len()).filter(|i| matches!(b[*i], b'h' | b'H')).find_map(|i| Some((i, scheme(&b[i..])?)))
}

/// Where the word that starts as a link at `at` ends.
fn link_end(text: &str, at: usize) -> usize {
    text[at..].find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == MENTION).map_or(text.len(), |e| at + e)
}

/// A link without the sentence's punctuation after it.
fn trimmed_link(mut url: &str) -> &str {
    // Counted once: many closing brackets at its end would count it again each.
    let count = |c: char| url.matches(c).count();
    let (mut round, mut square) = ((count('('), count(')')), (count('['), count(']')));
    while let Some(last) = url.chars().next_back() {
        let cut = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' => true,
            ')' => round.0 < round.1,
            ']' => square.0 < square.1,
            _ => false,
        };
        if !cut {
            break;
        }
        round.1 -= usize::from(last == ')');
        square.1 -= usize::from(last == ']');
        url = &url[..url.len() - last.len_utf8()];
    }
    url
}

/// `body` with its code and mention placeholders blanked to spaces, byte
/// for byte: what links and group mentions are looked for in, so a link or
/// "@everyone" in `code` is just text (Discord's way).
pub fn outside_code(body: &str, ranges: &[BodyRange]) -> String {
    if !ranges.iter().any(|r| r.kind == RangeKind::Monospace) && !body.contains(MENTION) {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    let mut pos: u32 = 0;
    for c in body.chars() {
        let code = ranges.iter().any(|r| r.kind == RangeKind::Monospace && r.start <= pos && pos < r.start.saturating_add(r.length));
        pos += c.len_utf16() as u32;
        if code || c == MENTION {
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
        } else {
            out.push(c);
        }
    }
    out
}

/// A run of text as shown: its style, the person it mentions, and the
/// link (a byte range of the body) and group mention it's part of.
struct Run {
    text: String,
    style: Style,
    mention: Option<String>,
    link: Option<Range<usize>>,
    group: Option<u16>,
}

fn render_runs(body: &str, ranges: &[BodyRange], name_of: &dyn Fn(&Aci) -> String, links: &[Range<usize>], groups: &[(Range<usize>, u16)]) -> Vec<Run> {
    let mut runs: Vec<Run> = vec![];
    let mut pos: u32 = 0; // UTF-16 offset
    let mut skip_until: u32 = 0;
    for (at, c) in body.char_indices() {
        let here = pos;
        pos += c.len_utf16() as u32;
        if here < skip_until {
            continue;
        }
        let style = ranges
            .iter()
            .filter(|r| r.start <= here && here < r.start.saturating_add(r.length))
            .fold(Style::default(), |s, r| s.with(&r.kind));
        if let Some((r, aci)) = ranges.iter().find_map(|r| match &r.kind {
            RangeKind::Mention { aci } if r.start == here => Some((r, aci)),
            _ => None,
        }) {
            skip_until = here + r.length.max(1);
            runs.push(Run { text: format!("@{}", name_of(aci)), style, mention: Some(aci.0.clone()), link: None, group: None });
            continue;
        }
        if c == MENTION {
            continue; // a placeholder with no mention range: nothing to show
        }
        let link = links.iter().find(|l| l.contains(&at)).cloned();
        let group = groups.iter().find(|g| g.0.contains(&at));
        let (group_at, group) = (group.map(|g| g.0.start), group.map(|g| g.1));
        match runs.last_mut() {
            Some(r) if r.mention.is_none() && r.style == style && r.link == link && r.group == group && (group.is_none() || last_group_at(groups, at) == group_at) => r.text.push(c),
            _ => runs.push(Run { text: c.to_string(), style, mention: None, link, group }),
        }
    }
    runs
}

/// [`plain`]'s text, each stretch of it with its style.
pub(crate) fn styled(body: &str, ranges: &[BodyRange], name_of: &dyn Fn(&Aci) -> String) -> Vec<(String, Style)> {
    render_runs(body, ranges, name_of, &[], &[]).into_iter().map(|r| (r.text, r.style)).collect()
}

/// Where the group mention holding the character before `at` starts, so
/// two mentions of one group side by side stay two runs.
fn last_group_at(groups: &[(Range<usize>, u16)], at: usize) -> Option<usize> {
    at.checked_sub(1).and_then(|b| groups.iter().find(|g| g.0.contains(&b)).map(|g| g.0.start))
}

/// Body and ranges → Discord-style text, for reading what was typed (a
/// command's options). To edit a message, [`source`], which [`compose`]
/// reads back the same whatever is in it.
pub fn markdown(body: &str, ranges: &[BodyRange]) -> String {
    fn marker(k: &RangeKind) -> &'static str {
        match k {
            RangeKind::Bold => "**",
            RangeKind::Italic => "*",
            RangeKind::Strikethrough => "~~",
            RangeKind::Spoiler => "||",
            RangeKind::Monospace => "`",
            RangeKind::Mention { .. } => "",
        }
    }
    let mut out = String::new();
    let mut open: Vec<&'static str> = vec![];
    let mut pos: u32 = 0;
    let mut skip_until = 0;
    let styles: Vec<&BodyRange> = ranges.iter().filter(|r| !matches!(r.kind, RangeKind::Mention { .. })).collect();
    for c in body.chars() {
        let here = pos;
        pos += c.len_utf16() as u32;
        if here < skip_until {
            continue;
        }
        let mut want: Vec<&'static str> = vec![];
        for r in &styles {
            let m = marker(&r.kind);
            if r.start <= here && here < r.start.saturating_add(r.length) && !want.contains(&m) {
                want.push(m);
            }
        }
        // Close what ends here (and what was opened after it), then open
        // what starts.
        if let Some(i) = open.iter().position(|m| !want.contains(m)) {
            for m in open.drain(i..).rev() {
                out.push_str(m);
            }
        }
        for m in want {
            if !open.contains(&m) {
                out.push_str(m);
                open.push(m);
            }
        }
        if let Some((r, aci)) = ranges.iter().find_map(|r| match &r.kind {
            RangeKind::Mention { aci } if r.start == here => Some((r, aci)),
            _ => None,
        }) {
            skip_until = here + r.length.max(1);
            out.push_str(&format!("<@{}>", aci.0));
            continue;
        }
        out.push(c);
    }
    for m in open.into_iter().rev() {
        out.push_str(m);
    }
    out
}

/// Does this message mention `who`?
pub fn mentions(ranges: &[BodyRange], who: &Aci) -> bool {
    ranges.iter().any(|r| matches!(&r.kind, RangeKind::Mention { aci } if aci == who))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "a9a9a9a9-0000-4000-8000-00000000a9a9";

    fn name(a: &Aci) -> String {
        if a.0 == A { "Ada".into() } else { "?".into() }
    }

    #[test]
    fn a_code_block_has_no_backticks_left() {
        let block = |typed: &str| {
            let (b, r) = compose(typed);
            let code: Vec<String> = r.iter().filter(|r| r.kind == RangeKind::Monospace).map(|r| b.chars().skip(r.start as usize).take(r.length as usize).collect()).collect();
            (b, code)
        };
        let is = |typed: &str, body: &str, code: &str| assert_eq!(block(typed), (body.to_string(), vec![code.to_string()]), "{typed:?}");
        is("```\nlet x = a * b;\n```", "let x = a * b;", "let x = a * b;");
        is("look:\n```\none\n\n  two\n```\nand after", "look:\none\n\n  two\nand after", "one\n\n  two");
        is("```rust\nfn main() {}\n```", "fn main() {}", "fn main() {}");
        is("```one line```", "one line", "one line");
        is("```not a language\nx```", "not a language\nx", "not a language\nx");
        is("```rust\n```", "rust", "rust");
        is("```\na `tick` b\n```", "a `tick` b", "a `tick` b");
        is("**bold ```x```**", "bold x", "x");
        // Not a block: as typed.
        for typed in ["```", "``````", "```never closed", "\\`\\`\\`x"] {
            assert_eq!(block(typed), (typed.replace('\\', ""), vec![]), "{typed:?}");
        }
    }

    #[test]
    fn markdown_becomes_signal_ranges() {
        let (b, r) = compose("**bold** and *it* ~~gone~~ ||secret|| `x*y*`");
        assert_eq!(b, "bold and it gone secret x*y*");
        let kinds: Vec<_> = r.iter().map(|r| (r.start, r.length, r.kind.clone())).collect();
        assert_eq!(
            kinds,
            vec![
                (0, 4, RangeKind::Bold),
                (9, 2, RangeKind::Italic),
                (12, 4, RangeKind::Strikethrough),
                (17, 6, RangeKind::Spoiler),
                (24, 4, RangeKind::Monospace),
            ]
        );
    }

    #[test]
    fn mentions_become_placeholders() {
        let (b, r) = compose(&format!("hi <@{A}>!"));
        assert_eq!(b, "hi \u{FFFC}!");
        assert_eq!(r, vec![BodyRange { start: 3, length: 1, kind: RangeKind::Mention { aci: Aci(A.into()) } }]);
        assert_eq!(plain(&b, &r, &name), "hi @Ada!");
        assert!(mentions(&r, &Aci(A.into())));
    }

    #[test]
    fn markdown_round_trips() {
        for s in [
            "**bold** and *it* ~~gone~~ ||secret|| `x*y*`".to_string(),
            format!("hi <@{A}>, **look at *this***"),
            "plain 🦉 text".to_string(),
        ] {
            let (b, r) = compose(&s);
            let md = markdown(&b, &r);
            assert_eq!(compose(&md), (b, r), "{s} → {md}");
        }
    }

    #[test]
    fn unmatched_markers_stay() {
        assert_eq!(compose("2 * 3 = 6").0, "2 * 3 = 6");
        assert_eq!(compose("**not closed").0, "**not closed");
        assert_eq!(compose("a ** b").0, "a ** b");
        let (b, r) = compose("**bold *open**");
        assert_eq!(b, "bold *open");
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].start, r[0].length), (0, 10));
        assert_eq!(compose("snake_case_name").0, "snake_case_name");
        assert_eq!(compose("_it_ works").0, "it works");
    }

    #[test]
    fn utf16_offsets_with_astral_chars() {
        // 🦉 is two UTF-16 units.
        let (b, r) = compose("🦉 **owl**");
        assert_eq!(b, "🦉 owl");
        assert_eq!((r[0].start, r[0].length), (3, 3));
        let spans = render(&b, &r, &name, None, &[]);
        let bold: String = spans.iter().filter(|s| s.style.bold).map(|s| match &s.segment {
            Segment::Text { text } => text.clone(),
            _ => String::new(),
        }).collect();
        assert_eq!(bold, "owl");
    }

    #[test]
    fn rendering_styles_and_mentions() {
        let body = format!("hey \u{FFFC}, look");
        let r = vec![
            BodyRange { start: 4, length: 1, kind: RangeKind::Mention { aci: Aci(A.into()) } },
            BodyRange { start: 7, length: 4, kind: RangeKind::Bold },
        ];
        let spans = render(&body, &r, &name, None, &[]);
        assert!(spans.iter().any(|s| s.mention.as_deref() == Some(A) && s.segment == Segment::Text { text: "@Ada".into() }));
        assert!(spans.iter().any(|s| s.style.bold && s.segment == Segment::Text { text: "look".into() }));
        // Out-of-range or overlapping ranges from other clients don't panic.
        let junk = vec![BodyRange { start: 100, length: 5, kind: RangeKind::Bold }, BodyRange { start: 0, length: u32::MAX, kind: RangeKind::Italic }];
        let _ = render(&body, &junk, &name, None, &[]);
    }

    fn links_in(text: &str) -> Vec<&str> {
        find_links(text).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn links_as_discord_finds_them() {
        assert_eq!(links_in("see https://a.org/x. And http://b.io!"), ["https://a.org/x", "http://b.io"]);
        assert_eq!(links_in("(https://example.org)"), ["https://example.org"], "the brackets around it aren't part of it");
        assert_eq!(links_in("https://a.org]"), ["https://a.org"]);
        assert_eq!(links_in("https://en.wikipedia.org/wiki/Owl_(bird)"), ["https://en.wikipedia.org/wiki/Owl_(bird)"], "a bracket it opened stays");
        assert_eq!(links_in("HTTPS://A.ORG/Path"), ["HTTPS://A.ORG/Path"]);
        assert_eq!(links_in("<https://a.org>"), ["https://a.org"]);
        assert_eq!(links_in("say \"https://a.org/q?x=1&y=2\""), ["https://a.org/q?x=1&y=2"]);
        assert_eq!(links_in("me@https://a.org"), ["https://a.org"]);
        assert!(links_in("foohttps://a.org").is_empty(), "not inside a word");
        assert!(links_in("https:// and http://.").is_empty(), "nothing after the scheme");
        assert!(links_in("ftp://a.org httpx://b").is_empty());
        assert_eq!(links_in("🦉 https://ö.example/ü"), ["https://ö.example/ü"]);
    }

    #[test]
    fn code_hides_links_and_mentions() {
        let (b, r) = compose("`https://a.org @everyone` https://b.org");
        let masked = outside_code(&b, &r);
        assert_eq!(masked.len(), b.len());
        assert_eq!(links_in(&masked), ["https://b.org"]);
        assert!(!masked.contains("@everyone"));
        // A mention's placeholder ends a link.
        let body = format!("https://a.org/{MENTION}x");
        assert_eq!(links_in(&outside_code(&body, &[])), ["https://a.org/"]);
    }

    #[test]
    fn spans_mark_links_and_groups() {
        let (b, r) = compose("**go https://a.org/x.** `https://no.org` @Night Shift 🦉");
        let at = b.find("@Night").unwrap();
        let spans = render(&b, &r, &name, None, &[(at..at + "@Night Shift".len(), 1)]);
        let text = |s: &Span| match &s.segment {
            Segment::Text { text } => text.clone(),
            _ => String::new(),
        };
        let link: Vec<_> = spans.iter().filter(|s| s.link.is_some()).collect();
        assert_eq!(link.len(), 1, "{spans:?}");
        assert_eq!((text(link[0]), link[0].link.as_deref(), link[0].style.bold), ("https://a.org/x".into(), Some("https://a.org/x"), true));
        assert!(spans.iter().any(|s| s.link.is_none() && s.style.monospace && text(s) == "https://no.org"), "no link in code");
        let group: Vec<_> = spans.iter().filter(|s| s.group.is_some()).collect();
        assert_eq!(group.len(), 1);
        assert_eq!((text(group[0]), group[0].group), ("@Night Shift".into(), Some(1)));
        // Emoji outside them still turn into emoji.
        assert!(spans.iter().any(|s| matches!(s.segment, Segment::Emoji { .. })));
        // Two mentions of one group side by side stay two.
        let b = "@here@here";
        let two = render(b, &[], &name, None, &[(0..5, 0), (5..10, 0)]);
        assert_eq!(two.iter().filter(|s| s.group == Some(0)).count(), 2);
        // plain() is untouched by marks.
        assert_eq!(plain("hi https://a.org", &[], &name), "hi https://a.org");
    }
}
