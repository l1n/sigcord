//! @mentions as the composer makes them, one rule for every app: whom
//! `@query` offers, best first, and the typed text with the mentions
//! picked in it written as `<@aci>`, which [`crate::rich::compose`] turns
//! into Signal's.
//!
//! An app keeps each picked mention as a range of its text and the ACI it
//! names, never by the name: then "@Adam" typed by hand after picking
//! "@Ada", or two people who share a name, can't reach the wrong person
//! (see DESIGN.md, What we type).

use crate::ids::Aci;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// What a candidate mentions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MentionKind {
    Person,
    Everyone,
    Here,
    Role,
}

/// One line of the mention list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MentionCandidate {
    pub kind: MentionKind,
    /// A person's ACI; empty for the rest, which go in as plain "@name"
    /// text (core finds them there: `Manifest::group_mentions`).
    pub aci: String,
    pub name: String,
    /// Their name's colour, or the role's.
    pub color: Option<u32>,
    /// Beside the name: a person's top role, or what a group mention does.
    pub detail: String,
}

impl MentionCandidate {
    /// @everyone, @here or a role: typed as text, not a picked mention.
    pub fn is_group(&self) -> bool {
        self.kind != MentionKind::Person
    }
}

/// How well `name` matches `query`, ignoring case: 0 if it starts with
/// it, 1 if a later word does ("love" for "Ada Lovelace"), 2 if it's
/// anywhere inside ("ace"); None if not at all. An empty query matches
/// everything first.
pub fn rank(name: &str, query: &str) -> Option<u8> {
    let n = name.to_lowercase();
    let q = query.to_lowercase();
    if n.starts_with(&q) {
        Some(0)
    } else if n.split_whitespace().skip(1).any(|w| w.trim_start_matches(|c: char| !c.is_alphanumeric()).starts_with(&q)) {
        Some(1)
    } else if n.contains(&q) {
        Some(2)
    } else {
        None
    }
}

/// The list for `query`, at most `limit` long: people who match, best
/// first (by [`rank`], then name), then the group mentions that match, in
/// the order given (everyone, here, roles from the top). Group mentions
/// keep up to a third of the room when they match, so a long list of
/// names can't push @everyone out; whatever one side doesn't use, the
/// other may.
pub fn choose(people: Vec<MentionCandidate>, groups: Vec<MentionCandidate>, query: &str, limit: usize) -> Vec<MentionCandidate> {
    let groups: Vec<MentionCandidate> = groups.into_iter().filter(|g| rank(&g.name, query).is_some()).collect();
    let mut ranked: Vec<(u8, String, MentionCandidate)> = people.into_iter().filter_map(|p| rank(&p.name, query).map(|r| (r, p.name.to_lowercase(), p))).collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.aci.cmp(&b.2.aci)));
    let held = groups.len().min(limit / 3);
    let mut out: Vec<MentionCandidate> = ranked.into_iter().map(|(_, _, p)| p).take(limit - held).collect();
    let room = limit - out.len();
    out.extend(groups.into_iter().take(room));
    out
}

