//! The made-up language, from the English as it's asked for: there's no
//! file to keep up, so what isn't in it isn't through `tr!`.
//!
//! "Mark As Read" is "[Mååŕŕķ Åš Ŕééåð]": every letter has something on it
//! (a font that lacks them, and what isn't translated, shows), vowels are
//! doubled till it's a third longer, as German is, in the words themselves,
//! where a real language's are longer too, and the brackets are round one
//! whole phrase: a missing one was cut off, and two side by side were glued.

use std::collections::HashMap;
use std::sync::Mutex;

use super::text;

/// `english` made up, once for each phrase, and kept: `tr!` gives words
/// that stay.
pub fn kept(key: u64, english: &'static str) -> &'static str {
    static KEPT: Mutex<Option<HashMap<u64, &'static str>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept.get_or_insert_default().entry(key).or_insert_with(|| made_up(english).leak())
}

pub fn made_up(english: &str) -> String {
    let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count();
    let (mut all, mut rest) = (0, english);
    while !rest.is_empty() {
        let (text, _, more) = text::next(rest);
        all += letters(text);
        rest = more;
    }
    if all == 0 {
        return english.into();
    }
    let mut longer = all.div_ceil(3);
    let mut out = String::from("[");
    let mut rest = english;
    while !rest.is_empty() {
        let (text, part, more) = text::next(rest);
        for c in text.chars() {
            let made = accented(c);
            out.push(made);
            if longer > 0 && "aeiouAEIOU".contains(c) {
                out.push(if c.is_uppercase() && !text.contains(|c: char| c.is_lowercase()) { made } else { accented(c.to_ascii_lowercase()) });
                longer -= 1;
            }
        }
        if let Some(name) = part {
            out.extend(["{", name, "}"]);
        }
        rest = more;
    }
    // Hardly a vowel in it: "KB", "2:05 PM".
    out.extend(std::iter::repeat_n('~', longer));
    out.push(']');
    out
}

fn accented(c: char) -> char {
    const PLAIN: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    const MADE: &str = "ÅƁÇÐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽåƀçðéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýž";
    PLAIN.chars().zip(MADE.chars()).find(|(p, _)| *p == c).map_or(c, |(_, m)| m)
}

#[cfg(test)]
mod tests {
    use super::made_up;

    #[test]
    fn longer_accented_and_whole() {
        assert_eq!(made_up("Mark As Read"), "[Ṁååŕķ Ååš Ŕééååð]");
        assert_eq!(made_up("Kick {name}"), "[Ķîîçķ {name}~]");
        assert_eq!(made_up("{weekday}, {month} {day}"), "{weekday}, {month} {day}");
        for s in ["Appearance", "Do Not Disturb", "New messages and mentions", "KB", "Discord's themes, and Nested: frames inside frames."] {
            let (was, is) = (s.chars().count(), made_up(s).chars().count() - 2);
            let letters = s.chars().filter(|c| c.is_alphabetic()).count();
            assert_eq!(is - was, letters.div_ceil(3), "{s}");
            assert!(!made_up(s).contains(|c: char| c.is_ascii_alphabetic()), "{s}");
        }
    }
}
