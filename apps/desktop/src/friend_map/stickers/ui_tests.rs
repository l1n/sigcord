//! A sticker put up from the map, dragged, resized and taken down, on the
//! demo in a headless window; and a friend's pack opened from theirs.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::friend_map::stickers::Art;

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
    map: Entity<MapScreen>,
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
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

/// The demo's map, with the friends' stickers on it.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    // The client runs on tokio, whose threads wake the window's tasks.
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    // The dialog slides in and out in real time: a spot read on the way
    // isn't where the map comes to rest.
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
    let map = cx.update(|window, cx| super::super::open(app.clone(), window, cx));
    let w = World { runtime, demo, app, map };
    until(cx, "the friends' stickers", |cx| cx.debug_bounds("map-area").is_some() && stickers(&w, cx).iter().filter(|s| !s.mine).count() == 2);
    (w, cx)
}

fn stickers(w: &World, cx: &mut VisualTestContext) -> Vec<StickerView> {
    cx.update(|_, cx| w.map.read(cx).view.stickers.clone())
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton, to: Point<Pixels>) {
    let m = Modifiers::default();
    cx.simulate_event(MouseMoveEvent { position: at, modifiers: m, pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: at, modifiers: m, button, click_count: 1, first_mouse: false });
    if to != at {
        cx.simulate_event(MouseMoveEvent { position: to, modifiers: m, pressed_button: Some(button) });
    }
    cx.simulate_event(MouseUpEvent { position: to, modifiers: m, button, click_count: 1 });
    draw(cx);
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let at = bounds(cx, selector).center();
    press(cx, at, MouseButton::Left, at);
}

#[gpui_kit::test]
fn put_up_moved_resized_and_taken_down(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let area = bounds(cx, "map-area");
    let spot = area.origin + point(px(160.), px(500.));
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
    let camera = cx.update(|_, cx| w.map.read(cx).camera.lat);
    press(cx, at, MouseButton::Left, at + point(px(60.), px(-80.)));
    until(cx, "it moved", |cx| new(&w, cx).1.lat > s.lat);
    assert_eq!(cx.update(|_, cx| w.map.read(cx).camera.lat), camera);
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
    assert!(cx.debug_bounds("map-area").is_none(), "the map made way");
    assert!(w.runtime.block_on(w.demo.you.sticker_image(&pack, 0)).is_ok());
}
