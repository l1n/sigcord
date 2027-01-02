//! The words people read, in their language (docs/design/languages.md).
//!
//! English stands in the code: `tr!("Mark As Read")`, `tr!("Kick {name}")`,
//! `tr_n!(n, "1 server", "{n} servers")`, and `word!(…)` in a const. In
//! English that's the literal, or `format!` of it. In another language the
//! phrase's key, made as it compiles, finds its translation, packed into
//! the app from words/<language>.po; what has none stays English.
//!
//! Which language is one choice for a whole process ([`start`],
//! [`choose`]): the app's, or an extension's or a widget's own, told the
//! same way. [`english`] is for words that leave the device, whoever is
//! reading here.

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt::{Display, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::*};
use std::sync::Mutex;

#[path = "../../guild-tr/src/text.rs"]
pub mod text;
mod line;
mod lists;
pub mod pack;
pub mod plural;
mod why;
#[cfg(any(test, made_up))]
mod made_up;
#[cfg(test)]
#[path = "../../guild-tr/src/po.rs"]
#[allow(dead_code)]
mod po;

pub use line::{bold, not_bold, Line, Span};
pub use why::{Reason, Why};
pub use lists::{and_more, and_others, because, commas, facts, headed, in_a_row, list, list_some, said, sentences, Row};

include!(concat!(env!("OUT_DIR"), "/languages.rs"));

/// See guild-tr's lib.rs for what they take.
#[macro_export]
macro_rules! tr {
    ($($x:tt)*) => { $crate::lang::__tr::whole_phrase!(($crate) $($x)*) };
}
#[macro_export]
macro_rules! tr_n {
    ($($x:tt)*) => { $crate::lang::__tr::counted_phrase!(($crate) $($x)*) };
}
#[macro_export]
macro_rules! word {
    ($($x:tt)*) => { $crate::lang::__tr::const_phrase!(($crate) $($x)*) };
}
#[doc(hidden)]
pub use guild_tr as __tr;

/// The made-up language: accents on every letter, a third longer, each
/// phrase in brackets, so what's cut, glued together or still bare shows.
/// Android's name for its own such one, so its words and ours come on
/// together. Only in debug builds and tests (build.rs).
pub const MADE_UP: &str = "en-XA";

// ------------------------------------------------------- the one in use

/// A language that isn't English.
pub struct Lang {
    code: &'static str,
    rtl: bool,
    words: Words,
}

enum Words {
    Packed { packed: pack::Packed, plural: plural::Rule },
    #[cfg(any(test, made_up))]
    MadeUp,
}

/// The process's: null for English.
static NOW: AtomicPtr<Lang> = AtomicPtr::new(std::ptr::null_mut());
/// How many reasons there are to look further than "English": another
/// language chosen, or a thread inside [`with`]. A word costs one load of
/// this while there are none, which is every English speaker's case.
static OTHER: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// What [`with`] and [`english`] say for this thread.
    static HERE: Cell<Option<Option<&'static Lang>>> = const { Cell::new(None) };
}

/// The language words are in here and now; none is English.
#[inline]
pub fn now() -> Option<&'static Lang> {
    if OTHER.load(Acquire) == 0 {
        return None;
    }
    HERE.get().unwrap_or_else(|| {
        // Only `set` writes it, from `&'static Lang`s.
        unsafe { NOW.load(Acquire).as_ref() }
    })
}

fn set(to: Option<&'static Lang>) {
    let was = NOW.swap(to.map_or(std::ptr::null_mut(), |l| std::ptr::from_ref(l).cast_mut()), AcqRel);
    if was.is_null() && to.is_some() {
        OTHER.fetch_add(1, AcqRel);
    } else if !was.is_null() && to.is_none() {
        OTHER.fetch_sub(1, AcqRel);
    }
}

/// `f` with this thread's words in `lang`, whatever the app's language is.
fn within<T>(lang: Option<&'static Lang>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Option<&'static Lang>>);
    impl Drop for Back {
        fn drop(&mut self) {
            HERE.set(self.0);
            OTHER.fetch_sub(1, AcqRel);
        }
    }
    OTHER.fetch_add(1, AcqRel);
    let _back = Back(HERE.replace(Some(lang)));
    f()
}

