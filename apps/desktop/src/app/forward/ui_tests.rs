//! Forward on the demo, in a headless window (see
//! docs/design/forwarding.md): from a message's right-click and its bar,
//! the picker of chats, a search in it, and what's sent. What may go, where
//! to and what's in it are core's, and tested there.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use std::time::Duration;

pub(in crate::app) struct World {
    pub(in crate::app) _runtime: tokio::runtime::Runtime,
    pub(in crate::app) demo: guild_core::demo::Demo,
    pub(in crate::app) app: Entity<GuildApp>,
}

/// The app on a fresh demo world, in #general.
pub(in crate::app) fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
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
    cx.update(|window, _| window.activate_window());
    let w = World { _runtime: runtime, demo, app: app.unwrap() };
    let (app, sid) = (w.app.clone(), w.demo.server.0.clone());
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        })
    });
    until(cx, "#general's messages", |cx| cx.update(|_, cx| app.read(cx).messages.iter().any(|m| m.actions.can_forward && !m.body.is_empty())));
    (w, cx)
}

pub(in crate::app) fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

pub(in crate::app) fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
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

pub(in crate::app) fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton) {
    let modifiers = Modifiers::default();
    cx.simulate_event(MouseMoveEvent { position: at, modifiers, pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: at, modifiers, button, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { position: at, modifiers, button, click_count: 1 });
    draw(cx);
}

pub(in crate::app) fn bounds(cx: &mut VisualTestContext, selector: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).filter(|b| b.size.height > px(0.))
}

pub(in crate::app) fn click(cx: &mut VisualTestContext, selector: &str) {
    let at = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} isn't drawn")).center();
    press(cx, at, MouseButton::Left);
}

/// The newest message with text to forward that's on screen, and its row.
fn a_message(w: &World, cx: &mut VisualTestContext) -> (MessageView, Bounds<Pixels>) {
    let app = w.app.clone();
    let (msgs, pane): (Vec<MessageView>, _) = cx.update(|_, cx| (app.read(cx).messages.to_vec(), app.read(cx).scroll.bounds()));
    let row = |m: &MessageView, cx: &mut VisualTestContext| bounds(cx, &format!("message-{}", m.sent_at)).filter(|b| b.top() >= pane.top() && b.bottom() <= pane.bottom());
    msgs.iter().rev().filter(|m| m.actions.can_forward && !m.body.is_empty()).find_map(|m| Some((m.clone(), row(m, cx)?))).expect("a message on screen")
}

fn bodies(w: &World, chat: &str) -> Vec<String> {
    let t = w.demo.you.share_targets().into_iter().find(|t| t.name == chat).expect("the chat");
    w.demo.you.messages(&group_id(&t.group).unwrap(), 5, None).into_iter().map(|m| m.body).collect()
}

#[gpui_kit::test]
fn the_menu_forwards_to_the_chats_picked(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (m, row) = a_message(&w, cx);
    press(cx, point(row.left() + px(300.), row.bottom() - px(4.)), MouseButton::Right);
    click(cx, "message-forward");
    until(cx, "the picker", |cx| bounds(cx, "forward-send").is_some());
    assert!(cx.update(|_, cx| w.app.read(cx).copy_menu.is_none()), "its menu closed");
    // Send does nothing until a chat is picked.
    click(cx, "forward-send");
    assert!(bounds(cx, "forward-send").is_some());

    // The search has the keys; core finds.
    cx.simulate_input("family");
    draw(cx);
    let form = cx.update(|_, cx| w.app.read(cx).forwarding.clone().unwrap().upgrade().unwrap());
    let shown = cx.update(|_, cx| form.read(cx).debug_shown(cx));
    assert_eq!(shown.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Family"]);
    click(cx, "forward-row-Family");
    click(cx, "forward-note");
    cx.simulate_input("look at this");
    drop(form);
    click(cx, "forward-send");
    until(cx, "sent, said and closed", |cx| cx.update(|_, cx| w.app.read(cx).notice.as_ref().is_some_and(|n| n.0 == "Forwarded to Family")) && bounds(cx, "forward-send").is_none());
    let sent = bodies(&w, "Family");
    assert_eq!(sent[sent.len() - 2..], [m.body.clone(), "look at this".into()]);
}

/// The bar over a message has it too, and one core won't send says why in
/// the picker, which stays.
#[gpui_kit::test]
fn the_bar_has_it_and_a_refusal_is_said(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    // One whose writer we have, to delete it.
    let g = cx.update(|_, cx| w.app.read(cx).selected_gid()).unwrap();
    w._runtime.block_on(w.demo.bots[0].send_text(&g, "forward this", None)).unwrap();
    // On screen: scrolled to, a draw after it came.
    until(cx, "Ada's", |cx| a_message(&w, cx).0.body == "forward this");
    let (m, row) = a_message(&w, cx);
    cx.simulate_event(MouseMoveEvent { position: row.center(), modifiers: Default::default(), pressed_button: None });
    draw(cx);
    click(cx, &format!("act-forward-{}", m.sent_at));
    until(cx, "the picker", |cx| bounds(cx, "forward-send").is_some());
    // Deleted by its writer while the picker is open.
    w._runtime.block_on(w.demo.bots[0].delete_message(&g, m.sent_at)).unwrap();
    let you = w.demo.you.clone();
    until(cx, "deleted", |_| you.messages(&g, 200, None).iter().any(|x| x.sent_at == m.sent_at && x.deleted));
    cx.simulate_input("family");
    draw(cx);
    click(cx, "forward-row-Family");
    let before = bodies(&w, "Family");
    click(cx, "forward-send");
    let form = cx.update(|_, cx| w.app.read(cx).forwarding.clone().unwrap().upgrade().unwrap());
    until(cx, "why not", |cx| cx.update(|_, cx| form.read(cx).debug_said() == Some(guild_core::forward::CANT.text())));
    assert_eq!(bodies(&w, "Family"), before);
}
