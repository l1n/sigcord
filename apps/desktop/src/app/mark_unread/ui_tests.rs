//! Mark Unread on the demo, in a headless window (see DESIGN.md,
//! Navigation: Mark Unread): Alt+click on someone else's message, its
//! right-click menu's Mark Unread, and a channel's menu. What's offered
//! and what it does are core's; here, that the app draws and wires them,
//! that the NEW line and bar move to the message marked, and that the
//! open channel stays unread until it's opened again.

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

/// The app on a fresh demo world, in #general with its messages, read.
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
    // In front, where the open chat is seen (the test platform's windows
    // start behind).
    cx.update(|window, _| window.activate_window());
    let w = World { _runtime: runtime, demo, app: app.unwrap() };
    let (app, sid) = (w.app.clone(), w.demo.server.0.clone());
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        })
    });
    until(cx, "#general's messages, read", |cx| cx.update(|_, cx| app.read(cx).messages.iter().any(|m| !m.is_me) && general(app.read(cx)).unread == 0));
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

/// Some frames, for anything that would read the channel to have done it.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..6 {
        cx.executor().advance_clock(Duration::from_millis(100));
        draw(cx);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton, modifiers: Modifiers) {
    cx.simulate_event(MouseMoveEvent { position: at, modifiers, pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: at, modifiers, button, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { position: at, modifiers, button, click_count: 1 });
    draw(cx);
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
}

fn general(a: &GuildApp) -> ChannelView {
    a.tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.name == "general").cloned().expect("#general")
}

/// The newest message from someone else that's on screen, and where.
fn theirs(w: &World, cx: &mut VisualTestContext) -> (MessageView, Point<Pixels>) {
    let app = w.app.clone();
    let msgs: Vec<MessageView> = cx.update(|_, cx| app.read(cx).messages.to_vec());
    for m in msgs.iter().rev().filter(|m| !m.is_me && m.actions.can_mark_unread) {
        if let Some(b) = bounds(cx, &format!("message-{}", m.sent_at)).filter(|b| b.size.height > px(0.) && b.top() > px(60.) && b.bottom() < px(760.)) {
            // Low in its row, past the avatar and short of the hover bar.
            return (m.clone(), point(b.left() + px(300.), b.bottom() - px(4.)));
        }
    }
    panic!("no message of someone else's on screen");
}

fn read(w: &World, cx: &mut VisualTestContext) -> ChannelView {
    let app = w.app.clone();
    cx.update(|_, cx| general(app.read(cx)))
}

fn new_line_at(w: &World, cx: &mut VisualTestContext) -> Option<u64> {
    let app = w.app.clone();
    cx.update(|_, cx| app.read(cx).jumps.visit.as_ref().filter(|v| !v.dismissed).map(|v| v.marker.sent_at))
}