/// `text` with each picked mention (a byte range of it, and whom it
/// names) written as `<@aci>`. One that isn't a range of whole characters
/// in the text, overlaps one before it, or names no ACI stays as typed.
pub fn encode_mentions(text: &str, mentions: &[(Range<usize>, Aci)]) -> String {
    let mut picks: Vec<&(Range<usize>, Aci)> = mentions
        .iter()
        .filter(|(r, a)| r.start < r.end && r.end <= text.len() && text.is_char_boundary(r.start) && text.is_char_boundary(r.end) && crate::rich::is_aci(&a.0))
        .collect();
    picks.sort_by_key(|(r, _)| r.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (r, aci) in picks {
        if r.start < at {
            continue;
        }
        out.push_str(&text[at..r.start]);
        out.push_str("<@");
        out.push_str(&aci.0);
        out.push('>');
        at = r.end;
    }
    out.push_str(&text[at..]);
    out
}

/// The `@query` the cursor is just after, if it's in one: where its `@`
/// is (a byte offset of `text`) and what's typed after it, the query the
/// list is asked for. The `@` starts a word ("me@example" isn't one), what
/// follows has no space and is at most 32 characters, and an "@Name"
/// already picked (`picked`, byte ranges) isn't a query.
pub fn query_at(text: &str, cursor: usize, picked: &[Range<usize>]) -> Option<(usize, String)> {
    let cursor = cursor.min(text.len());
    if !text.is_char_boundary(cursor) {
        return None;
    }
    let before = &text[..cursor];
    let at = before.rfind('@')?;
    if picked.iter().any(|r| r.start <= at && at < r.end) {
        return None;
    }
    if before[..at].chars().last().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let q = &before[at + 1..];
    if q.chars().any(char::is_whitespace) || q.chars().count() > 32 {
        return None;
    }
    Some((at, q.to_string()))
}

/// [`query_at`] in UTF-16 code units, as Dart counts: the cursor and the
/// picked mentions (start, length) in, where the `@` is out. A picked
/// range that doesn't fit the text is left out.
pub fn query_at_utf16(text: &str, cursor: usize, picked: &[(usize, usize)]) -> Option<(usize, String)> {
    let cursor = utf16_range(text, 0, cursor)?.end;
    let picked: Vec<Range<usize>> = picked.iter().filter_map(|&(start, len)| utf16_range(text, start, len)).collect();
    let (at, q) = query_at(text, cursor, &picked)?;
    Some((text[..at].encode_utf16().count(), q))
}

/// A range given in UTF-16 code units (Dart's strings', and Signal's), as
/// bytes of `text`; None if it doesn't fall between characters of it.
pub fn utf16_range(text: &str, start: usize, len: usize) -> Option<Range<usize>> {
    let end = start.checked_add(len)?;
    let mut units = 0;
    let mut from = None;
    let bounds = text.char_indices().map(|(i, c)| (i, c.len_utf16())).chain(std::iter::once((text.len(), 0)));
    for (i, w) in bounds {
        if units == start && from.is_none() {
            from = Some(i);
        }
        if units == end {
            return from.map(|f| f..i);
        }
        if units > end {
            return None;
        }
        units += w;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_queries() {
        assert_eq!(query_at("hi @ad", 6, &[]), Some((3, "ad".into())));
        assert_eq!(query_at("@", 1, &[]), Some((0, String::new())));
        assert_eq!(query_at("me@example", 10, &[]), None, "@ starts a word");
        assert_eq!(query_at("hi @ada lovelace", 16, &[]), None, "no spaces");
        assert_eq!(query_at("@Ada", 4, &[0..4]), None, "inside a picked mention");
        assert_eq!(query_at("hi @ad there", 6, &[]), Some((3, "ad".into())), "up to the cursor");
        assert_eq!(query_at(&format!("@{}", "a".repeat(33)), 34, &[]), None, "at most 32 characters");
        assert_eq!(query_at("é@", 1, &[]), None, "not between characters");
        // Dart's offsets: "🦉" is two UTF-16 units and four bytes.
        assert_eq!(query_at_utf16("🦉 @lo", 6, &[]), Some((3, "lo".into())));
        assert_eq!(query_at_utf16("🦉 @Ada x", 7, &[(3, 4)]), None, "picked");
        assert_eq!(query_at_utf16("🦉 @", 1, &[]), None, "inside the owl");
    }

    const ADA: &str = "a0000000-0000-4000-8000-000000000001";
    const SAM1: &str = "50000000-0000-4000-8000-000000000001";
    const SAM2: &str = "50000000-0000-4000-8000-000000000002";

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    fn person(name: &str, aci: &str) -> MentionCandidate {
        MentionCandidate { kind: MentionKind::Person, aci: aci.into(), name: name.into(), color: None, detail: String::new() }
    }

    fn group(kind: MentionKind, name: &str) -> MentionCandidate {
        MentionCandidate { kind, aci: String::new(), name: name.into(), color: None, detail: String::new() }
    }

    fn names(c: &[MentionCandidate]) -> Vec<&str> {
        c.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn a_name_typed_again_by_hand_stays_text() {
        // "@Ada" picked, then "@Adam" typed: only the pick is a mention.
        let text = "@Ada hi @Adam";
        assert_eq!(encode_mentions(text, &[(0..4, aci(ADA))]), format!("<@{ADA}> hi @Adam"));
    }

    #[test]
    fn two_people_of_one_name_each_get_their_own() {
        let text = "@Sam and @Sam";
        let out = encode_mentions(text, &[(9..13, aci(SAM2)), (0..4, aci(SAM1))]);
        assert_eq!(out, format!("<@{SAM1}> and <@{SAM2}>"));
    }

    #[test]
    fn bad_ranges_stay_as_typed() {
        let text = "hé @Ada";
        // Not on a character boundary (inside "é"), past the end, empty,
        // overlapping the one before, and not an ACI.
        assert_eq!(encode_mentions(text, &[(2..3, aci(ADA))]), text);
        assert_eq!(encode_mentions(text, &[(4..40, aci(ADA))]), text);
        assert_eq!(encode_mentions(text, &[(4..4, aci(ADA))]), text);
        assert_eq!(encode_mentions(text, &[(4..8, aci("ada"))]), text);
        assert_eq!(encode_mentions(text, &[(4..8, aci(ADA)), (5..8, aci(SAM1))]), format!("hé <@{ADA}>"));
        assert_eq!(encode_mentions("plain", &[]), "plain");
    }

    #[test]
    fn utf16_ranges_become_bytes() {
        // "😀" is two UTF-16 units and four bytes; "é" one and two.
        let text = "😀é @Ada";
        assert_eq!(utf16_range(text, 4, 4), Some(7..11));
        assert_eq!(&text[utf16_range(text, 4, 4).unwrap()], "@Ada");
        assert_eq!(utf16_range(text, 0, 2), Some(0..4));
        assert_eq!(utf16_range(text, 1, 1), None, "inside the emoji's pair");
        assert_eq!(utf16_range(text, 4, 5), None, "past the end");
        assert_eq!(utf16_range(text, 8, 0), Some(11..11));
    }

    #[test]
    fn ranks_start_then_later_word_then_inside() {
        assert_eq!(rank("Ada Lovelace", "ad"), Some(0));
        assert_eq!(rank("Ada Lovelace", "LOVE"), Some(1));
        assert_eq!(rank("Ada (Lovelace)", "love"), Some(1));
        assert_eq!(rank("Ada Lovelace", "ace"), Some(2));
        assert_eq!(rank("Ada Lovelace", "bob"), None);
        assert_eq!(rank("Ada Lovelace", ""), Some(0));
    }

    #[test]
    fn people_best_first_then_groups() {
        let people = vec![person("Grace Hopper", "g"), person("Ada Lovelace", "a"), person("Alan Turing", "t"), person("Bo", "b")];
        let groups = vec![group(MentionKind::Everyone, "everyone"), group(MentionKind::Here, "here"), group(MentionKind::Role, "Admins")];
        // "a": Ada and Alan start with it, Admins too; Grace has it inside.
        assert_eq!(names(&choose(people.clone(), groups.clone(), "a", 12)), ["Ada Lovelace", "Alan Turing", "Grace Hopper", "Admins"]);
        // A surname finds its person, and so does a piece of a name.
        assert_eq!(names(&choose(people.clone(), groups.clone(), "hop", 12)), ["Grace Hopper"]);
        assert_eq!(names(&choose(people.clone(), groups.clone(), "ace", 12)), ["Ada Lovelace", "Grace Hopper"]);
        // Nothing typed yet: everyone, by name, then the groups in order.
        assert_eq!(names(&choose(people, groups, "", 12)), ["Ada Lovelace", "Alan Turing", "Bo", "Grace Hopper", "everyone", "here", "Admins"]);
    }

    #[test]
    fn groups_keep_a_third_of_the_room() {
        let people: Vec<_> = (0..20).map(|i| person(&format!("Member {i:02}"), &format!("{i}"))).collect();
        let groups = vec![group(MentionKind::Everyone, "everyone"), group(MentionKind::Here, "here"), group(MentionKind::Role, "Mods"), group(MentionKind::Role, "Members"), group(MentionKind::Role, "Night Shift")];
        let all = choose(people.clone(), groups.clone(), "", 12);
        assert_eq!(all.len(), 12);
        assert_eq!(all.iter().filter(|c| c.is_group()).count(), 4, "a third");
        assert_eq!(all[7].name, "Member 07");
        // One group matches: the people take the rest.
        let m = choose(people.clone(), groups.clone(), "mem", 9);
        assert_eq!((m.len(), m.iter().filter(|c| c.is_group()).count()), (9, 1));
        assert_eq!(m.last().unwrap().name, "Members");
        // No people: the groups may take it all.
        assert_eq!(names(&choose(vec![], groups, "", 3)), ["everyone", "here", "Mods"]);
        assert_eq!(choose(vec![], vec![group(MentionKind::Role, "Mods")], "m", 0), vec![]);
    }

    #[test]
    fn same_names_keep_both_in_a_fixed_order() {
        let c = choose(vec![person("Sam", SAM2), person("Sam", SAM1)], vec![], "sa", 12);
        assert_eq!(c.iter().map(|c| c.aci.as_str()).collect::<Vec<_>>(), [SAM1, SAM2]);
    }
}
