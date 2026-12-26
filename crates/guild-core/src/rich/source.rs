//! A message as text to edit: what [`compose`] makes the same message of
//! again, whoever wrote it. Signal's own apps style ranges we'd never make
//! (starting on a line break, half over another) and send `*` that means
//! nothing, so markers go where [`compose`] takes them, and what it would
//! wrongly read as one gets Discord's backslash. A message that needs none
//! has none.

use super::{compose, BodyRange, RangeKind, Style, ESCAPABLE, FENCE, MENTION};

/// Body and ranges → the Discord-style text to edit it as.
pub fn source(body: &str, ranges: &[BodyRange]) -> String {
    if ranges.is_empty() && !body.contains(ESCAPABLE) {
        return body.to_string();
    }
    // Backslashes only if it takes them, on backticks last: that's also the
    // only way that takes backticks out of code they can't be typed in.
    for escape in [Escape::Nothing, Escape::Markers] {
        let text = write(body, ranges, escape);
        let (b, r) = compose(&text);
        if looks(&b, &r) == looks(body, ranges) {
            return text;
        }
    }
    write(body, ranges, Escape::All)
}

/// What gets a backslash where it would be read as a marker.
#[derive(Clone, Copy, PartialEq)]
enum Escape {
    Nothing,
    /// All but backticks.
    Markers,
    All,
}

fn marker(k: &RangeKind) -> Option<&'static str> {
    Some(match k {
        RangeKind::Bold => "**",
        RangeKind::Italic => "*",
        RangeKind::Strikethrough => "~~",
        RangeKind::Spoiler => "||",
        RangeKind::Monospace => "`",
        RangeKind::Mention { .. } => return None,
    })
}

/// The mention that starts at `at` (UTF-16).
fn mention_at(ranges: &[BodyRange], at: u32) -> Option<(&BodyRange, &str)> {
    ranges.iter().find_map(|r| match &r.kind {
        RangeKind::Mention { aci } if r.start == at => Some((r, aci.0.as_str())),
        _ => None,
    })
}

fn covers(r: &BodyRange, at: u32) -> bool {
    r.start <= at && at < r.start.saturating_add(r.length)
}

/// Each character with its style and whom it mentions, but for what can't
/// be typed: style on a space (compose starts none there; it hardly
/// shows), and code around a mention.
pub(super) fn looks(body: &str, ranges: &[BodyRange]) -> Vec<(char, Style, Option<String>)> {
    let mut at = 0;
    let mut out = vec![];
    for c in body.chars() {
        let mention = mention_at(ranges, at).filter(|_| c == MENTION).map(|(_, a)| a.to_string());
        let mut style = Style::default();
        if !c.is_whitespace() {
            style = ranges.iter().filter(|r| covers(r, at)).fold(style, |s, r| s.with(&r.kind));
            style.monospace &= mention.is_none();
        }
        out.push((c, style, mention));
        at += c.len_utf16() as u32;
    }
    out
}

struct Writer {
    out: String,
    /// Plain backslashes `out` ends with.
    slashes: usize,
    escape: Escape,
    /// Where the code being written starts in `out`, after its backtick.
    code_from: usize,
}

impl Writer {
    /// A marker or mention, after any backslashes, which it would make
    /// escapes of.
    fn mark(&mut self, m: &str) {
        self.double();
        self.out.push_str(m);
    }

    fn double(&mut self) {
        let n = std::mem::take(&mut self.slashes);
        if self.escape != Escape::Nothing {
            self.out.extend(std::iter::repeat_n('\\', n));
        }
    }

    /// Code's end, with `next` after it. Lines of code of their own, and
    /// code with a backtick in it, are a block.
    fn end_code(&mut self, next: Option<char>) {
        let from = self.code_from;
        let code = &self.out[from..];
        let before = &self.out[..from - 1];
        let lines = code.contains('\n') && (before.is_empty() || before.ends_with('\n')) && next.is_none_or(|c| c == '\n');
        let fits = !code.contains(FENCE) && !code.starts_with('\n') && !code.ends_with('\n') && !code.is_empty();
        if fits && (lines || code.contains('`')) {
            self.out.insert_str(from, "``\n");
            self.out.push('\n');
            self.out.push_str(FENCE);
        } else {
            self.out.push('`');
        }
        self.slashes = 0;
    }

    fn code(&mut self, c: char) {
        self.slashes = 0;
        self.out.push(c);
    }

    fn text(&mut self, c: char, plain: bool) {
        if !plain && (self.escape == Escape::All || self.escape == Escape::Markers && c != '`') {
            self.double();
            self.out.push('\\');
        }
        self.slashes = if c == '\\' { self.slashes + 1 } else { 0 };
        self.out.push(c);
    }
}

