use super::*;
use crate::emoji::Segment;
use crate::rich::{RangeKind, Span, Style};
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

/// What's typed on Signal (our markers say the styles), as a bridge posts it.
fn there(typed: &str) -> String {
    let (body, ranges) = crate::rich::compose(typed);
    posted(&body, &ranges)
}

fn in_posts(body: &str, ranges: &[BodyRange], most: usize) -> Vec<String> {
    written(body, ranges, &|_| "Ada".into(), &|n| (n == "snowy_owl").then(|| "<:snowy_owl:12>".into()), most)
}

fn posted(body: &str, ranges: &[BodyRange]) -> String {
    let posts = in_posts(body, ranges, 2000);
    assert!(posts.len() < 2, "{posts:?}");
    posts.concat()
}

#[test]
fn what_goes_to_discord() {
    for (typed, post) in [
        // As it stands.
        ("see you there", "see you there"),
        ("**b** *i* ~~s~~ ||h|| `c`", "**b** *i* ~~s~~ ||h|| `c`"),
        ("***both*** and **bold *and italic***", "***both*** and **bold *and italic***"),
        ("||**the** butler||, sorry", "||**the** butler||, sorry"),
        ("**two\nlines**", "**two\nlines**"),
        ("```\nlet x = *p;\nlet y;\n```", "```\nlet x = *p;\nlet y;\n```"),
        // What would turn into something.
        ("\\*\\*as typed\\*\\*", "\\*\\*as typed\\*\\*"),
        ("# no head", "\\# no head"),
        ("- a\n- b", "\\- a\n\\- b"),
        ("> no quote\n1. a\n1. b", "\\> no quote\n1\\. a\n1\\. b"),
        ("[words](https://a.org)", "\\[words](https://a.org)"),
        (":smile: :a_b: at 10:30:45", "\\:smile: \\:a_b: at 10:30:45"),
        // Ours are theirs; not in code.
        (":snowy_owl: **:snowy_owl:** `:snowy_owl:`", "<:snowy_owl:12> **<:snowy_owl:12>** `:snowy_owl:`"),
        // Links stay whole.
        ("https://a.org/b_c_d, and **https://a.org/b_c_d**", "https://a.org/b_c_d, and **https://a.org/b_c_d**"),
    ] {
        assert_eq!(there(typed), post, "{typed:?}");
    }
    for plain in ["2 * 3 = 6, snake_case_name, a || b, C:\\new", "¯\\_(ツ)_/¯", "1.5 or -1", "a > b #c"] {
        assert_eq!(posted(plain, &[]), plain);
    }
    // A space isn't slanted, and would be in the way.
    assert_eq!(posted("a b c", &[BodyRange { start: 1, length: 3, kind: RangeKind::Italic }]), "a *b* c");
    // Discord's own markup, typed by hand, is what it says.
    assert_eq!(posted("<@12> <#3> <:x:1> <t:5:R> a<b", &[]), "\\<@12> \\<#3> \\<\\:x:1> \\<t:5:R> a<b");
}

/// Each post has its own markers, and ends where a line or a word does.
#[test]
fn a_long_text_is_several_posts() {
    let (body, ranges) = crate::rich::compose("||one two three four|| five");
    assert_eq!(in_posts(&body, &ranges, 16), ["||one two||", "||three four||", "five"]);
    let (body, ranges) = crate::rich::compose("```\nlet a;\nlet b;\nlet c;\n```");
    assert_eq!(in_posts(&body, &ranges, 24), ["```\nlet a;\nlet b;\n```", "`let c;`"]);
    assert_eq!(in_posts(&"界".repeat(50), &[], 20).iter().map(|p| p.chars().count()).collect::<Vec<_>>(), [20, 20, 10]);
    assert_eq!(in_posts("\ta\n\tb", &[BodyRange { start: 0, length: 5, kind: RangeKind::Monospace }], 24), ["```\n    a\n    b\n```"]);
    assert!(in_posts("", &[], 20).is_empty() && in_posts(" \n ", &[], 20).is_empty());
}

