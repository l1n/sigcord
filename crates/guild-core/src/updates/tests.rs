//! Reading update.json and posts, and choosing: the cases each app's own
//! parser was tested with before it moved here (the desktop's
//! updates/tests.rs, the phone's updates_test.dart and
//! updates_ios_test.dart), which old builds still read the same way.

use super::*;
use std::path::Path;

const PUB: &str = "0f9a3b5c-1d2e-4f60-8a7b-9c0d1e2f3a4b";
const OTHER: &str = "7c1d2e3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f";
const LINK: &str = "https://signal.group/#CjQKIAbc";

fn cfg() -> Config {
    Config { link: LINK.into(), publishers: [PUB.to_string()].into() }
}

fn b(s: &str) -> Build {
    Build::parse(s).unwrap()
}

/// A `sig=` line (any 64 bytes: core only reads it; the Mac checks it).
fn sig_line(fill: u8) -> String {
    format!("sig={}", B64.encode([fill; 64]))
}

fn att(id: &str, content_type: &str, name: &str) -> Attachment {
    Attachment { id: id.into(), content_type: content_type.into(), file_name: Some(name.into()), size: 5, ..Default::default() }
}

fn apk(id: &str) -> Attachment {
    att(id, APK_MIME, "app-arm64-v8a-release.apk")
}

fn zip(id: &str) -> Attachment {
    att(id, "application/zip", "sigcord-mac.zip")
}

fn post<'a>(body: &'a str, author: &'a str, at: u64, files: &'a [Attachment]) -> Post<'a> {
    Post { author, body, attachments: files, sent_at: at, gone: false }
}

fn names(v: &[Offer]) -> Vec<String> {
    v.iter().map(|o| format!("{} ({}) @{}", o.line.name, o.line.build, o.sent_at)).collect()
}

#[test]
fn reads_androids_line() {
    let l = |body: &str| android_line(body).map(|l| (l.name, l.build.0[0]));
    assert_eq!(l("sigcord update 1.2.3 (2045)"), Some(("1.2.3".into(), 2045)));
    assert_eq!(l("New build!\nsigcord update 1.2.3-beta+4 (45)  \nFixes calls."), Some(("1.2.3-beta+4".into(), 45)));
    assert_eq!(l("notes\r\nsigcord update 2.0 (2100)\r\n"), Some(("2.0".into(), 2100)));
    assert_eq!(l("\t sigcord update 1.0.1 (2002)"), Some(("1.0.1".into(), 2002)));
    // Dart's line ends: \r alone, and U+2028 and U+2029, end a line too.
    assert_eq!(l("notes\rsigcord update 2.0 (2100)\rmore"), Some(("2.0".into(), 2100)));
    assert_eq!(l("notes\u{2028}sigcord update 2.0 (2100)\u{2029}more"), Some(("2.0".into(), 2100)));
    for body in [
        "",
        "sigcord update 1.2.3",
        "sigcord update 1.2.3 2045",
        "sigcord update (2045)",
        "sigcord update 1.2.3 (0)",
        "sigcord update 1.2.3 (2100000001)",
        "sigcord update 1.2.3 (12345678901)",
        "sigcord update 1 2 (5)",
        "sigcord update 1.2.3  (2045)",
        "Signal-Guilds Update 1.2.3 (2045)",
        "try sigcord update 1.2.3 (2045) later",
        "sigcord update 1.2.3 (2045) and more",
        "sigcord update .1 (5)",
        "sigcord update 12345678901234567890123456789012345678901 (5)",
        // The Mac's and iOS's lines are never Android's.
        "sigcord update mac 1.2.3 (45)",
        "sigcord update ios 1.2.3 (612193923)\nhttps://example.org/",
    ] {
        assert_eq!(l(body), None, "{body:?}");
    }
    assert_eq!(l(&format!("sigcord update mac 0.1.0 (20261215.1432)\n{}", sig_line(1))), None);
    // As Dart's RegExp did: the first line that looks right decides, even
    // if its number is out of range.
    assert_eq!(l("sigcord update 1.0 (0)\nsigcord update 1.1 (5)"), None);
    assert_eq!(l("sigcord update 1.0 x\nsigcord update 1.1 (5)"), Some(("1.1".into(), 5)));
}

