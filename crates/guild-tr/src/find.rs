//! What a source file says to people: its phrases in `tr!`, for
//! translators, and the words beside them that are still bare.

use crate::lex::{tokens, Kind, Language, Token};
use crate::po::Phrase;

#[derive(Debug, Default)]
pub struct Found {
    pub phrases: Vec<(usize, Phrase)>,
    /// Strings that look like words, and aren't in `tr!`: their line and text.
    pub bare: Vec<(usize, String)>,
    /// What's wrong with a `tr!`, where the macro itself can't see it.
    pub wrong: Vec<(usize, String)>,
}

/// A comment that starts so says why the words in what follows it (a line,
/// a statement, a whole function) stay as they are; at the top of a file
/// (`//!`), the file's.
pub const EXCUSE: &str = "Not translated:";
/// And one that starts so is for translators: it goes with the next phrase.
pub const NOTE: &str = "For translators:";

/// Calls whose strings nobody reads: logs, tests' handles, keys, and what
/// reads words rather than writing them.
const NOT_WORDS: &[&str] = &[
    // Logs and what ends the program.
    "trace", "debug", "info", "warn", "error", "log", "panic", "unreachable", "todo", "unimplemented", "expect", "assert", "assert_eq", "assert_ne", "debug_assert", "debug_assert_eq", "debugPrint",
    "print", "println", "eprintln", "eprint", "NSLog", "os_log", "fatalError", "preconditionFailure", "Suppress", "SuppressLint", "w", "i", "e", "d", "timed", "span", "info_span", "debug_span",
    // Names for the program.
    "id", "debug_selector", "group_hover", "ValueKey", "Key", "MethodChannel", "EventChannel", "invokeMethod", "getSystemService", "env", "option_env", "include_str", "include_bytes", "concat",
    "var", "header", "getString", "putString", "putExtra", "getStringExtra", "Regex", "RegExp", "parse", "NSPredicate", "named", "font_family", "Thread", "Builder",
    // Reading.
    "starts_with", "ends_with", "strip_prefix", "strip_suffix", "contains", "split", "rsplit", "split_once", "rsplit_once", "trim_start_matches", "trim_end_matches", "matches", "find", "rfind", "replace", "startsWith",
    "endsWith", "indexOf", "lastIndexOf", "replaceAll", "replaceFirst", "hasPrefix", "hasSuffix",
    // SQL.
    "execute", "execute_batch", "prepare", "prepare_cached", "query_row", "rawQuery",
];

const PHRASES: &[&str] = &["tr", "tr_n", "word"];

/// One open bracket.
struct Open {
    /// The macro or function it's the arguments of.
    of: Option<String>,
    quiet: bool,
    /// `words[…]`: a string in it is a key.
    index: bool,
}

