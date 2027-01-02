//! The map's pages beyond friends and their cards, in the app's window on
//! the demo: a story played, how a friend sees us, where we've been, and
//! what's offered to throw.

use super::ui_tests::{bounds, click, draw, keys, open_map, shows, until, World};
use super::*;
use core::prelude::v1::test;

fn playing(w: &World, cx: &mut VisualTestContext) -> Option<usize> {
    cx.update(|_, cx| w.map.read(cx).player.as_ref().map(|p| p.at))
}

#[gpui_kit::test]
fn a_story_plays_over_the_map(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    click(cx, "map-friend-Ada");
    click(cx, "map-card-play");
    assert!(shows(cx, "map-player") && shows(cx, "map-moment"));
    assert!(!shows(cx, "map-pin-Grace"), "nobody else is on the map");
    // One box to write to her in, not the card's too.
    assert!(shows(cx, "map-message") && shows(cx, "map-card"));
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.play(m.client.map_story(m.selected.as_ref()), Some(0), cx)));
    draw(cx);
    let n = cx.update(|_, cx| w.map.read(cx).player.as_ref().unwrap().view.items.len());
    assert!(n > 1, "the demo's Ada has been about");
    keys(cx, "right");
    assert_eq!(playing(&w, cx), Some(1));
    keys(cx, "left");
    assert_eq!(playing(&w, cx), Some(0));
    // On from the last it's over, the card still open.
    for _ in 0..n {
        keys(cx, "right");
    }
    assert_eq!(playing(&w, cx), None);
    assert!(shows(cx, "map-card") && shows(cx, "map-pin-Ada"));
    click(cx, "map-card-play");
    keys(cx, "escape");
    assert!(playing(&w, cx).is_none() && shows(cx, "map-card"));
}

#[gpui_kit::test]
fn how_a_friend_sees_us(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    click(cx, "map-friend-Ada");
    // Down the card, past what the window shows.
    let who = cx.update(|_, cx| w.map.read(cx).selected.clone()).unwrap();
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.see_as(&who, cx)));
    assert!(shows(cx, "map-seen") && shows(cx, "map-seen-pin") && !shows(cx, "map-pin-Grace"));
    // In the middle of what the panel leaves.
    let (at, area, panel) = (bounds(cx, "map-seen-pin").center(), bounds(cx, "map-area"), bounds(cx, "map-panel"));
    assert!((at.x - (panel.right() + area.right()) / 2.).abs() < px(3.), "{at:?}");
    keys(cx, "escape");
    assert!(shows(cx, "map-card") && !shows(cx, "map-seen"), "back to her card");
}

#[gpui_kit::test]
fn explored_and_a_month_of_it(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let place = bounds(cx, "map-pin-Grace");
    click(cx, "map-settings");
    click(cx, "map-to-explored");
    assert!(shows(cx, "map-explored") && !shows(cx, "map-pin-Grace"));
    until(cx, "squares are uncovered", |cx| cx.update(|_, cx| w.map.update(cx, |m, _| m.fog_over(cells::covers(&paint::Flat::of(&m.stage.camera, 1248.0, 840.0)), m.stage.camera.zoom).is_some_and(|l| l.iter().any(|(_, c)| !c.is_empty())))));
    click(cx, "map-month-0");
    assert!(shows(cx, "map-recap") && !shows(cx, "map-explored"));
    let card = cx.update(|_, cx| w.map.read(cx).recap().unwrap().picture.clone());
    until(cx, "its picture", |cx| cx.update(|_, cx| crate::pictures::has(cx, &card)));
    let before = bounds(cx, "map-recap");
    click(cx, "map-recap-squares");
    assert_eq!(bounds(cx, "map-recap").size, before.size, "the squares take the quilt's room");
    keys(cx, "escape");
    assert!(shows(cx, "map-explored") && !shows(cx, "map-recap"));
    keys(cx, "escape");
    assert!(shows(cx, "map-pin-Grace"));
    draw(cx);
    let (now, was) = (bounds(cx, "map-pin-Grace").center(), place.center());
    assert!((now.x - was.x).abs() < px(2.) && (now.y - was.y).abs() < px(2.), "the map's back where it was: {was:?}, {now:?}");
}

#[gpui_kit::test]
fn favourites_change_and_come_back(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let quick = |cx: &mut VisualTestContext| cx.update(|_, cx| w.map.read(cx).view.burst_rules.quick.clone());
    let ours = quick(cx);
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_tab(Tab::Favourites, false, cx)));
    draw(cx);
    click(cx, "map-slot-0");
    until(cx, "the shelves", |cx| cx.debug_bounds("map-art-0").is_some());
    click(cx, "map-art-0");
    until(cx, "it's changed", |cx| quick(cx) != ours);
    let now = quick(cx);
    assert_eq!((now.len(), &now[1..]), (ours.len(), &ours[1..]));
    click(cx, "map-slots-reset");
    until(cx, "ours are back", |cx| quick(cx) == ours);
}

#[gpui_kit::test]
fn closest_friends_and_what_they_listen_to(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let on = cx.update(|_, cx| w.map.read(cx).client.map_closest().on);
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_tab(Tab::Closest, false, cx)));
    draw(cx);
    click(cx, "map-closest-on");
    assert_eq!(cx.update(|_, cx| w.map.read(cx).client.map_closest().on), !on);
    cx.update(|_, cx| w.map.update(cx, |m, cx| m.debug_tab(Tab::Listening, false, cx)));
    // A row goes to them.
    click(cx, "map-listening-0");
    assert!(shows(cx, "map-card"));
}

/// Pictures of the ground, once they're there, are all it takes to move or
/// turn it; and none outlives the map.
#[gpui_kit::test]
fn the_ground_is_moved_not_drawn_again(cx: &mut TestAppContext) {
    let (w, cx) = open_map(cx);
    let map = w.map.downgrade();
    let ready = |cx: &mut VisualTestContext| {
        draw(cx);
        cx.update(|_, cx| map.read_with(cx, |m, _| m.debug_cells().0 > 0 && m.debug_cells().1 == 0 && !m.debug_live()).unwrap())
    };
    until(cx, "the ground is all pictures", ready);
    for (dx, dy) in [(40.0, 0.0), (0.0, -40.0), (-30.0, 30.0)] {
        cx.update(|_, cx| map.update(cx, |m, cx| m.debug_pan(dx, dy, cx)).unwrap());
        draw(cx);
        assert!(!cx.update(|_, cx| map.read_with(cx, |m, _| m.debug_live()).unwrap()), "a street was drawn on the way");
    }
    // Turned at once: from the pictures of before, or (their corners bare)
    // drawn; then pictures again.
    cx.update(|_, cx| map.update(cx, |m, cx| m.debug_turn(20.0, cx)).unwrap());
    until(cx, "pictures at the new angle", ready);
    let one = cx.update(|_, cx| map.read_with(cx, |m, _| m.debug_picture()).unwrap()).expect("a picture");
    keys(cx, "escape");
    drop(w);
    draw(cx);
    draw(cx);
    assert!(map.upgrade().is_none(), "the map is gone");
    assert!(one.upgrade().is_none(), "and its pictures");
}
