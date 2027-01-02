//! A phrase with some of it bold: the names in "Ada kicked Linus". The
//! phrase is whole, and a language puts the names where it has them; taken
//! apart at its marks after that, it's what to draw, in order.

use serde::{Deserialize, Serialize};

/// Words, with some of them bold.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line(pub Vec<Span>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub bold: bool,
}

/// Noncharacters: text has none, and [`bold`] takes them out of what does.
const BEGIN: char = '\u{FDD0}';
const END: char = '\u{FDD1}';

/// A name to hand to `tr!` for a line that [`Line::marked`] takes apart.
pub fn bold(name: &str) -> String {
    format!("{BEGIN}{}{END}", not_bold(name))
}

/// Somebody's text to hand to `tr!` for the same, which makes none of it
/// bold.
pub fn not_bold(text: &str) -> String {
    text.replace([BEGIN, END], "")
}

impl Line {
    /// `**bold**`, and nothing else: for a phrase of ours with no names in
    /// it, as somebody's name may have stars.
    pub fn of(s: &str) -> Line {
        Line::parts(s.split("**").enumerate().map(|(i, t)| (t, i % 2 == 1)))
    }

    /// A phrase whose bold parts were made with [`bold`].
    pub fn marked(s: &str) -> Line {
        Line::parts(s.split(BEGIN).enumerate().flat_map(|(i, t)| {
            let (name, rest) = if i == 0 { ("", t) } else { t.split_once(END).unwrap_or((t, "")) };
            [(name, true), (rest, false)]
        }))
    }

    fn parts<'a>(parts: impl Iterator<Item = (&'a str, bool)>) -> Line {
        Line(parts.filter(|(t, _)| !t.is_empty()).map(|(t, bold)| Span { text: t.into(), bold }).collect())
    }

    /// The words alone, as a screen reader says them.
    pub fn plain(&self) -> String {
        self.0.iter().map(|s| s.text.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tr;

    #[test]
    fn names_are_bold_wherever_they_stand() {
        let of = |l: Line| l.0.into_iter().map(|s| (s.text, s.bold)).collect::<Vec<_>>();
        let (who, name) = (bold("Ada"), bold("Li**nus"));
        let line = Line::marked(&tr!("{who} kicked {name}"));
        assert_eq!(line.plain(), "Ada kicked Li**nus");
        assert_eq!(of(line), [("Ada".into(), true), (" kicked ".into(), false), ("Li**nus".into(), true)]);
        assert_eq!(of(Line::marked("nobody")), [("nobody".into(), false)]);
        assert!(of(Line::marked("")).is_empty());
        // Somebody's name can't end its own mark.
        assert_eq!(of(Line::marked(&bold("A\u{FDD1}d\u{FDD0}a"))), [("Ada".into(), true)]);
        assert_eq!(of(Line::of("Tap **Continue**.")), [("Tap ".into(), false), ("Continue".into(), true), (".".into(), false)]);
    }
}
