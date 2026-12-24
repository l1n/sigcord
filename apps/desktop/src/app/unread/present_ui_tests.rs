//! Toasts and Jump to Present on the demo, in a headless window: a toast
//! floats above the bar while the bar shows, never over its words, and
//! goes back where it rests once the bar goes. The rule is core's
//! (`present::notice_bottom`); the phone's notices keep above its bar too.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app on a fresh demo world, in #general, in front.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    // Toasts, never the OS's notifications.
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
    // In front, where the open chat is seen and not toasted.
    cx.update(|window, _| window.activate_window());
    let w = World { runtime, demo, app: app.unwrap() };
    let (app, sid) = (w.app.clone(), w.demo.server.0.clone());
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        })
    });
    until(cx, "#general open", |cx| cx.update(|_, cx| app.read(cx).selected_group.is_some() && !app.read(cx).messages.is_empty()));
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

/// A toast just now (toasts go after a few seconds of real time), drawn.
fn toast(w: &World, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    let app = w.app.clone();
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.toasts.clear();
            a.map_toast("Friend map".into(), "You're with Ada".into(), cx);
        })
    });
    draw(cx);
    cx.debug_bounds("toasts").expect("the toast drawn")
}

#[gpui_kit::test]
fn a_toast_floats_above_jump_to_present_never_over_it(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    // Enough to be more than a screen up in.
    let group = cx.update(|_, cx| app.read(cx).debug_group_of("general")).expect("#general");
    let you = w.demo.you.clone();
    w.runtime.block_on(async {
        for i in 1..=60 {
            you.send_text(&group, &format!("history {i}"), None).await.unwrap();
        }
    });
    until(cx, "our 60 in #general", |cx| cx.update(|_, cx| app.read(cx).messages.iter().any(|m| m.body == "history 60")));
    let window_h = cx.update(|window, _| window.viewport_size().height);

    // At the newest: no bar, and the toast rests above the composer.
    until(cx, "at the newest", |cx| cx.debug_bounds("present-bar").is_none());
    let rest = toast(&w, cx);
    assert_eq!(rest.bottom(), window_h - px(88.), "where toasts rest: {rest:?}");

    // Scrolled up to the top: the bar, and the toast above it, where it
    // had covered "Jump To Present".
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        })
    });
    until(cx, "Jump to Present", |cx| cx.debug_bounds("present-bar").is_some());
    let bar = cx.debug_bounds("present-bar").unwrap();
    let up = toast(&w, cx);
    assert!(up.left() < bar.right() && rest.bottom() > bar.top(), "resting, the toast {rest:?} would cover the bar {bar:?}");
    assert!(up.bottom() <= bar.top() - px(guild_core::present::NOTICE_GAP) + px(0.5), "the toast {up:?} above the bar {bar:?}");
    assert!(up.bottom() >= bar.top() - px(guild_core::present::NOTICE_GAP) - px(0.5), "just above it, not higher: {up:?} {bar:?}");

    // Jump to Present: the bar goes, and the toast rests where it did.
    cx.update(|_, cx| app.update(cx, |a, cx| a.jump_to_present(cx)));
    until(cx, "the bar gone", |cx| cx.debug_bounds("present-bar").is_none());
    assert_eq!(toast(&w, cx).bottom(), rest.bottom(), "back where toasts rest");
}

/// What's under the messages growing (a reply's bar over the composer)
/// lifts where a toast rests: above it, never over it, as the phone's
/// SnackBars rest above its composer.
#[gpui_kit::test]
fn a_toast_rests_above_what_grows_under_the_messages(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let window_h = cx.update(|window, _| window.viewport_size().height);
    let list_bottom = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).scroll.bounds().bottom());
    let rest = toast(&w, cx);
    assert_eq!(rest.bottom(), window_h - px(88.), "where toasts rest: {rest:?}");
    assert!(rest.bottom() <= list_bottom(cx), "above the composer already: {rest:?}");

    let group = cx.update(|_, cx| app.read(cx).debug_group_of("general")).expect("#general");
    let you = w.demo.you.clone();
    let at = w.runtime.block_on(async { you.send_text(&group, "which owl?", None).await.unwrap() });
    let target = MessageRef { group, author: w.demo.you.me(), sent_at: at };
    let before = list_bottom(cx);
    cx.update(|_, cx| app.update(cx, |a, cx| {
        a.reply = Some(Reply { target, author_name: "You".into(), text: "which owl?".into() });
        cx.notify();
    }));
    until(cx, "the reply's bar over the composer", |cx| list_bottom(cx) < before - px(8.));
    let up = toast(&w, cx);
    let top = list_bottom(cx);
    assert!(up.bottom() < rest.bottom(), "lifted: {up:?} from {rest:?}");
    assert!((up.bottom() - (top - px(guild_core::present::NOTICE_GAP))).abs() < px(0.5), "just above what's under the messages ({top:?}): {up:?}");
}
