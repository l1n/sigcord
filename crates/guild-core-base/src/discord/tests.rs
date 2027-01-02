use super::*;
use crate::emoji::Segment;
use crate::rich::{RangeKind, Span};
use proptest::prelude::*;

/// A post's blocks as text: a style's letter and brackets round its words,
/// what's in front of a block, and a link's address.
fn drawn(source: &str) -> String {
    let d = read(source, &[]);
    let run = |r: &Run| {
        let s = r.style;
        let marks = [(s.bold, 'b'), (s.italic, 'i'), (s.underline, 'u'), (s.strikethrough, 's'), (s.spoiler, 'h'), (s.monospace, 'c')];
        let marks: String = marks.into_iter().filter(|m| m.0).map(|m| m.1).collect();
        if marks.is_empty() { r.text.clone() } else { format!("{marks}{{{}}}", r.text) }
    };
    let block = |b: &Block| {
        let words: String = b
            .pieces
            .iter()
            .map(|p| match p {
                Piece::Run(r) => run(r),
                Piece::Link(l) if l.masked() => format!("<{}→{}>", l.words.iter().map(run).collect::<String>(), l.url),
                Piece::Link(l) => format!("<{}>", l.words.iter().map(run).collect::<String>()),
            })
            .collect();
        let kind = match b.kind {
            Kind::Text => String::new(),
            Kind::Heading(n) => format!("H{n} "),
            Kind::Small => "small ".into(),
            Kind::Code => "CODE ".into(),
        };
        let marker = match b.marker {
            None if b.depth > 0 => format!("{}+ ", b.depth),
            None => String::new(),
            Some(Marker::Bullet) => format!("{}• ", b.depth),
            Some(Marker::Number(n)) => format!("{}{n}. ", "›".repeat(b.depth.into())),
        };
        format!("{}{marker}{kind}{words}", if b.quote { "│ " } else { "" })
    };
    d.blocks.iter().map(block).collect::<Vec<_>>().join(" ⏎ ")
}

