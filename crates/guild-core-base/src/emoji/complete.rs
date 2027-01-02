//! The composer's emoji suggestions, Discord's: `:fi` offers 🔥, and so
//! does `+:fi`, which reacts once sent (crate::typed_shortcut). Which
//! text asks for them and what picking one puts in the box, for every app.

use super::{cached_catalog, search, Found, Segment};
use crate::mention::utf16_range;
use serde::Serialize;
use std::ops::Range;

/// How many are offered at once.
pub const SUGGESTIONS: usize = 9;

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    /// `:fire:`, as listed.
    pub label: String,
    /// What takes the place of `:fi`: the emoji itself, or a server's as
    /// `:name:` (as the picker puts them), and a space.
    pub insert: String,
    /// Its picture: an [`Segment::Emoji`] or [`Segment::Custom`].
    pub picture: Segment,
}

/// The `:query` the cursor is just after: where its `:` is (a byte offset
/// of `text`) and what follows, at least two characters as on Discord, so
/// ":)" and ":D" open nothing. Not after a letter or digit ("10:30").
pub fn query_at(text: &str, cursor: usize, picked: &[Range<usize>]) -> Option<(usize, String)> {
    let before = text.get(..cursor.min(text.len()))?;
    let at = before.rfind(':')?;
    if picked.iter().any(|r| r.contains(&at)) || before[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == ':') {
        return None;
    }
    let q = &before[at + 1..];
    (q.len() >= 2 && !q.starts_with('-') && super::is_shortcode(q)).then(|| (at, q.to_string()))
}

/// [`query_at`] in UTF-16 code units, as Dart counts.
pub fn query_at_utf16(text: &str, cursor: usize, picked: &[(usize, usize)]) -> Option<(usize, String)> {
    let cursor = utf16_range(text, 0, cursor)?.end;
    let picked: Vec<Range<usize>> = picked.iter().filter_map(|&(start, len)| utf16_range(text, start, len)).collect();
    let (at, q) = query_at(text, cursor, &picked)?;
    Some((text[..at].encode_utf16().count(), q))
}

/// The list's heading.
pub fn header(query: &str) -> String {
    crate::tr!("EMOJI MATCHING :{name}", in "a heading: the emoji whose name begins as what's typed: :FI", name = query.to_uppercase())
}

/// What `query` offers: the server's own that match, then the standard
/// ones, by the picker's search. Of those, names that start with it come
/// first, the shortest first: the search's own order put `:heart_on_fire:`
/// at the top for `:fi`, for Enter to pick, and `:fire:` past the end.
pub fn suggest(query: &str, custom: &[Segment], limit: usize) -> Vec<Suggestion> {
    let q = query.to_lowercase();
    let mut standard: Vec<(usize, Suggestion)> = vec![];
    let mut out: Vec<Suggestion> = vec![];
    for f in search(query, custom, cached_catalog(), usize::MAX) {
        match f {
            Found::Custom(s) => {
                if let Segment::Custom { name, .. } = s {
                    out.push(Suggestion { label: format!(":{name}:"), insert: format!(":{name}: "), picture: s.clone() });
                }
            }
            Found::Standard(e) => {
                // Under the name being typed, if it's one of its others (✊
                // is `:fist_raised:`, and `:fist:`).
                let typed = emojis::get(&e.emoji).and_then(|m| m.shortcodes().filter(|c| c.starts_with(&q)).min_by_key(|c| c.len()));
                let name = typed.unwrap_or_else(|| e.shortcode.as_deref().unwrap_or(&e.name));
                standard.push((
                    typed.map_or(usize::MAX, str::len),
                    Suggestion { label: format!(":{name}:"), insert: format!("{} ", e.emoji), picture: Segment::Emoji { text: e.emoji.clone(), files: e.files.clone() } },
                ));
            }
        }
    }
    standard.sort_by_key(|(len, _)| *len); // stable
    out.extend(standard.into_iter().map(|(_, s)| s));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_they_open() {
        let q = |t: &str| query_at(t, t.len(), &[]);
        assert_eq!(q(":fi"), Some((0, "fi".into())));
        assert_eq!(q("+:fi"), Some((1, "fi".into())), "as for a colon alone");
        assert_eq!(q("hey :fi"), Some((4, "fi".into())));
        assert_eq!(q("(:fi"), Some((1, "fi".into())));
        for t in ["", ":", ":f", ":)", ":-D", "10:30", "a:fi", "::fi", ":fi:", ":fire: ", ":fi re", "https://x"] {
            assert_eq!(q(t), None, "{t:?}");
        }
        assert_eq!(query_at(":fire", 3, &[]), Some((0, "fi".into())), "up to the cursor");
        assert_eq!(query_at("@A :bc", 6, &[0..6]), None, "in a picked mention's name");
        assert_eq!(query_at_utf16("🦉 +:fi", 7, &[]), Some((4, "fi".into())));
    }

    #[test]
    fn names_that_start_with_it_come_first() {
        let labels = |q: &str| suggest(q, &[], SUGGESTIONS).into_iter().map(|s| s.label).collect::<Vec<_>>();
        let fi = labels("fi");
        assert!(fi.contains(&":fire:".to_string()) && fi.iter().all(|l| l.starts_with(":fi")), "{fi:?}");
        assert_eq!(labels("fire")[0], ":fire:");
        assert_eq!(labels("FIRE")[0], ":fire:");
        assert_eq!(labels("+1")[0], ":+1:", "by the name typed");
    }

    #[test]
    fn what_picking_one_puts_in_the_box() {
        let owl = Segment::Custom { name: "fire_owl".into(), pack_id: "p".into(), pack_key: "k".into(), sticker_id: 0, fallback: "🦉".into() };
        let got = suggest("fire", &[owl], 3);
        assert_eq!(got.iter().map(|s| (s.label.as_str(), s.insert.as_str())).take(2).collect::<Vec<_>>(), [(":fire_owl:", ":fire_owl: "), (":fire:", "🔥 ")]);
        assert_eq!(got.len(), 3);
        // Each, after a "+", is the reaction.
        for s in suggest("re", &[], 400) {
            assert!(crate::typed_shortcut::parse(&format!("+{}", s.insert)).is_some(), "{}", s.label);
        }
    }
}
