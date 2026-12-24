//! The mute and notification rows of the computer's menus, on the demo in
//! a headless window: core's rows (guild_core::notify_menu), in its order,
//! in the server's menu, a channel's, a category's and a 1:1 chat's, each
//! row's page and what its choices set. They had two rows opening one
//! page on the server menu, every choice inline on a channel's, and none
//! on a category's.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::views::{NotifyLevel, NotifySetting};
use std::time::Duration;

struct World {
    _runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app as `who` of the demo (you own it; Grace has Night Shift only),
/// in #general.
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

fn click(cx: &mut VisualTestContext, selector: &str) {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    press(cx, b.center(), MouseButton::Left);
}

/// Which of `labels` are drawn as menu rows, top to bottom.
fn rows(cx: &mut VisualTestContext, labels: &[&str]) -> Vec<String> {
    let mut v: Vec<(Pixels, String)> = labels.iter().filter_map(|l| bounds(cx, &format!("menu-item-{l}")).map(|b| (b.top(), l.to_string()))).collect();
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    v.into_iter().map(|(_, l)| l).collect()
}

/// A page's choices drawn, top to bottom.
fn choices(cx: &mut VisualTestContext, labels: &[&str]) -> Vec<String> {
    let mut v: Vec<(Pixels, String)> = labels.iter().filter_map(|l| bounds(cx, &format!("notify-item-{l}")).map(|b| (b.top(), l.to_string()))).collect();
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    v.into_iter().map(|(_, l)| l).collect()
}

const LENGTHS: [&str; 6] = ["For 15 Minutes", "For 1 Hour", "For 3 Hours", "For 8 Hours", "For 24 Hours", "Until I turn it back on"];
const LEVELS: [&str; 5] = ["Use Server Default", "Use Category Default", "All Messages", "Only @mentions", "Nothing"];

/// The server's menu: core's Mute Server and Notification Settings, one
/// row each (they opened the same page); Notification Settings' page has
/// the server's levels, and one picked sets it and closes the menu.
#[gpui_kit::test]
fn the_server_menu_has_cores_rows_and_their_pages(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let (app, you, sid) = (w.app.clone(), w.demo.you.clone(), w.demo.server.clone());
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_server_menu(cx)));
    draw(cx);
    assert_eq!(rows(cx, &["Mute Server", "Unmute Server", "Notification Settings"]), ["Mute Server", "Notification Settings"]);
    click(cx, "menu-item-Notification Settings");
    assert!(cx.update(|_, cx| app.read(cx).server_menu), "a page of the menu");
    assert_eq!(choices(cx, &LEVELS), ["All Messages", "Only @mentions", "Nothing"], "nothing above a server");
    assert!(bounds(cx, "menu-item-Mute Server").is_none(), "the page takes the menu's place");
    click(cx, "notify-item-Only @mentions");
    assert!(!cx.update(|_, cx| app.read(cx).server_menu), "a pick closes it");
    assert_eq!(you.notify_setting(sid.as_str()).level, NotifyLevel::Mentions);

    // Opened again: its rows, not the page last open.
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_server_menu(cx)));
    draw(cx);
    assert_eq!(rows(cx, &["Mute Server", "Notification Settings"]), ["Mute Server", "Notification Settings"]);
    click(cx, "menu-item-Mute Server");
    assert_eq!(choices(cx, &LENGTHS), LENGTHS, "core's lengths, Discord's For 3 Hours among them");
    click(cx, "server-menu-notify-back");
    assert_eq!(rows(cx, &["Mute Server", "Notification Settings"]), ["Mute Server", "Notification Settings"], "back to the rows");
}

