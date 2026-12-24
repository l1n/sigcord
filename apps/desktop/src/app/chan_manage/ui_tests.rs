//! A server channel's right-click on the demo, in a headless window: Edit
//! Channel, Permissions and Delete Channel by the tree's `can`, as the
//! phone's channel sheet has them, each opening the computer's own form.
//! And Follow on a channel's row, by core's `can_follow`: a role-gated
//! opt-in channel is followed by its role's members (the row hid Follow on
//! any role-gated channel).

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use gpui_kit::component::WindowExt as _;
use std::time::Duration;

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app as `who` of the demo (you own it; Ada moderates: Manage
/// Channels and Manage Roles; Grace has Night Shift only), in #general.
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
    let w = World { runtime, demo, app: app.unwrap() };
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

const MANAGE: [&str; 3] = ["Edit Channel", "Permissions", "Delete Channel"];

/// Of the channel admin rows, those drawn, top to bottom.
fn manage_rows(cx: &mut VisualTestContext) -> Vec<&'static str> {
    let mut v: Vec<(Pixels, &'static str)> = MANAGE.iter().filter_map(|l| bounds(cx, &format!("menu-item-{l}")).map(|b| (b.top(), *l))).collect();
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    v.into_iter().map(|(_, l)| l).collect()
}

/// #`name`'s menu, as a right-click on its row opens it.
fn right_click(w: &World, cx: &mut VisualTestContext, name: &str) {
    let row = bounds(cx, &format!("chan-row-{name}")).unwrap_or_else(|| panic!("#{name}'s row is drawn"));
    press(cx, row.center(), MouseButton::Right);
    let app = w.app.clone();
    assert!(cx.update(|_, cx| app.read(cx).chan_menu.is_some()), "#{name}'s menu opened");
}

fn click(cx: &mut VisualTestContext, label: &str) {
    let b = bounds(cx, &format!("menu-item-{label}")).unwrap_or_else(|| panic!("{label} is drawn"));
    press(cx, b.center(), MouseButton::Left);
}

fn dialog(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| window.has_active_dialog(cx))
}

fn close_dialogs(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.close_all_dialogs(cx));
    draw(cx);
}

/// The owner: all three, after the notification items, each opening its
/// form; the channel stays until the question's answered.
#[gpui_kit::test]
fn edit_permissions_and_delete_open_their_forms(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    right_click(&w, cx, "memes");
    assert_eq!(manage_rows(cx), MANAGE);
    let mute = bounds(cx, "menu-item-Notification Settings").expect("the notification rows").top();
    assert!(bounds(cx, "menu-item-Edit Channel").unwrap().top() > mute, "after them, as Discord orders it");

    click(cx, "Edit Channel");
    let app = w.app.clone();
    assert!(cx.update(|_, cx| app.read(cx).chan_menu.is_none()), "the click closes the menu");
    assert!(dialog(cx), "#memes' settings");
    assert!(bounds(cx, "channel-page-open-Overview").is_some(), "on its overview");
    close_dialogs(cx);

    right_click(&w, cx, "memes");
    click(cx, "Permissions");
    assert!(dialog(cx) && bounds(cx, "channel-page-open-Permissions").is_some(), "the same settings, on Permissions");
    close_dialogs(cx);

    right_click(&w, cx, "memes");
    click(cx, "Delete Channel");
    assert!(dialog(cx), "core's question first");
    close_dialogs(cx);
    cx.executor().advance_clock(Duration::from_millis(500));
    draw(cx);
    assert!(w.demo.you.manifest(&w.demo.server).unwrap().channels.iter().any(|c| c.name == "memes"), "not deleted unasked");
}

/// Grace manages nothing: none of them. With a role that manages channels
/// but not roles: Edit and Delete, no Permissions (overrides are
/// manage_roles in core).
#[gpui_kit::test]
fn each_by_its_permission(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[1].clone());
    right_click(&w, cx, "general");
    assert!(manage_rows(cx).is_empty());
    press(cx, point(px(1000.), px(420.)), MouseButton::Left);

    let (you, sid, grace) = (w.demo.you.clone(), w.demo.server.clone(), w.demo.bots[1].me());
    w.runtime.block_on(async {
        let chiefs = you.create_role(&sid, "Chiefs", 0, guild_core::Permissions::MANAGE_CHANNELS, false).await.unwrap();
        you.set_role(&sid, &grace, &chiefs, true).await.unwrap();
    });
    let app = w.app.clone();
    until(cx, "Grace manages channels", |cx| cx.update(|_, cx| app.read(cx).tree.can.manage_channels));
    right_click(&w, cx, "general");
    assert_eq!(manage_rows(cx), ["Edit Channel", "Delete Channel"]);
}

/// A role-gated opt-in channel: Grace, who has its role, is offered Follow
/// on its row (core's `can_follow`), and a click follows it.
#[gpui_kit::test]
fn follow_on_a_role_gated_channel_goes_by_what_we_can_see(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[1].clone());
    let (you, sid) = (w.demo.you.clone(), w.demo.server.clone());
    let night = you.manifest(&sid).unwrap().channels.iter().find(|c| c.name == "night-shift").unwrap().id.clone();
    w.runtime.block_on(you.edit_channel(&sid, &night, guild_core::client::ChannelEdit { opt_in: Some(true), ..Default::default() })).unwrap();
    let app = w.app.clone();
    let row = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.name == "night-shift").cloned());
    until(cx, "#night-shift opt-in, ours to follow", |cx| row(cx).is_some_and(|c| c.locked && c.opt_in && !c.joined && c.can_follow));
    let at = bounds(cx, "chan-row-night-shift").expect("its row").center();
    press(cx, at, MouseButton::Left);
    let grace = w.demo.bots[1].me();
    until(cx, "Grace follows it", |_| you.manifest(&sid).is_some_and(|m| m.members.get(&grace).is_some_and(|mm| mm.follows.contains(&night))));
}

/// Ada lists #night-shift (she manages channels) without its role: no
/// Follow, and a click on its row does nothing.
#[gpui_kit::test]
fn no_follow_where_the_role_is_missing(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[0].clone());
    let (you, sid) = (w.demo.you.clone(), w.demo.server.clone());
    let night = you.manifest(&sid).unwrap().channels.iter().find(|c| c.name == "night-shift").unwrap().id.clone();
    w.runtime.block_on(you.edit_channel(&sid, &night, guild_core::client::ChannelEdit { opt_in: Some(true), ..Default::default() })).unwrap();
    let app = w.app.clone();
    let row = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.name == "night-shift").cloned());
    until(cx, "#night-shift listed, opt-in", |cx| row(cx).is_some_and(|c| c.locked && c.opt_in));
    assert!(!row(cx).unwrap().can_follow, "Ada can't see into it");
    let at = bounds(cx, "chan-row-night-shift").expect("its row").center();
    press(cx, at, MouseButton::Left);
    cx.executor().advance_clock(Duration::from_millis(500));
    draw(cx);
    let ada = w.demo.bots[0].me();
    assert!(!you.manifest(&sid).unwrap().members[&ada].follows.contains(&night));
}