/// Discord's own rules: what's typed there, and what it shows.
#[test]
fn as_discord_shows_it() {
    let cases: &[(&str, &str)] = &[
        // Styles, in each other and side by side.
        ("**b** *i* _i_ __u__ ~~s~~ ||h|| `c`", "b{b} i{i} i{i} u{u} s{s} h{h} c{c}"),
        ("***both***", "bi{both}"),
        ("**bold *and italic***", "b{bold }bi{and italic}"),
        ("*italic **and bold***", "i{italic }bi{and bold}"),
        ("__*ui*__ __**ub**__ __***all***__", "iu{ui} bu{ub} biu{all}"),
        ("___ui___", "iu{ui}"),
        ("~~a **b ||c||**~~", "s{a }bs{b }bsh{c}"),
        ("**two\nlines**", "b{two\nlines}"),
        ("**a**b**c**", "b{a}bb{c}"),
        // What isn't a marker.
        ("2 * 3 = 6 and 2*3*4", "2 * 3 = 6 and 2i{3}4"),
        ("** not bold**", "b{ not bold}"),
        ("* not italic*x", "1• not italic*x"),
        ("a * b * c", "a * b * c"),
        ("**not closed", "**not closed"),
        ("snake_case_name and _under_scored", "snake_case_name and _under_scored"),
        ("****", "i{**}"),
        ("~single~ |bar| a || b", "~single~ |bar| a || b"),
        ("#tag #1 # no", "#tag #1 # no"),
        (">no space", ">no space"),
        ("-no space, 1.5 and -1", "-no space, 1.5 and -1"),
        ("100% sure. 2027.", "100% sure. 2027."),
        // Backslashes.
        ("\\*not\\* \\_it\\_ \\`x\\` \\||y||", "*not* _it_ `x` ||y||"),
        ("**a \\** b**", "b{a ** b}"),
        ("\\# no head", "# no head"),
        ("\\- no list\n\\> no quote\n1\\. none", "- no list\n> no quote\n1. none"),
        ("C:\\new\\ and \\\\", "C:\\new\\ and \\"),
        ("¯\\_(ツ)_/¯ and ¯\\\\\\_(ツ)_/¯", "¯\\_(ツ)_/¯ and ¯\\_(ツ)_/¯"),
        // Code: nothing in it is read.
        ("`**x** \\* <b> ||y||`", "c{**x** \\* <b> ||y||}"),
        ("``a ` b`` and `` ` ``", "c{a ` b} and c{`}"),
        ("`not closed", "`not closed"),
        ("``", "``"),
        ("```\nlet x = *p;\n```", "CODE c{let x = *p;}"),
        ("```rust\nfn main() {}\n```", "CODE c{fn main() {}}"),
        ("```one line```", "CODE c{one line}"),
        ("```\n# no head\n- no list\n> no quote\n```", "CODE c{# no head\n- no list\n> no quote}"),
        ("look: ```x``` there", "look:  ⏎ CODE c{x} ⏎  there"),
        ("before\n```\nx\n```\nafter", "before ⏎ CODE c{x} ⏎ after"),
        ("before\n\n```\nx\n\n  y\n```\n\nafter", "before\n ⏎ CODE c{x\n\n  y} ⏎ \nafter"),
        ("||```x```||", "CODE hc{x}"),
        ("```never closed", "```never closed"),
        // Headings and small text.
        ("# One\n## Two\n### Three\n#### Four", "H1 One ⏎ H2 Two ⏎ H3 Three ⏎ #### Four"),
        ("# **b** *i* `c`", "H1 b i{i} c{c}"),
        ("text\n# head\ntext", "text ⏎ H1 head ⏎ text"),
        ("text # not\n #not", "text # not\n #not"),
        ("-# small *i*\n-#not", "small small i{i} ⏎ -#not"),
        ("# \n#", "# \n#"),
        // Quotes.
        ("> a\n> b\nc", "│ a\nb ⏎ c"),
        ("> a\n\n> b", "│ a ⏎  ⏎ │ b"),
        (">>> a\n\nb\n# c", "│ a\n\nb ⏎ │ H1 c"),
        ("x\n> **a\n> b** c", "x ⏎ │ b{a\nb} c"),
        ("a > b\n > c", "a > b ⏎ │ c"),
        ("> # h\n> - a\n> ```\n> x\n> ```", "│ H1 h ⏎ │ 1• a ⏎ │ CODE c{x}"),
        ("> > a", "│ > a"),
        // Lists.
        ("- a\n- b", "1• a ⏎ 1• b"),
        ("* a\n  * b\n    * c\n* d", "1• a ⏎ 2• b ⏎ 3• c ⏎ 1• d"),
        ("1. a\n1. b\n5. c", "›1. a ⏎ ›2. b ⏎ ›3. c"),
        ("3. a\n4. b", "›3. a ⏎ ›4. b"),
        ("1. a\n   - x\n   - y\n2. b", "›1. a ⏎ 2• x ⏎ 2• y ⏎ ›2. b"),
        ("- a\n  more\nnot", "1• a\nmore ⏎ not"),
        ("- **a\n- b**", "1• **a ⏎ 1• b**"),
        ("x\n- a\n\n- b", "x ⏎ 1• a ⏎  ⏎ 1• b"),
        ("- ", "-"),
        ("**1. First** is", "b{1. First} is"),
        ("- # h\n- `c`", "1• H1 h ⏎ 1• c{c}"),
        // Links.
        ("see https://a.org/x. And <https://b.org>!", "see <https://a.org/x>. And <https://b.org>!"),
        ("**https://a.org** (https://a.org/b_c_d)", "<b{https://a.org}> (<https://a.org/b_c_d>)"),
        ("[words](https://a.org)", "<words→https://a.org>"),
        ("[words](<https://a.org/x>) [w](https://a.org \"title\")", "<words→https://a.org/x> <w→https://a.org>"),
        ("[a **b** c](https://a.org/Owl_(bird))", "<a b{b} c→https://a.org/Owl_(bird)>"),
        ("**[a](https://a.org)** [b]", "<b{a}→https://a.org> [b]"),
        ("[a [b] c](https://a.org)", "<a [b] c→https://a.org>"),
        ("[https://a.org](https://a.org)", "<https://a.org>"),
        ("[a](javascript:alert(1)) [b](/x) [c](https://) [ ](https://a.org)", "[a](javascript:alert(1)) [b](/x) [c](https://) [ ](<https://a.org>)"),
        ("<t:1767225600:R> <#12> <@34> <b> <javascript:x>", "<t:1767225600:R> <#12> <@34> <b> <javascript:x>"),
        ("foohttps://a.org `https://b.org`", "foohttps://a.org c{https://b.org}"),
        // An emoji's name isn't markers.
        (":a_b: and :c_d: _x :e_f:_", ":a_b: and :c_d: _x :e_f:_"),
        (":pepe_: :_pog: **:x_y:**", ":pepe_: :_pog: b{:x_y:}"),
    ];
    for (typed, shown) in cases {
        assert_eq!(drawn(typed), *shown, "{typed:?}");
    }
}

