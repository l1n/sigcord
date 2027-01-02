//! A message's words where they stand for it somewhere else, in plain text
//! with nothing to tap: what's behind a spoiler stays covered
//! (docs/design/spoilers.md).

use super::{render_runs, BodyRange, Span};
use crate::emoji::Segment;
use crate::ids::Aci;

/// In place of hidden words: always this long, so it doesn't say how much
/// it hides, and as Signal Desktop's.
pub const COVER: &str = "■■■■";

/// The parts of a text in order, each with whether it's hidden, as one
/// text. Hidden ones that touch are one cover.
pub fn cover<'a>(parts: impl IntoIterator<Item = (&'a str, bool)>) -> String {
    let mut out = String::new();
    let mut covering = false;
    for (text, hidden) in parts.into_iter().filter(|p| !p.0.is_empty()) {
        match hidden {
            true if covering => {}
            true => out.push_str(COVER),
            false => out.push_str(text),
        }
        covering = hidden;
    }
    out
}

/// [`super::plain`], with what's hidden covered.
pub fn covered(body: &str, ranges: &[BodyRange], name_of: &dyn Fn(&Aci) -> String) -> String {
    let runs = render_runs(body, ranges, name_of, &[], &[]);
    cover(runs.iter().map(|r| (r.text.as_str(), r.style.spoiler)))
}

/// The same of a text as it's drawn.
pub fn covered_spans(spans: &[Span]) -> String {
    cover(spans.iter().map(|s| {
        let text = match &s.segment {
            Segment::Text { text } | Segment::Emoji { text, .. } => text,
            Segment::Custom { fallback, .. } => fallback,
        };
        (text.as_str(), s.style.spoiler)
    }))
}

#[cfg(test)]
mod tests {
    use super::super::{compose, plain, render, RangeKind, MENTION};
    use super::*;

    const ADA: &str = "00000000-0000-4000-8000-00000000000a";

    fn name(_: &Aci) -> String {
        "Ada".into()
    }

    /// As typed → as it stands elsewhere, by both ways to it.
    fn said(typed: &str) -> String {
        let (body, ranges) = compose(typed);
        let it = covered(&body, &ranges, &name);
        assert_eq!(covered_spans(&render(&body, &ranges, &name, None, &[])), it, "{typed}");
        it
    }

    #[test]
    fn what_a_spoiler_hides_stays_hidden() {
        assert_eq!(said("the killer is ||the butler||, sorry"), "the killer is ■■■■, sorry");
        assert_eq!(said("||all of it||"), "■■■■");
        assert_eq!(said("**no** spoiler"), "no spoiler");
        assert_eq!(said(""), "");
        // However long it is, and whatever it's made of.
        assert_eq!(said("||a|| and ||a much longer one||"), "■■■■ and ■■■■");
        assert_eq!(said(&format!("ask ||<@{ADA}>|| about it")), "ask ■■■■ about it");
        assert_eq!(said(&format!("ask <@{ADA}> about ||it||")), "ask @Ada about ■■■■");
        assert_eq!(said("||🦉|| and 🦉"), "■■■■ and 🦉");
        assert_eq!(said("see ||https://example.org/the-end|| now"), "see ■■■■ now");
        assert_eq!(said("it ends\n||badly\nfor all||\nbye"), "it ends\n■■■■\nbye");
        // One spoiler with other styles, a mention and an emoji in it is one.
        assert_eq!(said(&format!("||it's **<@{ADA}>** 🦉 `x`||!")), "■■■■!");
    }

    /// From Signal's apps: any range over any part, in UTF-16.
    #[test]
    fn a_range_may_be_over_anything() {
        let hide = |start, length| BodyRange { start, length, kind: RangeKind::Spoiler };
        let of = |body: &str, ranges: &[BodyRange]| covered(body, ranges, &name);
        assert_eq!(of("🦉 owl", &[hide(0, 2)]), "■■■■ owl");
        assert_eq!(of("🦉 owl", &[hide(3, 300)]), "🦉 ■■■■", "past its end");
        assert_eq!(of("owl", &[hide(u32::MAX, 5), hide(1, 0)]), "owl");
        assert_eq!(of("one two", &[hide(0, 3), hide(2, 5)]), "■■■■", "two that overlap");
        let who = BodyRange { start: 3, length: 1, kind: RangeKind::Mention { aci: Aci(ADA.into()) } };
        assert_eq!(of(&format!("by {MENTION}."), &[hide(0, 5), who.clone()]), "■■■■");
        assert_eq!(plain(&format!("by {MENTION}."), &[hide(0, 5), who], &name), "by @Ada.", "copied text stays whole");
    }
}
