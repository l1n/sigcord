//! The emoji picker's search, as Discord's: the server's own emoji first,
//! then the standard ones. Within each, an exact name or shortcode comes
//! first, then a match at the start of a word, then a match anywhere, each
//! tier in picker order. The desktop calls [`search`] and the phone calls
//! it through guild-ffi's `emoji.search`, so both list the same emoji in
//! the same order.
//!
//! Colons are ignored (`:fire:` is `fire`), and so is case. A space and an
//! underscore count as the same, so `heart on fire` finds `:heart_on_fire:`
//! and `party parrot` finds a server's `:party_parrot:`. A standard emoji
//! also matches on gemoji's other shortcodes (`+1`, `satisfied`), as
//! Discord's does.

use super::{CatalogEntry, Segment};
use serde::Serialize;

/// The most a search returns: as many as a picker shows at once.
pub const SEARCH_LIMIT: usize = 400;

/// One search result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Found<'a> {
    /// One of the server's own: a [`Segment::Custom`] (its JSON has
    /// `"t": "custom"`).
    Custom(&'a Segment),
    /// A standard emoji (no `"t"` in its JSON).
    Standard(&'a CatalogEntry),
}

/// How well a name matched, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Exact,
    WordStart,
    Anywhere,
}

/// The server's `custom` emoji (other segments are skipped) and then the
/// `catalog`'s that match `query`, best first, at most `limit`. Nothing
/// for an empty query. Pass no custom emoji where the picker shows none
/// (outside a server).
pub fn search<'a>(query: &str, custom: &'a [Segment], catalog: &'a [CatalogEntry], limit: usize) -> Vec<Found<'a>> {
    let q = fold(&query.replace(':', ""));
    if q.is_empty() || limit == 0 {
        return vec![];
    }
    let custom = ranked(&q, custom.iter().filter_map(|s| match s {
        Segment::Custom { name, .. } => Some((Found::Custom(s), vec![name.as_str()])),
        _ => None,
    }));
    let standard = ranked(
        &q,
        catalog.iter().map(|e| {
            let mut keys = vec![e.name.as_str()];
            keys.extend(e.shortcode.as_deref());
            if let Some(em) = emojis::get(&e.emoji) {
                keys.extend(em.shortcodes().filter(|c| Some(*c) != e.shortcode.as_deref()));
            }
            (Found::Standard(e), keys)
        }),
    );
    custom.into_iter().chain(standard).take(limit).collect()
}