pub fn read(of: Language, source: &str) -> Found {
    let t = tokens(of, source);
    let mut found = Found::default();
    let whole_file = source.lines().take_while(|l| l.starts_with("//") || l.trim().is_empty() || l.starts_with("#!")).any(|l| l.trim_start_matches(['/', '!', ' ']).starts_with(EXCUSE));
    let mut stack: Vec<Open> = vec![];
    // Up to which token what's here is excused, or is a test.
    let mut excused = 0;
    let mut note: Option<(usize, String)> = None;
    let mut i = 0;
    while i < t.len() {
        let now = &t[i];
        match &now.kind {
            Kind::Comment => {
                if now.text.starts_with(EXCUSE) {
                    excused = excused.max(end_of_item(&t, i + 1));
                } else if let Some(n) = now.text.strip_prefix(NOTE) {
                    note = Some((i, n.trim().into()));
                } else if let Some((at, n)) = &mut note {
                    // It goes on over the next line.
                    if *at + 1 == i {
                        (*at, *n) = (i, format!("{n} {}", now.text));
                    }
                }
            }
            Kind::Mark('#') if of == Language::Rust && t.get(i + 1).is_some_and(|n| n.is('[') || n.is('!') && t.get(i + 2).is_some_and(|n| n.is('['))) => {
                let open = if t[i + 1].is('[') { i + 1 } else { i + 2 };
                let close = closing(&t, open);
                let names: Vec<&str> = t[open..close].iter().filter(|x| x.kind == Kind::Name).map(|x| x.text.as_str()).collect();
                let test = names.contains(&"test") && !names.contains(&"not") && (names.last() == Some(&"test") || names.first() == Some(&"cfg"));
                if test {
                    excused = excused.max(end_of_item(&t, close + 1));
                }
                // thiserror's: people read those.
                if names.first() == Some(&"error") && !whole_file && i >= excused {
                    found.bare.extend(t[open..close].iter().filter(|x| x.kind == Kind::Str && is_words(&x.text)).map(|x| (x.line, x.text.clone())));
                }
                i = close;
            }
            Kind::Mark('(' | '[' | '{') => {
                let before = before(&t, i);
                let (called, name) = match before {
                    Some(b) if t[b].is('!') && of == Language::Rust => (true, self::before(&t, b).map(|b| t[b].text.clone())),
                    Some(b) if t[b].kind == Kind::Name && !now.is('{') => (false, Some(t[b].text.clone())),
                    _ => (false, None),
                };
                if let Some(name) = name.as_deref().filter(|n| called && PHRASES.contains(n)) {
                    let close = closing(&t, i);
                    match phrase(name, &t[i + 1..close]) {
                        Ok(mut p) => {
                            if let Some((_, n)) = note.take() {
                                p.notes.push(n);
                            }
                            found.phrases.push((now.line, p));
                        }
                        Err(why) => found.wrong.push((now.line, why)),
                    }
                    // What's put into it can have words of its own.
                    stack.push(Open { of: Some(format!("{name}!")), quiet: false, index: false });
                } else {
                    let quiet = stack.last().is_some_and(|o| o.quiet) || name.as_deref().is_some_and(|n| NOT_WORDS.contains(&n) && !(n == "error" && !called && of == Language::Rust));
                    let index = now.is('[') && before.is_some_and(|b| t[b].kind == Kind::Name || t[b].is(']') || t[b].is(')') || t[b].is('?'));
                    stack.push(Open { of: name, quiet, index });
                }
            }
            Kind::Mark(')' | ']' | '}') => _ = stack.pop(),
            Kind::Str if i >= excused && !whole_file && is_words(&now.text) => {
                let inside = stack.last();
                let after = t[i + 1..].iter().find(|x| x.kind != Kind::Comment);
                let (p, q) = (before(&t, i).map(|b| &t[b]), before(&t, i).and_then(|b| before(&t, b)).map(|b| &t[b]));
                // A phrase's own strings: its first, and after `in`.
                let phrase = inside.is_some_and(|o| o.of.as_deref().is_some_and(|n| n.ends_with('!') && PHRASES.contains(&&n[..n.len() - 1]))) && !p.is_some_and(|p| p.is('='));
                // `"x" =>`, `"x" | "y"`, `== "x"`, `case "x"`, `import "x"`, `{"x": …}`.
                let read = after.is_some_and(|a| a.is('|') || a.is('=') && t[i + 1..].iter().filter(|x| x.kind != Kind::Comment).nth(1).is_some_and(|b| b.is('>')))
                    || inside.is_some_and(|o| o.index)
                    || p.is_some_and(|p| ["case", "import", "export", "part"].iter().any(|k| p.named(k)) || p.is('|') && !closure(&t, i))
                    || p.is_some_and(|p| p.is('=')) && q.is_some_and(|q| q.is('=') || q.is('!'))
                    || after.is_some_and(|a| a.is(':')) && of != Language::Kotlin && inside.is_some() && !p.is_some_and(|p| p.is('?'));
                if !phrase && !read && !inside.is_some_and(|o| o.quiet) {
                    found.bare.push((now.line, now.text.clone()));
                }
            }
            _ => {}
        }
        i += 1;
    }
    found
}

/// The string at `i` is what a closure gives: `|| "x"`, `|e| "x"`.
fn closure(t: &[Token], i: usize) -> bool {
    let back = |i: usize| before(t, i).map(|b| (b, &t[b]));
    let Some((end, _)) = back(i) else { return false };
    match back(end) {
        Some((_, a)) if a.is('|') => true,
        Some((a, _)) => matches!((back(a), back(a).and_then(|(b, _)| back(b))), (Some((_, bar)), Some((_, x))) if bar.is('|') && (x.is('(') || x.is(',') || x.is('=') || x.named("move"))),
        None => false,
    }
}

/// The token before, comments aside.
fn before(t: &[Token], i: usize) -> Option<usize> {
    t[..i].iter().rposition(|x| x.kind != Kind::Comment)
}

