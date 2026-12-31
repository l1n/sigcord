use super::custom::{editor, Draft, Tone};
use super::page::{Names, SwitchId};
use super::*;
use super::said::swatch;

fn g(n: u8) -> GroupId {
    GroupId([n; 32])
}

fn server() -> Place {
    Place::Server(ServerId("s1".into()))
}

/// A channel of the server's, and a chat.
fn channel() -> Vec<Place> {
    vec![Place::Chat(g(1)), server()]
}

fn chat() -> Vec<Place> {
    vec![Place::Chat(g(9))]
}

fn preset(id: &str) -> Color {
    Color::Preset { id: id.into() }
}

fn paper(id: &str) -> Paper {
    Paper::Preset { id: id.into() }
}

fn ramp(id: &str) -> Ramp {
    palette::color(id).unwrap().ramp
}

fn about(n: u32) -> photo::About {
    photo::About { width: n, height: n, ..Default::default() }
}

fn wall(s: &Styles, chain: &[Place]) -> Option<Ramp> {
    match s.worn(chain).paper {
        Some(WornPaper::Colors(r)) => Some(r),
        None => None,
        p => panic!("{p:?}"),
    }
}

#[test]
fn the_nearest_choice_holds() {
    let mut s = Styles::default();
    assert_eq!(s.worn(&channel()), Worn::default());
    assert!(s.set_color(&Place::All, Some(preset("teal"))));
    assert!(s.set_paper(&Place::All, &[], paper("navy")));
    assert_eq!(s.worn(&channel()).color, Some(ramp("teal")));
    // The server's wallpaper, with the colour that's chosen for all chats.
    assert!(s.set_paper(&server(), &[], paper("sky")));
    assert_eq!((wall(&s, &channel()), s.worn(&channel()).color), (Some(palette::wallpaper("sky").unwrap().ramp), Some(ramp("teal"))));
    assert_eq!(wall(&s, &chat()), Some(palette::wallpaper("navy").unwrap().ramp), "a chat outside it hasn't");
    // Auto for one chat is the colour of the wallpaper that chat has.
    assert!(s.set_color(&channel()[0], Some(Color::Auto)));
    assert_eq!(s.worn(&channel()).color, Some(ramp("sea")));
    assert!(s.reset(&Place::All, Reset::Color));
    assert_eq!(s.worn(&chat()).color, Some(ramp("indigo")), "and Auto is what holds with nothing chosen");
}

#[test]
fn none_here_is_a_choice_only_where_theres_one_outside() {
    let mut s = Styles::default();
    assert!(!s.set_paper(&chat()[0], &[], Paper::None), "there's none anyway");
    s.set_paper(&Place::All, &[], paper("pink"));
    assert!(wall(&s, &chat()).is_some());
    assert!(s.set_paper(&chat()[0], &[], Paper::None));
    assert_eq!((wall(&s, &chat()), s.worn(&chat()).color), (None, None), "and the theme's own colour with it");
    assert!(wall(&s, &channel()).is_some());
    // For all chats, it takes the wallpaper away.
    assert!(s.set_paper(&Place::All, &[], Paper::None));
    assert_eq!(s.own(&Place::All), Some(&Choice::default()));
}

#[test]
fn resets_take_back_what_they_say() {
    let mut s = Styles::default();
    for p in [Place::All, server(), Place::Chat(g(1)), Place::Chat(g(9))] {
        s.set_color(&p, Some(preset("plum")));
        s.set_paper(&p, &[], paper("frost"));
    }
    assert!(s.reset(&Place::Chat(g(9)), Reset::Color));
    assert!(!s.reset(&Place::Chat(g(9)), Reset::Color), "once");
    assert!(s.reset(&Place::Chat(g(9)), Reset::Wallpaper));
    assert_eq!(s.own(&Place::Chat(g(9))), None, "nothing is left of it");
    assert!(s.reset(&Place::All, Reset::Wallpaper));
    assert!(wall(&s, &channel()).is_some());
    assert!(s.reset(&Place::All, Reset::AllWallpapers));
    assert_eq!(wall(&s, &channel()), None);
    assert_eq!(s.worn(&channel()).color, Some(ramp("plum")));
    assert!(s.reset(&Place::All, Reset::AllColors));
    assert!(s.is_empty());
}

