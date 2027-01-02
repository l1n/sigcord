use super::*;

/// A language that counts three ways and orders things its own way.
const OTHER: &str = r#"
msgid ""
msgstr ""
"Plural-Forms: nplurals=3; plural=(n==1 ? 0 : n==0 ? 2 : 1);\n"

msgid "Mark As Read"
msgstr "gelesen!"

msgctxt "a button"
msgid "Message"
msgstr "schreib"

msgid "{who} kicked {whom}"
msgstr "{whom}: raus, sagt {who}"

msgid "{n} server of {who}"
msgid_plural "{n} servers of {who}"
msgstr[0] "ein Ding von {who}"
msgstr[1] "von {who} {n} Dinge"
msgstr[2] "{who} hat nichts"

msgid "{n}+ more"
msgid_plural "{n}+ more"
msgstr[0] "mehr als {n}"
msgstr[1] "viel mehr als {n}"
"#;

fn lang(po: &str, rtl: bool) -> &'static Lang {
    let file = po::File::parse(po).unwrap();
    let phrases = file.phrases.iter().map(|p| (text::key(&p.context, &p.one), p.forms.clone())).collect();
    let packed = pack::Packed::open(&pack::pack(file.header("Plural-Forms").unwrap(), phrases)).unwrap();
    let plural = plural::Rule::parse(packed.plural_forms()).unwrap();
    Box::leak(Box::new(Lang { code: "xx", rtl, words: Words::Packed { packed, plural } }))
}

const READ: Word = word!("Mark As Read");

struct Say {
    servers: usize,
}

fn all(who: &str, s: &Say) -> Vec<String> {
    vec![
        tr!("Mark As Read").into(),
        READ.text().into(),
        tr!("Message", in "a button").into(),
        tr!("Message").into(),
        tr!("{who} kicked {whom}", whom = "{who}".to_string()),
        tr_n!(n = s.servers, "{n} server of {who}", "{n} servers of {who}"),
        tr_n!(n = 0u8, "{n} server of {who}", "{n} servers of {who}"),
        tr_n!(n = s.servers as i32 - 1, "{n} server of {who}", "{n} servers of {who}"),
        tr_n!(n = 50, "{n}+ more"),
        tr_n!(n = 1, "1 wolf", "{n} wolves"),
    ]
}

#[test]
fn english_is_what_stands_in_the_code() {
    assert_eq!(
        all("Ada", &Say { servers: 2 }),
        ["Mark As Read", "Mark As Read", "Message", "Message", "Ada kicked {who}", "2 servers of Ada", "0 servers of Ada", "1 server of Ada", "50+ more", "1 wolf"]
    );
    assert_eq!((code(), rtl()), ("en", false));
}

#[test]
fn another_language_orders_and_counts_its_way() {
    let was = within(Some(lang(OTHER, false)), || all("Ada", &Say { servers: 2 }));
    assert_eq!(
        was,
        [
            "gelesen!",
            "gelesen!",
            "schreib",
            // The other "Message" has no words of its own yet.
            "Message",
            // What's put in isn't read as a part itself.
            "{who}: raus, sagt Ada",
            "von Ada 2 Dinge",
            "Ada hat nichts",
            "ein Ding von Ada",
            "viel mehr als 50",
            "1 wolf",
        ]
    );
    assert_eq!(all("Ada", &Say { servers: 2 })[0], "Mark As Read", "and back");
}

#[test]
fn each_value_is_made_once() {
    let mut made = 0;
    let mut next = || {
        made += 1;
        made
    };
    let s = within(Some(lang(OTHER, false)), || tr!("{a} and {b} and {a}", a = next(), b = next()));
    assert_eq!(s, "1 and 2 and 1");
}

#[test]
fn what_leaves_the_device_stays_english() {
    let other = lang(OTHER, false);
    within(Some(other), || {
        assert_eq!(english(|| tr!("Mark As Read")), "Mark As Read");
        assert_eq!(tr!("Mark As Read"), "gelesen!");
        // One inside the other, and out by a panic.
        let _ = std::panic::catch_unwind(|| english(|| panic!("out")));
        assert_eq!(tr!("Mark As Read"), "gelesen!");
    });
    // A thread's own: others go on in theirs.
    within(Some(other), || {
        std::thread::scope(|s| {
            s.spawn(|| assert_eq!(tr!("Mark As Read"), "Mark As Read"));
        });
    });
}

#[test]
fn a_name_written_the_other_way_is_kept_apart() {
    let (ltr, rtl) = (lang(OTHER, false), lang(OTHER, true));
    let kick = |who: &str| tr!("{who} kicked {whom}", whom = 2);
    within(Some(ltr), || {
        assert_eq!(kick("Ada"), "2: raus, sagt Ada");
        assert_eq!(kick("עדה"), "2: raus, sagt \u{2068}עדה\u{2069}");
    });
    within(Some(rtl), || {
        assert_eq!(kick("Ada"), "2: raus, sagt \u{2068}Ada\u{2069}");
        assert_eq!(kick("עדה"), "2: raus, sagt עדה");
        assert!(super::rtl());
    });
    // English as it always was.
    assert_eq!(kick("עדה"), "עדה kicked 2");
}

#[test]
fn the_made_up_language_is_every_phrase() {
    with(MADE_UP, || {
        let words = all("Ada", &Say { servers: 2 });
        for w in &words {
            assert!(w.starts_with('[') && w.ends_with(']') && w.matches('[').count() == 1, "{w}");
        }
        assert_eq!(words[5], "[2 šééŕṽééŕš ööƒ Ada]");
        assert_eq!(code(), MADE_UP);
        // What stays is the same one each time.
        assert!(std::ptr::eq(tr!("Mark As Read"), READ.text()));
    });
}

