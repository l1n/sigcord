//! A lint: a function handed the app's handle (`app: Entity<GuildApp>`)
//! that reads or updates it before returning is a crash waiting for a
//! caller inside the app's own update (a click's listener, `render`, a
//! subscription), where GPUI already holds the app. See
//! docs/design/desktop-structure.md, One update at a time.
//!
//! So each such function either takes what it needs as values (`this:
//! &mut GuildApp`, or the fields themselves), touches the handle only in
//! closures that run later (listeners, tasks, `window.defer`), or is listed
//! below with the reason its callers are outside the app's update. The
//! click sweep beside this checks the same thing at run time, for what it
//! can reach.
//!
//! The scan is by text, not a parser: comments and literals blanked, then
//! each `fn` whose parameters hold an `Entity<GuildApp>` or `WeakEntity`
//! of it is searched for `.read(`, `.update(`, `.read_with(` and
//! `.update_in(` on that parameter (or a plain `let x = app.clone()` of
//! it) outside a closure handed to something that runs it later.

use std::path::{Path, PathBuf};

/// Functions allowed to read the app handle they're given, and why that's
/// safe: who calls them, from where. Keep each reason true, or fix the
/// function instead.
const ALLOWED: &[(&str, &str, &str)] = &[
    ("app/home_chats.rs", "settings_section", "Drawn by Privacy & Safety (`UserSettings::render`, safety.rs): the form's update, not the app's."),
    ("app/stories/mod.rs", "settings_section", "Drawn by Privacy & Safety (`UserSettings::render`, safety.rs): the form's update, not the app's."),
    ("app/data_storage.rs", "settings_section", "Only in the closures it gives its choices, which their clicks run (`choices`); drawn by `UserSettings::render` (safety.rs), the form's update."),
    ("updates/settings.rs", "section", "Drawn by Privacy & Safety (`UserSettings::render`, safety.rs): the form's update, not the app's."),
    ("templates.rs", "settings_body", "Drawn by Server Settings' Template page (settings.rs): the settings form's update."),
    ("discovery.rs", "new", "`InvitesPage::new` and `DiscoveryPage::new`, made as Server Settings draws those pages (settings.rs): the settings form's update."),
    ("backup.rs", "start", "From `create`'s task once the save prompt answers (and from the shots): never inside the app's update."),
    ("friend_map/mod.rs", "open", "The rail's Friend Map button defers it (`window.defer`, app.rs): reading here from the click aborted the app. The shots call it between updates."),
    ("app/in_common.rs", "show_all", "Only in the closure it returns, which the rows' plain `on_click`s call, not a view's listener: nothing is being updated then."),
    ("updates/banner.rs", "start", "Once, from main's task after the window opens (main.rs)."),
    ("updates/banner.rs", "put_back", "Once, from main's task after the window opens (main.rs)."),
    ("updates/banner.rs", "snapshot", "From the banner's own Restart button (the banner's update) and its tasks (the half-minute install check), never the app's update."),
    ("updates/banner.rs", "show", "The screenshots only (shots.rs), between updates."),
];

/// Callees whose closure arguments run later, outside the call: listeners,
/// observers, tasks, deferrals, and a dialog's builder (gpui-kit's root
/// calls it as it draws).
fn runs_later(callee: &str) -> bool {
    // `confirm` is forms.rs's: its `on_ok` runs when OK is clicked.
    // So is `closing` (`Submit::closing`): at the button's press or Enter.
    const PREFIXES: &[&str] = &["on_", "capture_", "observe", "subscribe", "spawn", "defer", "listener", "open_dialog", "open_sheet", "after", "timer", "confirm", "closing"];
    PREFIXES.iter().any(|p| callee.starts_with(p))
}