#[test]
fn a_photo_goes_when_nothing_uses_it() {
    let mut s = Styles::default();
    s.set_photo(&Place::All, "a".into(), about(1), false);
    s.set_photo(&chat()[0], "b".into(), about(2), true);
    assert_eq!(s.take_unused(), Vec::<String>::new());
    // Another photo in its place, a preset, a reset, the chat gone.
    s.set_photo(&Place::All, "c".into(), about(3), false);
    assert_eq!(s.take_unused(), ["a"]);
    s.set_paper(&Place::All, &[], paper("sky"));
    assert_eq!(s.take_unused(), ["c"]);
    assert!(s.forget(&[Place::Chat(g(9))]));
    assert_eq!(s.take_unused(), ["b"]);
    assert!(s.photos().is_empty());
    s.set_photo(&server(), "d".into(), about(4), false);
    s.reset(&Place::All, Reset::AllWallpapers);
    assert_eq!(s.take_unused(), ["d"]);
}

#[test]
fn a_photo_thats_not_here_leaves_the_chat_as_it_was_before_it() {
    let mut s = Styles::default();
    s.set_paper(&Place::All, &[], paper("sky"));
    s.set_photo(&chat()[0], "a".into(), about(1), false);
    s.set_photo(&channel()[0], "b".into(), about(1), false);
    assert!(s.only_photos(&["b".to_string()].into()));
    assert_eq!(wall(&s, &chat()), Some(palette::wallpaper("sky").unwrap().ramp));
    assert!(matches!(s.worn(&channel()).paper, Some(WornPaper::Photo { .. })));
    assert!(!s.only_photos(&["b".to_string(), "c".to_string()].into()));
}

#[test]
fn blur_and_dim_are_the_wallpapers_and_stay_with_the_place() {
    let mut s = Styles::default();
    let here = chat()[0].clone();
    assert!(!s.set_dim(&here, false) && !s.set_blur(&here, true), "there's no wallpaper");
    s.set_photo(&here, "a".into(), photo::About { plain: photo::Reach { hi: 0xffffff, ..Default::default() }, ..about(1) }, false);
    assert!(s.worn(&chat()).dim, "on, as in Signal");
    assert!(s.set_dim(&here, false));
    assert!(s.set_blur(&here, true));
    assert_eq!(s.worn(&chat()), Worn { color: None, dim: false, paper: Some(WornPaper::Photo { id: "a".into(), blur: true, reach: photo::Reach::default(), tint: 0 }) });
    // Another wallpaper there keeps the switch as it was.
    s.set_paper(&here, &[], paper("sky"));
    assert!(!s.worn(&chat()).dim);
}

#[test]
fn colours_of_ones_own() {
    let mut s = Styles::default();
    assert!(!s.set_color(&Place::All, Some(Color::Custom { id: "x".into() })), "there's no such");
    let d = Draft { gradient: true, degrees: 90, first: Tone { hue: 0, saturation: 100 }, second: Tone { hue: 240, saturation: 100 }, id: None };
    assert_eq!(d.ramp(), Ramp { degrees: 90, from: 0xe60000, to: 0x0000ff });
    let id = s.save_custom(None, d.ramp()).unwrap();
    for p in [Place::All, chat()[0].clone()] {
        assert!(s.set_color(&p, Some(Color::Custom { id: id.clone() })));
    }
    assert_eq!(s.worn(&channel()).color, Some(d.ramp()));
    assert!(s.save_ask(&id).unwrap().body.contains("2 chats"));
    // Changed, it's changed where it's used; a copy isn't used anywhere.
    let copy = s.duplicate_custom(&id).unwrap();
    assert_eq!(s.save_custom(Some(&id), Ramp::solid(0x123456)), Some(id.clone()));
    assert_eq!(s.worn(&channel()).color, Some(Ramp::solid(0x123456)));
    assert_eq!((s.used(&copy), s.custom()[1].ramp), (0, d.ramp()));
    assert_eq!(s.delete_ask(&copy), None);
    assert!(s.delete_ask(&id).unwrap().danger);
    assert!(s.delete_custom(&id));
    assert_eq!((s.worn(&channel()).color, s.custom().len()), (None, 1));
    while s.save_custom(None, Ramp::solid(1)).is_some() {}
    assert_eq!(s.custom().len(), MOST_CUSTOM);
    assert_eq!(s.duplicate_custom(&copy), None);
}

