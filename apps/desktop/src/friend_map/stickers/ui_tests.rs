//! A sticker put up from the map, dragged, resized and taken down, on the
//! demo in a headless window; and a friend's pack opened from theirs.

use super::*;
use crate::friend_map::ui_tests::{bounds, click, open_map, press, until, World};
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::friend_map::stickers::Art;

/// The demo's map, with the friends' stickers on it.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    let (w, cx) = open_map(cx);
    until(cx, "the friends' stickers", |cx| stickers(&w, cx).iter().filter(|s| !s.mine).count() == 2);
    (w, cx)
}

fn stickers(w: &World, cx: &mut VisualTestContext) -> Vec<StickerView> {
    cx.update(|_, cx| w.map.read(cx).view.stickers.clone())
}

#[gpui_kit::test]
fn put_up_moved_resized_and_taken_down(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let area = bounds(cx, "map-area");
    let spot = area.origin + point(px(700.), px(420.));
    press(cx, spot, MouseButton::Right, spot);
    click(cx, "map-picked-sticker");
    until(cx, "the emoji", |cx| cx.debug_bounds("map-art-0").is_some());
    let before = stickers(&w, cx).len();
    // Nobody's ticked to begin with, so it can't go yet.
    click(cx, "map-art-0");
    click(cx, "map-sticker-go");
    assert_eq!(stickers(&w, cx).len(), before);
    click(cx, "map-sticker-to-0");
    click(cx, "map-sticker-go");
    until(cx, "it's up", |cx| stickers(&w, cx).len() == before + 1);
    let new = |w: &World, cx: &mut VisualTestContext| stickers(w, cx).into_iter().enumerate().filter(|(_, s)| s.mine).last().unwrap();
    let (i, s) = new(&w, cx);
    assert_eq!(s.title, "For Ada");
    let ada = w.demo.bots[0].clone();
    until(cx, "Ada has it", |_| ada.map_view().stickers.iter().any(|x| x.id == s.id && x.from.is_some()));
    let on_map = format!("map-sticker-{i}");
    let at = bounds(cx, &on_map).center();
    assert!((at.x - spot.x).abs() < px(3.) && (at.y - spot.y).abs() < px(3.), "where the map was clicked: {at:?} {spot:?}");

    // A drag moves it, not the map under it.
    let camera = cx.update(|_, cx| w.map.read(cx).stage.camera.lat);
    press(cx, at, MouseButton::Left, at + point(px(60.), px(-80.)));
    until(cx, "it moved", |cx| new(&w, cx).1.lat > s.lat);
    assert_eq!(cx.update(|_, cx| w.map.read(cx).stage.camera.lat), camera);
    let moved = bounds(cx, &on_map).center();
    assert!((moved.x - at.x - px(60.)).abs() < px(3.) && (moved.y - at.y + px(80.)).abs() < px(3.));

    // A click opens its card: larger, then down, on Ada's map too.
    click(cx, &on_map);
    click(cx, "map-sticker-size-2");
    until(cx, "larger", |cx| new(&w, cx).1.px > s.px);
    until(cx, "Ada sees where and how big", |_| ada.map_view().stickers.iter().any(|x| x.id == s.id && x.px > s.px && x.lat > s.lat));
    click(cx, "map-sticker-remove");
    until(cx, "it's down", |cx| stickers(&w, cx).iter().all(|x| x.id != s.id));
    until(cx, "for Ada too", |_| ada.map_view().stickers.iter().all(|x| x.id != s.id));
}

#[gpui_kit::test]
fn a_friends_sticker_opens_its_pack(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let grace = w.demo.bots[1].clone();
    let you = w.demo.you.me();
    let pack = w.runtime.block_on(async {
        use guild_core::png::{draw_emoji, Face};
        let stickers = vec![(draw_emoji(64, 0x8E6E53, Face::Eyes), "🦉".into())];
        let pack = grace.backend().upload_sticker_pack(guild_core::StickerUpload { title: "Night Birds".into(), author: "Grace".into(), stickers, cover: None }).await.unwrap();
        grace.install_sticker_pack(&pack, true).await.unwrap();
        let art = Art::Sticker(guild_core::Sticker { pack: pack.clone(), sticker_id: 0, emoji: "🦉".into() });
        grace.map_place_sticker(At::Spot(37.8005, -122.4500), art, [you].into(), 100).await.unwrap();
        pack
    });
    until(cx, "Grace's sticker", |cx| stickers(&w, cx).iter().any(|s| s.sticker.is_some()));
    let i = stickers(&w, cx).iter().position(|s| s.sticker.is_some()).unwrap();
    // Not ours: a drag leaves it, a click opens it.
    let at = bounds(cx, &format!("map-sticker-{i}")).center();
    press(cx, at, MouseButton::Left, at + point(px(50.), px(0.)));
    assert_eq!(bounds(cx, &format!("map-sticker-{i}")).center(), at);
    click(cx, &format!("map-sticker-{i}"));
    assert!(cx.debug_bounds("map-sticker-size-0").is_none(), "only its maker sizes it");
    click(cx, "map-sticker-pack");
    until(cx, "the pack, where it can be added", |cx| cx.update(|_, cx| w.app.read(cx).debug_sticker_pack_view()).is_some_and(|v| v.title == "Night Birds" && v.actions[0].label == "Add to my stickers" && v.marked == Some(0)));
    assert!(cx.debug_bounds("map-area").is_some(), "over the map, which waits");
    assert!(w.runtime.block_on(w.demo.you.sticker_image(&pack, 0)).is_ok());
}