#[test]
fn reads_the_macs_line() {
    let s = sig_line(7);
    let sig = B64.encode([7u8; 64]);
    let want = |name: &str, build: &str| Some(Line { name: name.into(), build: b(build), build_text: build.into(), sig: Some(sig.clone()), link: None });
    assert_eq!(mac_line(&format!("sigcord update mac 1.2.3 (45)\n{s}")), want("1.2.3", "45"));
    assert_eq!(mac_line(&format!("New build!\n  sigcord update mac 0.1.0 (20261215.1432)  \r\n{s}\r\nFixes calls.")), want("0.1.0", "20261215.1432"));
    assert_eq!(mac_line(&format!("{s}\nsigcord update mac 2.0-beta+4 (7)")), want("2.0-beta+4", "7"), "the signature may come first");
    // A broken sig= line before a good one: the good one.
    assert_eq!(mac_line(&format!("sigcord update mac 1.2.3 (45)\nsig=nope\n{s}")), want("1.2.3", "45"));
    let line = mac_line(&format!("sigcord update mac 1.2.3 (45)\n{s}")).unwrap();
    assert_eq!(decode_sig(line.sig.as_deref().unwrap()), Some([7u8; 64]));
    for body in [
        // Android's line, even with a signature: never ours.
        format!("sigcord update 1.2.3 (2045)\n{s}"),
        // No signature, or a broken one.
        "sigcord update mac 1.2.3 (45)".into(),
        format!("sigcord update mac 1.2.3 (45)\nsig={}", B64.encode([1u8; 63])),
        "sigcord update mac 1.2.3 (45)\nsig=nope".into(),
        // Not the line.
        format!("sigcord update mac 1.2.3\n{s}"),
        format!("sigcord update mac (45)\n{s}"),
        format!("sigcord update mac 1 2 (45)\n{s}"),
        format!("sigcord update mac 1.2.3 (1.2.3.4)\n{s}"),
        format!("sigcord update mac 1.2.3 (x)\n{s}"),
        format!("sigcord update mac 1.2.3 ()\n{s}"),
        format!("Sigcord Update Mac 1.2.3 (45)\n{s}"),
        format!("try sigcord update mac 1.2.3 (45) later\n{s}"),
        format!("sigcord update mac 1.2.3 (45) and more\n{s}"),
        format!("sigcord update mac -1 (45)\n{s}"),
        format!("sigcord update ios 1.2.3 (45)\nhttps://example.org/\n{s}"),
    ] {
        assert_eq!(mac_line(&body), None, "{body}");
    }
}

