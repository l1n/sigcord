use super::super::palette::{self, COLORS, WALLPAPERS};
use super::super::deep::along;
use super::super::skin::over;
use super::*;

/// The themes the apps have, out of the phone's own file (the desktop's
/// tests hold the two equal).
pub(crate) fn themes() -> Vec<(String, Theme)> {
    let dart = include_str!("../../../../mobile/app/lib/theme.dart");
    let out: Vec<_> = dart
        .split("= SigPalette(")
        .skip(1)
        .map(|b| {
            let b = &b[..b.find(");").unwrap()];
            let c = |name: &str| {
                let at = b.find(&format!(" {name}: Color(0xFF")).unwrap_or_else(|| panic!("{name}")) + name.len() + 13;
                u32::from_str_radix(&b[at..at + 6], 16).unwrap()
            };
            let id = b.split('\'').nth(1).unwrap().to_string();
            let t = Theme {
                dark: b.contains("dark: true"),
                high: false,
                chat: c("chat"),
                hover: c("hover"),
                mention_bar: c("mentionBar"),
                accent: c("accent"),
                text: c("text"),
                text_strong: c("header"),
                muted: c("muted"),
                faint: c("faint"),
                link: c("link"),
                mention_text: c("mentionText"),
                danger_text: c("dangerText"),
                green: c("green"),
                warning: c("warning"),
                unread: c("unread"),
                border: c("divider"),
                spoiler: c("spoiler"),
            };
            (id, t)
        })
        .collect();
    assert_eq!(out.len(), 6, "every theme");
    out
}

/// Every wallpaper there is, and some photos that are hard to write on.
fn papers() -> Vec<(String, WornPaper)> {
    let mut out: Vec<_> = WALLPAPERS.iter().map(|(p, _)| (p.id.to_string(), WornPaper::Colors(p.ramp))).collect();
    let photo = |name: &str, lo: u32, hi: u32| {
        let mean = mix(lo, hi, 0.5);
        (format!("photo: {name}"), WornPaper::Photo { id: name.into(), blur: false, reach: Reach { lo, hi, mean }, tint: mean })
    };
    out.extend([
        photo("black", 0x000000, 0x000000),
        photo("white", 0xffffff, 0xffffff),
        photo("grey", 0x808080, 0x808080),
        photo("noise", 0x000000, 0xffffff),
        photo("red and blue", 0x000000, 0xff00ff),
        photo("a sunset", 0x140a05, 0xffd070),
        photo("fog", 0xb0b4b8, 0xe8ecf0),
    ]);
    out
}

/// Every colour a spot on it may be, as it's painted.
fn spots(p: &WornPaper, painted: &Paper) -> Vec<u32> {
    let (reach, depth, scrim) = match (p, painted) {
        (_, Paper::Colors { ramp }) => return along(*ramp).collect(),
        (WornPaper::Photo { reach, .. }, Paper::Photo { depth, scrim, .. }) => (reach, depth, scrim),
        _ => panic!("another kind"),
    };
    // Each channel at its least, its most and between.
    let (lo, hi) = (channels(reach.lo), channels(reach.hi));
    let corner = |i: i32| {
        let at = [i / 9, i / 3 % 3, i % 3];
        packed([0, 1, 2].map(|c| lo[c] + (hi[c] - lo[c]) * at[c] / 2))
    };
    match depth {
        // What a copy may have in it (photo.rs's tests hold it to that):
        // no more than so bright, in any colour.
        Some(d) => (0..27).map(corner).chain([0xff8000, 0x80ff00, 0x00ff80, 0x0080ff, 0x8000ff, 0xff0080, 0xffc0a0, 0x203040]).map(|c| super::super::deep::deep(c, *d)).collect(),
        None => (0..27).map(|i| over(*scrim, corner(i))).collect(),
    }
}

fn worn(paper: &WornPaper, color: Option<Ramp>, dim: bool) -> Worn {
    Worn { color, paper: Some(paper.clone()), dim }
}