/// Words that leave the device, or stay in a file, made by functions that
/// also make the ones shown: in English, as people on every other app and
/// language get them today.
pub fn english<T>(f: impl FnOnce() -> T) -> T {
    within(None, f)
}

/// `f` with this thread's words in the language `code`, for a test. Panics
/// for a language there isn't.
pub fn with<T>(code: &str, f: impl FnOnce() -> T) -> T {
    within(find(code).unwrap_or_else(|| panic!("no language {code}")), f)
}

/// Its code ("de", "zh-Hant"), for the apps: what they draw with (fonts, a
/// screen reader's voice, their own toolkits' words) has to know.
pub fn code() -> &'static str {
    now().map_or("en", |l| l.code)
}

/// Whether it's written from right to left.
pub fn rtl() -> bool {
    now().is_some_and(|l| l.rtl)
}

// ------------------------------------------------------- which there are

/// A language to choose.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Choice {
    pub code: &'static str,
    /// Its own name for itself: someone looks for theirs, not for our word
    /// for it.
    pub name: &'static str,
}

/// All there are, English first.
pub fn choices() -> Vec<Choice> {
    // Not translated: each language's name is its own.
    let mut out = vec![Choice { code: "en", name: "English" }];
    out.extend(PACKED.iter().map(|p| Choice { code: p.0, name: p.1 }));
    #[cfg(any(test, made_up))]
    out.push(Choice { code: MADE_UP, name: "Made up (en-XA)" });
    out
}

/// The language `code`; `Some(None)` is English. Unpacked once, and kept.
fn find(code: &str) -> Option<Option<&'static Lang>> {
    static OPEN: Mutex<Vec<&'static Lang>> = Mutex::new(vec![]);
    if code == "en" {
        return Some(None);
    }
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(l) = open.iter().find(|l| l.code == code) {
        return Some(Some(l));
    }
    let lang = unpacked(code)?;
    let lang: &'static Lang = Box::leak(Box::new(lang));
    open.push(lang);
    Some(Some(lang))
}

fn unpacked(code: &str) -> Option<Lang> {
    #[cfg(any(test, made_up))]
    if code == MADE_UP {
        return Some(Lang { code: MADE_UP, rtl: false, words: Words::MadeUp });
    }
    let (code, _, bytes) = PACKED.iter().find(|p| p.0 == code)?;
    let packed = pack::Packed::open(bytes)?;
    let plural = plural::Rule::parse(packed.plural_forms())?;
    Some(Lang { code, rtl: is_rtl(code), words: Words::Packed { packed, plural } })
}

/// A language's letters go from right to left.
fn is_rtl(code: &str) -> bool {
    matches!(code.split('-').next(), Some("ar" | "arc" | "ckb" | "dv" | "fa" | "he" | "ks" | "ps" | "sd" | "syr" | "ug" | "ur" | "yi"))
}

/// Which of ours fits best what the system asks for, its favourite first
/// ("de-AT", "pt_BR.UTF-8", "zh-TW"): the first of its languages we have
/// in any form. English when we have none.
pub fn best(system: &[impl AsRef<str>]) -> &'static str {
    let ours: Vec<&'static str> = choices().iter().map(|c| c.code).collect();
    best_of(&ours, system)
}

fn best_of(ours: &[&'static str], system: &[impl AsRef<str>]) -> &'static str {
    let base = |c: &str| c.split('-').next().unwrap_or_default().to_lowercase();
    for want in system {
        let want = want.as_ref().split(['.', '@']).next().unwrap_or_default().replace('_', "-");
        // Which Chinese is said by the place, where the script isn't.
        let want = match want.to_lowercase().as_str() {
            "zh-tw" | "zh-hk" | "zh-mo" => "zh-Hant".into(),
            "zh" | "zh-cn" | "zh-sg" => "zh-Hans".into(),
            _ => want,
        };
        let mut tag = want.as_str();
        loop {
            if let Some(c) = ours.iter().find(|c| c.eq_ignore_ascii_case(tag)) {
                return c;
            }
            match tag.rsplit_once('-') {
                Some((shorter, _)) => tag = shorter,
                None => break,
            }
        }
        // "pt" for "pt-BR" alone: nearer than English. The made-up one is
        // nobody's near match.
        if let Some(c) = ours.iter().find(|c| base(c) == base(&want) && **c != MADE_UP) {
            return c;
        }
    }
    "en"
}

/// Where the choice is kept, in the app's own folder, for each device.
const FILE: &str = "language.json";

/// What was chosen in Settings: none for the system's.
fn chosen(dir: &Path) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(FILE)).ok()?).ok()?;
    v["language"].as_str().map(Into::into)
}