#[test]
fn reads_ios_line_and_page() {
    let l = |body: &str| ios_line(body).map(|l| (l.name, l.build.0[0], l.link.unwrap()));
    assert_eq!(l("sigcord update ios 1.2.3 (612193923)\nhttps://example.org/sigcord/"), Some(("1.2.3".into(), 612193923, "https://example.org/sigcord/".into())));
    assert_eq!(
        l("New build\n  https://example.org/sigcord/index.html  \r\nsigcord update ios 2.0 (7)\n"),
        Some(("2.0".into(), 7, "https://example.org/sigcord/index.html".into())),
        "the page may come first"
    );
    // The first page we'd open wins.
    assert_eq!(l("sigcord update ios 2.0 (7)\nhttps://user@example.org/\nhttps://example.net/").map(|x| x.2), Some("https://example.net/".into()));
    for body in [
        "sigcord update ios 1.2.3 (612193923)",
        "sigcord update ios 1.2.3 (612193923)\nhttp://example.org/",
        "sigcord update ios 1.2.3 (612193923)\nsee https://example.org/",
        "sigcord update ios 1.2.3 (612193923)\nhttps://example.org/ now",
        "sigcord update ios 1.2.3 (612193923)\nhttps://user:pw@example.org/",
        "sigcord update ios 1.2.3 (612193923)\nhttps:///nohost",
        "sigcord update ios 1.2.3 (612193923)\nhttps://example.org:x/",
        "sigcord update ios 1.2.3 (0)\nhttps://example.org/",
        "sigcord update 1.2.3 (2045)\nhttps://example.org/",
        "sigcord update mac 1.2.3 (45)\nhttps://example.org/",
    ] {
        assert_eq!(l(body), None, "{body:?}");
    }
    // Up to 2000 after https://, as Dart counted (UTF-16).
    let long = format!("sigcord update ios 1.0 (5)\nhttps://e.org/{}", "a".repeat(1994));
    assert!(l(&long).is_some());
    let longer = format!("sigcord update ios 1.0 (5)\nhttps://e.org/{}", "a".repeat(1995));
    assert!(l(&longer).is_none());
    let emoji = format!("sigcord update ios 1.0 (5)\nhttps://e.org/{}", "🦉".repeat(998));
    assert!(l(&emoji).is_none(), "an owl is two UTF-16 units");
    // Each as Dart's Uri.tryParse answered (dart run, Dart 3 with Flutter's SDK).
    for (link, ok) in [
        ("https://example.org", true),
        ("https://example.org:8443/x?y#z", true),
        ("https://example.org:/", true),
        ("https://[::1]/", true),
        ("https://@example.org/", true),
        ("https://user@example.org/", false),
        ("https://", false),
        ("https://:443/", false),
        ("https://[zz]/", false),
        ("https://ex%zzmple.org/", true),
        ("https://ex%41mple.org/", true),
        ("https://a@b@c/", false),
        ("https://exa<mple.org/", true),
        ("https://example.org:99999999999999999999/", true),
        ("https://example.org:x/", false),
        ("https:///nohost", false),
        ("https://[::1", false),
        ("https://a]b/", false),
        ("https://a[b/", false),
        (r"https://example.org\@evil/", true),
        ("https://%40/", true),
        ("https://.", true),
        ("https://a:1:2/", false),
        ("https://a?b@c/", true),
        ("https://a#@b/", true),
        ("https://[v1.x]/", true),
        ("https://[::1]x/", false),
        ("https://[::1]:8/", true),
        (r"https://a\b/", true),
        (r"https://user\@x/", true),
        (r"https://u@x\y/", false),
        (r"https://\x", false),
        ("https://u@/", false),
        ("https://@/", false),
        ("https://u:p@x/", false),
        ("https://x:0/", true),
        ("https://[1:2:3:4:5:6:7:8]/", true),
        ("https://[1:2:3:4:5:6:7:8:9]/", false),
        ("https://[::ffff:1.2.3.4]/", true),
        ("https://[vz.x]/", false),
        ("https://[v1.]/", false),
        ("https://x|y/", true),
        ("https://é.org/", true),
        ("https://[]/", false),
        ("https://[::1]:/", true),
        ("https://[::1]:x/", false),
        ("http://example.org/", false),
    ] {
        assert_eq!(is_install_page(link), ok, "{link}");
    }
}

#[test]
fn reads_linux_and_windows_lines_as_the_macs() {
    let s = sig_line(7);
    let sig = B64.encode([7u8; 64]);
    for (p, word) in [(Platform::Linux, "linux"), (Platform::Windows, "windows")] {
        let want = |name: &str, build: &str| Some(Line { name: name.into(), build: b(build), build_text: build.into(), sig: Some(sig.clone()), link: None });
        let l = |body: String| line(p, &body);
        assert_eq!(l(format!("sigcord update {word} 1.2.3 (45)\n{s}")), want("1.2.3", "45"));
        assert_eq!(l(format!("New build!\n  sigcord update {word} 0.1.0 (20261215.1432)  \r\n{s}\r\nFixes calls.")), want("0.1.0", "20261215.1432"));
        assert_eq!(l(format!("{s}\nsigcord update {word} 2.0-beta+4 (7)")), want("2.0-beta+4", "7"), "the signature may come first");
        assert_eq!(l(format!("sigcord update {word} 1.2.3 (45)\nsig=nope\n{s}")), want("1.2.3", "45"));
        for body in [
            format!("sigcord update {word} 1.2.3 (45)"),
            format!("sigcord update {word} 1.2.3 (45)\nsig={}", B64.encode([1u8; 63])),
            format!("sigcord update {word} 1.2.3\n{s}"),
            format!("sigcord update {word} 1.2.3 (1.2.3.4)\n{s}"),
            format!("Sigcord Update {} 1.2.3 (45)\n{s}", word.to_uppercase()),
            format!("try sigcord update {word} 1.2.3 (45) later\n{s}"),
            format!("sigcord update {word}  1.2.3 (45)\n{s}"),
            // The others' lines, signed or not.
            format!("sigcord update 1.2.3 (2045)\n{s}"),
            format!("sigcord update mac 1.2.3 (45)\n{s}"),
            format!("sigcord update ios 1.2.3 (45)\nhttps://example.org/\n{s}"),
        ] {
            assert_eq!(l(body.clone()), None, "{p:?}: {body}");
        }
    }
    assert_eq!(desktop_line(Platform::Android, "sigcord update 1.2.3 (2045)"), None, "Android's line has no word");
}