/// Everything that lies on a wallpaper, beside it and on the cards over it,
/// in every theme, all along a gradient; and on a message that's hovered,
/// jumped to or mentions us, on a card in it, on a reaction, in the
/// composer.
#[test]
fn words_are_readable_everywhere_on_every_wallpaper() {
    // The worst of each kind.
    let mut fail = std::collections::BTreeMap::<String, (f64, String)>::new();
    for (theme, base) in themes() {
        for high in [false, true] {
            let t = Theme { high, ..base };
            let (words, marks, body) = if high { HIGH } else { (WORDS, MARKS, BODY) };
            for (name, paper) in papers() {
                for dim in [false, true] {
                    let l = look(&worn(&paper, None, dim), &t);
                    let (i, skin) = (l.inks.unwrap(), l.skin.unwrap());
                    assert_eq!(skin.card.is_none(), dim, "{name}: on cards, or not");
                    let spots = spots(&paper, l.paper.as_ref().unwrap());
                    // Where a message's own text lies.
                    let under: Vec<u32> = spots.iter().map(|s| skin.card.map_or(*s, |c| over(c, *s))).chain([skin.beside.chat & 0xffffff]).collect();
                    let washes = [(t.mention_bar, 0.1), (t.mention_bar, 0.15), (t.accent, 0.2), (t.accent, 0.25)];
                    let on = skin.grounds(&spots, &washes);
                    // Roles may have any colour at all: the worst are the
                    // theme's own.
                    let roles = [0x000001, 0xffffff, 0x00ff00, 0x0000ff, 0x808080, t.chat].map(|c| readable(c, l.ground.unwrap()));
                    let mut need = |what: &str, ink: u32, on: u32, min: f64| {
                        let c = contrast(ink, on);
                        if c < min {
                            let was = fail.entry(format!("{theme}, {name}, dim {dim}, high {high}: {what}")).or_insert((99.0, String::new()));
                            if c < was.0 {
                                *was = (c, format!("{ink:06x} on {on:06x}: {c:.3} of {min}"));
                            }
                        }
                    };
                    for on in under {
                        need("text", i.text, on, body);
                        need("text_strong", i.text_strong, on, body);
                    }
                    for on in skin.grounds(&spots, &[(t.accent, 0.3), (t.accent, PILL)]) {
                        // White is as light as it gets, on the theme's own accent.
                        need("mention_text", i.mention_text, on, words.min(contrast(if t.dark { 0xffffff } else { 0 }, on)));
                    }
                    for on in on {
                        for (what, ink) in [("text", i.text), ("muted", i.muted), ("faint", i.faint), ("link", i.link), ("danger_text", i.danger_text), ("green", i.green), ("warning", i.warning)] {
                            need(what, ink, on, words);
                        }
                        roles.iter().for_each(|r| need("a role", *r, on, words));
                        need("mention_text", i.mention_text, on, words);
                        need("unread", i.unread, on, marks);
                        need("a service's mark", mark_ink(0x5865f2, l.ground.unwrap()), on, marks);
                        need("line", i.line, on, marks);
                        need("spoiler", i.spoiler, on, marks);
                    }
                }
            }
        }
    }
    let some: Vec<String> = fail.iter().take(40).map(|(k, v)| format!("{k} {}", v.1)).collect();
    assert!(fail.is_empty(), "{} of them, such as\n{}", fail.len(), some.join("\n"));
}

/// Discord's logo where there's no wallpaper: blurple, or near it, and it
/// stands out on a message that's hovered, jumped to or mentions us.
#[test]
fn a_services_mark_stands_out_in_every_theme() {
    for (theme, base) in themes() {
        for (high, least) in [(false, MARKS), (true, HIGH.1)] {
            let t = Theme { high, ..base };
            let ink = mark_ink(0x5865f2, plain_ground(&t));
            for on in [t.chat, t.hover, mix(t.chat, t.mention_bar, 0.15), mix(t.chat, t.accent, 0.2)] {
                assert!(contrast(ink, on) >= least, "{theme}, high {high}: {ink:06x} on {on:06x}");
            }
            assert!((Lch::of(ink).h - Lch::of(0x5865f2).h).abs() < 3.0, "{theme}: {ink:06x} is still blurple");
        }
    }
}

/// Without a wallpaper it's all as it was before there were tints: the
/// file is what core said then.
#[test]
fn without_a_wallpaper_nothing_changed() {
    let mut lines = 0;
    for (theme, base) in themes() {
        for (word, high) in [("plain", false), ("high", true)] {
            let was = include_str!("plain_looks.txt").lines().find_map(|l| l.strip_prefix(&format!("{theme} {word} "))).unwrap();
            let t = Theme { high, ..base };
            let now: Vec<String> = COLORS
                .iter()
                .map(|c| {
                    let l = look(&Worn { color: Some(c.ramp), paper: None, dim: true }, &t);
                    let m = l.mine.unwrap();
                    assert_eq!(Look { mine: None, ..l }, Look::default());
                    format!("{:06x},{:06x},{:06x}", m.name, m.send.from, m.send.to)
                })
                .collect();
            assert_eq!(now.join(" "), was, "{theme} {word}");
            lines += 1;
        }
    }
    assert_eq!(lines, include_str!("plain_looks.txt").lines().count());
}

