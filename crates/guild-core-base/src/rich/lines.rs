//! A text's lines, and which start at the right (docs/design/right-to-left.md).

use super::Span;
use crate::bidi::{self, Bit};
use crate::emoji::Segment;
use std::ops::Range;

impl Span {
    /// Its letters, if it isn't a picture.
    pub fn text(&self) -> &str {
        match &self.segment {
            Segment::Text { text } => text,
            _ => "",
        }
    }

    /// What it is for the order of a line it's in, `at` of its text.
    pub fn bit(&self, at: Range<usize>) -> Bit<'_> {
        match &self.segment {
            Segment::Text { text } if self.mention.is_none() && (self.link.is_none() || self.masked) && self.group.is_none() => {
                if self.style.monospace {
                    Bit::Code(&text[at])
                } else {
                    Bit::Text(&text[at])
                }
            }
            _ => Bit::Whole,
        }
    }
}

/// Each line of a text: the spans in it, and where in each one's text.
pub fn lines(spans: &[Span]) -> Vec<Vec<(usize, Range<usize>)>> {
    let mut out = vec![vec![]];
    for (i, span) in spans.iter().enumerate() {
        let mut from = 0;
        for (n, part) in span.text().split('\n').enumerate() {
            if n > 0 {
                out.push(vec![]);
            }
            if let Some(line) = out.last_mut().filter(|_| !part.is_empty() || !matches!(span.segment, Segment::Text { .. })) {
                line.push((i, from..from + part.len()));
            }
            from += part.len() + 1;
        }
    }
    out
}

/// For each line, whether it starts at the right: its first letter says so,
/// one of a mention, a link or code doesn't count, and a line without any
/// goes with the one before it. Nothing at all for a text with no letter
/// written from right to left, as nearly all are.
pub fn right_to_left(spans: &[Span]) -> Vec<bool> {
    if !spans.iter().any(|s| bidi::any(s.text())) {
        return vec![];
    }
    let said: Vec<Option<bool>> = lines(spans).into_iter().map(|line| bidi::starts_right(&line.into_iter().map(|(i, at)| spans[i].bit(at)).collect::<Vec<_>>())).collect();
    let mut last = said.iter().flatten().next().copied().unwrap_or(false);
    said.into_iter()
        .map(|s| {
            last = s.unwrap_or(last);
            last
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{compose, render};
    use super::*;

    fn of(text: &str) -> Vec<Span> {
        let (body, ranges) = compose(text);
        render(&body, &ranges, &|_| "עדה".into(), None, &[])
    }

    const ADA: &str = "<@a0000000-0000-4000-8000-000000000001>";

    #[test]
    fn lines_are_cut_at_their_breaks() {
        let spans = of("one **two\n\nthree** 🦉\nfour");
        let text: Vec<Vec<&str>> = lines(&spans).into_iter().map(|l| l.into_iter().map(|(i, at)| &spans[i].text()[at]).collect()).collect();
        assert_eq!(text, [vec!["one ", "two"], vec![], vec!["three", " ", ""], vec!["four"]]);
        assert_eq!(lines(&[]), [vec![]]);
    }

    #[test]
    fn each_line_has_its_own_edge() {
        let right = |t: &str| right_to_left(&of(t));
        assert_eq!(right("see you there 🦉"), [] as [bool; 0]);
        assert_eq!(right("see שלום"), [false]);
        assert_eq!(right("שלום\n- hello, עולם\n\n🦉\n- עולם"), [true, false, false, false, true]);
        // What has no letters goes along, with the first that has at the top.
        assert_eq!(right("🦉 (1)\nשלום\n...\nhello"), [true, true, true, false]);
        // Who's mentioned, where a link goes and code say nothing.
        assert_eq!(right(&format!("{ADA} hello, שלום")), [false]);
        assert_eq!(right(&format!("https://example.org {ADA} `let` שלום")), [true]);
        assert_eq!(right(ADA), [false]);
    }
}
