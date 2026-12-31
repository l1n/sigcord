//! The map in the app's window, on the demo in a headless one: where it
//! goes and how it's left, going from friend to friend, the search, the
//! colours, and a message from a friend's card.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

pub(super) struct World {
    pub runtime: tokio::runtime::Runtime,
    pub demo: guild_core::demo::Demo,
    pub app: Entity<GuildApp>,
    pub map: Entity<MapScreen>,
}

pub(super) fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

pub(super) fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(50));
        draw(cx);
        if f(cx) {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The demo's map, open in its app, with its friends on it.
pub(super) fn open_map(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    // The client runs on tokio, whose threads wake the window's tasks.
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    // The map flies in real time: a spot read on the way isn't where it
    // comes to rest.
    cx.update(|cx| cx.set_reduce_motion(true));
    crate::app::notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (demo.you.clone(), Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, Default::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let app = app.unwrap();
    draw(cx);
    let map = cx.update(|window, cx| super::open(app.clone(), window, cx));
    let w = World { runtime, demo, app, map };
    until(cx, "the map", |cx| cx.debug_bounds("map-pin-Ada").is_some() || cx.debug_bounds("map-friend-Ada").is_some());
    (w, cx)
}

pub(super) fn bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is drawn"))
}

pub(super) fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton, to: Point<Pixels>) {
    let m = Modifiers::default();
    cx.simulate_event(MouseMoveEvent { position: at, modifiers: m, pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: at, modifiers: m, button, click_count: 1, first_mouse: false });
    if to != at {
        cx.simulate_event(MouseMoveEvent { position: to, modifiers: m, pressed_button: Some(button) });
    }
    cx.simulate_event(MouseUpEvent { position: to, modifiers: m, button, click_count: 1 });
    draw(cx);
}

pub(super) fn click(cx: &mut VisualTestContext, selector: &str) {
    let at = bounds(cx, selector).center();
    press(cx, at, MouseButton::Left, at);
}

pub(super) fn shows(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    draw(cx);
    cx.debug_bounds(selector).is_some()
}

pub(super) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    draw(cx);
}

fn chosen(w: &World, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let m = w.map.read(cx);
        m.selected.as_ref().map(|a| m.client.display_name(a))
    })
}

/// All but the rail's and the title bar's; Escape closes what's open on it, the newest first,
/// and then the map, with the chat under it as it was.
#[gpui_kit::test]
fn it_fills_the_window_and_escape_leaves_it(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let chat = cx.update(|_, cx| w.app.read(cx).debug_selected_group());
    let area = bounds(cx, "map-area");
    assert_eq!((area.left(), area.top(), area.right(), area.bottom()), (px(72.), px(crate::app::title_bar::HIGH), px(1320.), px(840.)));
    click(cx, "map-friend-Ada");
    assert_eq!(chosen(&w, cx).as_deref(), Some("Ada"));
    press(cx, area.origin + point(px(700.), px(700.)), MouseButton::Right, area.origin + point(px(700.), px(700.)));
    assert!(chosen(&w, cx).is_none() && shows(cx, "map-picked"));
    keys(cx, "escape");
    assert!(!shows(cx, "map-picked"));
    click(cx, "map-settings");
    click(cx, "map-to-places");
    assert!(shows(cx, "map-page-back"));
    keys(cx, "escape");
    assert!(!shows(cx, "map-page-back") && shows(cx, "map-area"));
    keys(cx, "escape");
    assert!(!shows(cx, "map-area"));
    assert_eq!(cx.update(|_, cx| w.app.read(cx).debug_selected_group()), chat);
}

