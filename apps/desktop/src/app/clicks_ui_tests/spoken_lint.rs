//! A lint: whatever can be clicked says what it is to a screen reader
//! (docs/design/screen-readers.md, The tests). GPUI gives a bare `div` with
//! an `on_click` no name, no role and no stop for the keyboard, so each one
//! says its name just before it (`says…`, says.rs), or is made by something
//! that does: gpui-kit's own buttons with a label, or a helper of ours.
//! What's rightly silent says why in a comment: `// Spoken: the row around
//! it says it`.
//!
//! `screen_reader.rs` beside this reads what's really said, in the places it
//! opens; this finds the button in a place no test opens. The scan is by
//! text: a helper counts as naming its button if it has one of the words
//! below anywhere in it, or calls one that does.

use super::reentry_lint::{ident_char, scrub, walk};
use std::collections::HashSet;
use std::path::Path;

/// What names a control.
const NAMES: &[&str] = &[".says(", ".says_tip(", ".says_tab(", ".says_on(", ".says_row(", ".role(", ".accessibility_label(", ".label("];

struct File {
    path: String,
    raw: Vec<char>,
    /// Comments and strings blanked, so that offsets match.
    code: Vec<char>,
}

/// Where the bracket closed at `end` opens.
fn opening(s: &[char], end: usize) -> Option<usize> {
    let mut depth = 0;
    for j in (0..=end).rev() {
        match s[j] {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

fn back_over_space(s: &[char], mut j: usize) -> usize {
    while j > 0 && s[j - 1].is_whitespace() {
        j -= 1;
    }
    j
}

/// Where the chain of calls that ends at `end` starts, and the name it
/// starts with: "div", "Button::new", "item", "self.tool".
fn chain(s: &[char], end: usize) -> (usize, String) {
    let mut j = back_over_space(s, end);
    let mut name = String::new();
    // `if … { … } else { … }.on_click`: back to its first brace, unnamed.
    if j > 0 && s[j - 1] == '}' {
        while j > 0 && s[j - 1] == '}' {
            j = opening(s, j - 1).unwrap_or(0);
            let before = back_over_space(s, j);
            if before >= 4 && s[before - 4..before].iter().copied().eq("else".chars()) {
                j = back_over_space(s, before - 4);
            }
        }
        return (j, name);
    }
    loop {
        if j > 0 && matches!(s[j - 1], ')' | ']') {
            j = opening(s, j - 1).unwrap_or(0);
        }
        let stop = j;
        while j > 0 && (ident_char(s[j - 1]) || s[j - 1] == ':') {
            j -= 1;
        }
        let word: String = s[j..stop].iter().collect();
        if !word.is_empty() {
            name = if matches!(name.as_str(), "") || !matches!(word.as_str(), "self" | "this" | "Self") { word.clone() } else { name };
        }
        let before = back_over_space(s, j);
        if before > 0 && s[before - 1] == '.' {
            j = back_over_space(s, before - 1);
        } else {
            return (j, name);
        }
    }
}

/// Each `fn` and `let` of a file: its name, whether it's a `fn`, and what
/// it's made of.
fn helpers(s: &[char]) -> Vec<(String, bool, String)> {
    let mut out = vec![];
    for i in 0..s.len() {
        let is = |w: &str| (i == 0 || !ident_char(s[i - 1])) && s[i..].iter().take(w.len()).copied().eq(w.chars());
        let func = is("fn ");
        if !func && !is("let ") {
            continue;
        }
        let mut j = i + if func { 3 } else { 4 };
        if !func && s[j..].iter().take(4).copied().eq("mut ".chars()) {
            j += 4;
        }
        let start = j;
        while j < s.len() && ident_char(s[j]) {
            j += 1;
        }
        let name: String = s[start..j].iter().collect();
        if name.is_empty() {
            continue;
        }
        // A `fn` to the end of its braces, a `let` to its semicolon.
        let mut depth = 0i32;
        let mut end = j;
        while end < s.len() {
            match s[end] {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth < 0 || (func && depth == 0 && s[end] == '}') {
                        break;
                    }
                }
                ';' if depth == 0 => break,
                _ => {}
            }
            end += 1;
        }
        out.push((name, func, s[j..end.min(s.len())].iter().collect()));
    }
    out
}

/// The names called in `code`.
fn calls(code: &str) -> impl Iterator<Item = &str> {
    code.match_indices('(').filter_map(|(i, _)| {
        let from = code[..i].rfind(|c: char| !ident_char(c)).map_or(0, |k| k + code[k..].chars().next().unwrap().len_utf8());
        (from < i).then(|| &code[from..i])
    })
}

/// The `.when(` or `.map(` whose closure `at` is in, a few brackets out.
fn outer(s: &[char], at: usize) -> Option<usize> {
    let mut j = at;
    for _ in 0..4 {
        let mut depth = 0;
        j = (0..j).rev().find(|&k| {
            depth += match s[k] {
                ')' | ']' | '}' => 1,
                '(' | '[' | '{' => -1,
                _ => 0,
            };
            depth < 0
        })?;
        let word = (0..j).rev().take_while(|&k| ident_char(s[k])).last().unwrap_or(j);
        let name: String = s[word..j].iter().collect();
        if matches!(name.as_str(), "when" | "when_some" | "map") && word > 0 && s[word - 1] == '.' {
            return Some(word - 1);
        }
    }
    None
}

/// A chain without what's drawn inside it, whose names are its own.
fn itself(s: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        out.push(s[i]);
        if s[i] == '(' && (out.ends_with(".child(") || out.ends_with(".children(")) {
            let mut depth = 1;
            while depth > 0 && i + 1 < s.len() {
                i += 1;
                depth += match s[i] {
                    '(' | '[' | '{' => 1,
                    ')' | ']' | '}' => -1,
                    _ => 0,
                };
            }
            out.push(')');
        }
        i += 1;
    }
    out
}

fn unnamed(files: &[File]) -> Vec<String> {
    let names = |code: &str| NAMES.iter().any(|n| code.contains(n));
    // Helpers that name what they make: a `fn` for every file, a `let` for
    // its own. Until no more are found to call one that does.
    let all: Vec<(usize, String, bool, String)> =
        files.iter().enumerate().flat_map(|(f, x)| helpers(&x.code).into_iter().map(move |(n, func, code)| (f, n, func, code))).collect();
    let mut good: HashSet<(Option<usize>, &str)> = HashSet::new();
    loop {
        let before = good.len();
        for (f, name, func, code) in &all {
            let here = if *func { None } else { Some(*f) };
            if !good.contains(&(here, name.as_str())) && (names(code) || calls(code).any(|c| good.contains(&(None, c)) || good.contains(&(Some(*f), c)))) {
                good.insert((here, name));
            }
        }
        if good.len() == before {
            break;
        }
    }
    let mut out = vec![];
    for (f, x) in files.iter().enumerate() {
        let s = &x.code;
        let click: Vec<char> = ".on_click(".chars().collect();
        for at in (0..s.len().saturating_sub(click.len())).filter(|&i| s[i..i + click.len()] == click[..]) {
            let known = |name: &str| good.contains(&(Some(f), name)) || good.contains(&(None, name));
            let named = |at: usize| {
                let (start, name) = chain(s, at);
                let code = itself(&s[start..at]);
                let last = name.rsplit("::").next().unwrap_or(&name);
                // `if on { b.primary() } else { b.ghost() }`: whatever `b` is.
                let by_parts = name.is_empty() && code.split(|c| !ident_char(c)).any(known);
                (names(&code) || by_parts || known(last), start, name)
            };
            let (ok, start, name) = named(at);
            // The `d` of `.when(…, |d| d.on_click(…))`: what `.when` is on.
            let on_outer = || outer(s, start).is_some_and(|at| named(at).0);
            if ok || on_outer() || says_why(&x.raw, at) {
                continue;
            }
            let line = x.raw[..at].iter().filter(|&&c| c == '\n').count() + 1;
            out.push(format!("{}:{line}: {name}", x.path));
        }
    }
    out
}

/// gpui-kit's own that have no words unless they're given: `Slider::new(…)`
/// with no `.accessibility_label(…)` in what's called on it.
fn wordless(files: &[File]) -> Vec<String> {
    let mut out = vec![];
    for x in files {
        let s = &x.code;
        for made in ["Slider::new(", "Switch::new("] {
            for at in (0..s.len()).filter(|&i| (i == 0 || !ident_char(s[i - 1])) && s[i..].iter().take(made.len()).copied().eq(made.chars())) {
                // Along the chain, past each call's brackets.
                let mut depth = 0i32;
                let end = (at..s.len())
                    .find(|&j| {
                        depth += match s[j] {
                            '(' | '[' | '{' => 1,
                            ')' | ']' | '}' => -1,
                            _ => 0,
                        };
                        depth < 0 || (depth == 0 && matches!(s[j], ',' | ';'))
                    })
                    .unwrap_or(s.len());
                if !itself(&s[at..end]).contains(".accessibility_label(") {
                    let line = x.raw[..at].iter().filter(|&&c| c == '\n').count() + 1;
                    out.push(format!("{}:{line}: {made}…)", x.path));
                }
            }
        }
    }
    out
}

/// A `// Spoken:` comment on the lines just above.
fn says_why(raw: &[char], at: usize) -> bool {
    let before: String = raw[..at].iter().collect();
    before.lines().rev().skip(usize::from(!before.ends_with('\n'))).map(str::trim).take_while(|l| l.starts_with("//")).any(|l| l.contains("Spoken:"))
}

fn file(path: &str, src: &str) -> File {
    File { path: path.into(), raw: src.chars().collect(), code: scrub(src).chars().collect() }
}

#[test]
fn whatever_can_be_clicked_says_what_it_is() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths = vec![];
    walk(&root, &mut paths);
    paths.sort();
    let files: Vec<File> = paths
        .iter()
        .filter_map(|p| {
            let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            (!rel.contains("tests") && !rel.starts_with("shots")).then(|| file(&rel, &std::fs::read_to_string(p).unwrap()))
        })
        .collect();
    let bad: Vec<String> = unnamed(&files).into_iter().chain(wordless(&files)).collect();
    assert!(bad.is_empty(), "nothing says what these are to a screen reader. Name them with `.says(…)` just before `.on_click` (says.rs), or say why not above it (`// Spoken: …`):\n{}", bad.join("\n"));
}

