//! `./dev words`: the words people read, for translators and for us
//! (docs/design/languages.md).
//!
//! ```text
//! words                 what's through tr! and what isn't yet, by part of the app
//! words bare FILE...    a file's words that aren't
//! words lower           left.txt to what's left now: only ever down
//! words pot             every phrase, for a new language -> build/out/sigcord.pot
//! words po CODE [NAME]  words/CODE.po, made or brought up to date, its translations kept
//! words native          the phones' own files, from words/*.po
//! ```

mod find;
mod lex;
#[path = "../../guild-core-base/src/lang/made_up.rs"]
#[allow(dead_code)]
mod made_up;
mod native;
#[allow(dead_code)]
mod po;
mod text;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use find::Found;
use lex::Language;

/// Where the app's words are, and in which language that's written.
const SOURCES: &[(&str, Language)] = &[
    ("crates", Language::Rust),
    ("apps/desktop/src", Language::Rust),
    ("mobile/rust/guild-presage/src", Language::Rust),
    ("mobile/rust/guild-ffi/src", Language::Rust),
    ("mobile/app/lib", Language::Dart),
    ("mobile/app/android/app/src/main/kotlin/org/signalguilds", Language::Kotlin),
    ("mobile/app/android/app/src/direct", Language::Kotlin),
    ("mobile/app/android/app/src/play", Language::Kotlin),
    ("mobile/app/ios/Runner", Language::Swift),
    ("mobile/app/ios/MapWidget", Language::Swift),
    ("mobile/app/ios/Share", Language::Swift),
    ("mobile/app/ios/ScreenShare", Language::Swift),
];

/// What in them isn't the app talking to somebody, by how the path starts.
const NOT_OURS: &[(&str, &str)] = &[
    ("crates/guild-tr/", "this tool"),
    ("crates/guild-admind/", "bots and the bridge: what they say leaves the device (languages-lists.md), the rest is for whoever runs them"),
    ("crates/guild-signalcli/", "signal-cli's errors, for whoever runs a bot"),
    ("crates/web-", "stand-ins for std, tokio and the ciphers"),
    ("crates/guild-core/src/demo", "the demo's people talking"),
    ("crates/guild-core/src/mock", "the made-up Signal"),
    ("apps/desktop/src/shots", "pictures for us"),
    ("apps/desktop/src/demo_bot.rs", "the demo's bot"),
    ("apps/desktop/src/bin/", "tools"),
    ("apps/desktop/src/app/nav_probe.rs", "a test's"),
    ("apps/desktop/src/real_input.rs", "a test's"),
    ("apps/desktop/src/private_bus.rs", "a test's"),
    ("mobile/app/android/app/src/main/kotlin/org/signalguilds/signal_guilds/Loopback.kt", "a test's"),
    ("mobile/app/android/app/src/main/kotlin/org/signalguilds/signal_guilds/GroupLoopback.kt", "a test's"),
    ("mobile/app/ios/Runner/Loopback.swift", "a test's"),
    ("mobile/app/ios/Runner/GroupLoopback.swift", "a test's"),
    ("mobile/app/lib/chat_style_shots.dart", "pictures for us"),
    ("mobile/app/lib/sticker_perf.dart", "a test's"),
];

/// A file of tests alone.
fn is_tests(path: &str) -> bool {
    let (dirs, name) = path.rsplit_once('/').unwrap_or(("", path));
    dirs.split('/').any(|d| matches!(d, "tests" | "examples" | "benches" | "Tests" | "target" | "build" | ".build") || d.starts_with("target") || d.ends_with("ui_tests"))
        || name.trim_end_matches(".rs").ends_with("tests")
        || name == "fake.rs"
}

/// The checkout it runs in. Not the one it was built in (`env!`): a worktree's
/// clone of it was built in main, and would count main's files and write
/// main's list.
fn root() -> PathBuf {
    Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("./dev words, or cargo")).join("../..").canonicalize().expect("the checkout")
}