#[gpui_kit::test]
fn the_arrows_go_from_friend_to_friend(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let names: Vec<String> = cx.update(|_, cx| w.map.read(cx).view.friends.iter().map(|f| f.name.clone()).collect());
    keys(cx, "right");
    assert_eq!(chosen(&w, cx).as_ref(), names.first());
    keys(cx, "right");
    assert_eq!(chosen(&w, cx).as_ref(), names.get(1));
    keys(cx, "left left");
    assert_eq!(chosen(&w, cx).as_ref(), names.last(), "round to the end");
    // In the message box they're the text's.
    click(cx, "map-message");
    keys(cx, "right");
    assert_eq!(chosen(&w, cx).as_ref(), names.last());
}

#[gpui_kit::test]
fn a_search_finds_a_friend_and_goes_there(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    click(cx, "map-search");
    cx.simulate_input("gra");
    assert!(shows(cx, "map-friend-Grace") && !shows(cx, "map-friend-Ada"));
    keys(cx, "enter");
    assert_eq!(chosen(&w, cx).as_deref(), Some("Grace"));
    // They're in the middle of what the panel, and the credits along the
    // bottom, leave free.
    let (at, area, panel) = (bounds(cx, "map-pin-Grace").center(), bounds(cx, "map-area"), bounds(cx, "map-panel"));
    assert!((at.x - (panel.right() + area.right()) / 2.).abs() < px(3.) && (at.y - (area.center().y - px(9.))).abs() < px(3.), "{at:?}");
}

#[gpui_kit::test]
fn colours_are_chosen_and_the_map_stays(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    click(cx, "map-settings");
    click(cx, "map-colours-night");
    assert_eq!(cx.update(|_, cx| w.map.read(cx).colours.clone()), "night");
    assert!(shows(cx, "map-area") && shows(cx, "map-colours-night"));
}

#[gpui_kit::test]
fn a_message_goes_from_the_card(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    click(cx, "map-friend-Ada");
    click(cx, "map-message");
    cx.simulate_input("on the pier?");
    // Half written, it waits for her while we look at someone else.
    let ada = w.demo.bots[0].me();
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_select("Grace", cx)));
    draw(cx);
    assert_eq!(cx.update(|_, cx| w.map.read(cx).message.read(cx).value().to_string()), "");
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_select("Ada", cx)));
    draw(cx);
    click(cx, "map-message-send");
    let chat = w.demo.you.open_dm(&ada).unwrap();
    until(cx, "it's in the chat", |_| w.demo.you.messages(&chat, 5, None).last().is_some_and(|m| m.body == "on the pier?"));
    until(cx, "and it says so", |cx| cx.debug_bounds("map-banner").is_some());
    assert!(shows(cx, "map-area"), "still on the map");

    // Shift+Enter starts a line, and Enter sends them all.
    click(cx, "map-message");
    cx.simulate_input("by the boats");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("bring a coat");
    cx.simulate_keystrokes("enter");
    until(cx, "both lines", |_| w.demo.you.messages(&chat, 5, None).last().is_some_and(|m| m.body == "by the boats\nbring a coat"));
    assert_eq!(cx.update(|_, cx| w.map.read(cx).message.read(cx).value().to_string()), "");
}

/// The answer to what we did stays its few seconds, whatever comes
/// meanwhile; then the moment has its own.
#[gpui_kit::test]
fn a_moment_waits_for_an_answer(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let ada = w.demo.bots[0].clone();
    let me = w.demo.you.me();
    w.runtime.block_on(ada.map_buzz(&me)).unwrap();
    until(cx, "a moment", |cx| cx.update(|_, cx| w.map.read(cx).moment.is_some()));
    cx.update(|_, cx| {
        w.map.update(cx, |m, cx| {
            assert!(m.banner.is_none(), "it isn't an answer: {:?}", m.banner);
            let long_ago = Instant::now().checked_sub(Duration::from_secs(7)).unwrap();
            m.say("Buzzed Ada".into());
            m.moment = Some(("Ada buzzed you".into(), long_ago));
            m.reload(cx);
            assert_eq!(m.over_the_map(), Some("Buzzed Ada"));
            m.banner.as_mut().unwrap().1 = long_ago;
            m.reload(cx);
            assert_eq!(m.over_the_map(), Some("Ada buzzed you"));
            m.reload(cx);
            assert_eq!(m.over_the_map(), Some("Ada buzzed you"), "its time starts once it's seen");
            m.moment.as_mut().unwrap().1 = long_ago;
            m.reload(cx);
            assert_eq!(m.over_the_map(), None);
        })
    });
}