/// Our name and the Send button, in every colour, with and without a
/// wallpaper.
#[test]
fn our_colour_is_readable_and_so_is_whats_on_it() {
    for (theme, t) in themes() {
        for c in COLORS {
            for (paper, dim) in [(None, true), (Some(WornPaper::Colors(palette::wallpaper("sky").unwrap().ramp)), true), (Some(papers().pop().unwrap().1), true), (Some(papers().pop().unwrap().1), false)] {
                let l = look(&Worn { color: Some(c.ramp), paper: paper.clone(), dim }, &t);
                let m = l.mine.unwrap();
                let on = match (&paper, &l.skin) {
                    (Some(p), Some(skin)) => skin.grounds(&spots(p, l.paper.as_ref().unwrap()), &[]),
                    _ => vec![t.chat, t.hover],
                };
                for on in on {
                    assert!(contrast(m.name, on) >= WORDS, "{theme} {}: {:06x} on {on:06x}", c.id, m.name);
                }
                for end in [m.send.from, m.send.to] {
                    assert!(contrast(0xffffff, end) >= MARKS, "{theme} {}: white on {end:06x}", c.id);
                }
                assert_eq!(l.ground.is_some(), paper.is_some());
            }
        }
    }
}

/// With nothing chosen it's the theme's; and a colour alone changes no
/// other ink.
#[test]
fn nothing_chosen_changes_nothing() {
    let t = themes()[2].1;
    assert_eq!(look(&Worn::default(), &t), Look::default());
    let l = look(&Worn { color: Some(Ramp::solid(0xCF163E)), ..Worn::default() }, &t);
    assert!(l.paper.is_none() && l.inks.is_none() && l.mine.is_some());
}

/// The switch, off: the wallpaper is as it is, a touch darker in a dark
/// theme, and more of a dark one shows through the cards.
#[test]
fn off_it_is_as_it_is() {
    let of = |theme: usize, id: &str| match look(&worn(&WornPaper::Colors(palette::wallpaper(id).unwrap().ramp), None, false), &themes()[theme].1) {
        Look { paper: Some(Paper::Colors { ramp }), skin: Some(s), .. } => (ramp, s.card.unwrap() >> 24),
        l => panic!("{l:?}"),
    };
    let was = |id: &str| palette::wallpaper(id).unwrap().ramp;
    assert_eq!(of(0, "sunset").0, was("sunset"));
    assert_eq!(of(2, "sunset").0, was("sunset").map(|c| mix(c, 0, DIM)));
    assert!(of(2, "noir").1 <= of(2, "sky").1 && of(0, "sky").1 <= of(0, "noir").1);
    // A card is seen through, always.
    for (id, _) in papers().iter().filter(|(id, _)| !id.starts_with("photo")) {
        assert!(of(0, id).1 < 0xf8 && of(2, id).1 < 0xf8, "{id}: {:x} {:x}", of(0, id).1, of(2, id).1);
    }
}

/// What's round a wallpaper has its hue; round a grey one it's grey.
#[test]
fn everything_round_it_is_a_tint_of_it() {
    let around = |id: &str| look(&worn(&WornPaper::Colors(palette::wallpaper(id).unwrap().ramp), None, true), &themes()[2].1).skin.unwrap().beside.sidebar & 0xffffff;
    for id in ["aqua", "sunset", "navy", "rainforest"] {
        let (of, on) = (Lch::of(palette::wallpaper(id).unwrap().ramp.to), Lch::of(around(id)));
        assert!((of.h - on.h).abs() < 12.0 && on.c > 0.02, "{id}: {of:?} {on:?}");
    }
    assert_eq!(super::super::skin::skin(&themes()[2].1, 0x808080, (&[0x404040], 0x404040), false, &[], (BODY, WORDS)).beside.sidebar >> 8 & 0xff, super::super::skin::skin(&themes()[2].1, 0x808080, (&[0x404040], 0x404040), false, &[], (BODY, WORDS)).beside.sidebar & 0xff);
}

#[test]
fn an_ink_that_reads_already_is_left_alone() {
    let g = Ground { worst: 0x202020, dark: true, high: false };
    assert_eq!(readable(0xffffff, g), 0xffffff);
    assert_eq!(readable(0x76aff6, g), 0x76aff6);
    // Dark blue on a dark ground: lighter, still blue, and just enough.
    let blue = readable(0x0000c0, g);
    assert!(blue & 0xff > (blue >> 16 & 0xff) + 40, "{blue:06x}");
    assert!((WORDS..WORDS + 0.2).contains(&contrast(blue, g.worst)));
    // A black ink in a dark theme goes to the light side, not the near one.
    assert!(luminance(readable(0, Ground { worst: 0x909090, ..g })) > luminance(0x909090));
    let day = Ground { worst: 0xd0d0d0, dark: false, high: false };
    assert!(luminance(readable(0xffff00, day)) < luminance(0xd0d0d0));
}