/// Every source file with words, by its path from the root.
fn files() -> Vec<(String, Language)> {
    let root = root();
    let mut out = vec![];
    for (top, language) in SOURCES {
        let ends = match language {
            Language::Rust => ".rs",
            Language::Dart => ".dart",
            Language::Kotlin => ".kt",
            Language::Swift => ".swift",
        };
        let mut todo = vec![root.join(top)];
        while let Some(dir) = todo.pop() {
            for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = f.path();
                let name = path.strip_prefix(&root).expect("under it").to_string_lossy().replace('\\', "/");
                let kind = f.file_type().expect("a file's type");
                if is_tests(&name) || NOT_OURS.iter().any(|(p, _)| name.starts_with(p)) {
                } else if kind.is_dir() && !name.ends_with("/third_party") {
                    todo.push(path);
                } else if kind.is_file() && name.ends_with(ends) && !name.ends_with("/build.rs") {
                    out.push((name, *language));
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn read_all() -> Vec<(String, Found)> {
    let root = root();
    files().into_iter().map(|(f, l)| (f.clone(), find::read(l, &std::fs::read_to_string(root.join(&f)).unwrap_or_else(|e| panic!("{f}: {e}"))))).collect()
}

// ------------------------------------------------------------- what's left

/// "12 path": how many words in a file aren't through tr! yet, at most.
fn left_file() -> PathBuf {
    root().join("crates/guild-tr/left.txt")
}

fn left() -> BTreeMap<String, usize> {
    let file = std::fs::read_to_string(left_file()).unwrap_or_default();
    file.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.trim().split_once(' ')).map(|(n, f)| (f.to_string(), n.parse().expect("a number"))).collect()
}

fn write_left(left: &BTreeMap<String, usize>) {
    let mut out = String::from(
        "# Words that aren't through tr! yet, at most, in each file that has some\n\
         # (docs/design/languages.md). A new file's are. Only ever down: ./dev words lower\n",
    );
    left.iter().for_each(|(f, n)| out += &format!("{n} {f}\n"));
    std::fs::write(left_file(), out).expect("left.txt");
}

/// What's wrong: bare words that are new, and a file that's done and still
/// on the list.
#[cfg(test)]
fn new_bare(all: &[(String, Found)], left: &BTreeMap<String, usize>) -> Vec<String> {
    let mut out = vec![];
    for (file, found) in all {
        let may = left.get(file).copied().unwrap_or(0);
        if found.bare.len() > may {
            let words: Vec<String> = found.bare.iter().map(|(l, w)| format!("    {file}:{l}: {w:?}")).collect();
            let which = if may == 0 { "These words are".to_string() } else { format!("One of these is new ({} now, {may} before):", found.bare.len()) };
            out.push(format!("{which} bare. People read them? tr!(…), or a field core gives (docs/design/languages.md). Nobody does, or they leave the device? A comment above: {} why.\n{}", find::EXCUSE, words.join("\n")));
        } else if may > 0 && found.bare.is_empty() {
            out.push(format!("{file} has no bare words left: take it off crates/guild-tr/left.txt (./dev words lower)"));
        }
    }
    for file in left.keys().filter(|f| !all.iter().any(|(a, _)| a == *f)) {
        out.push(format!("{file} isn't here any more: take it off crates/guild-tr/left.txt (./dev words lower)"));
    }
    out
}

// --------------------------------------------------------------- phrases

/// Every phrase once, in the order of the files it's in, with those; and
/// what's wrong among them.
fn phrases(all: &[(String, Found)]) -> (Vec<po::Phrase>, Vec<String>) {
    let (mut out, mut wrong) = (Vec::<po::Phrase>::new(), vec![]);
    let mut at: BTreeMap<u64, usize> = BTreeMap::new();
    for (file, found) in all {
        wrong.extend(found.wrong.iter().map(|(l, w)| format!("{file}:{l}: {w}")));
        for (line, p) in &found.phrases {
            let key = text::key(&p.context, &p.one);
            let i = *at.entry(key).or_insert_with(|| {
                out.push(po::Phrase { places: vec![], notes: vec![], ..p.clone() });
                out.len() - 1
            });
            let first = &mut out[i];
            if (&first.context, &first.one) != (&p.context, &p.one) {
                wrong.push(format!("{file}:{line}: {:?} has the key of {:?}: change a word, or give it a context", p.one, first.one));
            } else if first.more != p.more {
                wrong.push(format!("{file}:{line}: {:?} is counted in one place and not in another, or otherwise ({:?}, {:?}): give one a context", p.one, first.more, p.more));
            }
            if !first.places.contains(file) {
                first.places.push(file.clone());
            }
            for n in p.notes.iter().filter(|n| !first.notes.contains(n)).cloned().collect::<Vec<_>>() {
                first.notes.push(n);
            }
        }
    }
    (out, wrong)
}

fn all_phrases() -> Vec<po::Phrase> {
    let (mut all, wrong) = phrases(&read_all());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    all.extend(native::phrases(&root()));
    all
}

/// words/CODE.po with every phrase there is now, and the translations it had.
fn refreshed(old: &str, code: &str, name: Option<&str>, phrases: Vec<po::Phrase>) -> Result<String, String> {
    let old = po::File::parse(old)?;
    let header = if old.header.is_empty() {
        let name = name.ok_or("a new language says what it calls itself: ./dev words po de Deutsch")?;
        format!("Project-Id-Version: sigcord\nLanguage: {code}\nX-Language-Name: {name}\nMIME-Version: 1.0\nContent-Type: text/plain; charset=UTF-8\nContent-Transfer-Encoding: 8bit\nPlural-Forms: nplurals=2; plural=(n != 1);")
    } else {
        old.header.clone()
    };
    let new: Vec<po::Phrase> = phrases
        .into_iter()
        .map(|p| {
            let forms = old.phrases.iter().find(|o| (&o.context, &o.one, &o.more) == (&p.context, &p.one, &p.more)).map(|o| o.forms.clone()).unwrap_or_default();
            po::Phrase { forms, ..p }
        })
        .collect();
    Ok(po::write(&header, &new))
}

/// The part of the app a file is in, for the table.
fn part(file: &str) -> String {
    let d: Vec<&str> = file.split('/').collect();
    match d[0] {
        "crates" => d[1].into(),
        "apps" => "desktop".into(),
        _ if d[1] == "rust" => d[2].into(),
        _ if d[2] == "lib" => "Dart".into(),
        _ if d[2] == "android" => "Kotlin".into(),
        _ => "Swift".into(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = root();
    match args[..] {
        [] => {
            let all = read_all();
            let mut by: BTreeMap<String, (usize, usize, usize, usize)> = BTreeMap::new();
            for (file, f) in &all {
                for p in [part(file), "~ in all".into()] {
                    let n = by.entry(p).or_default();
                    *n = (n.0 + f.phrases.len(), n.1 + f.bare.len(), n.2 + usize::from(!f.bare.is_empty()), n.3 + f.bare.iter().map(|b| b.1.len()).sum::<usize>());
                }
            }
            println!("{:<22}{:>9}{:>9}{:>9}{:>9}", "", "through", "bare", "in files", "bytes");
            by.iter().for_each(|(p, n)| println!("{p:<22}{:>9}{:>9}{:>9}{:>9}", n.0, n.1, n.2, n.3));
            println!("{} different phrases through tr!", phrases(&all).0.len());
        }
        ["bare", ref files @ ..] => {
            for (file, f) in read_all().iter().filter(|(f, _)| files.is_empty() || files.iter().any(|a| f.contains(a.trim_start_matches("./")))) {
                f.bare.iter().for_each(|(l, w)| println!("{file}:{l}: {w:?}"));
            }
        }
        ["lower", ref how @ ..] => {
            let (all, mut left) = (read_all(), left());
            if how == ["--first"] {
                left = all.iter().map(|(f, _)| (f.clone(), usize::MAX)).collect();
            }
            left = all.iter().filter_map(|(f, found)| Some((f.clone(), *left.get(f)?.min(&found.bare.len())))).filter(|(_, n)| *n > 0).collect();
            write_left(&left);
            println!("{} words left, in {} files", left.values().sum::<usize>(), left.len());
        }
        ["pot"] => {
            let out = root.join("build/out/sigcord.pot");
            std::fs::create_dir_all(out.parent().expect("a folder")).expect("build/out");
            let all = all_phrases();
            std::fs::write(&out, po::write("Project-Id-Version: sigcord\nContent-Type: text/plain; charset=UTF-8\nContent-Transfer-Encoding: 8bit", &all)).expect("build/out");
            println!("{} phrases -> {}", all.len(), out.display());
        }
        ["po", code, ref name @ ..] => {
            let file = root.join(format!("words/{code}.po"));
            let old = std::fs::read_to_string(&file).unwrap_or_default();
            match refreshed(&old, code, name.first().copied(), all_phrases()) {
                Ok(new) => std::fs::write(&file, new).expect("words/"),
                Err(why) => {
                    eprintln!("{why}");
                    std::process::exit(1);
                }
            }
            println!("{}", file.display());
        }
        ["native"] => native::write(&root),
        _ => {
            eprintln!("words: see ./dev help, or crates/guild-tr/src/main.rs");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A word somebody reads goes through tr!, so that it can be theirs.
    /// The files not done yet are in left.txt, each with how many it has;
    /// it only gets shorter.
    #[test]
    fn no_bare_words_are_added() {
        let all = read_all();
        assert!(all.len() > 500, "only {} files found: has something moved?", all.len());
        let wrong = new_bare(&all, &left());
        assert!(wrong.is_empty(), "\n{}\n", wrong.join("\n\n"));
    }

    #[test]
    fn what_the_list_says() {
        let all = |n: usize| vec![("a.rs".to_string(), Found { bare: (1..=n).map(|l| (l, format!("Some word {l}"))).collect(), ..Default::default() })];
        let left = |n: usize| if n == 0 { BTreeMap::new() } else { BTreeMap::from([("a.rs".to_string(), n)]) };
        for (has, may, fine) in [(0, 0, true), (1, 0, false), (2, 2, true), (3, 2, false), (1, 2, true), (0, 2, false)] {
            assert_eq!(new_bare(&all(has), &left(may)).is_empty(), fine, "{has} of {may}");
        }
        assert_eq!(new_bare(&[], &left(1)).len(), 1, "a file that's gone");
    }

    #[test]
    fn every_phrase_can_be_told_apart() {
        let (all, wrong) = phrases(&read_all());
        assert!(wrong.is_empty(), "\n{}\n", wrong.join("\n"));
        assert!(all.len() > 50);
    }

    /// Each words/CODE.po: whole, of phrases there are, in the parts there
    /// are; and the phones' own files made from it.
    #[test]
    fn each_language_is_right() {
        let (root, all) = (root(), all_phrases());
        for f in std::fs::read_dir(root.join("words")).expect("words/").flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "po")) {
            let file = po::File::parse(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let wrong: Vec<String> = file.phrases.iter().filter_map(|p| p.wrong().map(|w| format!("{:?}: {w}", p.one))).collect();
            assert!(wrong.is_empty(), "{}:\n{}", f.display(), wrong.join("\n"));
            let gone = file.phrases.iter().filter(|p| !all.iter().any(|a| (&a.context, &a.one) == (&p.context, &p.one))).count();
            assert_eq!(gone, 0, "{}: phrases the app hasn't any more: ./dev words po CODE", f.display());
        }
        assert_eq!(native::stale(&root), Vec::<String>::new(), "./dev words native");
    }

    #[test]
    fn a_language_keeps_its_translations() {
        let p = |one: &str| po::Phrase { one: one.into(), places: vec!["a.rs".into()], ..Default::default() };
        assert!(refreshed("", "de", None, vec![]).is_err());
        let new = refreshed("", "de", Some("Deutsch"), vec![p("Reply"), p("Send")]).unwrap();
        let done = new.replace("msgid \"Send\"\nmsgstr \"\"", "msgid \"Send\"\nmsgstr \"Senden\"");
        assert_ne!(new, done);
        let again = po::File::parse(&refreshed(&done, "de", None, vec![p("Edit"), p("Send")]).unwrap()).unwrap();
        assert_eq!(again.phrases.iter().map(|p| (p.one.as_str(), p.forms.concat())).collect::<Vec<_>>(), [("Edit", String::new()), ("Send", "Senden".into())]);
        assert_eq!(again.header("X-Language-Name"), Some("Deutsch"));
    }
}