/// The editor opens a colour as it was made.
#[test]
fn a_draft_is_the_colour_again() {
    for hue in (0..360).step_by(7) {
        for saturation in [20, 55, 100] {
            let d = Draft { id: Some("a".into()), gradient: false, degrees: 180, first: Tone { hue, saturation }, second: Tone::default() };
            let again = Draft::of(&Custom { id: "a".into(), ramp: d.ramp() });
            let (a, b) = (d.ramp().from, again.ramp().from);
            let off = [16, 8, 0].map(|s| (a >> s & 0xff).abs_diff(b >> s & 0xff)).into_iter().max().unwrap();
            assert!(off <= 4 && !again.gradient, "{hue} {saturation}: {a:06x} {b:06x}");
        }
    }
    assert_eq!(Draft::default().ramp(), Ramp::solid(Draft::default().first.color()));
    // Every one of them can have white on it, or is made to (ink.rs).
    assert_eq!(custom::editor(&Draft::default()).tracks[0].hues.len(), 13);
}

#[test]
fn signals_choices_dont_undo_ours() {
    let mut s = Styles::default();
    s.set_color(&chat()[0], Some(preset("plum")));
    let theirs = FromSignal {
        all: Choice { color: Some(Color::Auto), wallpaper: Some(Wallpaper { paper: paper("navy"), dim: false }) },
        chats: vec![
            (g(9), Choice { color: Some(preset("teal")), wallpaper: Some(Wallpaper { paper: paper("sky"), dim: true }) }),
            (g(1), Choice { color: Some(Color::Custom { id: "signal-7".into() }), wallpaper: None }),
            (g(2), Choice { color: Some(Color::Custom { id: "signal-8".into() }), wallpaper: None }),
        ],
        custom: vec![Custom { id: "signal-7".into(), ramp: Ramp::solid(0x112233) }],
        photos: vec![],
    };
    assert!(s.take_signals(theirs.clone()));
    assert_eq!(s.worn(&chat()).color, Some(ramp("plum")));
    assert_eq!(wall(&s, &chat()), Some(palette::wallpaper("sky").unwrap().ramp));
    assert_eq!(s.worn(&[Place::Chat(g(1))]).color, Some(Ramp::solid(0x112233)));
    assert!(!s.worn(&[Place::Chat(g(1))]).dim, "all chats' says not to");
    assert_eq!(s.own(&Place::Chat(g(2))), None, "a colour that didn't come");
    assert!(!s.take_signals(theirs), "twice is once");
}

#[test]
fn its_saved_and_read_back() {
    let mut s = Styles::default();
    let id = s.save_custom(None, Ramp::solid(5)).unwrap();
    s.set_color(&Place::All, Some(Color::Custom { id }));
    s.set_photo(&server(), "p".into(), about(3), true);
    s.set_color(&chat()[0], Some(Color::Auto));
    let json = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<Styles>(&json).unwrap(), s, "{json}");
    for p in [Place::All, server(), chat()[0].clone()] {
        assert_eq!(Place::parse(&p.key()), Some(p));
    }
    assert_eq!([Place::parse("chat:zz"), Place::parse("server:"), Place::parse("x")], [None, None, None]);
}