/// The lines of the screenshot that started this.
#[test]
fn the_three_lines_people_saw() {
    let line = "-# [link](https://fixupx.com/a/status/1) · react to the [original post](<https://discord.com/channels/1/2/3>) · ✖️ here drops this preview";
    assert_eq!(drawn(line), "small <link→https://fixupx.com/a/status/1> · react to the <original post→https://discord.com/channels/1/2/3> · ✖️ here drops this preview");
    let line = "@__somebody__ in **#general-chaos** (Some Server) at 2027-01-01 06:05 UTC:\n>>> At last, we have invented the 2027, from the cautionary tale *AI 2027*.";
    assert_eq!(drawn(line), "@u{somebody} in b{#general-chaos} (Some Server) at 2027-01-01 06:05 UTC: ⏎ │ At last, we have invented the 2027, from the cautionary tale i{AI 2027}.");
}

/// What a quote or a forwarded post has: Signal's styles, no marker.
#[test]
fn as_signal_can_say_it() {
    let is = |source: &str, text: &str| assert_eq!(shown(&read(source, &[])).0, text, "{source:?}");
    is("hello, 2 * 3 is 6: https://a.org", "hello, 2 * 3 is 6: https://a.org");
    is("1. one\n2. two", "1. one\n2. two");
    is("<https://a.org>", "https://a.org");
    is("**bold** and *italic*", "bold and italic");
    is("- a\n- b\n  - c\n    more", "• a\n• b\n  • c\n    more");
    is("> a\n> b\nc", "▎ a\n▎ b\nc");
    is("```rust\nlet a;\nlet b;\n```", "let a;\nlet b;");
    is("# Head\n-# small", "Head\nsmall");
    is("[words](https://a.org)", "words (https://a.org)");
    is("\\*\\*as typed\\*\\*", "**as typed**");
    let on = |start, length, kind| BodyRange { start, length, kind };
    let (_, ranges) = shown(&read("🦉 # no\n# 🦉 **head**\n> ||hid *den*||", &[]));
    assert_eq!(ranges, [on(8, 7, RangeKind::Bold), on(18, 7, RangeKind::Spoiler), on(22, 3, RangeKind::Italic)]);
    // Hidden with its words, a link's address too.
    let (text, ranges) = shown(&read("||[a](https://a.org)||", &[]));
    assert_eq!((text.as_str(), ranges), ("a (https://a.org)", vec![on(0, 17, RangeKind::Spoiler)]));
}

#[test]
fn what_the_apps_draw() {
    let d = read("# Night *owls*\n- one 🦉\n  - [two](https://a.org) @everyone `@everyone`\n> שלום\n[signal.org](https://evil.example/x)", &[]);
    let l = look(&d, None, &mut |t| t.match_indices("@everyone").map(|(i, w)| (i..i + w.len(), 0)).collect());
    assert_eq!(l.body, "Night owls\n• one 🦉\n  ◦ two @everyone @everyone\nשלום\nsignal.org (evil.example)");
    let text: String = l.spans.iter().map(|s| match &s.segment { Segment::Emoji { text, .. } => text.as_str(), _ => s.text() }).collect();
    assert_eq!(text, l.body, "the spans are the body");
    let of = |b: &TextBlock| (b.shape, b.quote, b.depth, b.marker.clone(), l.spans[b.from..b.to].iter().map(Span::text).collect::<String>());
    let all: Vec<_> = l.blocks.iter().map(of).collect();
    assert_eq!(all, [
        (Shape::H1, false, 0, "".into(), "Night owls".into()),
        (Shape::Text, false, 1, "•".into(), "one ".into()),
        (Shape::Text, false, 2, "◦".into(), "two @everyone @everyone".into()),
        (Shape::Text, true, 0, "".into(), "שלום".into()),
        (Shape::Text, false, 0, "".into(), "signal.org (evil.example)".into()),
    ]);
    assert_eq!(l.blocks.iter().map(|b| b.right_to_left.clone()).collect::<Vec<_>>(), [vec![], vec![], vec![], vec![true], vec![]]);
    assert_eq!(l.spans.iter().filter(|s| s.group.is_some()).count(), 1, "nobody's mentioned in code");
    assert!(l.spans.iter().filter(|s| s.link.is_some()).all(|s| s.masked), "{:?}", l.spans);
    // Words alone have no blocks.
    assert!(look(&read("just **words**", &[]), None, &mut |_| vec![]).blocks.is_empty());
}