/// Alt+click marks it unread: the NEW line and bar move to it, #general
/// counts it, and it stays so while #general is open. Opened again, it's
/// read. A plain click marks nothing.
#[gpui_kit::test]
fn alt_click_marks_a_message_unread_until_the_channel_is_opened_again(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (m, at) = theirs(&w, cx);
    press(cx, at, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert_eq!(read(&w, cx).unread, 0, "a plain click marks nothing");

    press(cx, at, MouseButton::Left, Modifiers { alt: true, ..Default::default() });
    let app = w.app.clone();
    until(cx, "marked unread", |cx| cx.update(|_, cx| general(app.read(cx)).unread > 0));
    assert_eq!(new_line_at(&w, cx), Some(m.sent_at), "the NEW line and bar start there");
    assert!(bounds(cx, "unread-bar").is_some(), "the bar shows");
    assert!(bounds(cx, "new-line").is_some(), "the line shows");
    let count = read(&w, cx).unread;

    // The open channel redraws and reads its messages; this stays unread.
    settle(cx);
    let app2 = w.app.clone();
    cx.update(|_, cx| {
        app2.update(cx, |a, cx| {
            a.reload_messages();
            cx.notify()
        })
    });
    settle(cx);
    assert_eq!(read(&w, cx).unread, count, "still unread while it's open");
    assert!(w.demo.you.holds_unread(&group_id(&m.group).unwrap()));

    // Leave and come back: read, its NEW line where it was marked.
    cx.update(|_, cx| app2.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
    settle(cx);
    assert!(read(&w, cx).unread > 0, "still unread from elsewhere");
    cx.update(|_, cx| app2.update(cx, |a, cx| a.debug_select_channel("general", cx)));
    until(cx, "read on coming back", |cx| cx.update(|_, cx| general(app2.read(cx)).unread == 0));
    assert_eq!(new_line_at(&w, cx), Some(m.sent_at));

    // Tapped again, all read: a new visit with no line, as core's open_chat
    // says (the phone kept the old one).
    cx.update(|_, cx| app2.update(cx, |a, cx| a.debug_select_channel("general", cx)));
    settle(cx);
    assert_eq!(new_line_at(&w, cx), None);
}

/// The open chat is read only while the window is in front, as the
/// phone's is only while the app is: what comes while it's behind stays
/// unread (and notifies), and is read once it's back.
#[gpui_kit::test]
fn the_open_chat_is_read_only_while_in_front(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    cx.deactivate_window();
    let app = w.app.clone();
    let gid = group_id(&read(&w, cx).group).unwrap();
    w._runtime.block_on(w.demo.bots[0].send_text(&gid, "while you were away", None)).unwrap();
    until(cx, "it arrives", |cx| cx.update(|_, cx| app.read(cx).messages.iter().any(|m| m.body == "while you were away")));
    settle(cx);
    assert!(read(&w, cx).unread > 0, "not seen while the window is behind");
    cx.update(|window, _| window.activate_window());
    until(cx, "read once it's in front", |cx| cx.update(|_, cx| general(app.read(cx)).unread == 0));
}

/// The right-click menu has Mark Unread on someone else's message, first.
#[gpui_kit::test]
fn the_message_menu_marks_it_unread(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (m, at) = theirs(&w, cx);
    press(cx, at, MouseButton::Right, Modifiers::default());
    let row = bounds(cx, "message-mark-unread").expect("Mark Unread is in the menu");
    press(cx, row.center(), MouseButton::Left, Modifiers::default());
    let app = w.app.clone();
    until(cx, "marked unread", |cx| cx.update(|_, cx| general(app.read(cx)).unread > 0 && app.read(cx).copy_menu.is_none()));
    assert_eq!(new_line_at(&w, cx), Some(m.sent_at));
    // Our own message's menu doesn't have it.
    let mine = cx.update(|_, cx| app.read(cx).messages.iter().rev().find(|m| m.is_me && !m.body.is_empty()).map(|m| m.sent_at));
    if let Some(b) = mine.and_then(|t| bounds(cx, &format!("message-{t}"))).filter(|b| b.top() > px(60.) && b.bottom() < px(760.)) {
        press(cx, point(b.left() + px(300.), b.bottom() - px(4.)), MouseButton::Right, Modifiers::default());
        assert!(bounds(cx, "message-mark-unread").is_none(), "ours never count as unread");
    }
}

/// A channel's menu: Mark Unread where there's nothing to read; marked,
/// it offers Mark As Read instead, and stays marked while it's open.
#[gpui_kit::test]
fn the_channel_menu_marks_it_unread(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_chan_menu("general", point(px(200.), px(230.)), cx)));
    draw(cx);
    assert!(!read(&w, cx).can_mark_read, "nothing to read");
    let row = bounds(cx, "chan-menu-unread").expect("Mark Unread is in the menu");
    press(cx, row.center(), MouseButton::Left, Modifiers::default());
    until(cx, "marked", |cx| cx.update(|_, cx| general(app.read(cx)).marked_unread));
    settle(cx);
    let c = read(&w, cx);
    assert!(c.marked_unread && c.can_mark_read && !c.can_mark_unread, "held while it's open");
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_chan_menu("general", point(px(200.), px(230.)), cx)));
    draw(cx);
    assert!(bounds(cx, "chan-menu-unread").is_none());
}