/// On My Way ticks people in the app's picker: those ticked stay listed
/// whatever's searched, and the next form starts with an empty search.
#[gpui_kit::test]
fn a_trip_is_told_to_those_ticked(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let ada = w.demo.bots[0].me();
    let trip = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            w.map.update(cx, |m, cx| {
                m.select(None, cx);
                m.trip_pick = Some((TripDest::Place { name: "Market".into(), lat: 37.8, lon: -122.45 }, BTreeSet::new()));
                cx.notify();
            })
        });
        draw(cx);
    };
    trip(cx);
    click(cx, "map-trip-go");
    assert!(shows(cx, "map-tick-Ada"), "nobody's ticked, so it can't go");
    click(cx, "map-tick-Ada");
    let picks = |cx: &mut VisualTestContext| cx.update(|_, cx| w.map.read(cx).ticks.clone().map(|t| t.1.into_iter().map(|p| p.name).collect::<Vec<_>>()));
    let all = picks(cx).unwrap();
    assert!(all.len() > 2);
    cx.update(|window, cx| w.map.read(cx).find_person.clone().update(cx, |i, cx| i.focus(window, cx)));
    cx.simulate_input("grace");
    until(cx, "the search", |cx| picks(cx).is_some_and(|p| p.len() == 2));
    assert!(shows(cx, "map-tick-Ada") && shows(cx, "map-tick-Grace"));
    click(cx, "map-trip-go");
    until(cx, "the trip", |cx| cx.update(|_, cx| w.map.read(cx).view.trip.is_some()));
    assert_eq!(picks(cx), None, "the form is closed");
    let to = w.demo.you.map_view().shares.into_iter().filter(|s| s.on_trip).map(|s| s.aci).collect::<Vec<_>>();
    assert_eq!(to, [ada]);
    trip(cx);
    assert_eq!(picks(cx).unwrap().len(), all.len());
}

/// What's pressed in a share's editor doesn't move from under the pointer,
/// whatever's chosen.
#[gpui_kit::test]
fn a_shares_editor_stays_put_as_its_choices_change(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let you = w.demo.you.clone();
    let ada = w.demo.bots[0].me();
    let name = you.display_name(&ada);
    w.runtime.block_on(you.map_share(&ada, Share::default())).unwrap();
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_edit_share(&name, cx)));
    let mode = |cx: &mut VisualTestContext| cx.update(|_, cx| w.map.read(cx).share_of(&ada).mode);
    let places = |cx: &mut VisualTestContext| -> Vec<(&'static str, Bounds<Pixels>)> {
        draw(cx);
        ["map-mode-0", "map-mode-1", "map-mode-2", "map-mode-3", "map-mode-4", "map-until-0", "map-until-1", "map-until-2", "map-close-friend"]
            .into_iter()
            .filter_map(|s| cx.debug_bounds(s).map(|b| (s, b)))
            .collect()
    };
    until(cx, "its editor", |cx| shows(cx, "map-mode-4"));
    let mut seen: std::collections::BTreeMap<&str, Bounds<Pixels>> = places(cx).into_iter().collect();
    for (i, m) in [(1, Some(ShareMode::Precise)), (2, Some(ShareMode::Approximate)), (3, Some(ShareMode::Frozen)), (4, Some(ShareMode::Ghost)), (0, None), (2, Some(ShareMode::Approximate))] {
        click(cx, &format!("map-mode-{i}"));
        until(cx, "the mode", |cx| mode(cx) == m && you.map_view().shares.iter().any(|s| s.aci == ada && s.on) == m.is_some());
        // The view's read again a moment after core has it.
        until(cx, "the row above it", |cx| cx.update(|_, cx| w.map.read(cx).view.shares.iter().any(|s| s.aci == ada && s.on)) == m.is_some());
        for (what, at) in places(cx) {
            assert_eq!(*seen.entry(what).or_insert(at), at, "{what}, at {m:?}");
        }
    }
    assert_eq!(seen.len(), 9, "all were there at some time");
}