#[test]
fn the_page_says_whats_chosen_and_offers_only_what_would_do_something() {
    let t = ink::tests::themes()[1].1;
    let names = Names { me: "Grace", place: "#general", server: "Night Owls", hint: "Message #general" };
    let mut s = Styles::default();
    let p = s.page(&[Place::All], &t, &names);
    assert_eq!((p.whom.as_str(), p.color.value.as_str(), p.wallpaper.value.as_str()), ("For all chats", "Auto", "None"));
    assert_eq!((p.colors.len(), p.papers.len()), (23, 22));
    assert!(p.resets.is_empty() && p.switches.is_empty() && p.photo.id.is_none());
    assert_eq!(p.preview[1].name, "Grace");
    let on = |p: &page::Page| (p.colors.iter().filter(|c| c.on).map(|c| c.name.clone()).collect::<Vec<_>>(), p.papers.iter().filter(|c| c.on).map(|c| c.name).collect::<Vec<_>>());
    assert_eq!(on(&p), (vec!["Auto".to_string()], vec!["None"]));

    s.set_paper(&server(), &[], paper("sky"));
    let p = s.page(&channel(), &t, &names);
    assert_eq!((p.whom.as_str(), p.color.value.as_str(), p.wallpaper.value.as_str()), ("For #general", "Same as all chats", "Same as Night Owls"));
    assert_eq!(on(&p), (vec![], vec![]));
    let auto = p.colors[0].ramp.unwrap();
    assert_eq!((Some(auto), &p.colors[0].spoken), (p.look.mine.map(|m| m.send), &swatch("Auto", Some(ramp("sea")))), "what Auto is here, on this wallpaper");
    assert_eq!((p.head.as_str(), p.hint.as_str()), ("#general", "Message #general"));
    assert!(p.resets.is_empty());

    s.set_photo(&channel()[0], "x".into(), about(1), true);
    s.set_color(&channel()[0], Some(preset("crimson")));
    let p = s.page(&channel(), &t, &names);
    assert_eq!((p.color.value.as_str(), p.wallpaper.value.as_str(), p.photo.id.as_deref()), ("Crimson", "Photo", Some("x")));
    assert_eq!(p.switches.iter().map(|s| (s.id, s.on)).collect::<Vec<_>>(), [(SwitchId::Blur, true), (SwitchId::Dim, true)]);
    assert_eq!(p.resets.iter().map(|r| r.what).collect::<Vec<_>>(), [Reset::Color, Reset::Wallpaper]);
    let p = s.page(&[Place::All], &t, &names);
    assert_eq!(p.resets.iter().map(|r| r.label).collect::<Vec<_>>(), ["Reset all colors", "Reset all wallpapers"]);
    assert!(p.resets[1].confirm.body.contains("The 2 with"));
}

/// A swatch is what's picked with it: as deep as it'll be, or as it is
/// with cards on it.
#[test]
fn a_swatch_is_drawn_as_the_chat_will_be() {
    let names = Names { me: "Grace", place: "Ada", server: "", hint: "Message @Ada" };
    let place = Place::Chat(g(1));
    for (theme, t) in ink::tests::themes() {
        for dim in [true, false] {
            let mut s = Styles::default();
            s.set_paper(&place, &[], paper("aqua"));
            s.set_dim(&place, dim);
            let page = s.page(&[place.clone()], &t, &names);
            let switch = page.switches.last().unwrap();
            assert!((switch.id, switch.on) == (SwitchId::Dim, dim) && switch.note.is_some());
            for swatch in page.papers.iter().filter(|p| p.pick != Paper::None) {
                let mini = swatch.mini.unwrap();
                s.set_paper(&place, &[], swatch.pick.clone());
                let look = s.page(&[place.clone()], &t, &names).look;
                assert_eq!(look.paper, Some(ink::Paper::Colors { ramp: mini.ramp }), "{theme} {}", swatch.name);
                assert_eq!((look.skin.unwrap().bar, look.skin.unwrap().card, look.inks.unwrap().text), (mini.bar, mini.card, mini.ink));
                assert_eq!(mini.card.is_none(), dim);
            }
        }
    }
}

