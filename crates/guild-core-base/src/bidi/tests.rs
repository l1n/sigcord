use super::*;

/// What's seen, from the left, each character by its place in the text.
fn seen(line: &Line, row: Range<usize>, text: &str) -> Vec<usize> {
    let place = |byte: usize| text[..byte].chars().count();
    line.from_left(row)
        .into_iter()
        .flat_map(|i| {
            let p = &line.pieces[i];
            let mut on: Vec<usize> = (place(p.text.start)..place(p.text.end)).collect();
            if p.from_right() {
                on.reverse();
            }
            on
        })
        .collect()
}

/// Unicode's own cases: cut into pieces and put in order, a text reads as
/// they say it does.
#[test]
fn unicode_says_the_same() {
    let whole = std::env::var("SG_BIDI_CASES").ok().map(|p| std::fs::read_to_string(p).expect("the file SG_BIDI_CASES names"));
    let cases = whole.as_deref().unwrap_or(include_str!("unicode_cases.txt"));
    let mut tried = 0;
    for case in cases.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let f: Vec<&str> = case.split(';').collect();
        let text: String = f[0].split(' ').map(|c| char::from_u32(u32::from_str_radix(c, 16).unwrap()).unwrap()).collect();
        let bits = [Bit::Text(&text)];
        let from_right = match f[1] {
            "2" => starts_right(&bits).unwrap_or(false),
            d => d == "1",
        };
        assert_eq!(from_right, f[2] == "1", "{case}");
        let line = line(&bits, from_right);
        // Marks that only say a direction aren't seen.
        let levels: Vec<&str> = f[3].split(' ').collect();
        let got: Vec<String> = seen(&line, 0..line.pieces.len(), &text).into_iter().filter(|i| levels[*i] != "x").map(|i| i.to_string()).collect();
        assert_eq!(got.join(" "), f[4], "{case}");
        tried += 1;
    }
    assert!(tried > 400, "{tried}");
}

/// The line as it's seen: each piece as it's drawn, from the left, where a
/// word from right to left is as it's written here.
fn drawn(bits: &[Bit], from_right: bool) -> String {
    let l = line(bits, from_right);
    row(bits, &l, 0..l.pieces.len())
}

fn row(bits: &[Bit], l: &Line, row: Range<usize>) -> String {
    let one = |i: usize| {
        let p = &l.pieces[i];
        match bits[p.bit] {
            Bit::Whole => "*".to_string(),
            Bit::Text(s) | Bit::Code(s) => p.turned.clone().unwrap_or_else(|| s[p.text.clone()].to_string()),
        }
    };
    l.from_left(row).into_iter().map(one).collect()
}

#[test]
fn most_text_is_none_of_it() {
    for s in ["", "see you there", "🦉 naïve Žluťoučký Ελλάδα Привет 你好 สวัสดี", "→ (2) “so”"] {
        assert!(!any(s), "{s}");
    }
    for s in ["שלום", "a ب", "ﷺ", "see \u{5d0}"] {
        assert!(any(s), "{s}");
    }
}

#[test]
fn a_line_starts_where_its_first_letter_does() {
    let at = |bits: &[Bit]| starts_right(bits);
    assert_eq!(at(&[Bit::Text("- 3 שלום hello")]), Some(true));
    assert_eq!(at(&[Bit::Text("see שלום")]), Some(false));
    assert_eq!(at(&[Bit::Text("(2) 🦉")]), None);
    // A mention, a link or code says nothing of what they're in, as
    // Signal's computer app has it too.
    assert_eq!(at(&[Bit::Whole, Bit::Text(" שלום")]), Some(true));
    assert_eq!(at(&[Bit::Code("let x"), Bit::Text(" שלום")]), Some(true));
    assert_eq!(at(&[Bit::Code("שלום")]), None);
}

/// A phrase of ours goes the way it's written, whoever's named first.
#[test]
fn a_name_turns_nothing_round() {
    assert_eq!(apart("Ada"), "Ada");
    let note = |name: &str| format!("{}: see you there", apart(name));
    assert_eq!(starts_right(&[Bit::Text(&note("נועה"))]), Some(false));
    assert_eq!(starts_right(&[Bit::Text("נועה: see you there")]), Some(true));
}