/// The source with comments and string and char literals blanked to
/// spaces (newlines kept, so offsets and lines still match).
pub(super) fn scrub(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < b.len() && b[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            loop {
                if i >= b.len() {
                    break;
                }
                if b[i] == '/' && b.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if b[i] == '*' && b.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(b[i]));
                    i += 1;
                }
            }
        } else if c == 'r' && (next == Some('"') || next == Some('#')) && !b.get(i.wrapping_sub(1)).is_some_and(|p| p.is_alphanumeric() || *p == '_') {
            // A raw string: r"…" or r#"…"#.
            let mut j = i + 1;
            let mut hashes = 0;
            while b.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if b.get(j) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            for _ in i..=j {
                out.push(' ');
            }
            i = j + 1;
            while i < b.len() {
                if b[i] == '"' && (0..hashes).all(|k| b.get(i + 1 + k) == Some(&'#')) {
                    for _ in 0..=hashes {
                        out.push(' ');
                    }
                    i += 1 + hashes;
                    break;
                }
                out.push(blank(b[i]));
                i += 1;
            }
        } else if c == '"' {
            out.push(' ');
            i += 1;
            while i < b.len() && b[i] != '"' {
                if b[i] == '\\' {
                    out.push(' ');
                    i += 1;
                }
                if i < b.len() {
                    out.push(blank(b[i]));
                    i += 1;
                }
            }
            out.push(' ');
            i += 1;
        } else if c == '\'' {
            // A char literal ('x', '\n', '\u{..}'), or a lifetime ('a).
            let end = if next == Some('\\') {
                (i + 2..b.len()).find(|&j| b[j] == '\'')
            } else if b.get(i + 2) == Some(&'\'') {
                Some(i + 2)
            } else {
                None
            };
            match end {
                Some(e) => {
                    for _ in i..=e {
                        out.push(' ');
                    }
                    i = e + 1;
                }
                None => {
                    out.push(c);
                    i += 1;
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

pub(super) fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The index of the bracket closing the one at `open`.
fn closing(s: &[char], open: usize) -> Option<usize> {
    let (o, c) = (s[open], match s[open] {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        _ => return None,
    });
    let mut depth = 0;
    for (j, &ch) in s.iter().enumerate().skip(open) {
        if ch == o {
            depth += 1;
        } else if ch == c {
            depth -= 1;
            if depth == 0 {
                return Some(j);
            }
        }
    }
    None
}

/// The identifier ending just before `end` (skipping spaces and a
/// turbofish), or "".
fn word_before(s: &[char], end: usize) -> String {
    let mut j = end;
    while j > 0 && s[j - 1].is_whitespace() {
        j -= 1;
    }
    let stop = j;
    while j > 0 && ident_char(s[j - 1]) {
        j -= 1;
    }
    s[j..stop].iter().collect()
}

/// The last non-space char before `end`, and the word ending there.
fn token_before(s: &[char], end: usize) -> (Option<char>, String) {
    let mut j = end;
    while j > 0 && s[j - 1].is_whitespace() {
        j -= 1;
    }
    (j.checked_sub(1).map(|k| s[k]), word_before(s, j))
}

struct Frame {
    /// A closure's body, or an async block: runs later.
    later: bool,
    /// The name called with this paren, if it's a call.
    callee: String,
    /// A brace-less closure body runs from here to the next `,` or `;`.
    expr_closure: bool,
}

/// Whether the body offset `at` sits inside something that runs later.
fn deferred_at(body: &[char], at: usize) -> bool {
    let mut stack: Vec<Frame> = vec![Frame { later: false, callee: String::new(), expr_closure: false }];
    let mut pending_later = false;
    let mut i = 0;
    while i < at {
        let c = body[i];
        match c {
            '(' | '[' | '{' => {
                let callee = if c == '(' { word_before(body, i) } else { String::new() };
                let (_, w) = token_before(body, i);
                let later = c == '{' && (pending_later || w == "async" || (w == "move" && is_async_move(body, i)));
                pending_later = false;
                stack.push(Frame { later, callee, expr_closure: false });
            }
            ')' | ']' | '}' => {
                if stack.len() > 1 {
                    stack.pop();
                }
                pending_later = false;
            }
            ',' | ';' => {
                if let Some(f) = stack.last_mut() {
                    f.expr_closure = false;
                }
            }
            '|' => {
                let (prev, w) = token_before(body, i);
                let starts_closure = matches!(prev, Some('(' | ',' | '=' | '{' | ';' | '>' | '[')) || w == "move" || w == "async" || w == "return" || prev.is_none();
                if starts_closure {
                    // The parameters: up to the next '|' (or this is '||').
                    let close = if body.get(i + 1) == Some(&'|') { Some(i + 1) } else { (i + 1..body.len()).find(|&j| body[j] == '|') };
                    if let Some(close) = close {
                        let callee = stack.iter().rev().find(|f| !f.callee.is_empty()).map(|f| f.callee.clone()).unwrap_or_default();
                        let later = runs_later(&callee);
                        let mut j = close + 1;
                        while j < body.len() && body[j].is_whitespace() {
                            j += 1;
                        }
                        // A return type: `-> T {`.
                        if body.get(j) == Some(&'-') && body.get(j + 1) == Some(&'>') {
                            while j < body.len() && body[j] != '{' {
                                j += 1;
                            }
                        }
                        if body.get(j) == Some(&'{') {
                            pending_later = later;
                        } else if later {
                            if let Some(f) = stack.last_mut() {
                                f.expr_closure = true;
                            }
                        }
                        i = j.min(close + 1);
                        continue;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    stack.iter().any(|f| f.later || f.expr_closure)
}

/// `async move {`: the brace at `i` follows `move`, which follows `async`.
fn is_async_move(body: &[char], i: usize) -> bool {
    let mut j = i;
    while j > 0 && body[j - 1].is_whitespace() {
        j -= 1;
    }
    let k = j.saturating_sub(4);
    if body[k..j].iter().collect::<String>() != "move" {
        return false;
    }
    word_before(body, k) == "async"
}

/// Each `(file, fn, line)` whose body reads its app handle now.
fn findings(root: &Path) -> Vec<(String, String, usize)> {
    let mut out = vec![];
    let mut files = vec![];
    walk(root, &mut files);
    files.sort();
    for path in files {
        let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        if rel.contains("ui_tests") || rel.ends_with("_tests.rs") || rel.contains("clicks_ui_tests/") || rel == "shots.rs" || rel.starts_with("shots/") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        let s: Vec<char> = scrub(&src).chars().collect();
        let line_of = |at: usize| s[..at].iter().filter(|&&c| c == '\n').count() + 1;
        let mut i = 0;
        while i + 3 < s.len() {
            let is_fn = s[i] == 'f' && s[i + 1] == 'n' && s[i + 2].is_whitespace() && (i == 0 || !ident_char(s[i - 1]));
            if !is_fn {
                i += 1;
                continue;
            }
            let mut j = i + 2;
            while j < s.len() && s[j].is_whitespace() {
                j += 1;
            }
            let name_start = j;
            while j < s.len() && ident_char(s[j]) {
                j += 1;
            }
            let name: String = s[name_start..j].iter().collect();
            // Generics, then the parameters.
            while j < s.len() && s[j].is_whitespace() {
                j += 1;
            }
            if s.get(j) == Some(&'<') {
                j = closing(&s, j).map_or(j, |e| e + 1);
            }
            while j < s.len() && s[j].is_whitespace() {
                j += 1;
            }
            if s.get(j) != Some(&'(') {
                i = j.max(i + 1);
                continue;
            }
            let Some(params_end) = closing(&s, j) else { break };
            let params: String = s[j + 1..params_end].iter().collect();
            let mut names: Vec<String> = split_top(&params)
                .into_iter()
                .filter_map(|p| {
                    let (n, ty) = p.split_once(':')?;
                    let ty: String = ty.chars().filter(|c| !c.is_whitespace()).collect();
                    let app = (ty.contains("Entity<GuildApp>") || ty.contains("Entity<super::GuildApp>") || ty.contains("Entity<crate::app::GuildApp>") || ty.contains("Entity<super::super::GuildApp>")) && !ty.contains("Vec<");
                    app.then(|| n.trim().trim_start_matches("mut ").to_string())
                })
                .collect();
            if names.is_empty() {
                i = params_end;
                continue;
            }
            // The body: the first '{' before any ';'.
            let mut k = params_end + 1;
            while k < s.len() && s[k] != '{' && s[k] != ';' {
                k += 1;
            }
            if s.get(k) != Some(&'{') {
                i = k;
                continue;
            }
            let Some(body_end) = closing(&s, k) else { break };
            let body = &s[k..=body_end];
            let text: String = body.iter().collect();
            // Plain copies of the handle.
            for n in names.clone() {
                for pat in [format!("= {n}.clone();"), format!("= {n}.clone()\n")] {
                    let mut from = 0;
                    while let Some(p) = text[from..].find(&pat) {
                        let at = from + p;
                        let before = &text[..at];
                        if let Some(let_at) = before.rfind("let ") {
                            let alias = before[let_at + 4..].trim().trim_start_matches("mut ").trim();
                            if !alias.is_empty() && alias.chars().all(ident_char) {
                                names.push(alias.to_string());
                            }
                        }
                        from = at + pat.len();
                    }
                }
            }
            let mut first: Option<usize> = None;
            for n in &names {
                for m in [".read(", ".update(", ".read_with(", ".update_in("] {
                    let pat = format!("{n}{m}");
                    let mut from = 0;
                    while let Some(p) = text[from..].find(&pat) {
                        let at = from + p;
                        from = at + pat.len();
                        let before = text[..at].chars().last();
                        if before.is_some_and(|c| ident_char(c) || c == '.') {
                            continue;
                        }
                        let char_at = text[..at].chars().count();
                        if !deferred_at(body, char_at) {
                            first = Some(first.map_or(char_at, |f: usize| f.min(char_at)));
                        }
                    }
                }
            }
            if let Some(at) = first {
                out.push((rel.clone(), name, line_of(k + at)));
            }
            i = body_end;
        }
    }
    out
}

/// `params` split at its top-level commas.
fn split_top(params: &str) -> Vec<String> {
    let mut out = vec![];
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in params.chars() {
        match c {
            '<' | '(' | '[' | '{' => depth += 1,
            '>' | ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

pub(super) fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

#[test]
fn no_function_reads_the_app_handle_it_is_given() {
    let found = findings(&src_root());
    let mut bad = vec![];
    for (file, name, line) in &found {
        if !ALLOWED.iter().any(|(f, n, _)| f == file && n == name) {
            bad.push(format!("  {file}:{line}  fn {name}"));
        }
    }
    assert!(
        bad.is_empty(),
        "These read or update the app handle they're given before returning, so a caller inside the app's update (a click's listener, render) crashes the app on GPUI's double lease. Take the values from `this` instead, touch the handle only in closures that run later, or call them from `window.defer` and add them to ALLOWED with the reason (docs/design/desktop-structure.md, One update at a time):\n{}",
        bad.join("\n")
    );
    // An allowance for a function that no longer reads (or is gone) goes.
    let stale: Vec<_> = ALLOWED.iter().filter(|(f, n, _)| !found.iter().any(|(ff, nn, _)| ff == f && nn == n)).map(|(f, n, _)| format!("  {f} fn {n}")).collect();
    assert!(stale.is_empty(), "ALLOWED lists functions that no longer read their app handle; drop them:\n{}", stale.join("\n"));
}

#[test]
fn the_lint_sees_a_read_and_not_a_deferred_one() {
    let dir = std::env::temp_dir().join(format!("sg-reentry-lint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("x.rs"),
        r#"
pub fn reads_now(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) {
    let name = app.read(cx).name.clone(); // a read: flagged
}
pub fn copies_then_reads(app: Entity<GuildApp>, cx: &mut App) {
    let a2 = app.clone();
    let form = cx.new(|cx| Form { n: a2.read(cx).n, s: "}" });
}
pub fn reads_later(app: Entity<GuildApp>, window: &mut Window, cx: &mut App) {
    // app.read(cx) in a comment
    let s = "app.read(cx)";
    window.defer(cx, move |_, cx| { app.read(cx); });
    let b = Button::new("x").on_click(move |_, _, cx| app.update(cx, |a, cx| a.go(cx)));
    cx.spawn(async move |cx| app.update(cx, |_, _| ()));
}
pub fn takes_values(this: &mut GuildApp, app: Entity<GuildApp>, cx: &mut Context<GuildApp>) {
    let n = this.name.clone();
    if a || b { n.len(); }
}
"#,
    )
    .unwrap();
    let found: Vec<_> = findings(&dir).into_iter().map(|(_, n, l)| (n, l)).collect();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(found, vec![("reads_now".to_string(), 3), ("copies_then_reads".to_string(), 7)]);
}