/// A channel's menu: Mute Channel's lengths, one picked mutes it that
/// long; muted, Unmute Channel says until when and undoes it at once.
/// Its levels' first follows its category, as Discord's.
#[gpui_kit::test]
fn a_channels_menu_mutes_and_unmutes(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    let group = cx.update(|_, cx| app.read(cx).debug_group_b64("general")).expect("#general");
    let open = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| app.update(cx, |a, cx| a.debug_chan_menu("general", point(px(200.), px(120.)), cx)));
        draw(cx);
    };
    open(cx);
    assert_eq!(rows(cx, &["Mute Channel", "Unmute Channel", "Notification Settings"]), ["Mute Channel", "Notification Settings"]);
    assert!(bounds(cx, "notify-item-For 1 Hour").is_none(), "no longer inline");
    click(cx, "menu-item-Notification Settings");
    assert_eq!(choices(cx, &LEVELS), ["Use Category Default", "All Messages", "Only @mentions", "Nothing"]);
    click(cx, "chan-menu-notify-back");
    click(cx, "menu-item-Mute Channel");
    click(cx, "notify-item-For 3 Hours");
    assert!(cx.update(|_, cx| app.read(cx).chan_menu.is_none()));
    let you = w.demo.you.clone();
    let until_ms = you.notify_setting(&group).muted_until.expect("muted");
    assert!(until_ms > notify::now_ms() + 3 * 3_500_000 && until_ms <= notify::now_ms() + 3 * 3_600_000, "{until_ms}");

    open(cx);
    assert_eq!(rows(cx, &["Mute Channel", "Unmute Channel", "Notification Settings"]), ["Unmute Channel", "Notification Settings"]);
    click(cx, "menu-item-Unmute Channel");
    assert!(cx.update(|_, cx| app.read(cx).chan_menu.is_none()));
    assert_eq!(you.notify_setting(&group).muted_until, None);
}

/// A category's menu is everyone's now, for its rows: Grace (no Manage
/// Channels) mutes Info, and its channel shows muted; the manager's rows
/// stay the manager's.
#[gpui_kit::test]
fn anyone_mutes_a_category(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[1].clone());
    let (app, grace, sid) = (w.app.clone(), w.demo.bots[1].clone(), w.demo.server.clone());
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_cat_menu("Info", point(px(200.), px(200.)), cx)));
    draw(cx);
    assert_eq!(rows(cx, &["Mute Category", "Notification Settings"]), ["Mute Category", "Notification Settings"]);
    assert!(bounds(cx, "menu-item-Edit Category").is_none(), "Edit Category is the manager's");
    click(cx, "menu-item-Mute Category");
    click(cx, "notify-item-Until I turn it back on");
    assert!(cx.update(|_, cx| app.read(cx).cat_menu.is_none()));
    let info = grace.channels(sid.as_str()).categories.into_iter().find(|c| c.name == "Info").expect("Info");
    let key = guild_core::notify_menu::category_target(sid.as_str(), info.id.as_deref().unwrap());
    assert_eq!(grace.notify_setting(&key), NotifySetting { level: NotifyLevel::Default, muted_until: Some(u64::MAX) });
    until(cx, "its channels muted", |_| grace.channels(sid.as_str()).categories.iter().find(|c| c.name == "Info").is_some_and(|c| c.channels.iter().all(|ch| ch.muted)));

    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_cat_menu("Info", point(px(200.), px(200.)), cx)));
    draw(cx);
    assert_eq!(rows(cx, &["Mute Category", "Unmute Category"]), ["Unmute Category"]);
}

/// The manager's category menu: core's rows first, then theirs.
#[gpui_kit::test]
fn a_managers_category_menu_has_both(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_cat_menu("Info", point(px(200.), px(200.)), cx)));
    draw(cx);
    assert_eq!(
        rows(cx, &["Delete Category", "Edit Category", "Notification Settings", "Mute Category"]),
        ["Mute Category", "Notification Settings", "Edit Category", "Delete Category"]
    );
}

/// A 1:1 chat's menu: only Mute @name, as Discord's and Signal's.
#[gpui_kit::test]
fn a_dms_menu_names_who_its_with(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.select_server(HOME.into(), cx)));
    until(cx, "Grace's chat in Home", |cx| cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| &c.channels).any(|c| c.name == "Grace" && c.kind == "dm")));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_chan_menu("Grace", point(px(210.), px(300.)), cx)));
    draw(cx);
    assert_eq!(rows(cx, &["Mute @Grace", "Mute Conversation", "Notification Settings"]), ["Mute @Grace"]);
}