#[test]
fn each_platform_reads_only_its_own() {
    let android = "sigcord update 1.2.3 (2045)";
    let mac = format!("sigcord update mac 0.1.1 (20261216.0900)\n{}", sig_line(2));
    let ios = "sigcord update ios 1.2.3 (612193923)\nhttps://example.org/";
    let linux = format!("sigcord update linux 0.1.1 (20261216.0900)\n{}", sig_line(2));
    let windows = format!("sigcord update windows 0.1.1 (20261216.0900)\n{}", sig_line(2));
    let read = |body: &str| [Platform::Android, Platform::Mac, Platform::Ios, Platform::Linux, Platform::Windows].map(|p| line(p, body).is_some());
    assert_eq!(read(android), [true, false, false, false, false]);
    assert_eq!(read(&mac), [false, true, false, false, false]);
    assert_eq!(read(ios), [false, false, true, false, false]);
    assert_eq!(read(&linux), [false, false, false, true, false]);
    assert_eq!(read(&windows), [false, false, false, false, true]);
    // Each desktop build reads its own platform's.
    use crate::desktop_os::DesktopOs;
    assert_eq!([DesktopOs::Mac, DesktopOs::Linux, DesktopOs::Windows].map(Platform::desktop), [Platform::Mac, Platform::Linux, Platform::Windows]);
    assert_eq!(serde_json::to_value([Platform::Linux, Platform::Windows]).unwrap(), serde_json::json!(["linux", "windows"]));
}

#[test]
fn builds_compare_as_numbers() {
    assert!(b("20261215.1432") < b("20261216.0900"));
    assert!(b("20261215.1432") < b("20261215.1500"));
    assert!(b("45") < b("20261215.1432"));
    assert!(b("1.10") > b("1.9"));
    assert_eq!(b("2"), b("2.0"));
    assert_eq!(Build::code(2045), b("2045"));
    assert_eq!(b("20261215.0745").to_string(), "20261215.745");
    assert_eq!(b("3").to_string(), "3");
    for bad in ["", ".", "1.", "1..2", "1.2.3.4", "a", "-1", "1 2", "1234567890123"] {
        assert_eq!(Build::parse(bad), None, "{bad}");
    }
    assert_eq!(serde_json::to_value(b("1.2")).unwrap(), "1.2");
    assert_eq!(serde_json::from_value::<Build>(serde_json::json!(2001)).unwrap(), Build::code(2001));
    assert_eq!(serde_json::from_value::<Build>(serde_json::json!("20261215.1432")).unwrap(), b("20261215.1432"));
}