/// A box shows on what it's on: chips on a card beside the chat, and the
/// composer's on its bar, whatever a photo has under it.
#[test]
fn a_box_is_told_from_what_its_on() {
    for (theme, t) in ink::tests::themes() {
        // Of a photo as deep as it may be: all it can have in a dark theme,
        // and what most of it is in a light one, where white is white.
        let (spots, mids): (&[u32], &[u32]) = if t.dark { (&[0, 0x202020, 0x404040], &[0x202020]) } else { (&[0xffffff, 0xc8c8c8], &[0xffffff, 0xf0f0f0, 0xe0e0e0, 0xc8c8c8]) };
        for hue in [0xc03030, 0xb0a020, 0x208040, 0x2050c0, 0x8030a0, 0x808080] {
            let skin = |mid: u32| skin::skin(&t, hue, (spots, mid), false, &[], (7.0, 4.5));
            let s = skin(mids[0]).beside;
            for (on, under) in [(s.hover_strong, s.rail), (s.chip, s.rail), (s.hover_strong, s.sidebar), (s.selected, s.sidebar), (s.rail, s.sidebar)] {
                let apart = ink::contrast(on & 0xffffff, under & 0xffffff);
                assert!(apart > 1.05, "{theme} {hue:06x}: {on:08x} on {under:08x} {apart}");
            }
            let seen = mids.iter().flat_map(|m| if t.dark { spots } else { std::slice::from_ref(m) }.iter().map(|s| (skin(*m), *s)));
            for (skin, spot) in seen {
                let bar = skin::over(skin.bar, spot);
                for on in [skin.over.input, skin.over.hover_strong] {
                    let apart = ink::contrast(skin::over(on, bar), bar);
                    assert!(apart > 1.07, "{theme} {hue:06x}: {on:08x} on a bar, {bar:06x} {apart}");
                }
            }
        }
    }
}

/// To someone who can't see them: what a swatch looks like, which one is
/// on, and steps along a slider that a person would take.
#[test]
fn a_screen_reader_has_words_for_it() {
    let mut s = Styles::default();
    let id = s.save_custom(None, Draft { gradient: true, ..Draft::default() }.ramp()).unwrap();
    s.set_color(&Place::All, Some(Color::Custom { id }));
    let page = s.page(&[Place::All], &ink::tests::themes()[1].1, &Names { me: "You", place: "", server: "", hint: "" });
    let on: Vec<&str> = page.colors.iter().filter(|c| c.on).map(|c| c.spoken.as_str()).collect();
    assert_eq!(on, ["Custom color, blue to purple"]);
    for (name, spoken) in page.colors.iter().map(|c| (c.name.as_str(), &c.spoken)).chain(page.papers.iter().map(|p| (p.name, &p.spoken))) {
        assert!(spoken.starts_with(name), "{spoken}");
    }

    let e = editor(&Draft { first: Tone { hue: 355, saturation: 100 }, degrees: 0, ..Draft::default() });
    let hue = &e.spoken.hue[0];
    assert_eq!((hue.said.as_str(), hue.up.as_ref().map(|s| s.to), hue.down.as_ref().map(|s| s.said.as_str())), ("355, red", Some(359), Some("345, pink")));
    assert_eq!((e.spoken.saturation[0].up.is_none(), e.spoken.saturation[0].down.as_ref().map(|s| s.to)), (true, Some(95)));
    assert_eq!((e.spoken.direction.said.as_str(), e.spoken.direction.down.is_none()), ("0 degrees", true));
}