#[test]
fn a_damaged_pack_is_no_language() {
    let good = pack::pack("nplurals=1; plural=0;", vec![(7, vec!["seven".into()]), (3, vec!["three".into()])]);
    let p = pack::Packed::open(&good).unwrap();
    assert_eq!((p.get(3, 0), p.get(7, 0), p.get(7, 1), p.get(5, 0), p.get(u64::MAX, 0)), (Some("three"), Some("seven"), None, None, None));
    assert!(pack::Packed::open(b"not one").is_none());
    for cut in 0..good.len() {
        let _ = pack::Packed::open(&good[..cut]);
    }
    let none = pack::Packed::open(&pack::pack("", vec![])).unwrap();
    assert_eq!(none.get(3, 0), None);
}

#[test]
fn the_systems_languages_pick_ours() {
    let ours = ["en", "de", "pt-BR", "zh-Hans", "zh-Hant", MADE_UP];
    for (system, best) in [
        (&["de-AT"][..], "de"),
        (&["de_DE.UTF-8"], "de"),
        (&["sr_RS@latin", "de"], "de"),
        (&["zh-TW"], "zh-Hant"),
        (&["zh-Hant-HK"], "zh-Hant"),
        (&["zh_CN.UTF-8"], "zh-Hans"),
        (&["zh"], "zh-Hans"),
        // One we haven't comes before one we have.
        (&["nl-NL", "pt-PT", "de"], "pt-BR"),
        (&["en-GB", "de"], "en"),
        (&["nl"], "en"),
        (&["C"], "en"),
        (&["", "POSIX"], "en"),
        (&[], "en"),
        (&["en-XA"], MADE_UP),
        (&["en-AU"], "en"),
    ] {
        assert_eq!(best_of(&ours, system), best, "{system:?}");
    }
}

/// The whole process's language: in one test, as the others share it.
#[test]
fn a_choice_is_kept_and_followed() {
    let dir = std::env::temp_dir().join(format!("sg-language-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // By a thread's own view of the process's: `set` would put the made-up
    // language into tests beside this one, so only the choosing is asked.
    assert_eq!(choice(&dir), None);
    std::fs::write(dir.join(FILE), "{\"language\": \"en-XA\"}").unwrap();
    assert_eq!((chosen(&dir).as_deref(), choice(&dir)), (Some(MADE_UP), Some(MADE_UP)));
    for bad in ["{\"language\": \"tlh\"}", "{}", "not json"] {
        std::fs::write(dir.join(FILE), bad).unwrap();
        assert_eq!(choice(&dir), None, "{bad}");
    }
    assert_eq!(start(Some(&dir), &["nl"]), "en");
    assert_eq!(choose(&dir, Some("en"), &["nl"]).unwrap(), "en");
    assert_eq!(choice(&dir), Some("en"));
    assert_eq!(choose(&dir, None, &["nl"]).unwrap(), "en");
    assert_eq!((choice(&dir), dir.join(FILE).exists()), (None, false));
    assert_eq!(choose(&dir, None, &["nl"]).unwrap(), "en", "nothing to take away");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn headings_in_capitals() {
    assert_eq!(capitals("Appearance"), "APPEARANCE");
    assert_eq!(tenths(34), "3.4");
}

#[test]
fn what_went_wrong_as_a_sentence() {
    assert_eq!(sentence("what is required"), "What is required.");
    assert_eq!(sentence(" the device is busy. "), "The device is busy.");
    assert_eq!((sentence("Really?"), sentence("")), ("Really?".into(), String::new()));
    assert_eq!(begun("écrit"), "Écrit");
    assert_eq!(begun("ßa"), "SSa");
    assert_eq!(begun("もう一度"), "もう一度");
    assert_eq!(begun("სხვა"), "სხვა");
    // English only: a name keeps its capital, and another language its own.
    assert_eq!(after_colon("You've left the group."), "you've left the group.");
    assert_eq!(after_colon("AutoMod flagged it."), "AutoMod flagged it.");
    assert_eq!(after_colon("GIF search is off."), "GIF search is off.");
    assert_eq!(with(MADE_UP, || after_colon("You've left the group.")), "You've left the group.");
}

#[test]
fn a_full_stop_as_the_language_has_it() {
    let said = |code: &'static str, words: &str| {
        let l = Box::leak(Box::new(Lang { code, rtl: false, words: Words::MadeUp }));
        within(Some(l), || sentence(words))
    };
    assert_eq!(said("ja", "もう一度"), "もう一度。");
    assert_eq!(said("ja", "もう一度。"), "もう一度。");
    assert_eq!(said("hi", "फिर से"), "फिर से।");
    assert_eq!(said("th", "ลองใหม่"), "ลองใหม่");
    assert_eq!(said("tr", "ilk"), "İlk.");
}

#[test]
fn thousands_are_told_apart() {
    let n = |n| Grouped(n).to_string();
    assert_eq!([n(0), n(999), n(1_000), n(12_034), n(1_000_007)], ["0", "999", "1,000", "12,034", "1,000,007"]);
    assert_eq!(crate::tr_n!(n = Grouped(1), "1 message", "{n} messages"), "1 message");
    assert_eq!(crate::tr_n!(n = Grouped(5_000), "1 message", "{n} messages"), "5,000 messages");
}