#[test]
fn config_is_all_or_nothing() {
    assert!(!Config::parse(r#"{"invite_link": "", "publishers": []}"#).enabled());
    assert!(!Config::parse("{}").enabled());
    assert_eq!(Config::try_parse("{}"), Ok(Config::default()), "empty is off, and fine");
    let c = Config::parse(&format!(r#"{{"invite_link": " {LINK} ", "publishers": ["{}", "{OTHER}"]}}"#, PUB.to_uppercase()));
    assert!(c.enabled());
    assert_eq!(c.link, LINK);
    assert_eq!(c.publishers, [PUB.to_string(), OTHER.to_string()].into());
    for half in [
        format!(r#"{{"invite_link": "{LINK}", "publishers": []}}"#),
        format!(r#"{{"invite_link": "", "publishers": ["{PUB}"]}}"#),
        format!(r#"{{"invite_link": "https://signal.me/#p/x", "publishers": ["{PUB}"]}}"#),
        format!(r#"{{"invite_link": "https://signal.group/#a b", "publishers": ["{PUB}"]}}"#),
        format!(r#"{{"invite_link": "{LINK}", "publishers": ["+15550100"]}}"#),
        format!(r#"{{"invite_link": "{LINK}", "publishers": "not a list"}}"#),
        format!(r#"{{"invite_link": 5, "publishers": ["{PUB}"]}}"#),
        "not json".into(),
        "[]".into(),
    ] {
        assert!(Config::try_parse(&half).is_err(), "{half}");
        assert!(!Config::parse(&half).enabled(), "{half}");
    }
    // update.json as shipped: whatever else it holds.
    let shipped = r#"{"about": "...", "invite_link": "", "publishers": [], "developer": ""}"#;
    assert_eq!(Config::try_parse(shipped), Ok(Config::default()));
}

#[test]
fn the_developer_is_an_aci_or_nobody() {
    assert_eq!(developer(&format!(r#"{{"developer": " {} "}}"#, PUB.to_uppercase())), Some(PUB.into()));
    for text in ["{}", r#"{"developer": ""}"#, r#"{"developer": "+15550100"}"#, r#"{"developer": 5}"#, "not json", "[]"] {
        assert_eq!(developer(text), None, "{text}");
    }
}

#[test]
fn android_chooses_the_highest_newer_version() {
    let (a1, a2) = ([apk("a1")], [apk("mine")]);
    let o = offers(
        [post("sigcord update 1.2.0 (2040)", PUB, 1, &a1), post("sigcord update 1.2.3 (2045)", PUB, 2, &a2), post("sigcord update 1.2.1 (2041)", PUB, 3, &a1)],
        &cfg(),
        Platform::Android,
        Build::code(2001),
    );
    assert_eq!(names(&o), ["1.2.3 (2045) @2", "1.2.1 (2041) @3", "1.2.0 (2040) @1"], "best first");
    assert_eq!((o[0].file.as_ref().unwrap().id.as_str(), o[0].author.as_str(), o[0].key()), ("mine", PUB, format!("{PUB}:2:2045")));
    assert_eq!(o[0].file_name(), "signal-guilds-2045-2.apk", "as the phone named it");

    // A version posted twice: the later post.
    let (fixed, first) = ([apk("fixed")], [apk("first")]);
    let o = newest_offer([post("sigcord update 1.2.3 (2045)", PUB, 5, &fixed), post("sigcord update 1.2.3 (2045)", PUB, 2, &first)], &cfg(), Platform::Android, Build::code(2001));
    assert_eq!(o.unwrap().file.unwrap().id, "fixed");

    let none = |p: Post, installed: u64, why: &str| assert!(newest_offer([p], &cfg(), Platform::Android, Build::code(installed)).is_none(), "{why}");
    none(post("sigcord update 9.9.9 (9999)", OTHER, 1, &a1), 2001, "not a publisher");
    none(post("sigcord update 1.0.0 (2001)", PUB, 1, &a1), 2001, "what we have");
    none(post("sigcord update 0.9.0 (2000)", PUB, 1, &a1), 2001, "older");
    none(post("sigcord update 1.2.3 (2045)", PUB, 1, &[]), 2001, "no file");
    none(post("sigcord update 1.2.3 (2045)", PUB, 1, &[att("p", "image/png", "shot.png")]), 2001, "not an APK");
    none(Post { gone: true, ..post("sigcord update 1.2.3 (2045)", PUB, 1, &a1) }, 2001, "deleted");
    none(post("just chatting", PUB, 1, &a1), 2001, "no line");
    assert!(newest_offer([post("sigcord update 1.2.3 (2045)", PUB, 1, &a1)], &Config::default(), Platform::Android, Build::default()).is_none(), "empty config");

    // A Mac update is never offered on Android, even with an .apk beside it;
    // among the Mac's posts, Android's own still counts.
    let mac = format!("sigcord update mac 0.1.1 (20261216.0900)\n{}", sig_line(1));
    let z = [zip("z")];
    none(post(&mac, PUB, 1, &z), 2001, "its line and its zip");
    let both = [zip("z"), apk("a")];
    none(post("sigcord update mac 0.1.1 (9999)", PUB, 1, &both), 2001, "the Mac's line with an apk");
    let o = newest_offer([post("sigcord update mac 0.1.1 (9999)", PUB, 3, &z), post("sigcord update 1.2.3 (2045)", PUB, 2, &a1)], &cfg(), Platform::Android, Build::code(2001));
    assert_eq!(o.map(|o| o.line.build), Some(Build::code(2045)));

    // An .apk sent as application/octet-stream counts; the publisher in any case.
    let octet = [att("o", "application/octet-stream", "X.APK")];
    let up = PUB.to_uppercase();
    assert!(newest_offer([post("sigcord update 1.2.3 (2045)", &up, 1, &octet)], &cfg(), Platform::Android, Build::code(2001)).is_some());
}

#[test]
fn the_mac_chooses_the_highest_newer_build() {
    let s = sig_line(3);
    let (z, z2) = ([zip("z1")], [zip("z2")]);
    let (l1, l2, l3) = (format!("sigcord update mac 0.1.0 (10)\n{s}"), format!("sigcord update mac 0.1.2 (12)\n{s}"), format!("sigcord update mac 0.1.1 (11)\n{s}"));
    let o = offers([post(&l1, PUB, 1, &z), post(&l2, PUB, 2, &z2), post(&l3, PUB, 3, &z)], &cfg(), Platform::Mac, b("5"));
    assert_eq!(o.iter().map(|o| o.line.build).collect::<Vec<_>>(), vec![b("12"), b("11"), b("10")], "best first");
    assert_eq!((o[0].line.name.as_str(), o[0].file.as_ref().unwrap().id.as_str(), o[0].author.as_str(), o[0].sent_at), ("0.1.2", "z2", PUB, 2));
    assert_eq!(o[0].file_name(), "sigcord-mac-12-2.zip", "as the Mac named it");
    assert_eq!(o[0].sig(), Some([3u8; 64]));

    let o = offers([post(&l2, PUB, 5, &z2), post(&l2, PUB, 2, &z)], &cfg(), Platform::Mac, b("5"));
    assert_eq!(o[0].file.as_ref().unwrap().id, "z2", "a build posted twice: the later post");

    let none = |p: Post, installed: &str, why: &str| assert!(offers([p], &cfg(), Platform::Mac, b(installed)).is_empty(), "{why}");
    none(post(&l2, OTHER, 1, &z), "5", "not a publisher");
    none(post(&l2, PUB, 1, &z), "12", "what we have");
    none(post(&l2, PUB, 1, &z), "13", "older");
    none(post(&l2, PUB, 1, &[]), "5", "no file");
    none(post(&l2, PUB, 1, &[att("p", "image/png", "shot.png")]), "5", "not a zip");
    let android = format!("sigcord update 1.2.3 (2045)\n{s}");
    none(post(&android, PUB, 1, &[apk("a")]), "5", "Android's post");
    none(post(&android, PUB, 1, &z), "5", "Android's line with a zip");
    none(Post { gone: true, ..post(&l2, PUB, 1, &z) }, "5", "deleted");
    assert!(offers([post(&l2, PUB, 1, &z)], &Config::default(), Platform::Mac, b("5")).is_empty(), "empty config");
    let octet = [att("o", "application/octet-stream", "SIGCORD.ZIP")];
    let up = PUB.to_uppercase();
    assert_eq!(offers([post(&l2, &up, 1, &octet)], &cfg(), Platform::Mac, b("5")).len(), 1);
}

#[test]
fn linux_and_windows_choose_as_the_mac_does() {
    let s = sig_line(4);
    let z = [att("z", "application/zip", "sigcord-linux.zip")];
    for (p, word) in [(Platform::Linux, "linux"), (Platform::Windows, "windows")] {
        let (l1, l2) = (format!("sigcord update {word} 0.1.0 (10)\n{s}"), format!("sigcord update {word} 0.1.2 (12)\n{s}"));
        let o = offers([post(&l1, PUB, 1, &z), post(&l2, PUB, 2, &z)], &cfg(), p, b("5"));
        assert_eq!(o.iter().map(|o| o.line.build).collect::<Vec<_>>(), vec![b("12"), b("10")], "{p:?}: best first");
        assert_eq!(o[0].file_name(), format!("sigcord-{word}-12-2.zip"));
        assert_eq!((o[0].sig(), o[0].view().code), (Some([4u8; 64]), None));
        let none = |post: Post, why: &str| assert!(offers([post], &cfg(), p, b("5")).is_empty(), "{p:?}: {why}");
        none(post(&l2, OTHER, 1, &z), "not a publisher");
        none(post(&l2, PUB, 1, &[]), "no file");
        none(post(&l2, PUB, 1, &[apk("a")]), "an .apk, not a zip");
        assert!(offers([post(&l2, PUB, 1, &z)], &cfg(), p, b("12")).is_empty(), "{p:?}: what we have");
        // The Mac's post, with its zip, isn't this platform's; nor this
        // platform's the Mac's or Android's.
        let mac = format!("sigcord update mac 0.1.3 (13)\n{s}");
        none(post(&mac, PUB, 1, &[zip("m")]), "the Mac's post");
        assert!(offers([post(&l2, PUB, 1, &z)], &cfg(), Platform::Mac, b("5")).is_empty(), "the Mac ignores {p:?}'s post");
        assert!(offers([post(&l2, PUB, 1, &[apk("a")])], &cfg(), Platform::Android, Build::code(1)).is_empty(), "Android ignores {p:?}'s post");
        assert!(offers([post(&l2, PUB, 1, &z)], &cfg(), Platform::Ios, Build::code(1)).is_empty(), "iOS ignores {p:?}'s post");
    }
    // Linux and Windows ignore each other's.
    let lin = format!("sigcord update linux 0.1.2 (12)\n{s}");
    assert!(offers([post(&lin, PUB, 1, &z)], &cfg(), Platform::Windows, b("5")).is_empty());
    let win = format!("sigcord update windows 0.1.2 (12)\n{s}");
    assert!(offers([post(&win, PUB, 1, &z)], &cfg(), Platform::Linux, b("5")).is_empty());
}

#[test]
fn ios_offers_a_page_not_a_file() {
    let (p1, p2) = ("sigcord update ios 1.2.3 (100)\nhttps://example.org/a/", "sigcord update ios 1.2.4 (101)\nhttps://example.org/b/");
    let o = offers([post(p1, PUB, 1, &[]), post(p2, PUB, 2, &[]), post(p1, PUB, 3, &[])], &cfg(), Platform::Ios, Build::code(99));
    assert_eq!(names(&o), ["1.2.4 (101) @2", "1.2.3 (100) @3", "1.2.3 (100) @1"]);
    assert_eq!((o[0].file.clone(), o[0].line.link.as_deref()), (None, Some("https://example.org/b/")));
    assert!(offers([post(p1, PUB, 1, &[])], &cfg(), Platform::Ios, Build::code(100)).is_empty(), "nothing at or below ours");
    assert!(offers([post(p1, OTHER, 1, &[])], &cfg(), Platform::Ios, Build::code(1)).is_empty(), "only a publisher's");
    assert!(offers([Post { gone: true, ..post(p1, PUB, 1, &[]) }], &cfg(), Platform::Ios, Build::code(1)).is_empty(), "not deleted");
    let v = serde_json::to_value(o[0].view()).unwrap();
    assert_eq!((v["code"].clone(), v["link"].clone(), v["file"].clone(), v["build"].clone()), (101.into(), "https://example.org/b/".into(), serde_json::Value::Null, "101".into()));
}

#[test]
fn downloads_of_builds_we_have_are_cleared() {
    let d = std::env::temp_dir().join(format!("sg-core-update-clean-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let (android, mac) = (d.join("android"), d.join("mac"));
    std::fs::create_dir_all(&android).unwrap();
    std::fs::create_dir_all(mac.join("staged-2-7/sigcord.app")).unwrap();
    let ls = |dir: &Path| {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    for f in ["signal-guilds-2001-1.apk", "signal-guilds-1999-1.apk", "signal-guilds-2045-1.apk.part", "signal-guilds-2045-2.apk", "signal-guilds-x-1.apk", "stray"] {
        std::fs::write(android.join(f), b"x").unwrap();
    }
    clean(&android, Platform::Android, Build::code(2001));
    assert_eq!(ls(&android), ["signal-guilds-2045-2.apk"], "the phone's folder is the updater's alone");
    for f in ["sigcord-mac-1-5.zip", "sigcord-mac-2-7.zip", "sigcord-mac-3-9.zip", "sigcord-mac-3-9.part", "swap.json"] {
        std::fs::write(mac.join(f), b"x").unwrap();
    }
    clean(&mac, Platform::Mac, b("2"));
    assert_eq!(ls(&mac), ["sigcord-mac-3-9.zip", "staged-2-7", "swap.json"], "the Mac's own files stay");
    // Linux's and Windows' folders as the Mac's, each clearing only its own.
    for (p, word, other) in [(Platform::Linux, "linux", "windows"), (Platform::Windows, "windows", "linux")] {
        let dir = d.join(word);
        std::fs::create_dir_all(dir.join("staged-2-7/sigcord")).unwrap();
        for f in [format!("sigcord-{word}-1-5.zip"), format!("sigcord-{word}-3-9.zip"), format!("sigcord-{word}-3-9.part"), format!("sigcord-{other}-1-5.zip"), "swap.json".into()] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        clean(&dir, p, b("2"));
        let mut want = vec![format!("sigcord-{other}-1-5.zip"), format!("sigcord-{word}-3-9.zip"), "staged-2-7".into(), "swap.json".into()];
        want.sort();
        assert_eq!(ls(&dir), want, "{p:?}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