/// Each process's first words come after this: the app's, the widgets', the
/// extensions'. `dir` is where sigcord keeps its files; `system` is what the
/// system says, the app's own language there first. Again as that changes.
/// Gives the language's code.
pub fn start(dir: Option<&Path>, system: &[impl AsRef<str>]) -> &'static str {
    let lang = dir.and_then(chosen).and_then(|c| find(&c)).unwrap_or_else(|| find(best(system)).flatten());
    set(lang);
    lang.map_or("en", |l| l.code)
}

/// Settings' choice, kept in `dir`; none goes by the system again. What's
/// been drawn has to be drawn again.
pub fn choose(dir: &Path, choice: Option<&str>, system: &[impl AsRef<str>]) -> std::io::Result<&'static str> {
    match choice {
        Some(c) => std::fs::write(dir.join(FILE), serde_json::json!({ "language": c }).to_string())?,
        None => match std::fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        },
    }
    Ok(start(Some(dir), system))
}

/// The choice kept in `dir`, for Settings to show: none is the system's.
pub fn choice(dir: &Path) -> Option<&'static str> {
    let kept = chosen(dir)?;
    choices().into_iter().find(|c| c.code == kept).map(|c| c.code)
}

// ------------------------------------------------------------ the words

/// `tr!` of a whole phrase.
#[inline]
pub fn word(key: u64, english: &'static str) -> &'static str {
    match now() {
        None => english,
        Some(l) => l.word(key, english),
    }
}

/// A phrase in a const or a table ([`word!`]): its words are looked up as
/// they're said.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Word {
    key: u64,
    english: &'static str,
}

impl Word {
    pub const fn new(key: u64, english: &'static str) -> Word {
        Word { key, english }
    }

    /// It, in the language there is now.
    pub fn text(self) -> &'static str {
        word(self.key, self.english)
    }

    /// What's compared and kept in files: the same in every language.
    pub const fn english(self) -> &'static str {
        self.english
    }
}

impl Display for Word {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.text())
    }
}

impl std::fmt::Debug for Word {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "word!({:?})", self.english)
    }
}

impl serde::Serialize for Word {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.text())
    }
}

/// How many, for `tr_n!`: any whole number.
pub trait Count {
    fn count(&self) -> u64;
}
macro_rules! counts {
    ($($t:ty)*) => { $(impl Count for $t { fn count(&self) -> u64 { (*self).try_into().unwrap_or(0) } })* };
}
counts!(u8 u16 u32 u64 u128 usize i32 i64 isize);
impl<T: Count> Count for &T {
    fn count(&self) -> u64 {
        (**self).count()
    }
}

impl Lang {
    #[inline(never)]
    pub fn word(&self, key: u64, english: &'static str) -> &'static str {
        match &self.words {
            Words::Packed { packed, .. } => packed.get(key, 0).unwrap_or(english),
            #[cfg(any(test, made_up))]
            Words::MadeUp => made_up::kept(key, english),
        }
    }

    /// `tr!` with parts.
    #[inline(never)]
    pub fn fill(&self, key: u64, english: &'static str, parts: &[(&str, &dyn Display)]) -> String {
        self.filled(self.word(key, english), parts)
    }

    /// `tr_n!`: the translation has a form for each way its language counts.
    #[inline(never)]
    pub fn fill_n(&self, key: u64, n: u64, one: &'static str, more: &'static str, parts: &[(&str, &dyn Display)]) -> String {
        let english = if n == 1 { one } else { more };
        let form = match &self.words {
            Words::Packed { packed, plural } => packed.get(key, plural.form(n)).unwrap_or(english),
            #[cfg(any(test, made_up))]
            Words::MadeUp => made_up::kept(text::key(english, "a form of its own"), english),
        };
        self.filled(form, parts)
    }

    fn filled(&self, phrase: &str, parts: &[(&str, &dyn Display)]) -> String {
        let mut out = String::with_capacity(phrase.len() + 16 * parts.len());
        let mut rest = phrase;
        while !rest.is_empty() {
            let (text, part, more) = text::next(rest);
            out.push_str(text);
            if let Some(name) = part {
                let from = out.len();
                if let Some((_, value)) = parts.iter().find(|(n, _)| *n == name) {
                    let _ = write!(out, "{value}");
                }
                keep_apart(&mut out, from, self.rtl);
            }
            rest = more;
        }
        out
    }
}

/// A name written the other way than the phrase round it, from `from` in
/// `out`, is marked as a run of its own (Unicode's first strong isolate):
/// without that, "Kick {name} (2)" with a Hebrew name puts the "(2)" on its
/// wrong side. Only where it's needed: most text is without the marks, for
/// what compares it, copies it or looks for it.
fn keep_apart(out: &mut String, from: usize, rtl: bool) {
    let other = |c: char| if rtl { c.is_alphabetic() && !crate::bidi::right_to_left(c) } else { crate::bidi::right_to_left(c) };
    if out[from..].chars().any(other) {
        out.insert(from, '\u{2068}');
        out.push('\u{2069}');
    }
}

// ----------------------------------------------- what more than one uses

/// A heading in capitals, where the language has any that are read well
/// so: Greek drops its accents in them and Turkish has two capital I's,
/// which Rust's `to_uppercase` knows nothing of.
pub fn capitals(words: &str) -> Cow<'_, str> {
    match code().split('-').next() {
        Some("el" | "tr" | "az" | "lt") => words.into(),
        _ => words.to_uppercase().into(),
    }
}

