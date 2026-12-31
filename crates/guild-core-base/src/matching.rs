//! How a search matches names, wherever one is typed: the quick switcher,
//! New Message, the share picker and the friend map's search.

/// A search's rule, here and in the share picker's
/// ([`crate::share::matching`]): `query`, trimmed, in any of `texts`,
/// ignoring case. An empty one finds everything.
pub fn finds(query: &str, texts: &[&str]) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&q))
}

/// How well `query` (lower case, not empty) matches `name`, higher being
/// better; None when it doesn't. The whole name beats its start, which
/// beats a word's start, then anywhere in it, then its letters in order
/// with gaps (so "gnrl" finds "general"). Within each, shorter names come
/// first.
pub fn score(query: &str, name: &str) -> Option<i64> {
    let n = name.to_lowercase();
    if query.is_empty() {
        return None;
    }
    let extra = (n.chars().count().saturating_sub(query.chars().count())).min(50) as i64;
    if n == query {
        return Some(1000);
    }
    if n.starts_with(query) {
        return Some(900 - extra);
    }
    // A word's start: after anything that isn't a letter or digit
    // ("general-chat", "📢・news").
    let mut prev_alnum = true;
    let mut anywhere = false;
    for (i, c) in n.char_indices() {
        if n[i..].starts_with(query) {
            if !prev_alnum {
                return Some(700 - extra);
            }
            anywhere = true;
        }
        prev_alnum = c.is_alphanumeric();
    }
    if anywhere {
        return Some(500 - extra);
    }
    fuzzy(query, &n)
}

/// The query's letters in order (spaces in it skipped), anywhere in the
/// name: 100 to 399, more for tight runs and word starts.
fn fuzzy(query: &str, name: &str) -> Option<i64> {
    let chars: Vec<char> = name.chars().collect();
    let mut at = 0usize;
    let (mut first, mut last) = (None, 0usize);
    let mut starts = 0i64;
    let mut wanted = 0i64;
    for q in query.chars().filter(|c| !c.is_whitespace()) {
        wanted += 1;
        let i = (at..chars.len()).find(|&i| chars[i] == q)?;
        if i == 0 || !chars[i - 1].is_alphanumeric() {
            starts += 1;
        }
        first.get_or_insert(i);
        last = i;
        at = i + 1;
    }
    let first = first? as i64;
    let gaps = (last as i64 - first + 1) - wanted;
    Some((300 - gaps * 4 - first.min(20) + starts * 10).clamp(100, 399))
}