#[test]
fn the_lint_sees_what_it_should() {
    let found = |src: &str| unnamed(&[file("x.rs", src)]).len();
    assert_eq!(found(r#"fn f() { div().id("a").child("x").on_click(|_, _, _| {}) }"#), 1);
    assert_eq!(found(r#"fn f() { div().id("a").child("x").says("X").on_click(|_, _, _| {}) }"#), 0);
    assert_eq!(found(r#"fn f() { div().child(div().says("X")).on_click(|_, _, _| {}) }"#), 1, "what's inside it isn't its name");
    assert_eq!(found(r#"fn f() { Button::new("b").icon("x").on_click(|_, _, _| {}) }"#), 1, "an icon alone is no name");
    assert_eq!(found(r#"fn f() { Button::new("b").label("Go").on_click(|_, _, _| {}) }"#), 0);
    let helped = r#"fn row(s: &str) -> D { div().says(s) } fn f() { let item = |s| row(s); item("a").on_click(|_, _, _| {}); self.tool("b").on_click(|_, _, _| {}) }"#;
    assert_eq!(found(helped), 1, "`item` is named by `row`; nothing knows `tool`");
    assert_eq!(found(r#"fn f() { div().says("X").when(on, |d| d.on_click(|_, _, _| {})) }"#), 0);
    assert_eq!(found(r#"fn f() { div().when(on, |d| d.on_click(|_, _, _| {})) }"#), 1);
    assert_eq!(found(r#"fn f() { let b = Button::new("b").label("Go"); if on { b.primary() } else { b.ghost() }.on_click(|_, _, _| {}) }"#), 0);
    assert_eq!(found("fn f() {\n    div()\n        // Spoken: the row says it.\n        .on_click(|_, _, _| {})\n}"), 0);
    assert_eq!(found("fn f() {\n    div()\n        // A comment about something else.\n        .on_click(|_, _, _| {})\n}"), 1);

    let wordless = |src: &str| wordless(&[file("x.rs", src)]).len();
    assert_eq!(wordless(r#"fn f() { div().child(Slider::new(&s).disabled(x)).accessibility_label("no") }"#), 1);
    assert_eq!(wordless(r#"fn f() { div().child(Slider::new(&s).accessibility_label("Hue").disabled(x)) }"#), 0);
}