/// "5,000": a count whose thousands are told apart, for `tr_n!`.
#[derive(Clone, Copy, Debug)]
pub struct Grouped(pub u64);

impl Display for Grouped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.0 / 1000, self.0 % 1000) {
            (0, n) => write!(f, "{n}"),
            (thousands, rest) => f.write_str(&crate::tr!("{thousands},{rest}", in "a number with its thousands told apart: 5,000", thousands = Grouped(thousands), rest = format!("{rest:03}"))),
        }
    }
}

impl Count for Grouped {
    fn count(&self) -> u64 {
        self.0
    }
}

/// "3.4": a number with a tenth.
pub fn tenths(tenths: u128) -> String {
    let (whole, tenth) = (tenths / 10, tenths % 10);
    crate::tr!("{whole}.{tenth}", in "a number with one decimal: 3.4")
}

/// What went wrong, as a sentence: a library's or a system's error begins
/// small and has no full stop, as those of ours that end a longer line.
/// (`ClientError`'s are sentences already.)
pub fn sentence(words: &str) -> String {
    ended(&begun(words.trim_start()))
}

/// `words` with a capital first, in a script that begins a sentence so.
pub fn begun(words: &str) -> String {
    let mut c = words.chars();
    match c.next() {
        // Turkish's small i has a capital of its own.
        Some('i') if matches!(code().split('-').next(), Some("tr" | "az")) => format!("İ{}", c.as_str()),
        // Georgian has capitals, and begins nothing with one.
        Some(first) if !('\u{10d0}'..='\u{10ff}').contains(&first) => first.to_uppercase().chain(c).collect(),
        _ => words.into(),
    }
}

/// `words` with the full stop its language has, unless it ends already.
pub fn ended(words: &str) -> String {
    let words = words.trim_end();
    if words.is_empty() || words.ends_with(['.', '!', '?', '。', '！', '？', '।', '؟', '۔', '։', '።']) {
        return words.into();
    }
    let stop = match code().split('-').next() {
        Some("ja" | "zh") => "。",
        Some("hi" | "bn" | "ne" | "pa") => "।",
        Some("ur") => "۔",
        Some("hy") => "։",
        Some("am") => "።",
        // These have none.
        Some("th" | "lo") => "",
        _ => ".",
    };
    format!("{words}{stop}")
}

/// A sentence of ours that goes on after a colon: "Not sent: you've blocked
/// Ada." English begins it small, unless it begins with a name that isn't
/// or with capitals (GIF); every other language has it as it is.
pub fn after_colon(sentence: &str) -> String {
    // Not translated: in English only.
    if now().is_some() || ["Signal", "AutoMod"].iter().any(|name| sentence.starts_with(name)) || sentence.chars().nth(1).is_some_and(char::is_uppercase) {
        return sentence.into();
    }
    let mut c = sentence.chars();
    c.next().map(|first| first.to_lowercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests;
