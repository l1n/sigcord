use super::super::palette::{self, COLORS, WALLPAPERS};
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
                danger_text: c("dangerText"),
                green: c("green"),
                warning: c("warning"),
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
    let photo = |name: &str, lo: u32, hi: u32| (format!("photo: {name}"), WornPaper::Photo { id: name.into(), blur: false, reach: Reach { lo, hi, mean: mix(lo, hi, 0.5) } });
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
    match (p, painted) {
        (_, Paper::Colors { ramp }) => (0..=64).map(|i| mix(ramp.from, ramp.to, i as f64 / 64.0)).collect(),
        (WornPaper::Photo { reach, .. }, Paper::Photo { scrim, .. }) => {
            let share = (scrim >> 24) as f64 / 255.0;
            let (lo, hi) = (channels(reach.lo), channels(reach.hi));
            let mut out = vec![];
            // Each channel at its least, its most and between.
            for i in 0..27 {
                let at = [i / 9, i / 3 % 3, i % 3];
                out.push(mix(packed([0, 1, 2].map(|c| lo[c] + (hi[c] - lo[c]) * at[c] / 2)), scrim & 0xffffff, share));
            }
            out
        }
        _ => panic!("another kind"),
    }
}

fn worn(paper: &WornPaper, color: Option<Ramp>, dim: bool) -> Worn {
    Worn { color, paper: Some(paper.clone()), dim }
}

/// Everything that lies on a wallpaper, in every theme, at its worst spot;
/// and on a message that's hovered, jumped to or mentions us.
#[test]
fn words_are_readable_everywhere_on_every_wallpaper() {
    let mut fail = vec![];
    for (theme, base) in themes() {
        for high in [false, true] {
            let t = Theme { high, ..base };
            let (words, marks, body) = if high { HIGH } else { (WORDS, MARKS, BODY) };
            for (name, paper) in papers() {
                for dim in [false, true] {
                    let l = look(&worn(&paper, None, dim), &t);
                    let i = l.inks.unwrap();
                    let on_paper = spots(&paper, l.paper.as_ref().unwrap());
                    let washes = [t.chat, t.hover, mix(t.chat, t.mention_bar, 0x1a as f64 / 255.0), mix(t.chat, t.mention_bar, 0x24 as f64 / 255.0), mix(t.chat, t.accent, 0.2)];
                    // Roles may have any colour at all: the worst are the
                    // theme's own.
                    let roles = [0x000001, 0xffffff, 0x00ff00, 0x0000ff, 0x808080, t.chat].map(|c| readable(c, l.ground.unwrap()));
                    let mut need = |what: &str, ink: u32, on: u32, min: f64| {
                        let c = contrast(ink, on);
                        if c < min {
                            fail.push(format!("{theme}, {name}, dim {dim}, high {high}: {what} {ink:06x} on {on:06x}: {c:.2}"));
                        }
                    };
                    for (k, on) in on_paper.iter().chain(&washes).copied().enumerate() {
                        if k < on_paper.len() {
                            need("text", i.text, on, body);
                            need("text_strong", i.text_strong, on, body);
                        }
                        for (what, ink) in [("text", i.text), ("muted", i.muted), ("faint", i.faint), ("link", i.link), ("danger_text", i.danger_text), ("green", i.green), ("warning", i.warning)] {
                            need(what, ink, on, words);
                        }
                        roles.iter().for_each(|r| need("a role", *r, on, words));
                        need("line", i.line, on, marks);
                        need("spoiler", i.spoiler, on, marks);
                    }
                }
            }
        }
    }
    assert!(fail.is_empty(), "{} of them, such as\n{}", fail.len(), fail[..fail.len().min(12)].join("\n"));
}

/// Our name and the Send button, in every colour, with and without a
/// wallpaper.
#[test]
fn our_colour_is_readable_and_so_is_whats_on_it() {
    for (theme, t) in themes() {
        for c in COLORS {
            for paper in [None, Some(WornPaper::Colors(palette::wallpaper("sky").unwrap().ramp)), Some(papers().pop().unwrap().1)] {
                let l = look(&Worn { color: Some(c.ramp), paper: paper.clone(), dim: true }, &t);
                let m = l.mine.unwrap();
                let mut on = vec![t.chat, t.hover];
                if let Some(p) = &paper {
                    on.extend(spots(p, l.paper.as_ref().unwrap()));
                }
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

/// No more of it is hidden than has to be: a wallpaper that's dark enough
/// already is as Signal's is, in a dark theme.
#[test]
fn only_as_much_is_hidden_as_text_needs() {
    let t = themes().into_iter().find(|(id, _)| id == "dark").unwrap().1;
    let shown = |id: &str, dim| match look(&worn(&WornPaper::Colors(palette::wallpaper(id).unwrap().ramp), None, dim), &t).paper {
        Some(Paper::Colors { ramp }) => ramp,
        p => panic!("{p:?}"),
    };
    assert_eq!(shown("navy", false), Ramp::solid(0x403B91));
    // Signal's own fifth of black.
    assert_eq!(shown("navy", true), Ramp::solid(mix(0x403B91, 0, 0.2)));
    let sky = shown("sky", false);
    assert!(luminance(sky.from) < luminance(0xD8EBFD) / 4.0, "{sky:x?}");
    // A light theme has white over it instead, and Signal's switch does
    // nothing there.
    let light = themes()[0].1;
    let l = |dim| look(&worn(&WornPaper::Colors(palette::wallpaper("navy").unwrap().ramp), None, dim), &light).paper;
    assert_eq!(l(true), l(false));
    assert!(matches!(l(true), Some(Paper::Colors { ramp }) if luminance(ramp.from) > 0.4));
}

/// A blurred photo has no very bright spots, so more of it shows.
#[test]
fn a_photo_shows_more_when_its_less_bright() {
    let t = themes()[2].1;
    let scrim = |hi: u32| match look(&worn(&WornPaper::Photo { id: "a".into(), blur: true, reach: Reach { lo: 0, hi, mean: 0x404040 } }, None, false), &t).paper {
        Some(Paper::Photo { scrim, .. }) => scrim >> 24,
        p => panic!("{p:?}"),
    };
    assert!(scrim(0xffffff) > scrim(0xc0c0c0) && scrim(0xc0c0c0) > scrim(0x707070));
    assert_eq!(scrim(0x303030), 0);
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