/// Those that match, by tier, keeping their order within a tier.
fn ranked<'a>(q: &str, items: impl Iterator<Item = (Found<'a>, Vec<&'a str>)>) -> Vec<Found<'a>> {
    let mut hits: Vec<(Tier, Found<'a>)> = items.filter_map(|(f, keys)| keys.iter().filter_map(|k| tier(q, k)).min().map(|t| (t, f))).collect();
    hits.sort_by_key(|(t, _)| *t); // stable
    hits.into_iter().map(|(_, f)| f).collect()
}

/// How `key` matches the folded query `q`, if it does.
fn tier(q: &str, key: &str) -> Option<Tier> {
    let k = fold(key);
    if k == q {
        return Some(Tier::Exact);
    }
    let mut anywhere = false;
    for (i, _) in k.match_indices(q) {
        // The start of the name, or of a word in it ("t-rex": "rex").
        if i == 0 || matches!(k.as_bytes()[i - 1], b' ' | b'-') {
            return Some(Tier::WordStart);
        }
        anywhere = true;
    }
    anywhere.then_some(Tier::Anywhere)
}

/// Lowercase, `_` as a space, and spaces collapsed and trimmed.
fn fold(s: &str) -> String {
    s.to_lowercase().replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::catalog;
    use super::*;

    fn custom(name: &str) -> Segment {
        Segment::Custom { name: name.into(), pack_id: "p".into(), pack_key: "k".into(), sticker_id: 0, fallback: "⭐".into() }
    }

    fn entry(emoji: &str, name: &str, shortcode: &str) -> CatalogEntry {
        CatalogEntry { emoji: emoji.into(), name: name.into(), shortcode: Some(shortcode.into()), category: "x".into(), files: vec![] }
    }

    /// Each result as its emoji, or `:name:` for the server's.
    fn shown(found: &[Found]) -> Vec<String> {
        found
            .iter()
            .map(|f| match f {
                Found::Custom(Segment::Custom { name, .. }) => format!(":{name}:"),
                Found::Custom(_) => unreachable!(),
                Found::Standard(e) => e.emoji.clone(),
            })
            .collect()
    }

    /// The phone's old Dart test, the same answers.
    fn small() -> Vec<CatalogEntry> {
        vec![
            entry("❤️‍🔥", "heart on fire", "heart_on_fire"),
            entry("🧑‍🚒", "firefighter", "firefighter"),
            entry("🔥", "fire", "fire"),
            entry("🧯", "fire extinguisher", "fire_extinguisher"),
            entry("👍", "thumbs up", "thumbsup"),
        ]
    }

    #[test]
    fn exact_then_word_start_then_anywhere_server_emoji_first() {
        let cat = small();
        let ours = [custom("campfire"), custom("fire_owl")];
        // The server's first (`fire_owl` starts with it, `campfire` only
        // has it), then the exact standard one, then the rest in order.
        assert_eq!(shown(&search(":fire:", &ours, &cat, 50)), [":fire_owl:", ":campfire:", "🔥", "❤️‍🔥", "🧑‍🚒", "🧯"]);
        assert_eq!(shown(&search("thumbs", &ours, &cat, 50)), ["👍"]);
        assert_eq!(shown(&search("ire", &ours, &cat, 50)), [":campfire:", ":fire_owl:", "❤️‍🔥", "🧑‍🚒", "🔥", "🧯"], "all anywhere: picker order");
    }

    #[test]
    fn colons_case_and_spaces_dont_matter() {
        let cat = small();
        for q in ["FIRE", ":fire", "fire:", "  fire  ", "::fire::"] {
            assert_eq!(shown(&search(q, &[], &cat, 50))[0], "🔥", "{q:?}");
        }
        for q in ["", " ", ":", "::", " : "] {
            assert!(search(q, &[custom("fire")], &cat, 50).is_empty(), "{q:?}");
        }
    }

    #[test]
    fn multi_word_names_match_with_spaces_or_underscores() {
        let cat = small();
        let ours = [custom("party_parrot")];
        for q in ["heart on fire", "heart_on_fire", ":heart_on_fire:", "Heart  On Fire"] {
            assert_eq!(shown(&search(q, &ours, &cat, 50)), ["❤️‍🔥"], "{q:?}");
        }
        // A later word of the name, with the words after it.
        assert_eq!(shown(&search("on fire", &ours, &cat, 50)), ["❤️‍🔥"]);
        assert_eq!(shown(&search("fire ext", &ours, &cat, 50)), ["🧯"]);
        // The server's names are words too.
        assert_eq!(shown(&search("party parrot", &ours, &cat, 50)), [":party_parrot:"]);
        assert_eq!(shown(&search("parrot", &ours, &cat, 50)), [":party_parrot:"]);
    }

    #[test]
    fn only_server_emoji_count_from_the_segments() {
        let segs = [Segment::Text { text: "fire".into() }, custom("fire")];
        assert_eq!(shown(&search("fire", &segs, &[], 50)), [":fire:"]);
    }

    #[test]
    fn the_limit_keeps_the_best() {
        let cat = catalog();
        let all = search("face", &[], &cat, usize::MAX);
        assert!(all.len() > 100, "{}", all.len());
        let some = search("face", &[], &cat, 10);
        assert_eq!(some, all[..10]);
        assert!(search("face", &[], &cat, 0).is_empty());
        assert!(search("a", &[], &cat, SEARCH_LIMIT).len() <= SEARCH_LIMIT);
        // The server's count against it first.
        let ours: Vec<Segment> = (0..20).map(|i| custom(&format!("face_{i}"))).collect();
        let r = search("face", &ours, &cat, 25);
        assert_eq!(r.len(), 25);
        assert!(r[..20].iter().all(|f| matches!(f, Found::Custom(_))));
    }

    #[test]
    fn the_real_catalog() {
        let cat = catalog();
        let first = |q: &str| shown(&search(q, &[], &cat, 5)).into_iter().next();
        assert_eq!(first("thumbsup").as_deref(), Some("👍"));
        assert_eq!(first("thumbs up").as_deref(), Some("👍"));
        // gemoji's other shortcodes.
        assert_eq!(first(":+1:").as_deref(), Some("👍"));
        assert_eq!(first("satisfied").as_deref(), Some("😆"));
        assert_eq!(first("owl").as_deref(), Some("🦉"));
        assert_eq!(first("heart on fire").as_deref(), Some("❤️‍🔥"));
        // A word starts after a hyphen too.
        assert_eq!(first("rex").as_deref(), Some("🦖"));
        assert!(search("zzqxj", &[], &cat, 50).is_empty());
        // Every result has the query in a name or shortcode.
        for q in ["cat", "ball", "red", "flag", "1"] {
            for f in search(q, &[], &cat, SEARCH_LIMIT) {
                let Found::Standard(e) = f else { unreachable!() };
                let keys: Vec<String> = std::iter::once(e.name.clone()).chain(emojis::get(&e.emoji).into_iter().flat_map(|m| m.shortcodes().map(String::from))).map(|k| fold(&k)).collect();
                assert!(keys.iter().any(|k| k.contains(q)), "{q} → {} {keys:?}", e.emoji);
            }
        }
    }

    #[test]
    fn results_are_json_the_phone_reads() {
        let cat = small();
        let ours = [custom("fire")];
        let v = serde_json::to_value(search("fire", &ours, &cat, 2)).unwrap();
        assert_eq!(v[0]["t"], "custom");
        assert_eq!(v[0]["name"], "fire");
        assert_eq!(v[1]["emoji"], "🔥");
        assert_eq!(v[1]["shortcode"], "fire");
        assert!(v[1].get("t").is_none());
    }

    #[test]
    fn odd_queries_never_panic() {
        let cat = catalog();
        for q in ["ß", "İ", "🔥", "‍", "a\u{0301}", "\u{FE0F}", "(", ".*", "\\", "-", "+"] {
            let _ = search(q, &[custom("x_y")], &cat, SEARCH_LIMIT);
        }
    }
}
