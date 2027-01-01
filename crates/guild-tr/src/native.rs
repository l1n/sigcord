//! The few words the phones' systems read from the app's own files, before
//! or without running it: what Android lists a widget as, why iOS asks for
//! the camera. Core can't be asked for those, so they're written from the
//! same words/*.po as everything else: res/values-CODE/words.xml for
//! Android, and Words/CODE.lproj/InfoPlist.strings for iOS. In English
//! they stand where the systems want them, in values/*.xml and Info.plist.

use std::path::{Path, PathBuf};

use crate::made_up::made_up as made;
use crate::po;

const ANDROID: &str = "mobile/app/android/app/src/main/res";
const IOS: &str = "mobile/app/ios";
const MARK: &str = "Written by ./dev words native from words/*.po: change those.";

/// (what the system calls it, its English)
type Words = Vec<(String, String)>;

fn between<'a>(s: &'a str, from: &str, to: &str) -> Option<(&'a str, &'a str)> {
    let s = &s[s.find(from)? + from.len()..];
    let end = s.find(to)?;
    Some((&s[..end], &s[end + to.len()..]))
}

fn plain(xml: &str) -> String {
    xml.replace("\\'", "'").replace("\\\"", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn android(root: &Path) -> Words {
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(ANDROID).join("values")).into_iter().flatten().flatten().map(|f| f.path()).collect();
    files.sort();
    let mut out = vec![];
    for f in files {
        let file = std::fs::read_to_string(&f).unwrap_or_default();
        let mut rest = file.as_str();
        while let Some((entry, more)) = between(rest, "<string ", "</string>") {
            rest = more;
            let (Some((name, _)), Some((_, text))) = (between(entry, "name=\"", "\""), entry.split_once('>')) else { continue };
            if !entry.contains("translatable=\"false\"") {
                out.push((name.into(), plain(text)));
            }
        }
    }
    out
}

/// Runner's alone: the extensions ask for nothing.
fn ios(root: &Path) -> Words {
    let file = std::fs::read_to_string(root.join(IOS).join("Runner/Info.plist")).unwrap_or_default();
    let (mut out, mut rest) = (vec![], file.as_str());
    while let Some((key, more)) = between(rest, "<key>", "</key>") {
        rest = more;
        if key.ends_with("UsageDescription") {
            let (text, _) = between(more, "<string>", "</string>").expect("a reason is a string");
            out.push((key.into(), plain(text)));
        }
    }
    out
}

fn phrase(system: &str, name: &str, english: &str, place: &str) -> po::Phrase {
    po::Phrase { context: format!("{system}: {name}"), one: english.into(), places: vec![place.into()], ..Default::default() }
}

pub fn phrases(root: &Path) -> Vec<po::Phrase> {
    let a = android(root).into_iter().map(|(n, e)| phrase("Android", &n, &e, &format!("{ANDROID}/values")));
    let i = ios(root).into_iter().map(|(n, e)| phrase("iPhone, why it asks", &n, &e, &format!("{IOS}/Runner/Info.plist")));
    a.chain(i).collect()
}

/// A language's words for `english`, if it has any.
fn theirs(file: &po::File, system: &str, name: &str, english: &str) -> Option<String> {
    let p = file.phrases.iter().find(|p| p.context == format!("{system}: {name}") && p.one == english && p.is_right())?;
    p.forms.first().cloned()
}

fn strings_xml(words: &[(String, String)]) -> String {
    let mut out = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- {MARK} -->\n<resources>\n");
    for (name, text) in words {
        let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('\\', "\\\\").replace('\'', "\\'").replace('"', "\\\"");
        out += &format!("    <string name=\"{name}\">{text}</string>\n");
    }
    out + "</resources>\n"
}

fn info_plist_strings(words: &[(String, String)]) -> String {
    let mut out = format!("/* {MARK} */\n");
    words.iter().for_each(|(key, text)| out += &format!("{key} = {};\n", po::quoted(text)));
    out
}

/// Android's name for a language's folder: "de", "pt-rBR", "b+zh+Hans".
fn folder(code: &str) -> String {
    match code.split('-').collect::<Vec<_>>()[..] {
        [language] => format!("values-{language}"),
        [language, place] if place.len() == 2 => format!("values-{language}-r{place}"),
        _ => format!("values-b+{}", code.replace('-', "+")),
    }
}

/// Every such file, as it should be.
fn files(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = vec![];
    let (android, ios) = (android(root), ios(root));
    for f in std::fs::read_dir(root.join("words")).into_iter().flatten().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "po")) {
        let code = f.file_stem().and_then(|s| s.to_str()).expect("a language's code").to_string();
        let file = po::File::parse(&std::fs::read_to_string(&f).expect("words/")).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        out.push((root.join(ANDROID).join(folder(&code)).join("words.xml"), strings_xml(&said(&file, "Android", &android))));
        out.push((root.join(IOS).join(format!("Words/{code}.lproj/InfoPlist.strings")), info_plist_strings(&said(&file, "iPhone, why it asks", &ios))));
    }
    // Made up, for debug builds alone (Runner's Words phase). Android makes
    // its own of values/*.xml: `pseudoLocalesEnabled` in app/build.gradle.
    let made_up: Words = ios.iter().map(|(n, e)| (n.clone(), made(e))).collect();
    out.push((root.join(IOS).join("Words/en-XA.lproj/InfoPlist.strings"), info_plist_strings(&made_up)));
    out
}

fn said(file: &po::File, system: &str, words: &Words) -> Words {
    words.iter().filter_map(|(n, e)| Some((n.clone(), theirs(file, system, n, e)?))).collect()
}

pub fn write(root: &Path) {
    for (path, text) in files(root) {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        std::fs::write(&path, text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        println!("{}", path.display());
    }
}

/// Those that aren't there, or say something else.
#[cfg(test)]
pub fn stale(root: &Path) -> Vec<String> {
    files(root).into_iter().filter(|(p, text)| std::fs::read_to_string(p).ok().as_ref() != Some(text)).map(|(p, _)| p.display().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_systems_read() {
        let root = crate::root();
        let p = phrases(&root);
        let has = |c: &str, e: &str| p.iter().any(|p| p.context == c && p.one == e);
        assert!(has("Android: media_access", "sigcord: what's playing"));
        assert!(has("iPhone, why it asks: NSMicrophoneUsageDescription", "Your microphone is used for calls and voice messages."));
    }

    #[test]
    fn written_as_they_read_them() {
        let w = [("a".to_string(), "it's \"5 < 6\" & more".to_string())];
        assert!(strings_xml(&w).contains(r#"<string name="a">it\'s \"5 &lt; 6\" &amp; more</string>"#));
        assert!(info_plist_strings(&w).contains(r#"a = "it's \"5 < 6\" & more";"#));
        assert_eq!(["de", "pt-BR", "zh-Hans"].map(folder), ["values-de", "values-pt-rBR", "values-b+zh+Hans"]);
    }
}
