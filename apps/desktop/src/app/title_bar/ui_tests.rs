//! The title bar on the demo, in a headless window: Home's faces with a
//! count, sigcord's icon without one or with Home open, a stranger's photo
//! never asked for, and what moves the window.

use super::*;
use guild_core::backend::{Backend, OutgoingMessage};
use guild_core::ids::dm_group;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::forms::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let rt = crate::bridge::Rt::new(runtime.handle().clone());
    let client = demo.you.clone();
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    (World { runtime, demo, app: app.unwrap() }, cx)
}

/// Core's servers read again, and drawn.
fn draw(w: &World, cx: &mut VisualTestContext) {
    w.app.update(cx, |a, _| a.reload_servers());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn home(w: &World) -> ServerView {
    w.demo.you.servers().remove(0)
}

fn read_all(w: &World) {
    for c in w.demo.you.channels(HOME).categories.into_iter().flat_map(|k| k.channels) {
        w.demo.you.mark_read(&group_id(&c.group).unwrap());
    }
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `backend` writes to us, and core counts it.
fn writes(w: &World, backend: &impl Backend) {
    let had = home(w).unread;
    let me = dm_group(&w.demo.you.me()).unwrap();
    w.runtime.block_on(backend.send(&me, OutgoingMessage { body: "hello?".into(), ..Default::default() })).unwrap();
    until("their message", || home(w).unread > had);
}

/// Where a face or something else named is, if it's drawn.
fn at(cx: &mut VisualTestContext, name: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(name.to_string().leak())
}

fn face(cx: &mut VisualTestContext, name: &str) -> Option<Bounds<Pixels>> {
    at(cx, &format!("home-face-{name}"))
}

#[gpui_kit::test]
fn faces_with_the_count_and_the_icon_without(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    read_all(&w);
    draw(&w, cx);
    let button = at(cx, "home-button").expect("the button");
    assert!(button.top() >= px(0.) && button.bottom() <= px(HIGH), "in the bar: {button:?}");
    assert_eq!(button.center().y, px(HIGH / 2.));
    let icon = at(cx, "home-icon").expect("nobody waits: the icon");
    assert_eq!(icon.size, size(px(FACE), px(FACE)));
    assert!(at(cx, "home-count").is_none());

    // One: their face where the icon was, and the count after it.
    writes(&w, &w.demo.vanilla);
    draw(&w, cx);
    assert_eq!(face(cx, "Linus"), Some(icon));
    assert!(at(cx, "home-icon").is_none());
    assert!(at(cx, "home-count").expect("the count").left() > icon.right());

    // Six wait: the five newest in a row, the last to write at its left, and
    // the count clear of them all.
    let us = dm_group(&w.demo.you.me()).unwrap();
    for b in [&w.demo.bots[0], &w.demo.bots[1]] {
        let had = home(&w).unread;
        w.runtime.block_on(b.send_text(&us, "hello?", None)).unwrap();
        until("their message", || home(&w).unread > had);
    }
    for name in ["Bo", "Cy", "Dee"] {
        writes(&w, &w.demo.network.account(name));
    }
    draw(&w, cx);
    let faces: Vec<_> = ["Dee", "Cy", "Bo", "Grace", "Ada"].into_iter().map(|n| face(cx, n).unwrap_or_else(|| panic!("no {n}"))).collect();
    assert!(face(cx, "Linus").is_none(), "he wrote first");
    for pair in faces.windows(2) {
        assert_eq!(pair[1].left() - pair[0].left(), px(STEP));
        assert!(pair[1].center().x > pair[0].right(), "each one's middle is seen");
    }
    let count = at(cx, "home-count").unwrap();
    assert!(count.left() >= faces[4].right() && count.right() < at(cx, "home-button").unwrap().right());

    // The smallest window has room for all of it.
    assert!(count.right() < px(500.));

    // Home open: neither count nor faces, its list says it all.
    w.app.update(cx, |a, cx| a.select_server(HOME.into(), cx));
    draw(&w, cx);
    assert!(at(cx, "home-icon").is_some() && at(cx, "home-count").is_none() && face(cx, "Dee").is_none());
}

#[gpui_kit::test]
fn a_strangers_photo_is_not_asked_for(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    read_all(&w);
    let rin = w.demo.network.account("Rin");
    w.demo.network.set_profile(&rin, None, None, Some(guild_core::png::draw_emoji(96, 0xB57EDC, guild_core::png::Face::Smile)));
    writes(&w, &rin);
    writes(&w, &w.demo.vanilla);
    draw(&w, cx);
    assert!(face(cx, "Rin").is_some());
    let asked = |cx: &mut VisualTestContext, who: &Aci| w.app.update(cx, |a, _| a.photo_asked(&who.0));
    assert!(asked(cx, &w.demo.vanilla.me()), "Linus's is, whether he has one or not");
    assert!(!asked(cx, &rin.me()), "Rin waits for our answer");
}

/// A press, a move of a few pixels with the button down, and up again.
fn drag(cx: &mut VisualTestContext, from: Point<Pixels>) {
    let to = from + point(px(4.), px(0.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
}

/// (Moving a window is `unimplemented!()` in a test, so this would panic.)
#[gpui_kit::test]
fn a_shaky_click_on_home_opens_it_and_moves_no_window(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    draw(&w, cx);
    assert_ne!(w.app.update(cx, |a, _| a.selected_server.clone()), HOME);
    let home = at(cx, "home-button").unwrap();
    drag(cx, home.center());
    assert_eq!(w.app.update(cx, |a, _| a.selected_server.clone()), HOME);
}

/// A double click on the bar makes the window bigger, or what the system's
/// settings say, and a right click on Linux's has the window's menu. (Both
/// are `unimplemented!()` in a test there; on a Mac this can't fail.)
#[gpui_kit::test]
fn a_double_click_on_home_is_homes_and_a_right_click_too(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    draw(&w, cx);
    let press = |cx: &mut VisualTestContext, position, button, click_count| {
        let modifiers = Modifiers::default();
        cx.simulate_event(MouseDownEvent { position, button, modifiers, click_count, first_mouse: false });
        cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count });
        draw(&w, cx);
    };
    let home = at(cx, "home-button").unwrap();
    let there = point(home.right() - px(6.), home.center().y);
    press(cx, there, MouseButton::Left, 1);
    assert_eq!(w.app.update(cx, |a, _| a.selected_server.clone()), HOME);
    assert!(at(cx, "home-button").unwrap().right() < there.x, "narrower with nothing but the icon: the bar's there now");
    press(cx, there, MouseButton::Left, 2);
    // The menu's there only where the window's frame is ours too.
    let window = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(window, Decorations::Client { tiling: Tiling::default() });
    draw(&w, cx);
    let home = at(cx, "home-button").unwrap().center();
    press(cx, home, MouseButton::Right, 1);
}

/// The bar is over what covers the app, so Home can be pressed then: it
/// mustn't open out of sight.
#[gpui_kit::test]
fn home_puts_away_what_covers_the_app(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    draw(&w, cx);
    let home = at(cx, "home-button").unwrap().center();
    let ada = w.demo.bots[0].me();
    for cover in ["a picture", "the sticker maker", "a link code"] {
        cx.update(|window, cx| {
            w.app.update(cx, |a, cx| {
                let night_owls = a.servers.iter().find(|s| s.name == "Night Owls").unwrap().id.clone();
                a.select_server(night_owls, cx);
                match cover {
                    "a picture" => a.debug_view_face(&ada.0, "Ada", window, cx),
                    "the sticker maker" => a.open_sticker_maker(window, cx),
                    _ => a.code_came("sgnl://linkdevice?uuid=made-up&pub_key=made-up", guild_core::ids::now_ms() + 60_000, cx),
                }
                assert!(a.viewing.open.is_some() || a.maker.is_some() || a.code_here.is_some(), "{cover} is open");
            })
        });
        draw(&w, cx);
        cx.simulate_click(home, Modifiers::default());
        w.app.update(cx, |a, _| {
            assert_eq!(a.selected_server, HOME, "{cover}");
            assert!(a.viewing.open.is_none() && a.maker.is_none() && a.code_here.is_none(), "{cover} is still there");
        });
    }
}

#[gpui_kit::test]
#[should_panic(expected = "not implemented")]
fn the_rest_of_the_bar_moves_the_window(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    draw(&w, cx);
    let home = at(cx, "home-button").unwrap();
    drag(cx, point(home.right() + px(200.), home.center().y));
}

/// What covers the app starts under the bar, whose buttons still work then.
#[gpui_kit::test]
fn what_is_under_the_bar(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    draw(&w, cx);
    let room = cx.update(|window, _| room(window));
    assert_eq!(room, Bounds::new(point(px(0.), px(HIGH)), size(px(1320.), px(840. - HIGH))));
    // A Mac's traffic lights go in full screen, and Home takes their place.
    let left = at(cx, "home-button").unwrap().left();
    cx.update(|window, _| window.toggle_fullscreen());
    draw(&w, cx);
    let full = at(cx, "home-button").unwrap().left();
    if cfg!(target_os = "macos") {
        assert!(left > px(LIGHTS + 2. * 23. + LIGHT) && full < px(LIGHTS + LIGHT), "{left:?}, then {full:?}");
    } else {
        assert_eq!(left, full);
    }
}

/// A Mac's traffic lights are one size, and so are the bar and Home beside
/// them; elsewhere all of it zooms, the window's buttons too.
#[gpui_kit::test]
fn the_bar_goes_with_the_windows_buttons_at_any_zoom(cx: &mut TestAppContext) {
    cx.update(|cx| crate::zoom::init(None, cx));
    let (w, cx) = open(cx);
    // (Not from in the window, which would be left as it was.)
    let zoom = |cx: &mut VisualTestContext, percent: u16| {
        TestAppContext::update(cx, |cx| crate::zoom::choose(percent, cx));
        draw(&w, cx);
        f32::from(percent) / 100.
    };
    let sizes = |cx: &mut VisualTestContext, by: f32| {
        let (home, room) = (at(cx, "home-button").unwrap(), cx.update(|window, _| room(window)));
        [home.left(), home.top(), home.size.width, home.size.height, at(cx, "home-count").unwrap().right(), room.top()].map(|l| f32::from(l) * by)
    };
    draw(&w, cx);
    let usual = sizes(cx, 1.);
    for percent in [50, 150, 200] {
        let by = zoom(cx, percent);
        // On the screen, or in the window's own pixels. (A digit is a whole
        // number of the display's pixels wide.)
        let now = sizes(cx, if cfg!(target_os = "macos") { by } else { 1. });
        assert!(usual.iter().zip(&now).all(|(a, b)| (a - b).abs() < 1.1), "{percent}%: {now:?}, not {usual:?}");
        let (under, all) = cx.update(|window, _| (room(window), window.viewport_size()));
        assert!((under.bottom() - all.height).abs() < px(0.01) && under.size.width == all.width);
    }

    // At 200% the channels and the chat take turns, and Home is for its list.
    assert!(at(cx, "channel-composer").is_some() && at(cx, "user-panel").is_none());
    let there = at(cx, "home-button").unwrap().center().map(|l| l * 2.);
    cx.simulate_click(there, Modifiers::default());
    draw(&w, cx);
    assert_eq!(w.app.update(cx, |a, _| a.selected_server.clone()), HOME);
    assert!(at(cx, "user-panel").is_some(), "its list, not a chat of it");
}

/// The system's bar said "sigcord"; ours doesn't, but the Window menu,
/// Mission Control and a screen reader still do.
#[test]
fn the_window_keeps_its_name() {
    let mut opts = WindowOptions { titlebar: Some(TitlebarOptions { title: Some("sigcord".into()), ..Default::default() }), ..Default::default() };
    ours(&mut opts);
    let bar = opts.titlebar.unwrap();
    assert_eq!(bar.title.as_deref(), Some("sigcord"));
    assert!(bar.appears_transparent && opts.app_owns_titlebar_drag);
    // The lights' middle is the bar's.
    assert_eq!(bar.traffic_light_position.unwrap().y + px(LIGHT / 2.), px(HIGH / 2.));
}