/// Nothing a Discord user can write takes long, however it's nested: 4,000
/// characters of each, in what even this unoptimized build does at once.
#[test]
fn nothing_takes_long() {
    let pieces = [
        "*", "**", "***", "_", "__", "~~", "||", "`", "``", "```", "[", "]", "[a](", "[](", "[a](http://(", "<", "<h", "\\", "> ", ">>> ", "- ", " - ", "1. ", "# ", "-# ", ":", ":a_:", "http://", "http://a)", "(",
        "**a *b __c ", "*a **b ", "_a __b ", "||a ~~b ", "`a``b", "```a\n", "> - **", "- a\n ", "**a\n> ", "[*a*](http://a) ", " (http://a)", "•  ", "• a\n", "🦉*", "é_", "\n", " \n",
    ];
    let start = std::time::Instant::now();
    let mut slowest = (std::time::Duration::ZERO, "");
    for p in pieces {
        for end in ["", "x", "**", "```", "](http://a)", ")", ">"] {
            let typed: String = p.chars().cycle().take(4000).chain(end.chars()).collect();
            let at = std::time::Instant::now();
            let d = read(&typed, &[]);
            look(&d, None, &mut |_| vec![]);
            let (text, ranges) = shown(&d);
            read(&text, &ranges);
            slowest = slowest.max((at.elapsed(), p));
        }
    }
    println!("slowest: {slowest:?}, all in {:?}", start.elapsed());
    assert!(slowest.0 < std::time::Duration::from_secs(2), "{slowest:?}");
}

/// Posts of what means something, thrown together.
fn post() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        8 => prop::sample::select(vec!["a", "b c", "word", "🦉", "é", "שלום", " ", "  ", "\n", "\n\n", "1", ".", ":x_y:"]),
        8 => prop::sample::select(vec!["*", "**", "***", "_", "__", "~~", "||", "`", "``", "```", "\\", "[", "](https://a.org/b)", "](<https://a.org>)", " <https://c.org> ", "https://d.org/e_f", ")", "(", ">", "<"]),
        4 => prop::sample::select(vec!["\n> ", "\n>>> ", "\n- ", "\n  - ", "\n1. ", "\n# ", "\n### ", "\n-# ", "\n```\n", "\n  ", "• ", "\n• ", " (https://a.org)"]),
    ];
    prop::collection::vec(piece, 0..24).prop_map(|p| p.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(6000))]

    /// What's quoted or passed on is read as it is: the same words in the
    /// same styles, whatever was typed.
    #[test]
    fn what_is_passed_on_stays_so(typed in post()) {
        let (text, ranges) = shown(&read(&typed, &[]));
        let units = text.encode_utf16().count() as u32;
        prop_assert!(ranges.iter().all(|r| r.length > 0 && r.start + r.length <= units), "{:?}", typed);
        if !ranges.is_empty() {
            prop_assert_eq!(shown(&read(&text, &ranges)), (text, ranges), "{:?}", typed);
        }
    }

    /// Anyone could send a text with any styles on it.
    #[test]
    fn any_styles_are_read(text in post(), on in prop::collection::vec((0u32..60, 0u32..u32::MAX), 0..4)) {
        let ranges: Vec<BodyRange> = on.into_iter().map(|(start, length)| BodyRange { start, length, kind: RangeKind::Bold }).collect();
        look(&read(&text, &ranges), None, &mut |_| vec![]);
    }

    /// The spans are the body, and each block's are in them, in order.
    #[test]
    fn blocks_are_of_the_spans(typed in post()) {
        let d = read(&typed, &[]);
        let l = look(&d, None, &mut |_| vec![]);
        let text: String = l.spans.iter().map(|s| match &s.segment { Segment::Emoji { text, .. } => text.as_str(), _ => s.text() }).collect();
        prop_assert_eq!(&text, &l.body);
        let mut at = 0;
        for b in &l.blocks {
            prop_assert!(at <= b.from && b.from <= b.to && b.to <= l.spans.len());
            at = b.to;
        }
    }
}