fn write(body: &str, ranges: &[BodyRange], escape: Escape) -> String {
    const CODE: &str = "`";
    let mut w = Writer { out: String::with_capacity(body.len() + 16), slashes: 0, escape, code_from: 0 };
    let mut open: Vec<&'static str> = vec![];
    let mut at: u32 = 0;
    let mut skip_until = 0;
    let mut before = None;
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        let here = at;
        at += c.len_utf16() as u32;
        if here < skip_until {
            continue;
        }
        let mention = mention_at(ranges, here);
        let space = c.is_whitespace() && mention.is_none();
        // What holds here, and until where. Over spaces a style goes on
        // only if it does after them, so none starts or ends on one.
        let after = if space { at + chars.clone().take_while(|c| c.is_whitespace()).map(|c| c.len_utf16() as u32).sum::<u32>() } else { here };
        let mut want: Vec<(&'static str, u32)> = vec![];
        for r in ranges.iter().filter(|r| covers(r, here) && (covers(r, after) || r.kind == RangeKind::Monospace)) {
            let end = r.start.saturating_add(r.length);
            match marker(&r.kind) {
                // No mention in code, nor a backtick.
                None => {}
                Some(CODE) if mention.is_some() || (escape == Escape::All && c == '`') => {}
                Some(m) => match want.iter_mut().find(|w| w.0 == m) {
                    Some(w) => w.1 = w.1.max(end),
                    None => want.push((m, end)),
                },
            }
        }
        // Close what ends here, and what was opened after it.
        let mut keep = open.iter().position(|m| !want.iter().any(|w| w.0 == *m)).unwrap_or(open.len());
        // Nothing opens before a space but code, and nothing inside code.
        let opens = |m: &str, open: &[&str]| !open.contains(&m) && (m == CODE || !space);
        if open.last() == Some(&CODE) && want.iter().any(|w| w.0 != CODE && opens(w.0, &open)) {
            keep = keep.min(open.len() - 1);
        }
        for m in open.drain(keep..).rev() {
            if m == CODE {
                w.end_code(Some(c));
            } else {
                w.mark(m);
            }
        }
        // The longest outside, code inside.
        want.sort_by_key(|&(m, end)| (m == CODE, std::cmp::Reverse(end)));
        for (m, _) in want {
            if opens(m, &open) {
                w.mark(m);
                w.code_from = w.out.len();
                open.push(m);
            }
        }
        if let Some((r, aci)) = mention {
            skip_until = here + r.length.max(1);
            w.mark(&format!("<@{aci}>"));
        } else if open.last() == Some(&CODE) {
            w.code(c);
        } else {
            let next = chars.peek().copied();
            let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            // One of these between letters (snake_case) or alone (a | b)
            // means nothing.
            let plain = match c {
                '_' => word(before) && word(next),
                '~' | '|' => open.is_empty() && before.is_some_and(char::is_whitespace) && next.is_some_and(char::is_whitespace),
                '<' => next != Some('@') && before != Some('\\'),
                c => !ESCAPABLE.contains(&c),
            };
            w.text(c, plain);
        }
        before = Some(c);
    }
    for m in open.into_iter().rev() {
        if m == CODE {
            w.end_code(None);
        } else {
            w.mark(m);
        }
    }
    w.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Aci;
    use proptest::prelude::*;

    const ADA: &str = "a9a9a9a9-0000-4000-8000-00000000a9a9";

    fn on(start: u32, length: u32, kind: RangeKind) -> BodyRange {
        BodyRange { start, length, kind }
    }

    /// Edited and saved with nothing changed, it's the same message.
    fn kept(body: &str, ranges: &[BodyRange]) -> String {
        let s = source(body, ranges);
        let (b, r) = compose(&s);
        assert_eq!(b, body, "{s:?}");
        assert_eq!(looks(&b, &r), looks(body, ranges), "{s:?}");
        s
    }

    #[test]
    fn several_lines_as_typed() {
        for typed in [
            "one\ntwo",
            "one\n\n\nafter two blank lines",
            "  indented\n    more\n\tand a tab",
            "- eggs\n- milk\n  - oat\n1. first\n2. second",
            "* eggs\n* milk\n* **oat** milk",
            "```\nlet x = a * b * c;\n\n    y_z();\n```\nand after",
            "```\nlet `x` = 1;\n```",
            "**bold\nover two** lines and `code\nover two`",
            "> quoted\n:party_blob: and ||spoiler\nlines||",
            "2 * 3 = 6, snake_case_name, a | b, ~5",
            "**look at *this***\n***both***\n***both** one*",
        ] {
            let (b, r) = compose(typed);
            assert_eq!(kept(&b, &r), typed);
        }
        // The language isn't in the message, so it's not in its edit.
        let (b, r) = compose("```rust\nfn main() {}\nmain()\n```");
        assert_eq!(kept(&b, &r), "```\nfn main() {}\nmain()\n```");
        // One with literal backticks around it, as we once sent them.
        kept("``\nlet x;\n``", &[on(2, 8, RangeKind::Monospace)]);
        let typed = format!("hi <@{ADA}>\n<@{ADA}>, **look <@{ADA}>**");
        let (b, r) = compose(&typed);
        assert_eq!(kept(&b, &r), typed);
    }

    /// Signal's own apps parse nothing: what they send plain stays plain.
    #[test]
    fn marks_that_meant_nothing_in_signal() {
        assert_eq!(kept("*not* bold\n**nor this**", &[]), "\\*not\\* bold\n\\*\\*nor this\\*\\*");
        assert_eq!(kept("¯\\_(ツ)_/¯", &[]), "¯\\\\\\_(ツ)\\_/¯");
        assert_eq!(kept("\\\\server\\share and C:\\new", &[]), "\\\\server\\share and C:\\new", "no need");
        // A code block with one: its fence stays as it is.
        let typed = "```\nlet x;\nlet y;\n```\n\\*sic\\*";
        let (b, r) = compose(typed);
        assert_eq!(kept(&b, &r), typed);
        kept(&format!("<@{ADA}> typed by hand"), &[]);
        kept("`a` ||b|| ~~c~~ _d_ \\*e\\*", &[]);
    }

    #[test]
    fn styles_as_signals_menu_makes_them() {
        use RangeKind::*;
        // Double-tapped lines: the style takes the line break before, or a
        // blank line, or a space after.
        assert_eq!(kept("one\ntwo\nthree", &[on(3, 5, Bold)]), "one\n**two**\nthree");
        kept("one\n\n  two", &[on(3, 7, Italic), on(0, 5, Spoiler)]);
        // Half over each other, and one inside the other, however ordered.
        kept("abc", &[on(0, 2, Bold), on(1, 2, Italic)]);
        kept("abc", &[on(0, 2, Italic), on(1, 2, Bold)]);
        kept("abcde", &[on(0, 5, Italic), on(0, 2, Bold)]);
        kept("a\nb\nc", &[on(0, 5, Strikethrough), on(2, 3, Spoiler), on(0, 3, Bold)]);
        // Code with style in or around it, a backtick, or a mention.
        kept("let x\n= 1", &[on(0, 9, Monospace), on(4, 3, Bold)]);
        kept("C:\\", &[on(0, 3, Monospace)]);
        kept("C:\\new", &[on(0, 3, Bold), on(3, 3, Monospace)]);
        kept("hi \u{FFFC}\n*you*", &[on(0, 10, Monospace), on(3, 1, Mention { aci: Aci(ADA.into()) })]);
        kept("a`b", &[on(0, 3, Monospace)]);
    }

    fn message() -> impl Strategy<Value = (String, Vec<BodyRange>)> {
        let kind = prop_oneof![
            Just(RangeKind::Bold),
            Just(RangeKind::Italic),
            Just(RangeKind::Spoiler),
            Just(RangeKind::Strikethrough),
            Just(RangeKind::Monospace),
        ];
        ("[ab🦉 \n*_~|`<@\\\\\u{FFFC}]{0,14}", proptest::collection::vec((0u32..14, 1u32..14, kind), 0..5)).prop_map(|(body, styles)| {
            let len = body.encode_utf16().count() as u32;
            let mut ranges: Vec<BodyRange> = styles.into_iter().filter(|s| s.0 < len).map(|(s, l, k)| on(s, l.min(len - s), k)).collect();
            let mut at = 0;
            for c in body.chars() {
                if c == MENTION {
                    ranges.push(on(at, 1, RangeKind::Mention { aci: Aci(ADA.into()) }));
                }
                at += c.len_utf16() as u32;
            }
            (body, ranges)
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4000))]

        /// Whatever a message holds, editing it changes nothing by itself.
        /// Some backticks in code are the one thing with no way to type them.
        #[test]
        fn any_message_is_kept((body, mut ranges) in message()) {
            if body.contains('`') {
                ranges.retain(|r| r.kind != RangeKind::Monospace);
            }
            let s = source(&body, &ranges);
            let (b, r) = compose(&s);
            prop_assert_eq!(&b, &body, "{:?}", s);
            prop_assert_eq!(looks(&b, &r), looks(&body, &ranges), "{:?}", s);
        }

        #[test]
        fn backticks_in_code_keep_the_words((body, ranges) in message()) {
            prop_assert_eq!(compose(&source(&body, &ranges)).0, body);
        }

        /// What we typed, whatever it is, comes back as the same message.
        #[test]
        fn any_text_typed_is_kept(typed in "[ab \n*_~|`\\\\]{0,16}") {
            let (b, r) = compose(&typed);
            let (b2, r2) = compose(&source(&b, &r));
            prop_assert_eq!(&b, &b2);
            prop_assert_eq!(looks(&b, &r), looks(&b2, &r2));
        }
    }
}