#[test]
fn words_and_marks_from_the_right() {
    // (Written here in the order they're read; `drawn` is from the left.)
    let t = |s| [Bit::Text(s)];
    assert_eq!(drawn(&t("אבג דהו"), true), "דהו אבג");
    assert_eq!(drawn(&t("אבג (2)"), true), "(2) אבג");
    assert_eq!(drawn(&t("אבג, דהו!"), true), "!דהו ,אבג");
    assert_eq!(drawn(&t("אבג?! (דהו)"), true), "(דהו) !?אבג");
    // In a line from the left the same words keep their order. A number
    // goes along with them, and its brackets with it; the line's own mark
    // is at its end.
    assert_eq!(drawn(&t("see אבג דהו (2)"), false), "see (2) דהו אבג");
    assert_eq!(drawn(&t("see אבג דהו (ok)"), false), "see דהו אבג (ok)");
    assert_eq!(drawn(&t("see אבג דהו!"), false), "see דהו אבג!");
    // As the two are written: the sign is before the number in Arabic.
    assert_eq!(drawn(&t("אבג 100%"), true), "100% אבג");
    assert_eq!(drawn(&t("مَرْحَبًا 100%"), true), "%100 مَرْحَبًا");
}

#[test]
fn what_is_a_run_of_its_own() {
    assert_eq!(drawn(&[Bit::Text("אבג "), Bit::Code("foo(3) bar()"), Bit::Text(" דהו")], true), "דהו foo(3) bar() אבג");
    assert_eq!(drawn(&[Bit::Text("אבג "), Bit::Whole, Bit::Text(", דהו "), Bit::Whole], true), "* דהו ,* אבג");
    assert_eq!(drawn(&[Bit::Text("see "), Bit::Whole, Bit::Text(" אבג "), Bit::Whole, Bit::Text(" דהו (ok)")], false), "see * דהו * אבג (ok)");
}

/// Where a row ends decides what stands on it, so each is put in order by
/// itself, and a space it ends in is at its end.
#[test]
fn a_line_over_several_rows() {
    let bits = [Bit::Text("one אבג דהו זחט two")];
    let l = line(&bits, false);
    let words: Vec<&str> = l.pieces.iter().map(|p| match bits[0] { Bit::Text(s) => &s[p.text.clone()], _ => "" }).collect();
    assert_eq!(words, ["one", " ", "אבג", " ", "דהו", " ", "זחט", " ", "two"]);
    assert_eq!(row(&bits, &l, 0..6), "one דהו אבג ");
    assert_eq!(row(&bits, &l, 6..9), "זחט two");
    let bits = [Bit::Text("אבג one two דהו")];
    let l = line(&bits, true);
    assert_eq!(row(&bits, &l, 0..4), " one אבג");
    assert_eq!(row(&bits, &l, 4..7), "דהו two");
}

#[test]
fn what_stays_together() {
    let goes_on = |bits: &[Bit]| line(bits, true).pieces.iter().map(|p| p.goes_on).collect::<Vec<_>>();
    // "(", "אבג", ")", ",", a space, "2"
    assert_eq!(goes_on(&[Bit::Text("(אבג), 2")]), [false, true, true, false, false]);
    // Bold for a part of a word.
    assert_eq!(goes_on(&[Bit::Text("אב"), Bit::Text("ג")]), [false, true]);
    // Emoji can be parted, and a word from one, but not its marks.
    assert_eq!(goes_on(&[Bit::Whole, Bit::Whole, Bit::Text("!"), Bit::Text(" ("), Bit::Whole, Bit::Text("אבג")]), [false, false, true, false, false, true, false]);
}

proptest::proptest! {
    /// Whatever's written, every character is drawn once, in any rows.
    #[test]
    fn nothing_is_lost(a in "[a-c א-ד(),.!0-9 \u{5b0}ا-ث\u{200f}\u{202e}\u{2067}\u{2069}]{0,24}", b in "[x-zש-ת() ]{0,8}", right: bool, at in 0usize..40) {
        let bits = [Bit::Text(&a), Bit::Whole, Bit::Code(&b), Bit::Text(&a)];
        let l = line(&bits, right);
        for (i, b) in bits.iter().enumerate() {
            if let Bit::Text(s) | Bit::Code(s) = b {
                let whole: String = l.pieces.iter().filter(|p| p.bit == i).map(|p| &s[p.text.clone()]).collect();
                proptest::prop_assert_eq!(&whole, s);
            }
        }
        let at = at.min(l.pieces.len());
        for row in [0..at, at..l.pieces.len()] {
            let mut on = l.from_left(row.clone());
            on.sort_unstable();
            proptest::prop_assert_eq!(on, row.collect::<Vec<_>>());
        }
    }
}
