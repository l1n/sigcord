//! Developer Mode on the demo, in a headless window (see DESIGN.md,
//! Developer Mode): its switch in User Settings, the ids at the foot of a
//! channel's and the server's menus, and a message's right-click with its
//! text and ids. What each item says and copies is core's
//! (`copy_items`); here, that the app draws those and puts each on the
//! clipboard. The test platform keeps its clipboard to itself.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use std::time::Duration;

struct World {
    _runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app on a fresh demo world, in #general with its messages.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (demo.you.clone(), crate::bridge::Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { _runtime: runtime, demo, app: app.unwrap() };
    let (app, sid) = (w.app.clone(), w.demo.server.0.clone());
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        })
    });
    until(cx, "#general's messages", |cx| cx.update(|_, cx| app.read(cx).messages.iter().any(|m| !m.body.is_empty())));
    (w, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = std::time::Instant::now();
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

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton) {
    cx.simulate_event(MouseMoveEvent { position: at, modifiers: Modifiers::default(), pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1 });
    draw(cx);
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
}

/// Click a row of a menu by its label; what it put on the clipboard.
fn copy(cx: &mut VisualTestContext, label: &str) -> String {
    let b = bounds(cx, &format!("copy-row-{label}")).unwrap_or_else(|| panic!("{label} is drawn"));
    press(cx, b.center(), MouseButton::Left);
    cx.update(|_, cx| cx.read_from_clipboard()).and_then(|c| c.text()).unwrap_or_default()
}

fn developer_mode(w: &World, cx: &mut VisualTestContext, on: bool) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_developer_mode(on, cx)));
    draw(cx);
}

/// User Settings' switch turns it on and off, in core.
#[gpui_kit::test]
fn the_switch_in_user_settings(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    cx.update(|window, cx| {
        safety::open_user_settings(app.clone(), window, cx);
    });
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(150));
        draw(cx);
    }
    assert!(!w.demo.you.developer_mode(), "off until turned on");
    // Near the page's foot: scrolled down to, as a person would, until
    // it stops moving.
    let first = bounds(cx, "developer-mode").expect("the switch is drawn").center();
    let mut at = first;
    for _ in 0..40 {
        let delta = ScrollDelta::Pixels(point(px(0.), px(-200.)));
        cx.simulate_event(ScrollEvent { position: point(px(660.), px(420.)), delta, ..Default::default() });
        draw(cx);
        let now = bounds(cx, "developer-mode").expect("the switch is drawn").center();
        if now == at {
            break;
        }
        at = now;
    }
    press(cx, at, MouseButton::Left);
    assert!(w.demo.you.developer_mode(), "a click on the switch, at {at:?} (first drawn at {first:?})");
    press(cx, at, MouseButton::Left);
    assert!(!w.demo.you.developer_mode());
}

/// A channel's menu ends with its ids while Developer Mode is on, each
/// copied by a click that closes the menu; the server's menu too.
#[gpui_kit::test]
fn the_channel_and_server_menus_copy_their_ids(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let general = cx.update(|_, cx| app.read(cx).current_channel().cloned()).expect("#general");
    let open_menu = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| app.update(cx, |a, cx| a.debug_chan_menu("general", point(px(200.), px(120.)), cx)));
        draw(cx);
    };
    open_menu(cx);
    assert!(cx.update(|_, cx| app.read(cx).chan_menu.is_some()));
    assert!(bounds(cx, "copy-row-Copy Channel ID").is_none(), "no ids while it's off");

    developer_mode(&w, cx, true);
    open_menu(cx);
    assert_eq!(copy(cx, "Copy Channel ID"), general.id);
    assert!(cx.update(|_, cx| app.read(cx).chan_menu.is_none()), "the click closes the menu");
    open_menu(cx);
    assert_eq!(copy(cx, "Copy Signal Group ID"), general.group);

    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.server_menu = true;
            cx.notify()
        })
    });
    draw(cx);
    assert_eq!(copy(cx, "Copy Server ID"), w.demo.server.0);
    assert!(!cx.update(|_, cx| app.read(cx).server_menu));
}

/// A right-click on a message: its text with Developer Mode off, and its
/// text and ids with it on.
#[gpui_kit::test]
fn a_messages_right_click_copies_its_text_and_ids(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let menu = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).copy_menu.clone());
    // Up the list from the composer until a right-click lands on a
    // message with text.
    let mut spot = None;
    for k in 0..40 {
        let at = point(px(700.), px(760. - 16. * k as f32));
        press(cx, at, MouseButton::Right);
        if menu(cx).is_some() {
            spot = Some(at);
            break;
        }
    }
    let at = spot.expect("a right-click on a message opens its menu");
    let m = menu(cx).unwrap();
    assert_eq!(m.items.iter().map(|i| (i.label.as_str(), i.id)).collect::<Vec<_>>(), [("Copy Text", false)], "only its text while Developer Mode is off");
    let text = m.items[0].text.clone();
    assert_eq!(copy(cx, "Copy Text"), text);
    assert!(menu(cx).is_none(), "the click closes it");

    developer_mode(&w, cx, true);
    press(cx, at, MouseButton::Right);
    let m = menu(cx).expect("its menu again");
    let labels: Vec<&str> = m.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels[..3], ["Copy Text", "Copy Message Timestamp", "Copy Author ID"]);
    let author = m.items[2].text.clone();
    assert!(cx.update(|_, cx| app.read(cx).messages.iter().any(|v| v.author == author && v.body == text)), "the message's own author");
    let stamp = copy(cx, "Copy Message Timestamp");
    assert!(stamp.parse::<u64>().is_ok(), "{stamp}");
    press(cx, at, MouseButton::Right);
    assert_eq!(copy(cx, "Copy Author ID"), author);
}