/// The rules: a close friend and a protected place from the settings, what
/// they make of a share in its editor, and what's asked before a trip.
#[gpui_kit::test]
fn protected_areas_and_close_friends(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let you = w.demo.you.clone();
    let me = you.map_view().me.unwrap();
    w.runtime.block_on(you.map_share(&w.demo.bots[1].me(), Share { mode: Some(ShareMode::Precise), ..Default::default() })).unwrap();
    let name = you.display_name(&w.demo.bots[1].me());
    // Wherever the demo has us, that's a place of ours.
    you.map_add_place("Here", PlaceKind::Custom, me.lat, me.lon).unwrap();
    let i = you.map_view().gates.areas.iter().position(|a| a.name == "Here").unwrap();
    click(cx, "map-settings");
    click(cx, "map-to-gates");
    assert!(shows(cx, "map-gates"));
    click(cx, "map-close-add");
    until(cx, "whom to tick", |cx| cx.debug_bounds("map-tick-Ada").is_some());
    click(cx, "map-tick-Ada");
    until(cx, "a close friend", |_| you.map_view().gates.close.iter().any(|p| p.name == "Ada"));
    keys(cx, "escape");
    // Drawn from the view, read again a moment after core has it.
    until(cx, "back to the page", |cx| shows(cx, "map-gates") && shows(cx, "map-close-Ada"));
    cx.update(|_, cx| {
        w.map.update(cx, |m, cx| {
            let area = m.view.gates.areas[i].clone();
            let c = m.client.clone();
            m.run(cx, async move { c.map_area(&guild_core::friend_map::gates::Spot::Place(area.place.unwrap()), None, Some(guild_core::friend_map::gates::Instead::Nothing)).await }, |_, _, _| {});
        })
    });
    until(cx, "the area", |_| you.map_view().shares.iter().any(|s| s.name == name && s.rule.is_some()));
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_tab(Tab::Sharing, false, cx)));
    let rule: &'static str = Box::leak(format!("map-share-rule-{name}").into_boxed_str());
    until(cx, "what the rule makes of it, in their row", |cx| shows(cx, rule));
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_edit_share(&name, cx)));
    until(cx, "what the rule makes of it, in the editor alone", |cx| shows(cx, "map-rule-now") && !shows(cx, rule));
    let row = |cx: &mut VisualTestContext| cx.update(|_, cx| w.map.read(cx).view.shares.iter().any(|s| s.name == name && s.rule.is_some()));
    click(cx, "map-close-friend");
    until(cx, "nothing holds for a close friend", |cx| !shows(cx, "map-rule-now") && !row(cx));
    click(cx, "map-close-friend");
    until(cx, "it holds again", |cx| shows(cx, "map-rule-now") && row(cx));
    // On My Way to them asks; kept to the rules, it goes.
    let who = w.demo.bots[1].me();
    cx.update(|_, cx| {
        w.map.update(cx, |m, cx| {
            m.to_page(Tab::Friends, cx);
            m.trip_pick = Some((TripDest::Place { name: "Market".into(), lat: 37.8, lon: -122.45 }, BTreeSet::from([who])));
            cx.notify();
        })
    });
    draw(cx);
    click(cx, "map-trip-go");
    assert!(shows(cx, "map-trip-ask") && you.map_view().trip.is_none());
    click(cx, "map-trip-keep");
    until(cx, "the trip", |_| you.map_view().trip.is_some());
}