fn closing(t: &[Token], open: usize) -> usize {
    let mut deep = 0;
    for (i, x) in t.iter().enumerate().skip(open) {
        match x.kind {
            Kind::Mark('(' | '[' | '{') => deep += 1,
            Kind::Mark(')' | ']' | '}') => {
                deep -= 1;
                if deep == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    t.len()
}

/// Past the statement, field, arm or whole function that starts at `from`.
fn end_of_item(t: &[Token], from: usize) -> usize {
    let (mut i, mut function) = (from, false);
    while i < t.len() {
        match t[i].kind {
            // `fn f<A, B>() -> Result<A, B> {`: these commas don't end it.
            Kind::Name if t[i].named("fn") && t.get(i + 1).is_some_and(|n| n.kind == Kind::Name) => function = true,
            Kind::Mark(',') if function => {}
            // Its attributes come first.
            Kind::Mark('#') if t.get(i + 1).is_some_and(|n| n.is('[')) => i = closing(t, i + 1),
            Kind::Mark('{') => {
                let close = closing(t, i);
                // `let x = X { … };` goes on; a function's body is its end.
                if !t.get(close + 1).is_some_and(|n| [';', ',', '.', ')', '?'].iter().any(|c| n.is(*c))) {
                    return close + 1;
                }
                i = close;
            }
            Kind::Mark('(' | '[') => i = closing(t, i),
            Kind::Mark(';' | ',' | ')' | ']' | '}') => return i,
            _ => {}
        }
        i += 1;
    }
    i
}

fn phrase(name: &str, inside: &[Token]) -> Result<Phrase, String> {
    let (mut p, mut strings, mut deep) = (Phrase::default(), vec![], 0);
    let args: Vec<&Token> = inside.iter().filter(|t| t.kind != Kind::Comment).collect();
    for (i, t) in args.iter().enumerate() {
        match t.kind {
            Kind::Mark('(' | '[' | '{') => deep += 1,
            Kind::Mark(')' | ']' | '}') => deep -= 1,
            Kind::Str if deep == 0 => {
                let (was, starts) = (i.checked_sub(1).map(|b| args[b]), i == 0 || args[i - 1].is(','));
                if starts {
                    strings.push(t.text.clone());
                } else if was.is_some_and(|w| w.named("in")) {
                    p.context = t.text.clone();
                }
            }
            _ => {}
        }
    }
    let mut strings = strings.into_iter();
    p.one = strings.next().ok_or("a phrase is a string as it stands here, for the tool to find it: a macro of ours around tr! hides it")?;
    if name == "tr_n" {
        p.more = Some(strings.next().unwrap_or_else(|| p.one.clone()));
    }
    Ok(p)
}

/// A string somebody reads, by its looks: words with spaces, or one that
/// starts like a name of something ("Reply"). Not ids, paths, formats, code.
pub fn is_words(s: &str) -> bool {
    let mut plain = String::new();
    let (mut rest, mut parts) = (s, false);
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| c + open) else { break };
        plain += &rest[..open];
        plain.push('\u{1}');
        parts = true;
        rest = &rest[close + 1..];
    }
    plain += rest;
    let code = ["://", "::", "()", "\\", "=\"", "</", "/>", "&&", "||", "${", ";\n", " = ", "==", "[^", ".*", "!important", "…/"];
    if code.iter().any(|c| plain.contains(c)) || ["http", "--", "-", "/", "#!", "SELECT ", "INSERT ", "UPDATE ", "DELETE ", "CREATE ", "ALTER ", "DROP ", "PRAGMA ", "BEGIN", "ATTACH "].iter().any(|c| plain.starts_with(c)) {
        return false;
    }
    // Letters, and what stands in and round words: "don't", "“Ada”,".
    let word = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        w.chars().filter(|c| c.is_alphabetic()).count() >= 2 && w.chars().all(|c| c.is_alphabetic() || ['\'', '’', '-', '/'].contains(&c))
    };
    let words: Vec<&str> = plain.split(|c: char| c.is_whitespace() || c == '\u{1}').filter(|w| word(w)).collect();
    match (words.len(), plain.split_whitespace().count()) {
        (0, _) => false,
        // "{n} more", "Kick {name}"; not "group_{id}", which is no word.
        (1, _) if parts => plain.contains(' ') && words[0].chars().any(char::is_lowercase),
        (1, 1) => {
            let w = words[0].trim_matches(|c: char| !c.is_alphabetic());
            let mut c = w.chars();
            let first = c.next().is_some_and(char::is_uppercase);
            plain.trim_end_matches(['.', '…', '!', '?', ':']).chars().all(|c| c.is_alphabetic() || ['\'', '’', '-'].contains(&c))
                && first
                && (c.clone().all(char::is_lowercase) && w.len() > 2 || w.len() > 5 && c.all(char::is_uppercase))
        }
        (1, n) => n <= 3 && words[0].chars().any(char::is_lowercase) && !plain.contains(['_', '/', '=']),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_looks_like_words() {
        for yes in ["Reply", "Mark As Read", "{n} more", "Kick {name}", "no such group", "APPEARANCE", "Couldn’t send.", "Only on this device.", "Loading…", "until {t}"] {
            assert!(is_words(yes), "{yes}");
        }
        for no in ["", "reply", "user-settings", "theme-{}", "https://signal.org a b", "image/png", "sg_pure", "KB", "{} MB", "{h}:{m}", "SELECT a FROM b", "%Y-%m-%d", "snake_case", "a::b c", "{}-{}", "GIF", " · ", "camelCase", "X-Header"] {
            assert!(!is_words(no), "{no}");
        }
    }

    fn bare(s: &str) -> Vec<String> {
        read(Language::Rust, s).bare.into_iter().map(|b| b.1).collect()
    }

    #[test]
    fn bare_words_are_found_and_the_rest_left() {
        let s = r##"
            fn f() { a.child("Hello there").id("Some Id").debug_selector(|| format!("Not This")); }
            fn g() { warn!("not this one"); let x = tr!("Nor this", in "a place"); tr!("{x} is fine", x = "But this") }
            #[derive(Error)] enum E { #[error("people see it")] A, #[serde(rename = "No One")] B }
            fn h(s: &str) { match s { "Not This" => 1, "Or This" | "And This" => 2, _ => 3 }; if s == "Nor This" {} }
            // Not translated: it goes to Signal.
            fn sent() -> String { format!("It stays {x}") }
            // Not translated: for the log.
            fn read<A, B>(a: A) -> Result<A, B> { Err("It stays too")? }
            fn j() -> [&str; 2] { [
                // Not translated: a name.
                "Stays Too",
                "Comes Too",
            ] }
            #[cfg(test)] mod tests { fn t() { f("In A Test") } }
            #[cfg(not(test))] fn k() { f("In The App") }
            #[test] fn l() { f("In Another") }
            fn m() { f("After It") }
            fn n() { a.unwrap_or_else(|| "From Nothing".into()); b.map_err(|e| "From One".into()); matches!(s, A | "Not That") }
        "##;
        assert_eq!(bare(s), ["Hello there", "But this", "people see it", "Comes Too", "In The App", "After It", "From Nothing", "From One"]);
        assert!(bare(&format!("//! A tool.\n//!\n//! Not translated: for us.\n{s}")).is_empty());
    }

    #[test]
    fn phrases_as_translators_get_them() {
        let s = r##"
            // For translators: on a button,
            // so short.
            const A: Word = word!("Send");
            fn f() { tr_n!(n = x.len(), "1 wolf", "{n} wolves", in "a zoo", b = f("no")); tr_n!(n, "{n} more"); }
            fn g() { tr!(concat!("a", "b")) }
        "##;
        let f = read(Language::Rust, s);
        let got: Vec<_> = f.phrases.iter().map(|(l, p)| (*l, p.one.as_str(), p.more.as_deref(), p.context.as_str(), p.notes.concat())).collect();
        assert_eq!(got, [(4, "Send", None, "", "on a button, so short.".into()), (5, "1 wolf", Some("{n} wolves"), "a zoo", "".into()), (5, "{n} more", Some("{n} more"), "", "".into())]);
        assert_eq!(f.wrong.len(), 1);
    }

    #[test]
    fn the_phones_languages() {
        let d = read(Language::Dart, "import 'a b.dart'; f() { Text('Hi there'); m['Some Key']; debugPrint('not this'); x == 'Nor This'; Text(a ? 'One' : 'Other one'); }").bare;
        assert_eq!(d.iter().map(|b| b.1.as_str()).collect::<Vec<_>>(), ["Hi there", "One", "Other one"]);
        let k = read(Language::Kotlin, "val ch = NotificationChannel(CHANNEL, \"Messages\", 4); DebugLog.w(TAG, \"no one reads it\")").bare;
        assert_eq!(k.len(), 1);
        let s = read(Language::Swift, "UIAlertAction(title: \"Not now\", style: .cancel); DebugLog.info(\"x y \\(z)\")").bare;
        assert_eq!(s.len(), 1);
    }
}
