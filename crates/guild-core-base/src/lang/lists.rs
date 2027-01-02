//! Whole phrases in a row (docs/design/languages.md, In a row). A sentence
//! is one phrase, whatever it's made of; but names, facts on one line, and
//! sentences that follow each other are as many as they happen to be. Each
//! way of putting them in a row is a phrase of its own here, so a language
//! says what stands between two, and nothing else joins words.

use crate::{tr, tr_n};
use serde::Deserialize;

/// Which way, for the phone to ask by ([`in_a_row`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Row {
    List,
    Commas,
    Said,
    Facts,
    Sentences,
}

pub fn in_a_row(way: Row, parts: Vec<String>) -> String {
    match way {
        Row::List => list(&parts),
        Row::Commas => commas(&parts),
        Row::Said => said(parts),
        Row::Facts => facts(parts),
        Row::Sentences => sentences(parts),
    }
}

/// One after the other, by `two`; the empty ones are left out.
fn row(parts: impl IntoIterator<Item = impl Into<String>>, two: impl Fn(&str, &str) -> String) -> String {
    parts.into_iter().map(Into::into).filter(|p: &String| !p.trim().is_empty()).reduce(|a, b| two(&a, &b)).unwrap_or_default()
}

/// "#a, #b and #c": names, one after the other.
pub fn list(names: &[impl AsRef<str>]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().into(),
        [before @ .., last] => tr!("{list} and {last}", in "a list of names, and its last: a, b and c", list = commas(before), last = last.as_ref()),
    }
}

/// "#a, #b, #c": names where there may be others, or that stand alone
/// (tags, days).
pub fn commas(names: &[impl AsRef<str>]) -> String {
    row(names.iter().map(AsRef::as_ref), |list, next| tr!("{list}, {next}", in "a list of names, and one more: a, b"))
}

/// [`list`] up to `most` names; past that the first `named` of them, and
/// how many more: "Ada, Bo and 3 more".
pub fn list_some(names: &[impl AsRef<str>], most: usize, named: usize) -> String {
    if names.len() <= most.max(named) {
        return list(names);
    }
    and_more(&names[..named], names.len() - named)
}

/// "Ada, Bo and 3 more": the first names, and how many aren't named.
pub fn and_more(names: &[impl AsRef<str>], more: usize) -> String {
    tr_n!(more, "{names} and {more} more", in "the first few names, and how many more there are: a, b and 3 more", names = commas(names))
}

/// "Ada, Bo and others": the first names, where how many more isn't said.
pub fn and_others(names: &[impl AsRef<str>]) -> String {
    tr!("{names} and others", in "the first few names, and that there are more: a, b and others", names = commas(names))
}

/// What a screen reader says of one thing, fact after fact: "Ada, online,
/// typing". A line of [`facts`] among them is said so too: their "·" is
/// read out as "middle dot".
pub fn said(parts: impl IntoIterator<Item = String>) -> String {
    let two = |facts: &str, next: &str| tr!("{facts}, {next}", in "what a screen reader says of one thing, fact after fact: Ada, online, typing");
    let (dot, pause) = (beside("", ""), two("", ""));
    row(parts.into_iter().map(|p| if p.contains(&dot) { p.replace(&dot, &pause) } else { p }), two)
}

/// Facts on one line: "3 members · Signal group".
pub fn facts(parts: impl IntoIterator<Item = impl Into<String>>) -> String {
    row(parts, beside)
}

fn beside(facts: &str, next: &str) -> String {
    tr!("{facts} · {next}", in "facts on one line, and the next: 3 members · Signal group · Ada")
}

/// Sentences, each whole with its full stop, one after the other.
pub fn sentences(parts: impl IntoIterator<Item = impl Into<String>>) -> String {
    row(parts, |before, next| tr!("{before} {next}", in "two sentences, one after the other: what stands between them"))
}

/// A heading and how many are under it: "Roles — 3".
pub fn headed(heading: &str, n: usize) -> String {
    tr!("{heading} — {n}", in "a heading, and how many are under it: Roles — 3")
}

/// What happened or didn't, and why: "Couldn't remove Ada: Signal didn't
/// allow it". Each is whole, `why` begun small where English does
/// (`after_colon`); `ended` gives the line its full stop.
pub fn because(what: &str, why: &str) -> String {
    tr!("{what}: {why}", in "what happened or didn't, and why: Couldn't remove Ada: Signal didn't allow it")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang;

    #[test]
    fn in_english() {
        let n = ["Ada", "Bo", "Cy", "Dee", "Eve"];
        assert_eq!((list(&n[..0]), list(&n[..1]), list(&n[..2]), list(&n[..3])), ("".into(), "Ada".into(), "Ada and Bo".into(), "Ada, Bo and Cy".into()));
        assert_eq!((commas(&n[..1]), commas(&n[..3])), ("Ada".into(), "Ada, Bo, Cy".into()));
        assert_eq!(list_some(&n[..3], 3, 2), "Ada, Bo and Cy");
        assert_eq!(list_some(&n, 3, 2), "Ada, Bo and 3 more");
        assert_eq!(list_some(&n[..4], 3, 3), "Ada, Bo, Cy and 1 more");
        assert_eq!(and_others(&n[..2]), "Ada, Bo and others");
        let s = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(said(s(&["Ada", "", " ", "Moderator · sigcord", "muted"])), "Ada, Moderator, sigcord, muted");
        assert_eq!(facts(["3 members", "", "Signal group"]), "3 members · Signal group");
        assert_eq!(facts([""; 0]), "");
        assert_eq!(sentences(["It's off.", "", "Turn it on."]), "It's off. Turn it on.");
        assert_eq!(headed("Roles", 3), "Roles — 3");
        assert_eq!(because("Couldn't remove Ada", "Signal didn't allow it"), "Couldn't remove Ada: Signal didn't allow it");
    }

    /// What's between them has no words of its own, so nothing here is in
    /// brackets but "and" and "more".
    #[test]
    fn made_up() {
        lang::with(lang::MADE_UP, || {
            assert_eq!(said(["[Å]".to_string(), facts(["[Ḃ]", "[Ç]"])]), "[Å], [Ḃ], [Ç]");
            let more = list_some(&["Ada", "Bo", "Cy", "Dee"], 2, 2);
            assert!(more.starts_with("[Ada, Bo ") && !more.contains("more"), "{more}");
        });
    }

    /// Each with another's marks: a Hebrew name doesn't turn the line.
    #[test]
    fn a_name_from_right_to_left_is_a_run_of_its_own() {
        lang::with(lang::MADE_UP, || assert_eq!(facts(["עדה", "2"]), "\u{2068}עדה\u{2069} · 2"));
        assert_eq!(facts(["עדה", "2"]), "עדה · 2", "English as it was");
    }
}
