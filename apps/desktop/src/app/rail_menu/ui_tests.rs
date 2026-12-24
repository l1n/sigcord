//! A server's right-click on the rail, on the demo in a headless window:
//! the phone's long-press sheet's items (server_sheet.dart), by the same
//! core flags and in its order, each doing what the sheet's does. It had
//! only Developer Mode's ids.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use gpui_kit::component::WindowExt as _;
use std::time::Duration;

struct World {
    _runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app as `who` of the demo (you own it; Ada moderates; Grace has
/// Night Shift only), in #general.
fn open_as(cx: &mut TestAppContext, who: fn(&guild_core::demo::Demo) -> Client) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (who(&demo), crate::bridge::Rt::new(runtime.handle().clone()));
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
    until(cx, "#general open", |cx| cx.update(|_, cx| app.read(cx).current_channel().is_some_and(|c| c.name == "general")));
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

const ITEMS: [&str; 7] = ["Mark As Read", "Mute Server", "Unmute Server", "Notification Settings", "Server Settings", "Copy Invite Link", "Leave Server"];

/// The sheet's items drawn, top to bottom.
fn items(cx: &mut VisualTestContext) -> Vec<&'static str> {
    let mut v: Vec<(Pixels, &'static str)> = ITEMS.iter().filter_map(|l| bounds(cx, &format!("menu-item-{l}")).map(|b| (b.top(), *l))).collect();
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    v.into_iter().map(|(_, l)| l).collect()
}

/// A right-click on the demo server's icon.
fn right_click(w: &World, cx: &mut VisualTestContext) {
    let icon = bounds(cx, "rail-server-Night Owls").expect("the server's icon");
    press(cx, icon.center(), MouseButton::Right);
    let app = w.app.clone();
    assert!(cx.update(|_, cx| app.read(cx).rail_menu.is_some()), "its menu opened");
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    press(cx, b.center(), MouseButton::Left);
}

fn menu_open(w: &World, cx: &mut VisualTestContext) -> bool {
    let app = w.app.clone();
    cx.update(|_, cx| app.read(cx).rail_menu.is_some())
}

/// The owner's: Mark As Read, Mute Server, Notification Settings, Server
/// Settings and Copy Invite Link, in the sheet's order; no Leave (the owner hands the server
/// on first). Mark As Read reads the server and then rests; Copy Invite
/// Link copies core's link.
#[gpui_kit::test]
fn the_owners_menu_reads_and_copies_the_link(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let (you, sid) = (w.demo.you.clone(), w.demo.server.clone());
    until(cx, "something to read, and the link on", |_| {
        let t = you.channels(sid.as_str());
        t.can_mark_read && t.invite_link.is_some()
    });
    right_click(&w, cx);
    assert_eq!(items(cx), ["Mark As Read", "Mute Server", "Notification Settings", "Server Settings", "Copy Invite Link"]);

    click(cx, "menu-item-Mark As Read");
    assert!(!menu_open(&w, cx), "the click closes it");
    until(cx, "the server read", |_| !you.channels(sid.as_str()).can_mark_read);
    right_click(&w, cx);
    assert!(bounds(cx, "menu-item-Mark As Read").is_none());
    click(cx, "rail-menu-read-resting");
    assert!(menu_open(&w, cx), "nothing to read: it rests, and the menu stays");

    click(cx, "menu-item-Copy Invite Link");
    assert!(!menu_open(&w, cx));
    let copied = cx.update(|_, cx| cx.read_from_clipboard()).and_then(|c| c.text());
    assert_eq!(copied, you.channels(sid.as_str()).invite_link);
}

/// Mute Server offers its lengths, as the sheet's does; muted, the menu
/// offers Unmute Server, which undoes it at once.
#[gpui_kit::test]
fn mute_offers_its_lengths_and_unmute_undoes_it(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let (you, sid) = (w.demo.you.clone(), w.demo.server.clone());
    right_click(&w, cx);
    click(cx, "menu-item-Mute Server");
    assert!(menu_open(&w, cx), "a page of the menu");
    click(cx, "notify-item-For 1 Hour");
    assert!(!menu_open(&w, cx));
    let until_ms = you.notify_setting(sid.as_str()).muted_until.expect("muted");
    assert!(until_ms > notify::now_ms() + 3_000_000 && until_ms <= notify::now_ms() + 3_600_000);

    let app = w.app.clone();
    until(cx, "the rail says muted", |cx| cx.update(|_, cx| app.read(cx).servers.iter().any(|s| s.id == sid.0 && s.muted)));
    right_click(&w, cx);
    assert_eq!(items(cx)[1], "Unmute Server");
    click(cx, "menu-item-Unmute Server");
    assert!(!menu_open(&w, cx));
    assert_eq!(you.notify_setting(sid.as_str()).muted_until, None);
}

/// From Home, the server not open: its own flags (its tree read when the
/// menu opens), and Server Settings opens the server, then its settings.
#[gpui_kit::test]
fn server_settings_opens_the_server_first(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.select_server(HOME.into(), cx)));
    until(cx, "Home", |cx| cx.update(|_, cx| app.read(cx).selected_server == HOME));
    right_click(&w, cx);
    assert!(items(cx).contains(&"Server Settings"), "the server's caps, not Home's");
    click(cx, "menu-item-Server Settings");
    assert!(cx.update(|_, cx| app.read(cx).selected_server == w.demo.server.0), "the server opened");
    assert!(cx.update(|window, cx| window.has_active_dialog(cx)), "its settings");
}

/// Grace (no admin powers) may leave: Leave Server asks core's question
/// first, and Cancel keeps her in.
#[gpui_kit::test]
fn a_member_may_leave_after_the_question(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[1].clone());
    right_click(&w, cx);
    let shown = items(cx);
    // Mark As Read first, or resting there (not one of these).
    let mute = usize::from(shown[0] == "Mark As Read");
    assert_eq!(shown[mute], "Mute Server", "{shown:?}");
    assert_eq!(shown.last(), Some(&"Leave Server"), "{shown:?}");
    click(cx, "menu-item-Leave Server");
    assert!(!menu_open(&w, cx));
    assert!(cx.update(|window, cx| window.has_active_dialog(cx)), "it asks first");
    cx.update(|window, cx| window.close_dialog(cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    draw(cx);
    assert!(w.demo.bots[1].servers().iter().any(|v| v.id == w.demo.server.0), "still in the server");
}