#[test]
fn nobody_is_called() {
    assert_eq!(posted("@everyone and @here, all@heretics", &[]), "@\u{200b}everyone and @\u{200b}here, all@\u{200b}heretics");
}

/// A letter as anybody sees it: of a space, only that it's one.
fn letters(text: &str, ranges: &[BodyRange]) -> Vec<(char, Style)> {
    let mut out: Vec<(char, Style)> = vec![];
    for (c, style) in rich::styled(text, ranges, &|_| "Ada".into()).iter().flat_map(|(t, s)| t.chars().map(|c| (c, *s))).filter(|l| l.0 != '\u{200b}') {
        // (A hidden link has no bar in it.)
        if c == 'C' && out.iter().rev().map(|l| l.0).take(2).eq(['7', '%']) {
            out.truncate(out.len() - 2);
            out.push(('|', style));
            continue;
        }
        match (c.is_whitespace(), out.last()) {
            (false, _) => out.push((c, style)),
            (true, None) => {}
            (true, Some((' ', _))) => {}
            (true, _) => out.push((' ', Style::default())),
        }
    }
    while out.last().is_some_and(|l| l.0 == ' ') {
        out.pop();
    }
    out
}

fn kind() -> impl Strategy<Value = RangeKind> {
    prop::sample::select(vec![RangeKind::Bold, RangeKind::Italic, RangeKind::Strikethrough, RangeKind::Spoiler, RangeKind::Monospace])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10000))]

    /// There and back: whatever is typed here, in whatever styles, Discord
    /// shows the same words, hides the same of them, and has the styles.
    #[test]
    fn there_and_back(text in post(), on in prop::collection::vec((0u32..50, 1u32..20, kind()), 0..5)) {
        let ranges: Vec<BodyRange> = on.into_iter().map(|(start, length, kind)| BodyRange { start, length, kind }).collect();
        let was = letters(&text, &ranges);
        let post = posted(&text, &ranges);
        let (back, on) = shown(&read(&post.replace("<:snowy_owl:12>", ":snowy_owl:"), &[]));
        let is = letters(&back, &on);
        let of = |l: &[(char, Style)]| l.iter().map(|l| l.0).collect::<String>();
        prop_assert_eq!(of(&is), of(&was), "{:?}", post);
        for (i, (is, was)) in is.iter().zip(&was).enumerate() {
            prop_assert!(is.1.spoiler || !was.1.spoiler, "{} of {:?}", i, post);
            // A link is hidden if any of it is. Code may have to be words,
            // and has no marker in it that would end what it's in; nor has
            // a link.
            if !was.1.monospace && !text.contains("http") {
                prop_assert_eq!(is.1, was.1, "{} of {:?}", i, post);
            }
        }
    }

    /// The same in several posts, wherever they're cut.
    #[test]
    fn there_and_back_in_posts(text in post(), on in prop::collection::vec((0u32..50, 1u32..40, kind()), 0..4), most in 40usize..60) {
        let ranges: Vec<BodyRange> = on.into_iter().map(|(start, length, kind)| BodyRange { start, length, kind }).collect();
        let posts = in_posts(&text, &ranges, most);
        let mut is = vec![];
        for p in &posts {
            prop_assert!(p.chars().count() <= most, "{:?}", p);
            let (back, on) = shown(&read(&p.replace("<:snowy_owl:12>", ":snowy_owl:"), &[]));
            is.extend(letters(&back, &on).into_iter().filter(|l| l.0 != ' '));
        }
        let was: Vec<(char, Style)> = letters(&text, &ranges).into_iter().filter(|l| l.0 != ' ').collect();
        let of = |l: &[(char, Style)]| l.iter().map(|l| l.0).collect::<String>();
        prop_assert_eq!(of(&is), of(&was), "{:?}", posts);
        prop_assert!(is.iter().zip(&was).all(|(is, was)| is.1.spoiler || !was.1.spoiler), "{:?}", posts);
    }
}
