//! What the macros, the tool, core's build script and core itself have to
//! agree on: how a phrase's key is made from its English, and what its
//! `{parts}` are. Each takes this file as a module of its own (`#[path]`):
//! macros can't lend out plain functions.
#![allow(dead_code)]

/// What stands between a phrase's context and its English, in its key and
/// in gettext's own files.
pub const CONTEXT_END: char = '\u{4}';

/// A phrase's key: FNV-1a over its context and its English, stirred once
/// more so that short phrases spread over all 64 bits. Two phrases of the
/// app with one key fail the tool's test.
pub fn key(context: &str, english: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: u8| h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    context.bytes().for_each(&mut eat);
    eat(CONTEXT_END as u8);
    english.bytes().for_each(&mut eat);
    h ^= h >> 32;
    h = h.wrapping_mul(0xd6e8_feb8_6659_fd93);
    h ^ (h >> 32)
}

/// A phrase from its start: the text up to its next `{part}`, that part's
/// name, and what's after it. A brace that isn't one is text ([`check`]
/// lets none through).
pub fn next(s: &str) -> (&str, Option<&str>, &str) {
    let mut from = 0;
    while let Some(open) = s[from..].find('{').map(|i| i + from) {
        if let Some(close) = s[open..].find('}').map(|i| i + open) {
            let name = &s[open + 1..close];
            if is_name(name) {
                return (&s[..open], Some(name), &s[close + 1..]);
            }
        }
        from = open + 1;
    }
    (s, None, "")
}

fn is_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The names of its parts, in order, each once.
pub fn parts(s: &str) -> Vec<&str> {
    let (mut out, mut rest) = (vec![], s);
    while let (_, Some(name), more) = next(rest) {
        if !out.contains(&name) {
            out.push(name);
        }
        rest = more;
    }
    out
}

/// What's wrong with a phrase as English or as somebody's translation of
/// it, if anything is.
pub fn check(s: &str) -> Result<(), String> {
    if s.trim().is_empty() {
        return Err("there are no words here".into());
    }
    if s.trim() != s {
        return Err("a phrase neither starts nor ends with a space: give the whole of what's shown, with {parts}, as other languages order it another way".into());
    }
    let mut rest = s;
    loop {
        let (text, part, more) = next(rest);
        if text.contains(['{', '}']) {
            return Err("a part is a plain name in braces, {like_this}: format it first, and give it a name".into());
        }
        if part.is_none() {
            return Ok(());
        }
        rest = more;
    }
}

/// The text a Rust string literal stands for, from its source.
pub fn literal(source: &str) -> Option<String> {
    if let Some(raw) = source.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        return raw[hashes..].strip_prefix('"')?.strip_suffix(&format!("\"{}", "#".repeat(hashes))).map(Into::into);
    }
    let inner = source.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut it = inner.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            c @ ('\\' | '"' | '\'') => out.push(c),
            'x' => out.push(char::from(u8::from_str_radix(&it.by_ref().take(2).collect::<String>(), 16).ok()?)),
            'u' => {
                it.next_if_eq(&'{')?;
                let hex: String = it.by_ref().take_while(|c| *c != '}').filter(|c| *c != '_').collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            // The line goes on below, less its indent.
            '\n' => while it.next_if(|c| c.is_whitespace()).is_some() {},
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_by_name() {
        assert_eq!(next("Kick {name} now"), ("Kick ", Some("name"), " now"));
        assert_eq!(next("no parts"), ("no parts", None, ""));
        assert_eq!(parts("{a}, {b} and {a}"), ["a", "b"]);
        assert_eq!(parts("🦉{owl_2}"), ["owl_2"]);
        // Not a name: text, and refused.
        assert_eq!(next("a {} b {c}"), ("a {} b ", Some("c"), ""));
    }

    #[test]
    fn what_a_phrase_may_be() {
        for good in ["Reply", "Kick {name}", "{n} new messages", "“{text}”", "{a}, {b}", "50% off…"] {
            assert_eq!(check(good), Ok(()), "{good}");
        }
        for bad in ["", " ", "and ", " more", "{}", "{0}", "{n:02}", "{name", "name}", "{{x}}", "{a.b}", "{a} {}"] {
            assert!(check(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn keys_tell_phrases_apart() {
        assert_ne!(key("", "Open"), key("", "open"));
        assert_ne!(key("a door", "Open"), key("", "Open"));
        // Where the context ends is part of it.
        assert_ne!(key("a", "bc"), key("ab", "c"));
        // Never changes: a translated phrase would lose its words.
        assert_eq!(key("", "Mark As Read"), 0x98f71c66b600e680);
    }

    #[test]
    fn literals() {
        for (source, text) in [
            (r#""plain""#, "plain"),
            (r#""a \"b\" \\ \n""#, "a \"b\" \\ \n"),
            (r#""\u{2019}s \x41""#, "’s A"),
            ("\"one \\\n        two\"", "one two"),
            (r##"r"a\b""##, "a\\b"),
            (r###"r#"say "x""#"###, "say \"x\""),
        ] {
            assert_eq!(literal(source).as_deref(), Some(text), "{source}");
        }
        assert_eq!(literal("b\"bytes\""), None);
    }
}
